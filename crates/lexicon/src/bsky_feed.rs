//! `bsky_feed` — ATProto Bluesky Custom Feed Generator wire DTOs and NSID constants.
//!
//! Pure serde definitions for:
//! - `GET /.well-known/did.json` (`DidWebDocumentDto`)
//! - `GET /xrpc/app.bsky.feed.describeFeedGenerator` (`DescribeFeedGeneratorResponseDto`)
//! - `GET /xrpc/app.bsky.feed.getFeedSkeleton` (`FeedSkeletonResponseDto`)
//! - Structured XRPC error responses (`XrpcErrorDto`)
//!
//! No I/O; no validation logic (domain invariants live in `appview_domain::feed`).

use serde::{Deserialize, Serialize};

/// Well-known path for a `did:web` service document.
pub const DID_WEB_WELL_KNOWN_PATH: &str = "/.well-known/did.json";

/// ATProto XRPC NSID for feed generator discovery metadata.
pub const DESCRIBE_FEED_GENERATOR_NSID: &str = "app.bsky.feed.describeFeedGenerator";

/// ATProto XRPC NSID for fetching a personalized or fallback feed skeleton.
pub const GET_FEED_SKELETON_NSID: &str = "app.bsky.feed.getFeedSkeleton";

/// ATProto collection NSID for public Bluesky posts.
pub const BSKY_POST_COLLECTION: &str = "app.bsky.feed.post";

/// ATProto collection NSID for feed generator declaration records.
pub const BSKY_FEED_GENERATOR_COLLECTION: &str = "app.bsky.feed.generator";

/// Canonical DID document service fragment for Bluesky Feed Generators.
pub const BSKY_FEED_GENERATOR_SERVICE_ID: &str = "#bsky_fg";

/// Canonical DID document service type for Bluesky Feed Generators.
pub const BSKY_FEED_GENERATOR_SERVICE_TYPE: &str = "BskyFeedGenerator";

/// One service entry inside a `did:web` document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DidWebServiceDto {
    pub id: String,
    #[serde(rename = "type")]
    pub service_type: String,
    #[serde(rename = "serviceEndpoint")]
    pub service_endpoint: String,
}

/// Minimal W3C / ATProto `did:web` document advertising the feed generator service.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DidWebDocumentDto {
    #[serde(rename = "@context")]
    pub context: Vec<String>,
    pub id: String,
    pub service: Vec<DidWebServiceDto>,
}

/// One advertised feed entry in `app.bsky.feed.describeFeedGenerator`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeedDescriptorDto {
    pub uri: String,
}

/// Response wire shape for `GET /xrpc/app.bsky.feed.describeFeedGenerator`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DescribeFeedGeneratorResponseDto {
    pub did: String,
    pub feeds: Vec<FeedDescriptorDto>,
}

/// One post reference in `app.bsky.feed.getFeedSkeleton`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkeletonFeedPostDto {
    pub post: String,
}

/// Response wire shape for `GET /xrpc/app.bsky.feed.getFeedSkeleton`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeedSkeletonResponseDto {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cursor: Option<String>,
    pub feed: Vec<SkeletonFeedPostDto>,
}

/// Standard ATProto XRPC JSON error envelope (carries zero feed items and no cursor).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct XrpcErrorDto {
    pub error: String,
    pub message: String,
}
