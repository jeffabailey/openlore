//! `bsky_labeler` — ATProto Bluesky Labeler wire DTOs and NSID constants.
//!
//! Pure serde definitions for:
//! - `GET /.well-known/did.json` (`LabelerDidDocumentDto` with `#atproto_label`
//!   `AtprotoLabeler` service and `Multikey` verification method)
//! - `GET /xrpc/com.atproto.label.queryLabels` (`QueryLabelsResponseDto`, `LabelDto`)
//! - Standard ATProto XRPC error envelope (`XrpcErrorDto`, re-exported from `bsky_feed`)
//!
//! No I/O; no validation or signing logic (domain invariants live in `labeler-domain`).

use serde::{Deserialize, Serialize};

pub use crate::bsky_feed::{DidWebServiceDto, XrpcErrorDto, DID_WEB_WELL_KNOWN_PATH};

/// ATProto XRPC NSID for querying signed labels.
pub const QUERY_LABELS_NSID: &str = "com.atproto.label.queryLabels";

/// Canonical DID document service fragment for ATProto Labelers.
pub const ATPROTO_LABEL_SERVICE_ID: &str = "#atproto_label";

/// Canonical DID document service type for ATProto Labelers.
pub const ATPROTO_LABEL_SERVICE_TYPE: &str = "AtprotoLabeler";

/// Canonical DID document verificationMethod fragment for ATProto Labeler signing keys.
pub const ATPROTO_LABEL_KEY_FRAGMENT: &str = "#atproto_label";

/// Canonical DID document verificationMethod type for ATProto Labeler Multikeys.
pub const ATPROTO_LABEL_KEY_TYPE: &str = "Multikey";

/// W3C DID v1 JSON-LD context URI.
pub const DID_V1_CONTEXT: &str = "https://www.w3.org/ns/did/v1";

/// W3C Multikey v1 JSON-LD context URI.
pub const MULTIKEY_V1_CONTEXT: &str = "https://w3id.org/security/multikey/v1";

/// One Multikey verification method entry inside a labeler `did:web` document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LabelerVerificationMethodDto {
    pub id: String,
    #[serde(rename = "type")]
    pub key_type: String,
    pub controller: String,
    #[serde(rename = "publicKeyMultibase")]
    pub public_key_multibase: String,
}

/// W3C / ATProto `did:web` document advertising the `#atproto_label` service and Multikey.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LabelerDidDocumentDto {
    #[serde(rename = "@context")]
    pub context: Vec<String>,
    pub id: String,
    #[serde(rename = "verificationMethod")]
    pub verification_method: Vec<LabelerVerificationMethodDto>,
    pub service: Vec<DidWebServiceDto>,
}

/// ATProto JSON byte-string wrapper (`{"$bytes": "<base64>"}`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AtprotoBytesDto {
    #[serde(rename = "$bytes")]
    pub bytes: String,
}

/// ATProto v1 signed label wire object (`com.atproto.label.defs#label`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LabelDto {
    pub ver: i64,
    pub src: String,
    pub uri: String,
    pub val: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub neg: Option<bool>,
    pub cts: String,
    pub sig: AtprotoBytesDto,
}

/// Response wire shape for `GET /xrpc/com.atproto.label.queryLabels`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QueryLabelsResponseDto {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cursor: Option<String>,
    pub labels: Vec<LabelDto>,
}
