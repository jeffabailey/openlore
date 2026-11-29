//! `labeler-domain` — Pure functional core for the OpenLore Bluesky Philosophy Labeler (ADR-001).
//!
//! Zero I/O, zero async runtime, zero wall-clock reads:
//! - Smart constructors (`LabelVal`, `UriPattern`, `LabelLimit`, `LabelCursor`,
//!   `LabelSigningKey`, `LabelVerifyingKey`, `LabelerConfig`, `QueryLabelsRequest`)
//! - ADR-071 self-attested eligibility and same-author soft-retraction state machine
//!   (`Absent | Active | Retracted`), reusing `claim_domain::retraction`
//! - Deterministic ATProto v1 DAG-CBOR P-256 low-S signing and verification
//! - `/.well-known/did.json` document projection with `#atproto_label` Multikey (`zDn...`)
//! - Deduplicated `uriPatterns` / `sources` filtering and keyset cursor pagination

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::fmt;

use base64::engine::general_purpose::STANDARD_NO_PAD;
use base64::Engine;
use chrono::{DateTime, SecondsFormat, Utc};
use ciborium::Value as CborValue;
use claim_domain::{ClaimLineage, Did, ReferenceType};
use lexicon::bsky_labeler::{
    AtprotoBytesDto, DidWebServiceDto, LabelDto, LabelerDidDocumentDto,
    LabelerVerificationMethodDto, QueryLabelsResponseDto, ATPROTO_LABEL_KEY_FRAGMENT,
    ATPROTO_LABEL_KEY_TYPE, ATPROTO_LABEL_SERVICE_ID, ATPROTO_LABEL_SERVICE_TYPE, DID_V1_CONTEXT,
    MULTIKEY_V1_CONTEXT,
};
use p256::ecdsa::signature::hazmat::{PrehashSigner, PrehashVerifier};
use p256::ecdsa::{Signature, SigningKey, VerifyingKey};
use ports::{IndexedClaim, PeerClaimProvenance};
use sha2::{Digest, Sha256};

/// ATProto label format version for signed labels (K5).
pub const ATPROTO_LABEL_VERSION: i64 = 1;

/// OpenLore philosophy object URI prefix (`org.openlore.philosophy.<slug>`).
pub const PHILOSOPHY_OBJECT_PREFIX: &str = "org.openlore.philosophy.";

/// Maximum byte length for an ATProto label `val` slug (K4).
pub const MAX_LABEL_VAL_BYTES: usize = 128;

/// Minimum allowed `limit` for `com.atproto.label.queryLabels` (K4).
pub const MIN_QUERY_LIMIT: u32 = 1;

/// Default `limit` when omitted from `com.atproto.label.queryLabels` (K4).
pub const DEFAULT_QUERY_LIMIT: u32 = 50;

/// Maximum allowed `limit` for `com.atproto.label.queryLabels` (K4).
pub const MAX_QUERY_LIMIT: u32 = 250;

/// Multicodec varint prefix for compressed P-256 public keys (`0x1200` -> `[0x80, 0x24]`).
const P256_MULTICODEC_PREFIX: [u8; 2] = [0x80, 0x24];

