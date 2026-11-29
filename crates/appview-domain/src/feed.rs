//! `feed` — pure Bluesky Custom Feed Generator domain core (D3, D5, K1-K3).
//!
//! Zero I/O, zero async, zero mutation of external state.
//!
//! ## Trust & Algebraic Invariants
//!
//! - **C1 / L1 (`EligibleSelfClaims`)**: Only active, non-retracted ADR-071
//!   `SelfAttested` claims (`provenance == PeerClaimProvenance::SelfAttested`,
//!   bare `author_did == verified_against`, non-retraction assertion, and
//!   `!claim_domain::is_self_retracted`) can enter [`build_feed_skeleton`].
//! - **L2**: Personalized feeds exclude the viewer's own posts, admit only peers
//!   sharing at least one active self-attested philosophy with the viewer, and
//!   sort strictly newest-first `(indexed_at_ms DESC, post_uri DESC)`.
//! - **C2 / L3 (`FeedCursor`, `FeedLimit`)**: Smart constructors refuse malformed
//!   cursors and out-of-range limits (`1..=100`) before pagination arithmetic.
//! - **L4**: Multi-page cursor walks cover the exact full stream with zero
//!   duplicates and zero skipped posts, injecting `onboarding_post_uri` exactly
//!   once at index 0 in cold-start mode.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use claim_domain::{ClaimLineage, RetractionIndex};
use ports::{FeedPostRow, IndexedClaim, PeerClaimProvenance};

use crate::BareDid;

/// Collection NSID for Bluesky custom feed generator declarations.
const FEED_GENERATOR_COLLECTION: &str = "app.bsky.feed.generator";
/// Collection NSID for public Bluesky posts.
const BSKY_POST_COLLECTION: &str = "app.bsky.feed.post";
/// Canonical wire token for [`FeedCursor::AfterOnboarding`].
const ONBOARDING_CURSOR_TOKEN: &str = "onboarding";
/// Canonical separator between `indexed_at_ms` and `post_uri` in [`FeedCursor::AtPost`].
const CURSOR_SEPARATOR: &str = "::";

/// Domain errors for feed configuration, request parsing, and skeleton assembly.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FeedError {
    /// The requested feed AT-URI does not match the configured single feed.
    UnknownFeed { uri: String },
    /// A raw feed AT-URI is malformed.
    InvalidFeedUri { raw: String, reason: String },
    /// A raw Bluesky post AT-URI is malformed.
    InvalidPostUri { raw: String, reason: String },
    /// A pagination cursor string is malformed or non-canonical.
    InvalidCursor { raw: String },
    /// A requested page limit falls outside the ATProto `1..=100` bound.
    InvalidLimit { raw: u32 },
    /// Feed generator configuration failed validation.
    InvalidConfig {
        field: &'static str,
        value: String,
        reason: String,
    },
}

impl fmt::Display for FeedError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownFeed { uri } => write!(
                f,
                "unknown feed URI {uri:?}: request the feed URI listed by app.bsky.feed.describeFeedGenerator"
            ),
            Self::InvalidFeedUri { raw, reason } => write!(
                f,
                "invalid feed URI {raw:?}: {reason} (expected at://<did>/{FEED_GENERATOR_COLLECTION}/<rkey>)"
            ),
            Self::InvalidPostUri { raw, reason } => write!(
                f,
                "invalid post URI {raw:?}: {reason} (expected at://<did>/{BSKY_POST_COLLECTION}/<rkey>)"
            ),
            Self::InvalidCursor { raw } => write!(
                f,
                "invalid feed cursor {raw:?}: pass the opaque cursor returned by a prior getFeedSkeleton response"
            ),
            Self::InvalidLimit { raw } => write!(
                f,
                "invalid feed limit {raw}: limit must be between {} and {} inclusive",
                FeedLimit::MIN,
                FeedLimit::MAX
            ),
            Self::InvalidConfig {
                field,
                value,
                reason,
            } => write!(f, "invalid feed config {field}={value:?}: {reason}"),
        }
    }
}

impl std::error::Error for FeedError {}

/// Validated Bluesky Feed Generator AT-URI (`at://<did>/app.bsky.feed.generator/<rkey>`).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FeedUri(String);

