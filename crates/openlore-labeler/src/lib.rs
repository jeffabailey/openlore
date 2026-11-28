//! `openlore-labeler` — Fifth composition root for the OpenLore Bluesky Philosophy Labeler (ADR-001).
//!
//! Isolates the `#atproto_label` P-256 signing key outside `openlore-indexer`
//! (Core-3 / ADR-023) and opens `index.duckdb` strictly read-only through
//! [`ports::LabelClaimReadPort`].

#![forbid(unsafe_code)]

pub mod http;

use base64::engine::general_purpose::{STANDARD, STANDARD_NO_PAD};
use base64::Engine;

pub use labeler_domain::{
    labeler_did_document, materialize_labels, query_labels, sign_label, verify_label, LabelCursor,
    LabelLimit, LabelSigningKey, LabelVal, LabelVerifyingKey, LabelerConfig, LabelerError,
    QueryLabelsPage, QueryLabelsRequest, SignedLabel, UnsignedLabel, UriPattern,
};

/// Default environment variable carrying the 32-byte P-256 labeler signing key
/// (64-char hex or base64).
pub const DEFAULT_SIGNING_KEY_ENV: &str = "OPENLORE_LABELER_SIGNING_KEY";

/// Decode a 32-byte P-256 signing key from hex (64 ASCII hex digits) or
/// standard/unpadded base64. Fails closed with a structured diagnostic.
pub fn parse_signing_key_material(raw: &str) -> Result<LabelSigningKey, LabelerError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(LabelerError::InvalidSigningKey {
            reason: "signing key material is empty".to_string(),
        });
    }
    if trimmed.len() == 64 && trimmed.bytes().all(|b| b.is_ascii_hexdigit()) {
        let mut bytes = [0u8; 32];
        let (pairs, _) = trimmed.as_bytes().as_chunks::<2>();
        for (i, chunk) in pairs.iter().enumerate() {
            let hi = hex_nibble(chunk[0]).ok_or_else(|| LabelerError::InvalidSigningKey {
                reason: "invalid hex digit in signing key".to_string(),
            })?;
            let lo = hex_nibble(chunk[1]).ok_or_else(|| LabelerError::InvalidSigningKey {
                reason: "invalid hex digit in signing key".to_string(),
            })?;
            bytes[i] = (hi << 4) | lo;
        }
        return LabelSigningKey::from_bytes(&bytes);
    }
    let decoded = STANDARD_NO_PAD
        .decode(trimmed)
        .or_else(|_| STANDARD.decode(trimmed))
        .map_err(|err| LabelerError::InvalidSigningKey {
            reason: format!("expected 64-char hex or base64 32-byte P-256 key: {err}"),
        })?;
    LabelSigningKey::from_bytes(&decoded)
}

/// Load the `#atproto_label` P-256 signing key from an environment variable.
/// Fails closed before binding any HTTP listener (B3 / Y3).
pub fn load_signing_key_from_env(env_var: &str) -> Result<LabelSigningKey, LabelerError> {
    let raw = std::env::var(env_var).map_err(|_| LabelerError::InvalidSigningKey {
        reason: format!("environment variable `{env_var}` is not set"),
    })?;
    parse_signing_key_material(&raw)
}

fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}