/// Domain errors returned by smart constructors, signing, verification, and request parsing.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LabelerError {
    #[error("WHAT: invalid label value {raw:?}; WHY: {reason}; HOW: use a lowercase [a-z0-9-]+ slug up to 128 bytes")]
    InvalidLabelVal { raw: String, reason: &'static str },

    #[error("WHAT: invalid uriPattern {raw:?}; WHY: {reason}; HOW: pass a non-empty whitespace-free URI or prefix ending with a single '*'")]
    InvalidUriPattern { raw: String, reason: &'static str },

    #[error("WHAT: missing uriPatterns; WHY: com.atproto.label.queryLabels requires at least one uriPatterns value; HOW: pass one or more uriPatterns query parameters")]
    EmptyUriPatterns,

    #[error("WHAT: invalid source DID {raw:?}; WHY: {reason}; HOW: pass a bare did:plc:... or did:web:... without #fragment or whitespace")]
    InvalidSourceDid { raw: String, reason: &'static str },

    #[error("WHAT: invalid limit {value}; WHY: queryLabels limit must be in 1..=250; HOW: omit limit for default 50 or pass an integer between 1 and 250")]
    InvalidLimit { value: u32 },

    #[error("WHAT: invalid cursor {raw:?}; WHY: {reason}; HOW: pass an opaque cursor returned by a previous queryLabels response (<did>::<val>)")]
    InvalidCursor { raw: String, reason: &'static str },

    #[error("WHAT: invalid P-256 signing key; WHY: {reason}; HOW: provide a valid 32-byte non-zero P-256 private scalar")]
    InvalidSigningKey { reason: String },

    #[error("WHAT: invalid P-256 Multikey; WHY: {reason}; HOW: provide a base58btc zDn... compressed P-256 Multikey")]
    InvalidMultikey { reason: String },

    #[error("WHAT: invalid labeler config field `{field}`; WHY: {reason}; HOW: configure a bare did:plc:/did:web: DID and an http(s):// serviceEndpoint")]
    InvalidConfig {
        field: &'static str,
        reason: &'static str,
    },

    #[error("WHAT: DAG-CBOR encoding failed; WHY: {detail}; HOW: ensure all unsigned label fields are valid UTF-8 and integers")]
    EncodingFailed { detail: String },

    #[error("WHAT: label signature verification failed; WHY: {detail}; HOW: sign SHA-256(DAG-CBOR(unsigned)) with deterministic low-S P-256 ECDSA")]
    SignatureVerificationFailed { detail: String },
}

/// Validate a bare ATProto DID (`did:plc:...` or `did:web:...`, no `#fragment`, no whitespace).
pub fn validate_bare_did(raw: &str) -> Result<Did, LabelerError> {
    if raw.is_empty() {
        return Err(LabelerError::InvalidSourceDid {
            raw: raw.to_string(),
            reason: "DID is empty",
        });
    }
    if raw.chars().any(char::is_whitespace) {
        return Err(LabelerError::InvalidSourceDid {
            raw: raw.to_string(),
            reason: "DID must not contain whitespace",
        });
    }
    if raw.contains('#') {
        return Err(LabelerError::InvalidSourceDid {
            raw: raw.to_string(),
            reason: "DID must be bare without #fragment",
        });
    }
    let suffix = raw
        .strip_prefix("did:plc:")
        .or_else(|| raw.strip_prefix("did:web:"));
    match suffix {
        Some(id) if !id.is_empty() => Ok(Did(raw.to_string())),
        _ => Err(LabelerError::InvalidSourceDid {
            raw: raw.to_string(),
            reason: "DID must start with did:plc: or did:web: followed by a non-empty identifier",
        }),
    }
}

/// Validated OpenLore Bluesky Labeler service identity and public endpoint.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LabelerConfig {
    did: Did,
    service_endpoint: String,
}

impl LabelerConfig {
    /// Construct a validated [`LabelerConfig`].
    pub fn new(
        did: impl Into<String>,
        service_endpoint: impl Into<String>,
    ) -> Result<Self, LabelerError> {
        let did_raw = did.into();
        let did = validate_bare_did(&did_raw).map_err(|_| LabelerError::InvalidConfig {
            field: "did",
            reason: "must be a bare did:plc:... or did:web:... without whitespace or #fragment",
        })?;

        let endpoint = service_endpoint.into();
        let rest = endpoint
            .strip_prefix("https://")
            .or_else(|| endpoint.strip_prefix("http://"));
        let valid_endpoint = matches!(rest, Some(host) if !host.is_empty())
            && !endpoint.chars().any(char::is_whitespace);
        if !valid_endpoint {
            return Err(LabelerError::InvalidConfig {
                field: "service_endpoint",
                reason: "must be a whitespace-free http:// or https:// URL with a non-empty host",
            });
        }

        Ok(Self {
            did,
            service_endpoint: endpoint,
        })
    }

    pub fn did(&self) -> &Did {
        &self.did
    }

    pub fn service_endpoint(&self) -> &str {
        &self.service_endpoint
    }
}

/// Validated ATProto label value slug (`[a-z0-9-]+`, 1..=128 bytes).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LabelVal(String);

impl LabelVal {
    /// Parse a raw label slug (`[a-z0-9-]+`, 1..=128 bytes).
    pub fn parse(raw: &str) -> Result<Self, LabelerError> {
        if raw.is_empty() {
            return Err(LabelerError::InvalidLabelVal {
                raw: raw.to_string(),
                reason: "label value must not be empty",
            });
        }
        if raw.len() > MAX_LABEL_VAL_BYTES {
            return Err(LabelerError::InvalidLabelVal {
                raw: raw.to_string(),
                reason: "label value exceeds 128 bytes",
            });
        }
        if !raw
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        {
            return Err(LabelerError::InvalidLabelVal {
                raw: raw.to_string(),
                reason: "label value must match [a-z0-9-]+",
            });
        }
        Ok(Self(raw.to_string()))
    }

    /// Derive a [`LabelVal`] from an OpenLore philosophy object URI
    /// (`org.openlore.philosophy.<slug>`).
    pub fn from_philosophy_object(object: &str) -> Result<Self, LabelerError> {
        let slug = object
            .strip_prefix(PHILOSOPHY_OBJECT_PREFIX)
            .ok_or_else(|| LabelerError::InvalidLabelVal {
                raw: object.to_string(),
                reason: "object URI must start with `org.openlore.philosophy.`",
            })?;
        Self::parse(slug)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Validated ATProto `uriPatterns` matcher (exact URI, trailing `prefix*`, or global `*`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UriPattern {
    Global,
    Prefix(String),
    Exact(String),
}

impl UriPattern {
    /// Parse and validate one `uriPatterns` entry (K4).
    pub fn parse(raw: &str) -> Result<Self, LabelerError> {
        if raw.is_empty() {
            return Err(LabelerError::InvalidUriPattern {
                raw: raw.to_string(),
                reason: "uriPattern must not be empty",
            });
        }
        if raw.chars().any(char::is_whitespace) {
            return Err(LabelerError::InvalidUriPattern {
                raw: raw.to_string(),
                reason: "uriPattern must not contain whitespace",
            });
        }
        if raw == "*" {
            return Ok(Self::Global);
        }
        if let Some(prefix) = raw.strip_suffix('*') {
            if prefix.contains('*') || prefix.is_empty() {
                return Err(LabelerError::InvalidUriPattern {
                    raw: raw.to_string(),
                    reason: "wildcard '*' is allowed only once as a trailing suffix or sole '*'",
                });
            }
            return Ok(Self::Prefix(prefix.to_string()));
        }
        if raw.contains('*') {
            return Err(LabelerError::InvalidUriPattern {
                raw: raw.to_string(),
                reason: "wildcard '*' is allowed only as a trailing suffix or sole '*'",
            });
        }
        Ok(Self::Exact(raw.to_string()))
    }

    /// True if `uri` satisfies this pattern.
    #[must_use]
    pub fn matches(&self, uri: &str) -> bool {
        match self {
            Self::Global => true,
            Self::Prefix(prefix) => uri.starts_with(prefix),
            Self::Exact(exact) => uri == exact,
        }
    }
}

/// Bounded page size in `1..=250` (default 50) for `com.atproto.label.queryLabels`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LabelLimit(u32);

impl LabelLimit {
    /// Construct a bounded [`LabelLimit`] in `1..=250`.
    pub fn try_new(value: u32) -> Result<Self, LabelerError> {
        if (MIN_QUERY_LIMIT..=MAX_QUERY_LIMIT).contains(&value) {
            Ok(Self(value))
        } else {
            Err(LabelerError::InvalidLimit { value })
        }
    }

    pub const fn value(self) -> u32 {
        self.0
    }

    pub const fn as_usize(self) -> usize {
        self.0 as usize
    }
}

impl Default for LabelLimit {
    fn default() -> Self {
        Self(DEFAULT_QUERY_LIMIT)
    }
}

/// Canonical keyset pagination cursor (`<did>::<val>`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LabelCursor {
    uri: Did,
    val: LabelVal,
}

impl LabelCursor {
    /// Parse a canonical `<did>::<val>` cursor.
    pub fn parse(raw: &str) -> Result<Self, LabelerError> {
        let Some((did_part, val_part)) = raw.split_once("::") else {
            return Err(LabelerError::InvalidCursor {
                raw: raw.to_string(),
                reason: "cursor must have canonical `<did>::<val>` format",
            });
        };
        let uri = validate_bare_did(did_part).map_err(|_| LabelerError::InvalidCursor {
            raw: raw.to_string(),
            reason: "cursor DID segment must be a bare did:plc:... or did:web:...",
        })?;
        let val = LabelVal::parse(val_part).map_err(|_| LabelerError::InvalidCursor {
            raw: raw.to_string(),
            reason: "cursor val segment must match [a-z0-9-]+ up to 128 bytes",
        })?;
        Ok(Self { uri, val })
    }

    /// Construct a cursor from a validated `(uri, val)` pair.
    #[must_use]
    pub fn from_pair(uri: Did, val: LabelVal) -> Self {
        Self { uri, val }
    }

    /// Serialize to canonical `<did>::<val>` wire format.
    #[must_use]
    pub fn encode(&self) -> String {
        format!("{}::{}", self.uri.0, self.val.as_str())
    }

    /// Keyset comparison tuple `(uri, val)`.
    #[must_use]
    pub fn key(&self) -> (&str, &str) {
        (self.uri.0.as_str(), self.val.as_str())
    }
}

/// Validated `com.atproto.label.queryLabels` request (private fields enforce C3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueryLabelsRequest {
    uri_patterns: Vec<UriPattern>,
    sources: Vec<Did>,
    limit: LabelLimit,
    cursor: Option<LabelCursor>,
}

impl QueryLabelsRequest {
    /// Validate raw query parameters into a [`QueryLabelsRequest`] (K4 / C3).
    pub fn parse(
        uri_patterns: &[String],
        sources: &[String],
        limit: Option<u32>,
        cursor: Option<&str>,
    ) -> Result<Self, LabelerError> {
        if uri_patterns.is_empty() {
            return Err(LabelerError::EmptyUriPatterns);
        }
        let parsed_patterns = uri_patterns
            .iter()
            .map(|raw| UriPattern::parse(raw))
            .collect::<Result<Vec<_>, _>>()?;
        let parsed_sources = sources
            .iter()
            .map(|raw| validate_bare_did(raw))
            .collect::<Result<Vec<_>, _>>()?;
        let parsed_limit = match limit {
            Some(v) => LabelLimit::try_new(v)?,
            None => LabelLimit::default(),
        };
        let parsed_cursor = cursor.map(LabelCursor::parse).transpose()?;

        Ok(Self {
            uri_patterns: parsed_patterns,
            sources: parsed_sources,
            limit: parsed_limit,
            cursor: parsed_cursor,
        })
    }

    pub fn uri_patterns(&self) -> &[UriPattern] {
        &self.uri_patterns
    }

    pub fn sources(&self) -> &[Did] {
        &self.sources
    }

    pub fn limit(&self) -> LabelLimit {
        self.limit
    }

    pub fn cursor(&self) -> Option<&LabelCursor> {
        self.cursor.as_ref()
    }
}

/// P-256 ECDSA signing key for `#atproto_label` signatures.
/// Redacts secret material in `Debug`.
#[derive(Clone)]
pub struct LabelSigningKey {
    inner: SigningKey,
}

impl fmt::Debug for LabelSigningKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LabelSigningKey")
            .field("public_key_multibase", &self.verifying_key().to_multibase())
            .finish()
    }
}

impl LabelSigningKey {
    /// Construct a [`LabelSigningKey`] from an exact 32-byte P-256 private scalar.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, LabelerError> {
        if bytes.len() != 32 {
            return Err(LabelerError::InvalidSigningKey {
                reason: format!("expected exactly 32 bytes, got {}", bytes.len()),
            });
        }
        let inner =
            SigningKey::from_slice(bytes).map_err(|err| LabelerError::InvalidSigningKey {
                reason: format!("invalid P-256 scalar: {err}"),
            })?;
        Ok(Self { inner })
    }

    /// Derive the corresponding public [`LabelVerifyingKey`].
    #[must_use]
    pub fn verifying_key(&self) -> LabelVerifyingKey {
        LabelVerifyingKey {
            inner: *self.inner.verifying_key(),
        }
    }
}