impl FeedUri {
    /// Parse and validate an AT-URI pointing to an `app.bsky.feed.generator` record.
    pub fn parse(raw: &str) -> Result<Self, FeedError> {
        parse_at_uri(raw, FEED_GENERATOR_COLLECTION)
            .map(|_| Self(raw.to_string()))
            .map_err(|reason| FeedError::InvalidFeedUri {
                raw: raw.to_string(),
                reason: reason.to_string(),
            })
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Validated public Bluesky post AT-URI (`at://<did>/app.bsky.feed.post/<rkey>`).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PostUri(String);

impl PostUri {
    /// Parse and validate an AT-URI pointing to an `app.bsky.feed.post` record.
    pub fn parse(raw: &str) -> Result<Self, FeedError> {
        parse_at_uri(raw, BSKY_POST_COLLECTION)
            .map(|_| Self(raw.to_string()))
            .map_err(|reason| FeedError::InvalidPostUri {
                raw: raw.to_string(),
                reason: reason.to_string(),
            })
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Bare author DID embedded in the AT-URI authority segment.
    #[must_use]
    pub fn author_did(&self) -> BareDid {
        let rest = self.0.strip_prefix("at://").unwrap_or(&self.0);
        let did = rest.split('/').next().unwrap_or(rest);
        BareDid::of(did)
    }
}

/// Validate `at://<did>/<expected_collection>/<rkey>` with bare DID and single-segment rkey.
fn parse_at_uri<'a>(
    raw: &'a str,
    expected_collection: &str,
) -> Result<(&'a str, &'a str), &'static str> {
    if raw.chars().any(char::is_whitespace) {
        return Err("AT-URI must not contain whitespace");
    }
    let body = raw
        .strip_prefix("at://")
        .ok_or("AT-URI must start with at://")?;
    let mut parts = body.split('/');
    let did = parts.next().ok_or("missing DID authority")?;
    let collection = parts.next().ok_or("missing collection segment")?;
    let rkey = parts.next().ok_or("missing rkey segment")?;
    if parts.next().is_some() {
        return Err("AT-URI must have exactly three path segments");
    }
    if !is_valid_bare_did(did) {
        return Err("invalid bare DID authority");
    }
    if collection != expected_collection {
        return Err("unexpected collection NSID");
    }
    if rkey.is_empty() || rkey.contains('#') || rkey.contains('?') {
        return Err("rkey must be non-empty without query or fragment");
    }
    Ok((did, rkey))
}

fn is_valid_bare_did(raw: &str) -> bool {
    raw.starts_with("did:")
        && raw.len() > 4
        && !raw.contains('#')
        && !raw.contains('/')
        && !raw.chars().any(char::is_whitespace)
}

/// Bounded `getFeedSkeleton` page size (`1..=100`, default `50`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FeedLimit(u32);

impl FeedLimit {
    pub const MIN: u32 = 1;
    pub const MAX: u32 = 100;
    pub const DEFAULT: Self = Self(50);

    /// Construct a validated page limit within `1..=100`.
    pub fn try_new(raw: u32) -> Result<Self, FeedError> {
        if (Self::MIN..=Self::MAX).contains(&raw) {
            Ok(Self(raw))
        } else {
            Err(FeedError::InvalidLimit { raw })
        }
    }

    #[must_use]
    pub const fn get(self) -> u32 {
        self.0
    }

    #[must_use]
    pub const fn as_usize(self) -> usize {
        self.0 as usize
    }
}

impl Default for FeedLimit {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// Canonical pagination cursor for [`build_feed_skeleton`] (C2, L3, L4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FeedCursor {
    /// Emitted when cold-start page 1 returned only the onboarding post (`limit == 1`)
    /// and regular posts remain.
    AfterOnboarding,
    /// Emitted after the last regular post on a page; the next page resumes
    /// strictly after `(indexed_at_ms, post_uri)` in descending order.
    AtPost {
        indexed_at_ms: i64,
        post_uri: PostUri,
    },
}

impl FeedCursor {
    /// Encode into the canonical opaque wire string.
    #[must_use]
    pub fn encode(&self) -> String {
        match self {
            Self::AfterOnboarding => ONBOARDING_CURSOR_TOKEN.to_string(),
            Self::AtPost {
                indexed_at_ms,
                post_uri,
            } => format!("{indexed_at_ms}{CURSOR_SEPARATOR}{}", post_uri.as_str()),
        }
    }

    /// Parse a canonical cursor string, refusing malformed or non-canonical forms.
    pub fn parse(raw: &str) -> Result<Self, FeedError> {
        if raw == ONBOARDING_CURSOR_TOKEN {
            return Ok(Self::AfterOnboarding);
        }
        let invalid = || FeedError::InvalidCursor {
            raw: raw.to_string(),
        };
        let (ts_str, uri_str) = raw.split_once(CURSOR_SEPARATOR).ok_or_else(invalid)?;
        let indexed_at_ms: i64 = ts_str.parse().map_err(|_| invalid())?;
        // Require canonical decimal formatting (reject "+1", "01", whitespace, etc.)
        // so encode(parse(s)) == s holds strictly.
        if indexed_at_ms.to_string() != ts_str {
            return Err(invalid());
        }
        let post_uri = PostUri::parse(uri_str).map_err(|_| invalid())?;
        Ok(Self::AtPost {
            indexed_at_ms,
            post_uri,
        })
    }
}

/// Viewer identity resolved at the HTTP/JWT boundary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ViewerIdentity {
    /// No Authorization header was sent; receives cold-start fallback.
    Unauthenticated,
    /// Verified Bluesky viewer DID from an ATProto service-auth JWT.
    Authenticated(BareDid),
}

