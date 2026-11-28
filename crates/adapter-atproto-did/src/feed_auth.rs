//! `feed_auth` — ATProto service-auth JWT verifier (D7, ES256 / ES256K).
//!
//! Verifies Bluesky AppView service-auth Bearer JWTs presented on
//! `app.bsky.feed.getFeedSkeleton`:
//! - Base64url-no-pad `header.payload.signature` framing
//! - Header `alg` in `{"ES256", "ES256K"}`
//! - Claims `iss` (bare DID), `aud == expected_aud`, `exp > now`, `lxm == expected_lxm`
//! - Signature verification against the `#atproto` `publicKeyMultibase` key from
//!   the viewer's resolved DID document (`z`-prefixed base58btc multicodec
//!   `0x80 0x24` for P-256 / ES256 or `0xe7 0x01` for secp256k1 / ES256K).

use std::time::{SystemTime, UNIX_EPOCH};

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use claim_domain::Did;
use ports::FeedAuthError;

use crate::peer_resolve::resolve_peer_did;

/// Multicodec varint prefix for compressed P-256 (`0x1200` -> `[0x80, 0x24]`).
const MULTICODEC_P256_PUB: [u8; 2] = [0x80, 0x24];
/// Multicodec varint prefix for compressed secp256k1 (`0xe7` -> `[0xe7, 0x01]`).
const MULTICODEC_SECP256K1_PUB: [u8; 2] = [0xe7, 0x01];

/// Supported ATProto service-auth JWS algorithms.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ServiceJwtAlg {
    Es256,
    Es256k,
}

/// Parsed (unverified) parts of a service-auth JWT.
struct ParsedServiceJwt<'a> {
    alg: ServiceJwtAlg,
    signing_input: &'a str,
    signature_bytes: Vec<u8>,
    iss: Did,
    aud: String,
    exp: u64,
    lxm: Option<String>,
}

/// Verify an ATProto service-auth JWT by resolving the `iss` DID document's
/// `#atproto` verification method.
pub(crate) async fn verify_service_jwt(
    token: &str,
    expected_aud: &str,
    expected_lxm: &str,
) -> Result<Did, FeedAuthError> {
    let now_secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| FeedAuthError::Invalid)?
        .as_secs();
    let parsed = parse_and_check_claims(token, expected_aud, expected_lxm, now_secs)?;
    let iss_for_resolve = parsed.iss.clone();
    let peer_info = tokio::task::spawn_blocking(move || resolve_peer_did(&iss_for_resolve))
        .await
        .map_err(|_| FeedAuthError::Invalid)?
        .map_err(|_| FeedAuthError::Invalid)?;

    let multikey = peer_info
        .verification_methods
        .iter()
        .find(|m| m.id.ends_with("#atproto"))
        .or_else(|| peer_info.verification_methods.first())
        .map(|m| m.public_key_multibase.as_str())
        .ok_or(FeedAuthError::Invalid)?;

    verify_signature_with_multikey(&parsed, multikey)?;
    Ok(parsed.iss)
}

/// Pure verification helper over a pre-resolved multibase key and clock timestamp.
pub fn verify_jwt_with_multikey(
    token: &str,
    expected_aud: &str,
    expected_lxm: &str,
    public_key_multibase: &str,
    now_secs: u64,
) -> Result<Did, FeedAuthError> {
    let parsed = parse_and_check_claims(token, expected_aud, expected_lxm, now_secs)?;
    verify_signature_with_multikey(&parsed, public_key_multibase)?;
    Ok(parsed.iss)
}