/// P-256 ECDSA verifying key for `#atproto_label` signatures and `zDn...` Multikey encoding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LabelVerifyingKey {
    inner: VerifyingKey,
}

impl LabelVerifyingKey {
    /// Encode as W3C / ATProto compressed P-256 Multikey (`zDn...`):
    /// `base58btc([0x80, 0x24] || compressed_sec1_point)`.
    #[must_use]
    pub fn to_multibase(&self) -> String {
        let compressed = self.inner.to_encoded_point(true);
        let mut buf = Vec::with_capacity(2 + compressed.as_bytes().len());
        buf.extend_from_slice(&P256_MULTICODEC_PREFIX);
        buf.extend_from_slice(compressed.as_bytes());
        multibase::encode(multibase::Base::Base58Btc, buf)
    }

    /// Decode a `zDn...` compressed P-256 Multikey into a [`LabelVerifyingKey`].
    pub fn from_multibase(encoded: &str) -> Result<Self, LabelerError> {
        let (base, raw) =
            multibase::decode(encoded).map_err(|err| LabelerError::InvalidMultikey {
                reason: format!("multibase decode failed: {err}"),
            })?;
        if base != multibase::Base::Base58Btc {
            return Err(LabelerError::InvalidMultikey {
                reason: format!("expected Base58Btc ('z'), got {base:?}"),
            });
        }
        if raw.len() != 35 {
            return Err(LabelerError::InvalidMultikey {
                reason: format!(
                    "expected 35 bytes (2-byte prefix + 33-byte SEC1), got {}",
                    raw.len()
                ),
            });
        }
        if raw[..2] != P256_MULTICODEC_PREFIX {
            return Err(LabelerError::InvalidMultikey {
                reason: format!(
                    "expected P-256 multicodec [0x80, 0x24], got {:?}",
                    &raw[..2]
                ),
            });
        }
        let inner = VerifyingKey::from_sec1_bytes(&raw[2..]).map_err(|err| {
            LabelerError::InvalidMultikey {
                reason: format!("invalid compressed SEC1 point: {err}"),
            }
        })?;
        Ok(Self { inner })
    }
}