/// Validated public Bluesky post candidate for feed assembly.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FeedPost {
    pub post_uri: PostUri,
    pub author_did: BareDid,
    pub indexed_at_ms: i64,
}

impl FeedPost {
    /// Validate a raw store row into a domain [`FeedPost`], ensuring the post
    /// AT-URI is well-formed and its authority matches `row.author_did`.
    pub fn from_row(row: &FeedPostRow) -> Result<Self, FeedError> {
        let post_uri = PostUri::parse(&row.post_uri)?;
        if !is_valid_bare_did(&row.author_did) {
            return Err(FeedError::InvalidPostUri {
                raw: row.post_uri.clone(),
                reason: format!("invalid author DID {:?}", row.author_did),
            });
        }
        let author_did = BareDid::of(&row.author_did);
        if post_uri.author_did() != author_did {
            return Err(FeedError::InvalidPostUri {
                raw: row.post_uri.clone(),
                reason: "post URI authority does not match author_did".to_string(),
            });
        }
        Ok(Self {
            post_uri,
            author_did,
            indexed_at_ms: row.indexed_at_ms,
        })
    }
}

/// Validated configuration for the single v1 OpenLore Bluesky Custom Feed Generator.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FeedConfig {
    service_did: BareDid,
    service_endpoint: String,
    feed_uri: FeedUri,
    onboarding_post_uri: PostUri,
}

impl FeedConfig {
    /// Validate and construct a [`FeedConfig`].
    pub fn new(
        service_did: &str,
        service_endpoint: &str,
        feed_uri: &str,
        onboarding_post_uri: &str,
    ) -> Result<Self, FeedError> {
        let service_did = service_did.trim();
        if !is_valid_bare_did(service_did) {
            return Err(FeedError::InvalidConfig {
                field: "service_did",
                value: service_did.to_string(),
                reason: "must be a bare DID (e.g. did:web:feed.openlore.org)".to_string(),
            });
        }
        let service_endpoint = service_endpoint.trim().trim_end_matches('/');
        let parsed_url =
            url::Url::parse(service_endpoint).map_err(|err| FeedError::InvalidConfig {
                field: "service_endpoint",
                value: service_endpoint.to_string(),
                reason: format!("must be a valid http(s) URL: {err}"),
            })?;
        if !matches!(parsed_url.scheme(), "https" | "http") {
            return Err(FeedError::InvalidConfig {
                field: "service_endpoint",
                value: service_endpoint.to_string(),
                reason: "scheme must be https or http".to_string(),
            });
        }
        let feed_uri = FeedUri::parse(feed_uri.trim())?;
        let onboarding_post_uri = PostUri::parse(onboarding_post_uri.trim())?;
        Ok(Self {
            service_did: BareDid::of(service_did),
            service_endpoint: service_endpoint.to_string(),
            feed_uri,
            onboarding_post_uri,
        })
    }

    #[must_use]
    pub fn service_did(&self) -> &BareDid {
        &self.service_did
    }

    #[must_use]
    pub fn service_endpoint(&self) -> &str {
        &self.service_endpoint
    }

    #[must_use]
    pub fn feed_uri(&self) -> &FeedUri {
        &self.feed_uri
    }

    #[must_use]
    pub fn onboarding_post_uri(&self) -> &PostUri {
        &self.onboarding_post_uri
    }
}

/// Pure trust witness (C1, L1, K1, D3): the active, non-retracted ADR-071
/// `SelfAttested` philosophy claims eligible to drive personalized and
/// cold-start feeds.
///
/// Construction is private to [`Self::from_indexed`], making it impossible to
/// pass `AppSigned`, third-party (`author != verified_against`), or
/// author-self-retracted claims into [`build_feed_skeleton`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EligibleSelfClaims {
    philosophies_by_author: BTreeMap<BareDid, BTreeSet<String>>,
}

impl EligibleSelfClaims {
    /// Filter raw indexed claims down to strictly active, non-retracted ADR-071
    /// `SelfAttested` philosophy assertions.
    ///
    /// Reuses [`claim_domain::is_self_retracted`] directly so there is only one
    /// retraction predicate in the workspace.
    #[must_use]
    pub fn from_indexed(claims: &[IndexedClaim]) -> Self {
        let normalized_authors: Vec<BareDid> = claims
            .iter()
            .map(|c| BareDid::of(&c.author_did.0))
            .collect();
        let lineages: Vec<ClaimLineage<'_>> = claims
            .iter()
            .zip(&normalized_authors)
            .map(|(claim, author)| ClaimLineage {
                author_did: &author.0,
                cid: &claim.cid.0,
                references: &claim.references,
            })
            .collect();

        let retractions = RetractionIndex::build(&lineages);
        let mut philosophies_by_author: BTreeMap<BareDid, BTreeSet<String>> = BTreeMap::new();
        for ((claim, author), lineage) in claims.iter().zip(&normalized_authors).zip(&lineages) {
            if !is_active_self_attested_claim(claim, lineage, &retractions) {
                continue;
            }
            philosophies_by_author
                .entry(author.clone())
                .or_default()
                .insert(claim.object.clone());
        }

        Self {
            philosophies_by_author,
        }
    }

