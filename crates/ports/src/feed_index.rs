//! `feed_index` — read/write ports for the Bluesky Custom Feed Generator.
//!
//! Capability split (D2, D8):
//! - [`FeedIndexReadPort`] is strictly READ-ONLY and returns an atomic snapshot
//!   (`claims` + recent `posts`) under a single store lock so ingest passes
//!   cannot interleave between claims and posts.
//! - [`FeedPostStorePort`] is the ingest-side write port for `indexed_bsky_posts`.
//! - [`BskyPostListingPort`] is the async SSRF-guarded ATProto `listRecords`
//!   port for `app.bsky.feed.post`.

use async_trait::async_trait;
use claim_domain::Did;
use serde::{Deserialize, Serialize};

use crate::{IndexStoreError, IndexedClaim};

/// One indexed public Bluesky post row stored in `indexed_bsky_posts`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeedPostRow {
    pub post_uri: String,
    pub author_did: String,
    pub indexed_at_ms: i64,
}

/// Point-in-time snapshot of indexed claims and recent public Bluesky posts
/// read under a single store lock (D8).
#[derive(Debug, Clone, PartialEq)]
pub struct FeedSnapshot {
    pub claims: Vec<IndexedClaim>,
    pub posts: Vec<FeedPostRow>,
}

/// Strictly read-only feed snapshot port wired into `feed_handler`.
/// Exposes zero write, delete, purge, or signing capabilities.
pub trait FeedIndexReadPort: Send + Sync {
    /// Read an atomic point-in-time snapshot of claims (with full provenance,
    /// `verified_against`, and `references`) and up to `max_posts` recent
    /// Bluesky post rows.
    fn read_feed_snapshot(&self, max_posts: usize) -> Result<FeedSnapshot, IndexStoreError>;
}

/// Write-side port used only by ingest passes to persist recent public Bluesky
/// posts for active self-attested authors.
pub trait FeedPostStorePort: Send + Sync {
    /// Idempotently upsert public Bluesky post rows keyed by `post_uri`.
    fn upsert_bsky_posts(&self, posts: &[FeedPostRow]) -> Result<(), IndexStoreError>;
}

/// Async SSRF-guarded port for listing recent public `app.bsky.feed.post`
/// records for an author DID.
#[async_trait]
pub trait BskyPostListingPort: Send + Sync {
    async fn list_bsky_posts(
        &self,
        author_did: &Did,
        limit: usize,
    ) -> Result<Vec<FeedPostRow>, String>;
}