/// Unsigned ATProto v1 label ready for deterministic DAG-CBOR P-256 signing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnsignedLabel {
    pub ver: i64,
    pub src: Did,
    pub uri: Did,
    pub val: LabelVal,
    pub neg: bool,
    pub cts: DateTime<Utc>,
}

impl UnsignedLabel {
    /// Construct a v1 positive or negation unsigned label.
    #[must_use]
    pub fn v1(src: Did, uri: Did, val: LabelVal, neg: bool, cts: DateTime<Utc>) -> Self {
        Self {
            ver: ATPROTO_LABEL_VERSION,
            src,
            uri,
            val,
            neg,
            cts,
        }
    }

    /// Format `cts` as deterministic RFC 3339 UTC with millisecond precision.
    #[must_use]
    pub fn cts_rfc3339(&self) -> String {
        self.cts.to_rfc3339_opts(SecondsFormat::Millis, true)
    }

    /// Encode this unsigned label into RFC 8949 / DAG-CBOR canonical map order:
    /// `cts`, optional `neg` (only when `true`), `src`, `uri`, `val`, `ver`.
    pub fn to_dag_cbor(&self) -> Result<Vec<u8>, LabelerError> {
        let mut entries: Vec<(CborValue, CborValue)> = Vec::with_capacity(6);
        entries.push((
            CborValue::Text("cts".into()),
            CborValue::Text(self.cts_rfc3339()),
        ));
        if self.neg {
            entries.push((CborValue::Text("neg".into()), CborValue::Bool(true)));
        }
        entries.push((
            CborValue::Text("src".into()),
            CborValue::Text(self.src.0.clone()),
        ));
        entries.push((
            CborValue::Text("uri".into()),
            CborValue::Text(self.uri.0.clone()),
        ));
        entries.push((
            CborValue::Text("val".into()),
            CborValue::Text(self.val.as_str().to_string()),
        ));
        entries.push((
            CborValue::Text("ver".into()),
            CborValue::Integer(self.ver.into()),
        ));

        let mut buf = Vec::new();
        ciborium::into_writer(&CborValue::Map(entries), &mut buf).map_err(|err| {
            LabelerError::EncodingFailed {
                detail: err.to_string(),
            }
        })?;
        Ok(buf)
    }
}

/// Cryptographically signed ATProto v1 label (private fields enforce C2:
/// only constructible via [`sign_label`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignedLabel {
    unsigned: UnsignedLabel,
    sig: [u8; 64],
}

impl SignedLabel {
    pub fn unsigned(&self) -> &UnsignedLabel {
        &self.unsigned
    }

    pub fn ver(&self) -> i64 {
        self.unsigned.ver
    }

    pub fn src(&self) -> &Did {
        &self.unsigned.src
    }

    pub fn uri(&self) -> &Did {
        &self.unsigned.uri
    }

    pub fn val(&self) -> &LabelVal {
        &self.unsigned.val
    }

    pub fn neg(&self) -> bool {
        self.unsigned.neg
    }

    pub fn cts(&self) -> DateTime<Utc> {
        self.unsigned.cts
    }

    pub fn sig_bytes(&self) -> &[u8; 64] {
        &self.sig
    }

    /// Project to the ATProto v1 wire DTO (`neg` omitted when positive).
    #[must_use]
    pub fn to_dto(&self) -> LabelDto {
        LabelDto {
            ver: self.unsigned.ver,
            src: self.unsigned.src.0.clone(),
            uri: self.unsigned.uri.0.clone(),
            val: self.unsigned.val.as_str().to_string(),
            neg: self.unsigned.neg.then_some(true),
            cts: self.unsigned.cts_rfc3339(),
            sig: AtprotoBytesDto {
                bytes: STANDARD_NO_PAD.encode(self.sig),
            },
        }
    }
}

/// Deterministically sign an [`UnsignedLabel`] with RFC 6979 P-256 low-S ECDSA
/// over `SHA-256(DAG-CBOR(unsigned))` (D3 / K5 / L2).
pub fn sign_label(
    unsigned: &UnsignedLabel,
    signing_key: &LabelSigningKey,
) -> Result<SignedLabel, LabelerError> {
    let cbor = unsigned.to_dag_cbor()?;
    let digest = Sha256::digest(&cbor);
    let raw_sig: Signature =
        signing_key
            .inner
            .sign_prehash(&digest)
            .map_err(|err| LabelerError::EncodingFailed {
                detail: format!("P-256 sign_prehash failed: {err}"),
            })?;
    let low_s = raw_sig.normalize_s().unwrap_or(raw_sig);
    let sig_slice = low_s.to_bytes();
    let mut sig = [0u8; 64];
    sig.copy_from_slice(&sig_slice);
    Ok(SignedLabel {
        unsigned: unsigned.clone(),
        sig,
    })
}