    /// True iff `author` holds at least one active self-attested philosophy claim.
    #[must_use]
    pub fn is_eligible_author(&self, author: &BareDid) -> bool {
        self.philosophies_by_author.contains_key(author)
    }

    /// Active self-attested philosophy URIs held by `author`, if any.
    #[must_use]
    pub fn active_philosophies(&self, author: &BareDid) -> Option<&BTreeSet<String>> {
        self.philosophies_by_author.get(author)
    }

    /// True iff `viewer` and `peer` share at least one active self-attested philosophy.
    #[must_use]
    pub fn shares_philosophy(&self, viewer: &BareDid, peer: &BareDid) -> bool {
        let Some(viewer_set) = self.philosophies_by_author.get(viewer) else {
            return false;
        };
        let Some(peer_set) = self.philosophies_by_author.get(peer) else {
            return false;
        };
        !viewer_set.is_disjoint(peer_set)
    }

    /// Iterator over all authors holding at least one active self-attested claim.
    pub fn eligible_authors(&self) -> impl Iterator<Item = &BareDid> {
        self.philosophies_by_author.keys()
    }
}

/// Canonical ADR-071 + ADR-060 eligibility predicate for one indexed claim.
fn is_active_self_attested_claim(
    claim: &IndexedClaim,
    lineage: &ClaimLineage<'_>,
    retractions: &RetractionIndex<'_>,
) -> bool {
    claim.provenance == PeerClaimProvenance::SelfAttested
        && is_valid_bare_did(&claim.author_did.0)
        && claim.verified_against.0 == claim.author_did.0
        && !claim.object.trim().is_empty()
        && !lineage.is_retraction()
        && !retractions.is_self_retracted(lineage)
}

/// Validated query input to [`build_feed_skeleton`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FeedRequest {
    pub feed: FeedUri,
    pub viewer: ViewerIdentity,
    pub limit: FeedLimit,
    pub cursor: Option<FeedCursor>,
}

/// Pure output of [`build_feed_skeleton`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FeedSkeletonResponse {
    pub feed: Vec<PostUri>,
    pub cursor: Option<FeedCursor>,
}

/// Domain value for a `did:web` service entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DidWebService {
    pub id: String,
    pub service_type: String,
    pub service_endpoint: String,
}

/// Domain value for `/.well-known/did.json`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DidWebDocument {
    pub context: Vec<String>,
    pub id: String,
    pub service: Vec<DidWebService>,
}

/// Domain value for `app.bsky.feed.describeFeedGenerator`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DescribeFeedGeneratorResponse {
    pub did: String,
    pub feeds: Vec<FeedUri>,
}

/// Build the `/.well-known/did.json` document advertising `#bsky_fg`.
#[must_use]
pub fn did_web_document(cfg: &FeedConfig) -> DidWebDocument {
    DidWebDocument {
        context: vec!["https://www.w3.org/ns/did/v1".to_string()],
        id: cfg.service_did().0.clone(),
        service: vec![DidWebService {
            id: "#bsky_fg".to_string(),
            service_type: "BskyFeedGenerator".to_string(),
            service_endpoint: cfg.service_endpoint().to_string(),
        }],
    }
}

/// Build the `app.bsky.feed.describeFeedGenerator` response listing only the single v1 feed.
#[must_use]
pub fn describe_feed_generator(cfg: &FeedConfig) -> DescribeFeedGeneratorResponse {
    DescribeFeedGeneratorResponse {
        did: cfg.service_did().0.clone(),
        feeds: vec![cfg.feed_uri().clone()],
    }
}