fn parse_and_check_claims<'a>(
    token: &'a str,
    expected_aud: &str,
    expected_lxm: &str,
    now_secs: u64,
) -> Result<ParsedServiceJwt<'a>, FeedAuthError> {
    let trimmed = token.trim();
    if trimmed.is_empty() || expected_aud.trim().is_empty() || expected_lxm.trim().is_empty() {
        return Err(FeedAuthError::Invalid);
    }
    let mut parts = trimmed.split('.');
    let header_b64 = parts.next().ok_or(FeedAuthError::Invalid)?;
    let payload_b64 = parts.next().ok_or(FeedAuthError::Invalid)?;
    let sig_b64 = parts.next().ok_or(FeedAuthError::Invalid)?;
    if parts.next().is_some() {
        return Err(FeedAuthError::Invalid);
    }
    let dot_idx = header_b64.len() + 1 + payload_b64.len();
    let signing_input = &trimmed[..dot_idx];

    let header_bytes = URL_SAFE_NO_PAD
        .decode(header_b64)
        .map_err(|_| FeedAuthError::Invalid)?;
    let header: serde_json::Value =
        serde_json::from_slice(&header_bytes).map_err(|_| FeedAuthError::Invalid)?;
    let alg = match header.get("alg").and_then(|v| v.as_str()) {
        Some("ES256") => ServiceJwtAlg::Es256,
        Some("ES256K") => ServiceJwtAlg::Es256k,
        _ => return Err(FeedAuthError::Invalid),
    };

    let payload_bytes = URL_SAFE_NO_PAD
        .decode(payload_b64)
        .map_err(|_| FeedAuthError::Invalid)?;
    let payload: serde_json::Value =
        serde_json::from_slice(&payload_bytes).map_err(|_| FeedAuthError::Invalid)?;

    let iss_str = payload
        .get("iss")
        .and_then(|v| v.as_str())
        .ok_or(FeedAuthError::Invalid)?;
    if !iss_str.starts_with("did:") || iss_str.contains('#') {
        return Err(FeedAuthError::Invalid);
    }
    let aud = payload
        .get("aud")
        .and_then(|v| v.as_str())
        .ok_or(FeedAuthError::Invalid)?
        .to_string();
    if aud != expected_aud {
        return Err(FeedAuthError::Invalid);
    }
    let exp = payload
        .get("exp")
        .and_then(|v| v.as_u64())
        .ok_or(FeedAuthError::Invalid)?;
    if now_secs >= exp {
        return Err(FeedAuthError::Expired);
    }
    let lxm = payload
        .get("lxm")
        .and_then(|v| v.as_str())
        .map(str::to_string);
    if lxm.as_deref() != Some(expected_lxm) {
        return Err(FeedAuthError::Invalid);
    }

    let signature_bytes = URL_SAFE_NO_PAD
        .decode(sig_b64)
        .map_err(|_| FeedAuthError::Invalid)?;

    Ok(ParsedServiceJwt {
        alg,
        signing_input,
        signature_bytes,
        iss: Did(iss_str.to_string()),
        aud,
        exp,
        lxm,
    })
}

fn verify_signature_with_multikey(
    parsed: &ParsedServiceJwt<'_>,
    public_key_multibase: &str,
) -> Result<(), FeedAuthError> {
    let encoded = public_key_multibase
        .strip_prefix('z')
        .ok_or(FeedAuthError::Invalid)?;
    let decoded = decode_base58btc(encoded).ok_or(FeedAuthError::Invalid)?;
    if decoded.len() < 3 {
        return Err(FeedAuthError::Invalid);
    }
    let prefix = [decoded[0], decoded[1]];
    let key_bytes = &decoded[2..];

    match (parsed.alg, prefix) {
        (ServiceJwtAlg::Es256, MULTICODEC_P256_PUB) => {
            use p256::ecdsa::signature::Verifier;
            let vk = p256::ecdsa::VerifyingKey::from_sec1_bytes(key_bytes)
                .map_err(|_| FeedAuthError::Invalid)?;
            let sig = p256::ecdsa::Signature::from_slice(&parsed.signature_bytes)
                .map_err(|_| FeedAuthError::Invalid)?;
            vk.verify(parsed.signing_input.as_bytes(), &sig)
                .map_err(|_| FeedAuthError::Invalid)
        }
        (ServiceJwtAlg::Es256k, MULTICODEC_SECP256K1_PUB) => {
            use k256::ecdsa::signature::Verifier;
            let vk = k256::ecdsa::VerifyingKey::from_sec1_bytes(key_bytes)
                .map_err(|_| FeedAuthError::Invalid)?;
            let sig = k256::ecdsa::Signature::from_slice(&parsed.signature_bytes)
                .map_err(|_| FeedAuthError::Invalid)?;
            vk.verify(parsed.signing_input.as_bytes(), &sig)
                .map_err(|_| FeedAuthError::Invalid)
        }
        _ => Err(FeedAuthError::Invalid),
    }
}

/// Pure base58btc decoder (Bitcoin alphabet) for `z`-prefixed multibase keys.
fn decode_base58btc(input: &str) -> Option<Vec<u8>> {
    const ALPHABET: &[u8; 58] = b"123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz";
    let mut digits = vec![0u8];
    for byte in input.bytes() {
        let mut carry = ALPHABET.iter().position(|&c| c == byte)? as u32;
        for d in &mut digits {
            carry += u32::from(*d) * 58;
            *d = (carry & 0xff) as u8;
            carry >>= 8;
        }
        while carry > 0 {
            digits.push((carry & 0xff) as u8);
            carry >>= 8;
        }
    }
    let leading_zeros = input.bytes().take_while(|&b| b == b'1').count();
    let mut out = vec![0u8; leading_zeros];
    for &b in digits.iter().rev() {
        if out.len() == leading_zeros && b == 0 {
            continue;
        }
        out.push(b);
    }
    Some(out)
}