/// Verify a [`SignedLabel`]'s 64-byte low-S P-256 ECDSA signature over
/// `SHA-256(DAG-CBOR(unsigned))` against `verifying_key` (L2).
pub fn verify_label(
    signed: &SignedLabel,
    verifying_key: &LabelVerifyingKey,
) -> Result<(), LabelerError> {
    let sig = Signature::from_slice(&signed.sig).map_err(|err| {
        LabelerError::SignatureVerificationFailed {
            detail: format!("malformed 64-byte compact signature: {err}"),
        }
    })?;
    if sig.normalize_s().is_some() {
        return Err(LabelerError::SignatureVerificationFailed {
            detail: "signature is not low-S normalized".to_string(),
        });
    }
    let cbor = signed.unsigned.to_dag_cbor()?;
    let digest = Sha256::digest(&cbor);
    verifying_key
        .inner
        .verify_prehash(&digest, &sig)
        .map_err(|err| LabelerError::SignatureVerificationFailed {
            detail: format!("P-256 verify_prehash failed: {err}"),
        })
}

/// Per-`(uri, val)` ADR-071 label state (`Absent` is represented by absence from the map).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EligibleLabelState {
    Active { cts: DateTime<Utc> },
    Retracted { cts: DateTime<Utc> },
}

impl EligibleLabelState {
    fn from_indexed(claims: &[IndexedClaim]) -> BTreeMap<(String, LabelVal), Self> {
        let lineages: Vec<ClaimLineage<'_>> = claims
            .iter()
            .map(|c| ClaimLineage {
                author_did: c.author_did.0.as_str(),
                cid: c.cid.0.as_str(),
                references: &c.references,
            })
            .collect();

        // Pre-index latest same-author retraction timestamp per (author_did, target_cid)
        // in a single O(N) pass so both retraction check and D7 timestamp lookup are O(1).
        let mut latest_retraction_cts: std::collections::HashMap<(&str, &str), DateTime<Utc>> =
            std::collections::HashMap::new();
        for claim in claims {
            for reference in &claim.references {
                if reference.ref_type == ReferenceType::Retracts {
                    let key = (claim.author_did.0.as_str(), reference.cid.0.as_str());
                    latest_retraction_cts
                        .entry(key)
                        .and_modify(|ts| {
                            if claim.composed_at > *ts {
                                *ts = claim.composed_at;
                            }
                        })
                        .or_insert(claim.composed_at);
                }
            }
        }

        let mut states: BTreeMap<(String, LabelVal), Self> = BTreeMap::new();

        for (claim, lineage) in claims.iter().zip(&lineages) {
            // Core-1 / ADR-071 eligibility gate:
            // 1. Provenance must be SelfAttested
            if claim.provenance != PeerClaimProvenance::SelfAttested {
                continue;
            }
            // 2. author_did must be a valid bare DID and match verified_against exactly
            if validate_bare_did(&claim.author_did.0).is_err()
                || claim.verified_against.0 != claim.author_did.0
            {
                continue;
            }
            // 3. Retraction marker claims themselves never emit positive philosophy labels
            if lineage.is_retraction() {
                continue;
            }
            // 4. Object must be a valid org.openlore.philosophy.<slug>
            let Ok(val) = LabelVal::from_philosophy_object(&claim.object) else {
                continue;
            };

            let key = (claim.author_did.0.clone(), val);
            let retraction_cts = latest_retraction_cts
                .get(&(claim.author_did.0.as_str(), claim.cid.0.as_str()))
                .copied();

            if let Some(retraction_cts) = retraction_cts {
                match states.get_mut(&key) {
                    Some(Self::Active { .. }) => {
                        // Active sibling claim dominates retracted claim.
                    }
                    Some(Self::Retracted { cts }) => {
                        if retraction_cts > *cts {
                            *cts = retraction_cts;
                        }
                    }
                    None => {
                        states.insert(
                            key,
                            Self::Retracted {
                                cts: retraction_cts,
                            },
                        );
                    }
                }
            } else {
                match states.get_mut(&key) {
                    Some(Self::Active { cts }) => {
                        if claim.composed_at > *cts {
                            *cts = claim.composed_at;
                        }
                    }
                    Some(slot @ Self::Retracted { .. }) => {
                        *slot = Self::Active {
                            cts: claim.composed_at,
                        };
                    }
                    None => {
                        states.insert(
                            key,
                            Self::Active {
                                cts: claim.composed_at,
                            },
                        );
                    }
                }
            }
        }

        states
    }
}

/// Project an atomic snapshot of `IndexedClaim`s into deterministically ordered
/// `(uri ASC, val ASC)` signed ATProto v1 labels (L1, D7).
pub fn materialize_labels(
    labeler_did: &Did,
    claims: &[IndexedClaim],
    signing_key: &LabelSigningKey,
) -> Result<Vec<SignedLabel>, LabelerError> {
    let states = EligibleLabelState::from_indexed(claims);
    let mut signed = Vec::with_capacity(states.len());
    for ((uri, val), state) in states {
        let (neg, cts) = match state {
            EligibleLabelState::Active { cts } => (false, cts),
            EligibleLabelState::Retracted { cts } => (true, cts),
        };
        let unsigned = UnsignedLabel::v1(labeler_did.clone(), Did(uri), val, neg, cts);
        signed.push(sign_label(&unsigned, signing_key)?);
    }
    Ok(signed)
}