/// Pure feed skeleton assembly (L1, L2, L4, D3, D5, K1-K3).
///
/// - Rejects any unknown feed URI with [`FeedError::UnknownFeed`].
/// - Personalized mode (authenticated viewer with >=1 active self-attested claim):
///   matching peers' posts newest-first `(indexed_at_ms DESC, post_uri DESC)`,
///   strictly excluding viewer's own posts.
/// - Cold-start mode (unauthenticated or zero-claim viewer):
///   onboarding post once at index 0 on page 1, followed by active self-attested
///   developers' posts newest-first.
pub fn build_feed_skeleton(
    req: &FeedRequest,
    claims: &EligibleSelfClaims,
    posts: &[FeedPost],
    cfg: &FeedConfig,
) -> Result<FeedSkeletonResponse, FeedError> {
    if req.feed != *cfg.feed_uri() {
        return Err(FeedError::UnknownFeed {
            uri: req.feed.as_str().to_string(),
        });
    }

    let personalized_viewer = match &req.viewer {
        ViewerIdentity::Authenticated(did) if claims.is_eligible_author(did) => Some(did),
        _ => None,
    };

    let sorted_posts = eligible_sorted_posts(personalized_viewer, claims, posts, cfg);
    let limit = req.limit.as_usize();

    if personalized_viewer.is_none() && req.cursor.is_none() {
        return Ok(build_cold_start_first_page(
            cfg.onboarding_post_uri(),
            &sorted_posts,
            limit,
        ));
    }

    let remaining: Vec<&FeedPost> = match &req.cursor {
        None | Some(FeedCursor::AfterOnboarding) => sorted_posts.iter().collect(),
        Some(FeedCursor::AtPost {
            indexed_at_ms,
            post_uri,
        }) => sorted_posts
            .iter()
            .filter(|post| {
                (post.indexed_at_ms, post.post_uri.as_str()) < (*indexed_at_ms, post_uri.as_str())
            })
            .collect(),
    };

    Ok(paginate_posts(&remaining, limit))
}

/// Filter, deduplicate by URI (keeping newest timestamp), and sort strictly
/// descending by `(indexed_at_ms DESC, post_uri DESC)`.
fn eligible_sorted_posts(
    personalized_viewer: Option<&BareDid>,
    claims: &EligibleSelfClaims,
    posts: &[FeedPost],
    cfg: &FeedConfig,
) -> Vec<FeedPost> {
    let mut deduped: BTreeMap<&str, &FeedPost> = BTreeMap::new();
    for post in posts {
        let admitted = match personalized_viewer {
            Some(viewer) => {
                post.author_did != *viewer && claims.shares_philosophy(viewer, &post.author_did)
            }
            None => {
                claims.is_eligible_author(&post.author_did)
                    && post.post_uri != *cfg.onboarding_post_uri()
            }
        };
        if !admitted {
            continue;
        }
        deduped
            .entry(post.post_uri.as_str())
            .and_modify(|existing| {
                if post.indexed_at_ms > existing.indexed_at_ms {
                    *existing = post;
                }
            })
            .or_insert(post);
    }

    let mut ordered: Vec<FeedPost> = deduped.into_values().cloned().collect();
    ordered.sort_by(|a, b| {
        b.indexed_at_ms
            .cmp(&a.indexed_at_ms)
            .then_with(|| b.post_uri.as_str().cmp(a.post_uri.as_str()))
    });
    ordered
}

/// Cold-start page 1: emit `onboarding_post` at index 0, fill remaining `limit - 1`
/// slots from `sorted_posts`, and emit [`FeedCursor::AfterOnboarding`] when
/// `limit == 1` and regular posts remain.
fn build_cold_start_first_page(
    onboarding_post: &PostUri,
    sorted_posts: &[FeedPost],
    limit: usize,
) -> FeedSkeletonResponse {
    let remaining_slots = limit.saturating_sub(1);
    let mut feed = Vec::with_capacity(limit.min(sorted_posts.len() + 1));
    feed.push(onboarding_post.clone());

    if remaining_slots == 0 {
        let cursor = (!sorted_posts.is_empty()).then_some(FeedCursor::AfterOnboarding);
        return FeedSkeletonResponse { feed, cursor };
    }

    let take_count = sorted_posts.len().min(remaining_slots);
    feed.extend(
        sorted_posts[..take_count]
            .iter()
            .map(|post| post.post_uri.clone()),
    );
    let cursor = (sorted_posts.len() > remaining_slots).then(|| {
        let last = &sorted_posts[take_count - 1];
        FeedCursor::AtPost {
            indexed_at_ms: last.indexed_at_ms,
            post_uri: last.post_uri.clone(),
        }
    });
    FeedSkeletonResponse { feed, cursor }
}

/// Paginate a descending slice of eligible posts with a strict `AtPost` cursor.
fn paginate_posts(posts: &[&FeedPost], limit: usize) -> FeedSkeletonResponse {
    let take_count = posts.len().min(limit);
    let feed = posts[..take_count]
        .iter()
        .map(|post| post.post_uri.clone())
        .collect();
    let cursor = (posts.len() > limit).then(|| {
        let last = posts[take_count - 1];
        FeedCursor::AtPost {
            indexed_at_ms: last.indexed_at_ms,
            post_uri: last.post_uri.clone(),
        }
    });
    FeedSkeletonResponse { feed, cursor }
}

#[cfg(test)]
mod tests {
    //! Broad property tests for Laws L1, L2, L3, and L4 (256 cases each,
    //! independent spec oracles, within the K13 feedback-loop budget).

    use std::collections::{BTreeMap, BTreeSet};

    use chrono::{TimeZone, Utc};
    use claim_domain::{Cid, ClaimReference, Did, KeyId, ReferenceType};
    use ports::{AuthorRelationship, IndexedClaim, PeerClaimProvenance};
    use proptest::prelude::*;

    use super::*;

    const DIDS: [&str; 4] = [
        "did:plc:maya",
        "did:plc:sam",
        "did:plc:jordan",
        "did:plc:alex",
    ];
    const PHILOSOPHIES: [&str; 3] = [
        "org.openlore.philosophy.local-first",
        "org.openlore.philosophy.memory-safety",
        "org.openlore.philosophy.type-safety",
    ];
    const TEST_SERVICE_DID: &str = "did:web:feed.openlore.org";
    const TEST_SERVICE_ENDPOINT: &str = "https://feed.openlore.org";
    const TEST_FEED_URI: &str =
        "at://did:web:feed.openlore.org/app.bsky.feed.generator/shared-philosophies";
    const TEST_ONBOARDING_URI: &str =
        "at://did:web:feed.openlore.org/app.bsky.feed.post/onboarding001";

    fn test_config() -> FeedConfig {
        FeedConfig::new(
            TEST_SERVICE_DID,
            TEST_SERVICE_ENDPOINT,
            TEST_FEED_URI,
            TEST_ONBOARDING_URI,
        )
        .expect("valid test FeedConfig")
    }

    #[derive(Debug, Clone)]
    struct ClaimSpec {
        author_idx: usize,
        cid_idx: usize,
        philosophy_idx: usize,
        provenance: PeerClaimProvenance,
        foreign_verified_against: bool,
        with_fragment: bool,
        reference: Option<(ReferenceType, usize)>,
    }

    fn arb_claim_specs() -> impl Strategy<Value = Vec<ClaimSpec>> {
        let provenance = prop_oneof![
            Just(PeerClaimProvenance::SelfAttested),
            Just(PeerClaimProvenance::AppSigned),
        ];
        let ref_type = prop_oneof![
            Just(ReferenceType::Retracts),
            Just(ReferenceType::Counters),
            Just(ReferenceType::Supersedes),
            Just(ReferenceType::Corrects),
        ];
        let spec = (
            0..DIDS.len(),
            0usize..12,
            0..PHILOSOPHIES.len(),
            provenance,
            any::<bool>(),
            any::<bool>(),
            proptest::option::of((ref_type, 0usize..12)),
        )
            .prop_map(
                |(
                    author_idx,
                    cid_idx,
                    philosophy_idx,
                    provenance,
                    foreign_verified_against,
                    with_fragment,
                    reference,
                )| ClaimSpec {
                    author_idx,
                    cid_idx,
                    philosophy_idx,
                    provenance,
                    foreign_verified_against,
                    with_fragment,
                    reference,
                },
            );
        proptest::collection::vec(spec, 0..=20)
    }

    fn materialize_claims(specs: &[ClaimSpec]) -> Vec<IndexedClaim> {
        specs
            .iter()
            .enumerate()
            .map(|(i, spec)| {
                let bare = DIDS[spec.author_idx];
                let author_did = if spec.with_fragment {
                    format!("{bare}#org.openlore.application")
                } else {
                    bare.to_string()
                };
                let verified_against = if spec.foreign_verified_against {
                    DIDS[(spec.author_idx + 1) % DIDS.len()].to_string()
                } else {
                    author_did.clone()
                };
                let references = spec
                    .reference
                    .map(|(ref_type, target_cid)| ClaimReference {
                        ref_type,
                        cid: Cid(format!("bafy{target_cid}")),
                    })
                    .into_iter()
                    .collect();
                IndexedClaim {
                    author_did: Did(author_did),
                    cid: Cid(format!("bafy{}", spec.cid_idx)),
                    subject: format!("github:dev/repo-{i}"),
                    predicate: "embodies".to_string(),
                    object: PHILOSOPHIES[spec.philosophy_idx].to_string(),
                    confidence: 0.9,
                    composed_at: Utc
                        .timestamp_millis_opt(1_730_000_000_000 + i as i64)
                        .single()
                        .expect("valid ts"),
                    verified_against: KeyId(verified_against),
                    evidence: vec![format!("https://example.org/{i}")],
                    references,
                    relationship: AuthorRelationship::NetworkUnfollowed,
                    provenance: spec.provenance,
                }
            })
            .collect()
    }