/// Project `/.well-known/did.json` advertising `#atproto_label` service and `zDn...` Multikey (O1, K5).
#[must_use]
pub fn labeler_did_document(
    config: &LabelerConfig,
    verifying_key: &LabelVerifyingKey,
) -> LabelerDidDocumentDto {
    LabelerDidDocumentDto {
        context: vec![DID_V1_CONTEXT.to_string(), MULTIKEY_V1_CONTEXT.to_string()],
        id: config.did().0.clone(),
        verification_method: vec![LabelerVerificationMethodDto {
            id: format!("{}{}", config.did().0, ATPROTO_LABEL_KEY_FRAGMENT),
            key_type: ATPROTO_LABEL_KEY_TYPE.to_string(),
            controller: config.did().0.clone(),
            public_key_multibase: verifying_key.to_multibase(),
        }],
        service: vec![DidWebServiceDto {
            id: ATPROTO_LABEL_SERVICE_ID.to_string(),
            service_type: ATPROTO_LABEL_SERVICE_TYPE.to_string(),
            service_endpoint: config.service_endpoint().to_string(),
        }],
    }
}

/// One page returned by [`query_labels`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueryLabelsPage {
    pub labels: Vec<SignedLabel>,
    pub cursor: Option<LabelCursor>,
}

impl QueryLabelsPage {
    /// Convert to ATProto `com.atproto.label.queryLabels` wire DTO.
    #[must_use]
    pub fn to_dto(&self) -> QueryLabelsResponseDto {
        QueryLabelsResponseDto {
            cursor: self.cursor.as_ref().map(LabelCursor::encode),
            labels: self.labels.iter().map(SignedLabel::to_dto).collect(),
        }
    }
}