    fn arb_feed_posts(max_len: usize) -> impl Strategy<Value = Vec<FeedPost>> {
        let ts_pool = prop_oneof![
            Just(1_730_000_100_000i64),
            Just(1_730_000_200_000i64),
            Just(1_730_000_200_000i64), // deliberate equal-millisecond ties
            1_730_000_000_000i64..1_730_000_500_000i64,
        ];
        let post = (0..DIDS.len(), "[a-z0-9]{1,12}", ts_pool).prop_map(
            |(author_idx, rkey, indexed_at_ms)| {
                let did = DIDS[author_idx];
                let uri = format!("at://{did}/app.bsky.feed.post/{rkey}");
                FeedPost {
                    post_uri: PostUri::parse(&uri).expect("valid generated post URI"),
                    author_did: BareDid::of(did),
                    indexed_at_ms,
                }
            },
        );
        proptest::collection::vec(post, 0..=max_len)
    }

    /// Independent spec oracle for active self-attested philosophies per author
    /// (does NOT call `EligibleSelfClaims`).
    fn independent_active_self_attested(
        claims: &[IndexedClaim],
    ) -> BTreeMap<String, BTreeSet<String>> {
        let mut out: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        for claim in claims {
            if claim.provenance != PeerClaimProvenance::SelfAttested {
                continue;
            }
            if claim.author_did.0.contains('#') || !claim.author_did.0.starts_with("did:") {
                continue;
            }
            if claim.verified_against.0 != claim.author_did.0 {
                continue;
            }
            if claim
                .references
                .iter()
                .any(|r| r.ref_type == ReferenceType::Retracts)
            {
                continue;
            }
            let bare_author = claim.author_did.0.as_str();
            let self_retracted = claims.iter().any(|other| {
                let other_bare = other
                    .author_did
                    .0
                    .split('#')
                    .next()
                    .unwrap_or(&other.author_did.0);
                other_bare == bare_author
                    && other
                        .references
                        .iter()
                        .any(|r| r.ref_type == ReferenceType::Retracts && r.cid == claim.cid)
            });
            if self_retracted {
                continue;
            }
            out.entry(bare_author.to_string())
                .or_default()
                .insert(claim.object.clone());
        }
        out
    }

    fn arb_valid_cursor() -> impl Strategy<Value = FeedCursor> {
        let at_post = (any::<i64>(), 0..DIDS.len(), "[a-zA-Z0-9._-]{1,32}").prop_map(
            |(ts, did_idx, rkey)| {
                let uri = format!("at://{}/app.bsky.feed.post/{rkey}", DIDS[did_idx]);
                FeedCursor::AtPost {
                    indexed_at_ms: ts,
                    post_uri: PostUri::parse(&uri).expect("valid post uri"),
                }
            },
        );
        prop_oneof![Just(FeedCursor::AfterOnboarding), at_post]
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(256))]

        /// Law L1: Every non-onboarding post in personalized or cold-start responses
        /// belongs to an author in the independent active-self-attested author set.
        #[test]
        fn l1_self_attested_only_trust_invariant(
            specs in arb_claim_specs(),
            posts in arb_feed_posts(30),
            viewer_opt in proptest::option::of(0..DIDS.len()),
            limit in 1u32..=100,
        ) {
            let cfg = test_config();
            let claims = materialize_claims(&specs);
            let eligible = EligibleSelfClaims::from_indexed(&claims);
            let spec_active = independent_active_self_attested(&claims);
            let viewer = match viewer_opt {
                Some(idx) => ViewerIdentity::Authenticated(BareDid::of(DIDS[idx])),
                None => ViewerIdentity::Unauthenticated,
            };
            let req = FeedRequest {
                feed: cfg.feed_uri().clone(),
                viewer,
                limit: FeedLimit::try_new(limit).expect("valid limit"),
                cursor: None,
            };
            let resp = build_feed_skeleton(&req, &eligible, &posts, &cfg).expect("valid skeleton");
            for uri in &resp.feed {
                if uri == cfg.onboarding_post_uri() {
                    continue;
                }
                let author = uri.author_did();
                prop_assert!(
                    spec_active.contains_key(&author.0),
                    "unattested or retracted author {} leaked into feed",
                    author.0
                );
            }
        }

        /// Law L2: Personalized mode excludes viewer's own posts, matches >=1 shared
        /// active self-attested philosophy, and sorts strictly (ts DESC, uri DESC).
        #[test]
        fn l2_personalized_match_self_exclusion_and_newest_first(
            specs in arb_claim_specs(),
            posts in arb_feed_posts(30),
            viewer_idx in 0..DIDS.len(),
            limit in 1u32..=100,
        ) {
            let cfg = test_config();
            let claims = materialize_claims(&specs);
            let eligible = EligibleSelfClaims::from_indexed(&claims);
            let spec_active = independent_active_self_attested(&claims);
            let viewer_did = BareDid::of(DIDS[viewer_idx]);
            let req = FeedRequest {
                feed: cfg.feed_uri().clone(),
                viewer: ViewerIdentity::Authenticated(viewer_did.clone()),
                limit: FeedLimit::try_new(limit).expect("valid limit"),
                cursor: None,
            };
            let resp = build_feed_skeleton(&req, &eligible, &posts, &cfg).expect("valid skeleton");

            if let Some(viewer_phils) = spec_active.get(&viewer_did.0) {
                let mut max_ts_by_uri: BTreeMap<&str, i64> = BTreeMap::new();
                for p in &posts {
                    max_ts_by_uri
                        .entry(p.post_uri.as_str())
                        .and_modify(|t| *t = (*t).max(p.indexed_at_ms))
                        .or_insert(p.indexed_at_ms);
                }
                for uri in &resp.feed {
                    let author = uri.author_did();
                    prop_assert_ne!(author.0.as_str(), viewer_did.0.as_str());
                    let peer_phils = spec_active.get(&author.0).expect("active peer");
                    prop_assert!(!viewer_phils.is_disjoint(peer_phils));
                }
                for pair in resp.feed.windows(2) {
                    let a = (max_ts_by_uri[pair[0].as_str()], pair[0].as_str());
                    let b = (max_ts_by_uri[pair[1].as_str()], pair[1].as_str());
                    prop_assert!(a > b, "ordering violated: {:?} <= {:?}", a, b);
                }
            }
        }

        /// Law L3: Valid cursors round-trip losslessly; malformed strings are refused.
        #[test]
        fn l3_feed_cursor_round_trip(cursor in arb_valid_cursor()) {
            let encoded = cursor.encode();
            let parsed = FeedCursor::parse(&encoded);
            prop_assert_eq!(parsed, Ok(cursor));
        }

        /// Law L3 refusal arm: arbitrary non-canonical strings fail with InvalidCursor.
        #[test]
        fn l3_malformed_cursor_is_refused(raw in ".{0,128}") {
            if let Ok(parsed) = FeedCursor::parse(&raw) {
                // Any accepted string must be strictly canonical.
                prop_assert_eq!(parsed.encode(), raw);
            }
        }

        /// Law L4: Walking build_feed_skeleton page-by-page from cursor=None until
        /// cursor=None yields the exact full matching stream with zero duplicates
        /// and onboarding_post exactly once at index 0 in cold-start.
        #[test]
        fn l4_pagination_completeness_and_non_duplication(
            specs in arb_claim_specs(),
            posts in arb_feed_posts(40),
            viewer_opt in proptest::option::of(0..DIDS.len()),
            limit in 1u32..=100,
        ) {
            let cfg = test_config();
            let claims = materialize_claims(&specs);
            let eligible = EligibleSelfClaims::from_indexed(&claims);
            let viewer = match viewer_opt {
                Some(idx) => ViewerIdentity::Authenticated(BareDid::of(DIDS[idx])),
                None => ViewerIdentity::Unauthenticated,
            };
            let is_cold_start = match &viewer {
                ViewerIdentity::Unauthenticated => true,
                ViewerIdentity::Authenticated(did) => !eligible.is_eligible_author(did),
            };

            let mut walked: Vec<PostUri> = Vec::new();
            let mut seen: BTreeSet<String> = BTreeSet::new();
            let mut cursor: Option<FeedCursor> = None;
            let max_pages = posts.len() + 3;
            let mut pages = 0usize;

            loop {
                pages += 1;
                prop_assert!(pages <= max_pages, "pagination did not terminate");
                let req = FeedRequest {
                    feed: cfg.feed_uri().clone(),
                    viewer: viewer.clone(),
                    limit: FeedLimit::try_new(limit).expect("valid limit"),
                    cursor: cursor.clone(),
                };
                let resp = build_feed_skeleton(&req, &eligible, &posts, &cfg).expect("valid page");
                prop_assert!(resp.feed.len() <= limit as usize);
                for uri in resp.feed {
                    prop_assert!(
                        seen.insert(uri.as_str().to_string()),
                        "duplicate post across pages: {}",
                        uri.as_str()
                    );
                    walked.push(uri);
                }
                match resp.cursor {
                    Some(next) => cursor = Some(next),
                    None => break,
                }
            }

            // Compare concatenated multi-page walk against single-shot reference.
            let full_req = FeedRequest {
                feed: cfg.feed_uri().clone(),
                viewer,
                limit: FeedLimit::try_new(100).expect("valid limit"),
                cursor: None,
            };
            let full = build_feed_skeleton(&full_req, &eligible, &posts, &cfg).expect("full");
            prop_assert_eq!(&walked, &full.feed);

            if is_cold_start {
                let onboarding_count = walked
                    .iter()
                    .filter(|u| *u == cfg.onboarding_post_uri())
                    .count();
                prop_assert_eq!(onboarding_count, 1);
                prop_assert_eq!(walked.first(), Some(cfg.onboarding_post_uri()));
            }
        }
    }
}