/// Filter, deduplicate, order `(uri ASC, val ASC)`, and keyset-paginate signed labels (L3, L4).
#[must_use]
pub fn query_labels(labels: &[SignedLabel], request: &QueryLabelsRequest) -> QueryLabelsPage {
    let mut deduped: BTreeMap<(&str, &str), &SignedLabel> = BTreeMap::new();

    for label in labels {
        let source_allowed =
            request.sources().is_empty() || request.sources().iter().any(|src| src == label.src());
        if !source_allowed {
            continue;
        }
        let pattern_matches = request
            .uri_patterns()
            .iter()
            .any(|pattern| pattern.matches(&label.uri().0));
        if !pattern_matches {
            continue;
        }
        let key = (label.uri().0.as_str(), label.val().as_str());
        if let Some(cursor) = request.cursor() {
            if key <= cursor.key() {
                continue;
            }
        }
        deduped.entry(key).or_insert(label);
    }

    let limit = request.limit().as_usize();
    let mut iter = deduped.into_values();
    let mut page: Vec<SignedLabel> = Vec::with_capacity(limit);
    for label in iter.by_ref().take(limit) {
        page.push(label.clone());
    }
    let has_more = iter.next().is_some();
    let next_cursor = if has_more {
        page.last()
            .map(|last| LabelCursor::from_pair(last.uri().clone(), last.val().clone()))
    } else {
        None
    };

    QueryLabelsPage {
        labels: page,
        cursor: next_cursor,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;
    use claim_domain::{Cid, ClaimReference, KeyId, ReferenceType};
    use ports::AuthorRelationship;
    use proptest::prelude::*;
    use std::collections::{BTreeMap, BTreeSet};

    const TEST_KEY: [u8; 32] = [
        0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88, 0x99, 0xaa, 0xbb, 0xcc, 0xdd, 0xee, 0xff,
        0x01, 0x23, 0x45, 0x67, 0x89, 0xab, 0xcd, 0xef, 0x10, 0x20, 0x30, 0x40, 0x50, 0x60, 0x70,
        0x80, 0x90,
    ];

    fn test_signing_key() -> LabelSigningKey {
        LabelSigningKey::from_bytes(&TEST_KEY).expect("valid test P-256 key")
    }

    fn labeler_did() -> Did {
        Did("did:web:labeler.openlore.org".to_string())
    }

    // -------------------------------------------------------------------------
    // Smart constructor acceptance + refusal tests (nw-type-level-design)
    // -------------------------------------------------------------------------

    #[test]
    fn label_val_accepts_valid_and_refuses_invalid() {
        assert_eq!(
            LabelVal::from_philosophy_object("org.openlore.philosophy.local-first")
                .expect("valid philosophy object")
                .as_str(),
            "local-first"
        );
        assert!(LabelVal::from_philosophy_object("local-first").is_err());
        assert!(LabelVal::from_philosophy_object("org.openlore.philosophy.").is_err());
        assert!(LabelVal::from_philosophy_object("org.openlore.philosophy.Local_First").is_err());
        let too_long = format!("org.openlore.philosophy.{}", "a".repeat(129));
        assert!(LabelVal::from_philosophy_object(&too_long).is_err());
    }

    #[test]
    fn uri_pattern_accepts_valid_and_refuses_invalid() {
        assert_eq!(UriPattern::parse("*").unwrap(), UriPattern::Global);
        assert_eq!(
            UriPattern::parse("did:plc:sam*").unwrap(),
            UriPattern::Prefix("did:plc:sam".to_string())
        );
        assert_eq!(
            UriPattern::parse("did:plc:sam").unwrap(),
            UriPattern::Exact("did:plc:sam".to_string())
        );
        assert!(UriPattern::parse("").is_err());
        assert!(UriPattern::parse("did:plc:sam ").is_err());
        assert!(UriPattern::parse("did:*:sam").is_err());
        assert!(UriPattern::parse("did:plc:sam**").is_err());
    }

    #[test]
    fn label_limit_enforces_1_to_250() {
        assert_eq!(LabelLimit::default().value(), 50);
        assert_eq!(LabelLimit::try_new(1).unwrap().value(), 1);
        assert_eq!(LabelLimit::try_new(250).unwrap().value(), 250);
        assert!(LabelLimit::try_new(0).is_err());
        assert!(LabelLimit::try_new(251).is_err());
    }

    #[test]
    fn label_cursor_round_trips_and_refuses_malformed() {
        let parsed = LabelCursor::parse("did:plc:sam::local-first").unwrap();
        assert_eq!(parsed.encode(), "did:plc:sam::local-first");
        assert!(LabelCursor::parse("did:plc:sam").is_err());
        assert!(LabelCursor::parse("did:plc:sam#key::local-first").is_err());
        assert!(LabelCursor::parse("not-a-did::local-first").is_err());
        assert!(LabelCursor::parse("did:plc:sam::INVALID").is_err());
    }

    #[test]
    fn signing_key_and_multikey_reject_invalid_inputs() {
        assert!(LabelSigningKey::from_bytes(&[0u8; 31]).is_err());
        assert!(LabelSigningKey::from_bytes(&[0u8; 32]).is_err());
        let key = test_signing_key();
        let mb = key.verifying_key().to_multibase();
        assert!(mb.starts_with("zDn"), "expected zDn prefix, got {mb}");
        assert_eq!(
            LabelVerifyingKey::from_multibase(&mb).unwrap(),
            key.verifying_key()
        );
        assert!(LabelVerifyingKey::from_multibase("not-multibase").is_err());
    }

    // -------------------------------------------------------------------------
    // Proptest L1: ADR-071 provenance and soft-retraction law
    // -------------------------------------------------------------------------

    const DIDS: [&str; 4] = [
        "did:plc:alice",
        "did:plc:bob",
        "did:plc:carol",
        "did:plc:sam",
    ];
    const SLUGS: [&str; 3] = ["local-first", "memory-safety", "type-safety"];

    #[derive(Debug, Clone)]
    struct ClaimSpec {
        author_idx: usize,
        slug_idx: usize,
        provenance_mode: u8, // 0=SelfAttested, 1=AppSigned, 2=ForeignVerifiedAgainst, 3=FragmentVerifiedAgainst
        ts_offset: i64,
        retracts_target: Option<usize>,
    }

    fn arb_claim_specs() -> impl Strategy<Value = Vec<ClaimSpec>> {
        proptest::collection::vec(
            (
                0..DIDS.len(),
                0..SLUGS.len(),
                0u8..4u8,
                1i64..1000i64,
                proptest::option::of(0usize..12usize),
            )
                .prop_map(
                    |(author_idx, slug_idx, provenance_mode, ts_offset, retracts_target)| {
                        ClaimSpec {
                            author_idx,
                            slug_idx,
                            provenance_mode,
                            ts_offset,
                            retracts_target,
                        }
                    },
                ),
            0..16,
        )
    }

    fn build_indexed_claims(specs: &[ClaimSpec]) -> Vec<IndexedClaim> {
        specs
            .iter()
            .enumerate()
            .map(|(i, spec)| {
                let author = DIDS[spec.author_idx];
                let (provenance, verified_against) = match spec.provenance_mode {
                    0 => (PeerClaimProvenance::SelfAttested, author.to_string()),
                    1 => (
                        PeerClaimProvenance::AppSigned,
                        format!("{author}#org.openlore.application"),
                    ),
                    2 => (
                        PeerClaimProvenance::SelfAttested,
                        DIDS[(spec.author_idx + 1) % DIDS.len()].to_string(),
                    ),
                    _ => (
                        PeerClaimProvenance::SelfAttested,
                        format!("{author}#atproto"),
                    ),
                };
                let references = match spec.retracts_target {
                    Some(target) if target < i => vec![ClaimReference {
                        ref_type: ReferenceType::Retracts,
                        cid: Cid(format!("bafycid{target:04}")),
                    }],
                    _ => Vec::new(),
                };
                IndexedClaim {
                    author_did: Did(author.to_string()),
                    cid: Cid(format!("bafycid{i:04}")),
                    subject: format!("github:dev/repo-{i}"),
                    predicate: "practices".to_string(),
                    object: format!("{PHILOSOPHY_OBJECT_PREFIX}{}", SLUGS[spec.slug_idx]),
                    confidence: 0.9,
                    composed_at: Utc
                        .timestamp_millis_opt(1_730_000_000_000 + spec.ts_offset * 1000)
                        .single()
                        .unwrap(),
                    verified_against: KeyId(verified_against),
                    evidence: Vec::new(),
                    references,
                    relationship: AuthorRelationship::NetworkUnfollowed,
                    provenance,
                }
            })
            .collect()
    }

    proptest! {
        #[test]
        fn law_l1_adr071_provenance_and_soft_retraction(specs in arb_claim_specs()) {
            let claims = build_indexed_claims(&specs);
            let key = test_signing_key();
            let emitted = materialize_labels(&labeler_did(), &claims, &key).unwrap();

            // Independent reference set-comprehension over raw claims
            let mut active_pairs: BTreeSet<(String, String)> = BTreeSet::new();
            let mut retracted_pairs: BTreeSet<(String, String)> = BTreeSet::new();

            for c in &claims {
                let is_retraction_claim = c.references.iter().any(|r| r.ref_type == ReferenceType::Retracts);
                let is_self_attested_eligible = c.provenance == PeerClaimProvenance::SelfAttested
                    && c.verified_against.0 == c.author_did.0
                    && !c.author_did.0.contains('#')
                    && !is_retraction_claim;
                if !is_self_attested_eligible {
                    continue;
                }
                let val = c.object.strip_prefix(PHILOSOPHY_OBJECT_PREFIX).unwrap().to_string();
                let is_same_author_retracted = claims.iter().any(|m| {
                    m.author_did.0 == c.author_did.0
                        && m.references.iter().any(|r| r.ref_type == ReferenceType::Retracts && r.cid == c.cid)
                });
                if is_same_author_retracted {
                    retracted_pairs.insert((c.author_did.0.clone(), val));
                } else {
                    active_pairs.insert((c.author_did.0.clone(), val));
                }
            }

            let mut expected: BTreeMap<(String, String), bool> = BTreeMap::new();
            for pair in &retracted_pairs {
                if !active_pairs.contains(pair) {
                    expected.insert(pair.clone(), true);
                }
            }
            for pair in &active_pairs {
                expected.insert(pair.clone(), false);
            }

            let actual: BTreeMap<(String, String), bool> = emitted
                .iter()
                .map(|l| ((l.uri().0.clone(), l.val().as_str().to_string()), l.neg()))
                .collect();

            prop_assert_eq!(actual.len(), emitted.len(), "duplicate (uri, val) emitted");
            prop_assert_eq!(actual, expected);
        }

        // ---------------------------------------------------------------------
        // Proptest L2: DAG-CBOR + P-256 low-S sign/verify round-trip + tamper
        // ---------------------------------------------------------------------
        #[test]
        fn law_l2_dag_cbor_p256_low_s_round_trip(
            key_byte in 1u8..=250u8,
            did_idx in 0..DIDS.len(),
            slug in "[a-z0-9][a-z0-9-]{0,30}",
            neg in any::<bool>(),
            ts_ms in 1_700_000_000_000i64..1_800_000_000_000i64,
            tamper_offset in 0usize..64usize,
        ) {
            let mut key_bytes = TEST_KEY;
            key_bytes[0] = key_byte;
            let signing_key = LabelSigningKey::from_bytes(&key_bytes).unwrap();
            let config = LabelerConfig::new(
                "did:web:labeler.openlore.org",
                "https://labeler.openlore.org",
            ).unwrap();
            let did_doc = labeler_did_document(&config, &signing_key.verifying_key());
            let advertised_mb = &did_doc.verification_method[0].public_key_multibase;
            prop_assert!(advertised_mb.starts_with("zDn"));
            let advertised_vk = LabelVerifyingKey::from_multibase(advertised_mb).unwrap();

            let unsigned = UnsignedLabel::v1(
                config.did().clone(),
                Did(DIDS[did_idx].to_string()),
                LabelVal::parse(&slug).unwrap(),
                neg,
                Utc.timestamp_millis_opt(ts_ms).single().unwrap(),
            );
            let signed1 = sign_label(&unsigned, &signing_key).unwrap();
            let signed2 = sign_label(&unsigned, &signing_key).unwrap();
            prop_assert_eq!(signed1.sig_bytes(), signed2.sig_bytes());
            prop_assert!(verify_label(&signed1, &advertised_vk).is_ok());

            // 1-bit signature flip must fail
            let mut bad_sig = signed1.clone();
            bad_sig.sig[tamper_offset] ^= 0x01;
            prop_assert!(verify_label(&bad_sig, &advertised_vk).is_err());

            // Mutated neg must fail
            let mut bad_neg = signed1.clone();
            bad_neg.unsigned.neg = !bad_neg.unsigned.neg;
            prop_assert!(verify_label(&bad_neg, &advertised_vk).is_err());
        }

        // ---------------------------------------------------------------------
        // Proptest L3 & L4: uriPatterns/sources filtering, dedup, and pagination
        // ---------------------------------------------------------------------
        #[test]
        fn law_l3_l4_filtering_dedup_and_pagination(
            specs in arb_claim_specs(),
            patterns in proptest::collection::vec(
                prop_oneof![
                    Just("*".to_string()),
                    Just("did:plc:sam".to_string()),
                    Just("did:plc:alice".to_string()),
                    Just("did:plc:b*".to_string()),
                    Just("did:plc:*".to_string()),
                    Just("did:plc:nonexistent".to_string()),
                ],
                1..=5,
            ),
            sources_mode in 0u8..3u8, // 0=empty, 1=includes labeler, 2=excludes labeler
            limit in prop_oneof![1u32..=5u32, Just(250u32)],
        ) {
            let claims = build_indexed_claims(&specs);
            let key = test_signing_key();
            let all_labels = materialize_labels(&labeler_did(), &claims, &key).unwrap();
            let sources: Vec<String> = match sources_mode {
                0 => Vec::new(),
                1 => vec!["did:web:other.example".to_string(), labeler_did().0],
                _ => vec!["did:web:other.example".to_string()],
            };

            let full_req = QueryLabelsRequest::parse(&patterns, &sources, Some(250), None).unwrap();
            let full_page = query_labels(&all_labels, &full_req);

            // Walk page by page using `limit`
            let mut walked: Vec<SignedLabel> = Vec::new();
            let mut cursor: Option<String> = None;
            let mut pages = 0usize;
            loop {
                let req = QueryLabelsRequest::parse(&patterns, &sources, Some(limit), cursor.as_deref()).unwrap();
                let page = query_labels(&all_labels, &req);
                prop_assert!(page.labels.len() <= limit as usize);
                walked.extend(page.labels);
                pages += 1;
                prop_assert!(pages <= all_labels.len() + 2, "pagination did not terminate");
                match page.cursor {
                    Some(c) => cursor = Some(c.encode()),
                    None => break,
                }
            }

            prop_assert_eq!(&walked, &full_page.labels);
            if sources_mode == 2 {
                prop_assert!(walked.is_empty());
            }
            // Strictly ordered & unique by (uri, val)
            for pair in walked.windows(2) {
                let k0 = (pair[0].uri().0.as_str(), pair[0].val().as_str());
                let k1 = (pair[1].uri().0.as_str(), pair[1].val().as_str());
                prop_assert!(k0 < k1);
            }
        }
    }
}
