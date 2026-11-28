//! Acceptance test doubles, fixtures, and HTTP DSL helpers for the Bluesky
//! Custom Feed Generator.
//!
//! Functional-paradigm note: doubles are value-threaded records with validating
//! constructors so invalid inputs (empty DIDs, malformed AT-URIs, empty tokens)
//! are rejected just like the production adapters.

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::time::Duration;

use async_trait::async_trait;
use chrono::{DateTime, TimeZone, Utc};
use claim_domain::{Cid, ClaimReference, Did, KeyId, ReferenceType};
use ports::{
    AuthorRelationship, BskyPostListingPort, FeedAuthError, FeedAuthPort, FeedPostRow,
    IndexedClaim, PeerClaimProvenance,
};
use serde_json::Value;

/// Canonical `did:web` identity for the OpenLore feed generator service.
pub const FEED_SERVICE_DID: &str = "did:web:feed.openlore.org";

/// Public HTTPS endpoint advertised in `/.well-known/did.json`.
pub const FEED_SERVICE_ENDPOINT: &str = "https://feed.openlore.org";

/// Single personalized OpenLore custom feed AT-URI.
pub const FEED_URI: &str =
    "at://did:web:feed.openlore.org/app.bsky.feed.generator/shared-philosophies";

/// Configured onboarding post AT-URI for cold-start fallback.
pub const ONBOARDING_POST_URI: &str =
    "at://did:web:feed.openlore.org/app.bsky.feed.post/onboarding001";

/// An unrecognized feed AT-URI used to exercise unknown-feed refusal.
pub const UNKNOWN_FEED_URI: &str =
    "at://did:web:feed.openlore.org/app.bsky.feed.generator/nonexistent";

/// Developer Maya (authenticated viewer in the walking skeleton).
pub const MAYA_DID: &str = "did:plc:maya-feed-test";

/// Developer Sam (matching peer sharing `local-first` with Maya).
pub const SAM_DID: &str = "did:plc:sam-feed-test";

/// Developer Jordan (attested peer with a non-overlapping philosophy; must not match Maya).
pub const JORDAN_DID: &str = "did:plc:jordan-feed-test";

/// Developer Alex (holds only non-self-attested / third-party / unpublished claims; must never appear).
pub const ALEX_DID: &str = "did:plc:alex-feed-test";

/// Shared philosophy URI for Maya and Sam.
pub const LOCAL_FIRST_PHILOSOPHY: &str = "org.openlore.philosophy.local-first";

/// Non-overlapping philosophy URI held by Jordan.
pub const MEMORY_SAFETY_PHILOSOPHY: &str = "org.openlore.philosophy.memory-safety";

/// Deterministic Bearer token representing Maya's service-auth JWT in tests.
pub const MAYA_BEARER_TOKEN: &str = "openlore-test-jwt-maya";

/// Deterministic Bearer token representing Alex's service-auth JWT (zero active self-attested claims).
pub const ALEX_BEARER_TOKEN: &str = "openlore-test-jwt-alex";

/// Deterministic expired Bearer token for auth-refusal tests.
pub const EXPIRED_BEARER_TOKEN: &str = "openlore-test-jwt-expired";

/// Sam's newer public Bluesky post AT-URI.
pub const SAM_NEWER_POST_URI: &str = "at://did:plc:sam-feed-test/app.bsky.feed.post/3k7newer0001";

/// Sam's older public Bluesky post AT-URI.
pub const SAM_OLDER_POST_URI: &str = "at://did:plc:sam-feed-test/app.bsky.feed.post/3k7older0001";

/// Sam's earliest public Bluesky post AT-URI (used for multi-page exact-multiple boundary tests).
pub const SAM_EARLIEST_POST_URI: &str =
    "at://did:plc:sam-feed-test/app.bsky.feed.post/3k7earliest1";

/// Sam's newly ingested public Bluesky post AT-URI arriving concurrently between page requests.
pub const SAM_CONCURRENT_NEW_POST_URI: &str =
    "at://did:plc:sam-feed-test/app.bsky.feed.post/3k7newest999";

/// Maya's own public Bluesky post AT-URI (newer than Sam's posts; must be excluded).
pub const MAYA_OWN_POST_URI: &str = "at://did:plc:maya-feed-test/app.bsky.feed.post/3k7maya00001";

/// Jordan's recent public Bluesky post AT-URI (non-overlapping philosophy; must be excluded).
pub const JORDAN_POST_URI: &str = "at://did:plc:jordan-feed-test/app.bsky.feed.post/3k7jordan001";

/// Jordan's second public Bluesky post AT-URI (shares timestamp with Sam's older post for tie-break tests).
pub const JORDAN_EQUAL_TS_POST_URI: &str =
    "at://did:plc:jordan-feed-test/app.bsky.feed.post/3k7jordan002";

/// Alex's public Bluesky post AT-URI (must never appear in personalized or cold-start feeds).
pub const ALEX_POST_URI: &str = "at://did:plc:alex-feed-test/app.bsky.feed.post/3k7alex00001";

/// Validating constructor for a [`FeedPostRow`] fixture: enforces AT-URI shape
/// and non-empty DID matching the post authority, mirroring the production
/// `PostUri` / adapter checks.
pub fn bsky_post_row(
    post_uri: &str,
    author_did: &str,
    indexed_at_ms: i64,
) -> Result<FeedPostRow, String> {
    if !author_did.starts_with("did:") || author_did.trim().is_empty() {
        return Err(format!("invalid author DID: {author_did:?}"));
    }
    let expected_prefix = format!("at://{author_did}/app.bsky.feed.post/");
    let rkey = post_uri
        .strip_prefix(&expected_prefix)
        .ok_or_else(|| format!("post URI {post_uri:?} must start with {expected_prefix:?}"))?;
    if rkey.is_empty() || rkey.contains('/') {
        return Err(format!("invalid post rkey in {post_uri:?}"));
    }
    Ok(FeedPostRow {
        post_uri: post_uri.to_string(),
        author_did: author_did.to_string(),
        indexed_at_ms,
    })
}

/// In-memory validating double for [`BskyPostListingPort`] (`app.bsky.feed.post`).
#[derive(Debug, Clone, Default)]
pub struct FakeBskyPostListing {
    posts: Vec<FeedPostRow>,
}

impl FakeBskyPostListing {
    #[must_use]
    pub fn new() -> Self {
        Self { posts: Vec::new() }
    }

    #[must_use]
    pub fn with_post(mut self, post: FeedPostRow) -> Self {
        self.posts.push(post);
        self
    }

    #[must_use]
    pub fn all_posts(&self) -> &[FeedPostRow] {
        &self.posts
    }
}

#[async_trait]
impl BskyPostListingPort for FakeBskyPostListing {
    async fn list_bsky_posts(
        &self,
        author_did: &Did,
        limit: usize,
    ) -> Result<Vec<FeedPostRow>, String> {
        if !author_did.0.starts_with("did:") {
            return Err(format!("invalid author DID: {:?}", author_did.0));
        }
        if limit == 0 {
            return Err("limit must be at least 1".to_string());
        }
        Ok(self
            .posts
            .iter()
            .filter(|post| post.author_did == author_did.0)
            .take(limit)
            .cloned()
            .collect())
    }
}

/// In-memory validating double for [`FeedAuthPort`] (Bluesky AppView service-auth JWT verification).
#[derive(Debug, Clone, Default)]
pub struct FakeFeedAuth {
    valid_tokens: BTreeMap<String, Did>,
    expired_tokens: Vec<String>,
}

impl FakeFeedAuth {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Register a valid bearer token for `viewer_did`.
    pub fn with_valid_token(mut self, token: &str, viewer_did: &str) -> Result<Self, String> {
        if token.trim().is_empty() {
            return Err("bearer token must not be empty".to_string());
        }
        if !viewer_did.starts_with("did:") {
            return Err(format!("invalid viewer DID: {viewer_did:?}"));
        }
        self.valid_tokens
            .insert(token.to_string(), Did(viewer_did.to_string()));
        Ok(self)
    }

    /// Register a token that must be rejected as expired.
    #[must_use]
    pub fn with_expired_token(mut self, token: &str) -> Self {
        self.expired_tokens.push(token.to_string());
        self
    }
}

#[async_trait]
impl FeedAuthPort for FakeFeedAuth {
    async fn verify_service_jwt(
        &self,
        token: &str,
        expected_aud: &str,
        expected_lxm: &str,
    ) -> Result<Did, FeedAuthError> {
        let trimmed = token.trim();
        if trimmed.is_empty() || expected_aud.trim().is_empty() || expected_lxm.trim().is_empty() {
            return Err(FeedAuthError::Invalid);
        }
        if self.expired_tokens.iter().any(|expired| expired == trimmed) {
            return Err(FeedAuthError::Expired);
        }
        self.valid_tokens
            .get(trimmed)
            .cloned()
            .ok_or(FeedAuthError::Invalid)
    }
}

/// Build an active self-attested [`IndexedClaim`] for seeding `index.duckdb`.
#[must_use]
pub fn self_attested_claim(
    cid: &str,
    author_did: &str,
    subject: &str,
    philosophy: &str,
    composed_at_ms: i64,
) -> IndexedClaim {
    let composed_at: DateTime<Utc> = Utc
        .timestamp_millis_opt(composed_at_ms)
        .single()
        .expect("valid test timestamp");
    IndexedClaim {
        author_did: Did(author_did.to_string()),
        cid: Cid(cid.to_string()),
        subject: subject.to_string(),
        predicate: "embodies".to_string(),
        object: philosophy.to_string(),
        confidence: 0.9,
        composed_at,
        verified_against: KeyId(author_did.to_string()),
        evidence: vec![format!("https://example.org/evidence/{cid}")],
        references: Vec::new(),
        relationship: AuthorRelationship::NetworkUnfollowed,
        provenance: PeerClaimProvenance::SelfAttested,
    }
}

/// Build a CLI app-signed [`IndexedClaim`] (`provenance == AppSigned`); must be
/// excluded from personalized and cold-start feeds.
#[must_use]
pub fn app_signed_claim(
    cid: &str,
    author_did: &str,
    subject: &str,
    philosophy: &str,
    composed_at_ms: i64,
) -> IndexedClaim {
    let mut claim = self_attested_claim(cid, author_did, subject, philosophy, composed_at_ms);
    claim.provenance = PeerClaimProvenance::AppSigned;
    claim.verified_against = KeyId(format!("{author_did}#org.openlore.application"));
    claim
}

/// Build a foreign-repo third-party [`IndexedClaim`] where `verified_against`
/// belongs to a different DID than `author_did`; must be excluded from feeds.
#[must_use]
pub fn foreign_repo_claim(
    cid: &str,
    author_did: &str,
    repo_did: &str,
    subject: &str,
    philosophy: &str,
    composed_at_ms: i64,
) -> IndexedClaim {
    assert_ne!(
        author_did, repo_did,
        "foreign_repo_claim requires repo_did != author_did"
    );
    let mut claim = self_attested_claim(cid, author_did, subject, philosophy, composed_at_ms);
    claim.verified_against = KeyId(repo_did.to_string());
    claim
}

/// Build a self-attested `Retracts` [`IndexedClaim`] targeting `target_cid`.
#[must_use]
pub fn retraction_claim(
    cid: &str,
    author_did: &str,
    target_cid: &str,
    subject: &str,
    philosophy: &str,
    composed_at_ms: i64,
) -> IndexedClaim {
    let mut claim = self_attested_claim(cid, author_did, subject, philosophy, composed_at_ms);
    claim.references = vec![ClaimReference {
        ref_type: ReferenceType::Retracts,
        cid: Cid(target_cid.to_string()),
    }];
    claim
}

/// Percent-encode a single query parameter value (RFC 3986 unreserved chars stay literal).
#[must_use]
pub fn percent_encode_query_value(raw: &str) -> String {
    let mut encoded = String::with_capacity(raw.len());
    for byte in raw.bytes() {
        let unreserved = byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~');
        if unreserved {
            encoded.push(char::from(byte));
        } else {
            encoded.push('%');
            encoded.push_str(&format!("{byte:02X}"));
        }
    }
    encoded
}

/// Parsed HTTP/1.1 response from the real `XrpcQueryServer` listener.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpResponse {
    pub status: u16,
    pub body: String,
}

impl HttpResponse {
    /// Parse the response body as JSON, panicking with full HTTP context if invalid.
    #[must_use]
    pub fn json(&self) -> Value {
        serde_json::from_str(&self.body).unwrap_or_else(|err| {
            panic!(
                "expected JSON body on HTTP {}, parse failed ({err}); raw body: {:?}",
                self.status, self.body
            )
        })
    }
}

/// Issue a real HTTP/1.1 GET request to `addr` over loopback TCP with an optional Bearer token.
pub fn http_get(addr: SocketAddr, path_and_query: &str, bearer: Option<&str>) -> HttpResponse {
    let auth_header = bearer.map(|token| format!("Bearer {token}"));
    http_get_with_raw_auth(addr, path_and_query, auth_header.as_deref())
}

/// Issue a real HTTP/1.1 GET request to `addr` over loopback TCP with a raw `Authorization` header value.
pub fn http_get_with_raw_auth(
    addr: SocketAddr,
    path_and_query: &str,
    authorization: Option<&str>,
) -> HttpResponse {
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_secs(5))
        .unwrap_or_else(|err| panic!("connect to query server at {addr}: {err}"));
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .expect("set read timeout");
    stream
        .set_write_timeout(Some(Duration::from_secs(5)))
        .expect("set write timeout");

    let mut request = format!(
        "GET {path_and_query} HTTP/1.1\r\nHost: {addr}\r\nAccept: application/json\r\nConnection: close\r\n"
    );
    if let Some(auth) = authorization {
        request.push_str(&format!("Authorization: {auth}\r\n"));
    }
    request.push_str("\r\n");

    stream
        .write_all(request.as_bytes())
        .unwrap_or_else(|err| panic!("write HTTP GET {path_and_query}: {err}"));

    let mut raw = Vec::new();
    stream
        .read_to_end(&mut raw)
        .unwrap_or_else(|err| panic!("read HTTP response for {path_and_query}: {err}"));

    parse_http_response(&raw)
}

fn parse_http_response(raw: &[u8]) -> HttpResponse {
    let text = String::from_utf8_lossy(raw);
    let (head, body_part) = text
        .split_once("\r\n\r\n")
        .unwrap_or_else(|| panic!("malformed HTTP response without header separator: {text:?}"));
    let status_line = head
        .lines()
        .next()
        .unwrap_or_else(|| panic!("empty HTTP response head: {text:?}"));
    let status: u16 = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|code| code.parse().ok())
        .unwrap_or_else(|| panic!("invalid HTTP status line: {status_line:?}"));

    let is_chunked = head.lines().any(|line| {
        line.to_ascii_lowercase().starts_with("transfer-encoding:")
            && line.to_ascii_lowercase().contains("chunked")
    });
    let body = if is_chunked {
        decode_chunked_body(body_part)
    } else {
        body_part.to_string()
    };

    HttpResponse { status, body }
}

fn decode_chunked_body(raw: &str) -> String {
    let mut out = String::new();
    let mut rest = raw;
    while let Some((size_line, after_size)) = rest.split_once("\r\n") {
        let size_hex = size_line.split(';').next().unwrap_or("").trim();
        let size = usize::from_str_radix(size_hex, 16)
            .unwrap_or_else(|err| panic!("invalid chunk size {size_hex:?}: {err}"));
        if size == 0 {
            break;
        }
        assert!(
            after_size.len() >= size,
            "truncated chunked body: expected {size} bytes, got {}",
            after_size.len()
        );
        out.push_str(&after_size[..size]);
        rest = after_size[size..].strip_prefix("\r\n").unwrap_or("");
    }
    out
}

/// Assert `/.well-known/did.json` advertises the `#bsky_fg` `BskyFeedGenerator` service.
pub fn assert_did_web_advertises_feed_generator(
    response: &HttpResponse,
    expected_did: &str,
    expected_endpoint: &str,
) {
    assert_eq!(
        response.status, 200,
        "GET /.well-known/did.json must return HTTP 200; got HTTP {} body: {:?}",
        response.status, response.body
    );
    let doc = response.json();
    assert_eq!(
        doc.get("id").and_then(Value::as_str),
        Some(expected_did),
        "did.json id must equal {expected_did:?}; got {doc}"
    );
    let services = doc
        .get("service")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("did.json must contain a service array; got {doc}"));
    let has_bsky_fg = services.iter().any(|svc| {
        svc.get("id").and_then(Value::as_str) == Some("#bsky_fg")
            && svc.get("type").and_then(Value::as_str) == Some("BskyFeedGenerator")
            && svc.get("serviceEndpoint").and_then(Value::as_str) == Some(expected_endpoint)
    });
    assert!(
        has_bsky_fg,
        "did.json must advertise #bsky_fg BskyFeedGenerator at {expected_endpoint:?}; got {doc}"
    );
}

/// Assert `app.bsky.feed.describeFeedGenerator` advertises only the single OpenLore feed URI.
pub fn assert_describe_lists_single_feed(
    response: &HttpResponse,
    expected_did: &str,
    expected_feed_uri: &str,
) {
    assert_eq!(
        response.status, 200,
        "GET /xrpc/app.bsky.feed.describeFeedGenerator must return HTTP 200; got HTTP {} body: {:?}",
        response.status, response.body
    );
    let doc = response.json();
    assert_eq!(
        doc.get("did").and_then(Value::as_str),
        Some(expected_did),
        "describeFeedGenerator did must equal {expected_did:?}; got {doc}"
    );
    let feeds = doc
        .get("feeds")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("describeFeedGenerator must contain a feeds array; got {doc}"));
    let uris: Vec<&str> = feeds
        .iter()
        .filter_map(|entry| entry.get("uri").and_then(Value::as_str))
        .collect();
    assert_eq!(
        uris,
        vec![expected_feed_uri],
        "describeFeedGenerator must list only the single OpenLore feed URI; got {doc}"
    );
}

/// Assert `app.bsky.feed.getFeedSkeleton` returns the expected post AT-URIs in exact order
/// and excludes every forbidden post AT-URI.
pub fn assert_skeleton_posts_in_order_excluding(
    response: &HttpResponse,
    expected_posts: &[&str],
    forbidden_posts: &[&str],
) {
    let _ = assert_skeleton_page_and_cursor(response, expected_posts, forbidden_posts);
}

/// Assert `app.bsky.feed.getFeedSkeleton` returns HTTP 200 with `expected_posts`
/// in exact order and none of `forbidden_posts`, returning the optional opaque
/// pagination cursor for follow-up page requests.
#[must_use]
pub fn assert_skeleton_page_and_cursor(
    response: &HttpResponse,
    expected_posts: &[&str],
    forbidden_posts: &[&str],
) -> Option<String> {
    assert_eq!(
        response.status, 200,
        "GET /xrpc/app.bsky.feed.getFeedSkeleton must return HTTP 200; got HTTP {} body: {:?}",
        response.status, response.body
    );
    let doc = response.json();
    let feed = doc
        .get("feed")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("getFeedSkeleton must contain a feed array; got {doc}"));
    let actual_posts: Vec<&str> = feed
        .iter()
        .filter_map(|item| item.get("post").and_then(Value::as_str))
        .collect();
    assert_eq!(
        actual_posts, expected_posts,
        "getFeedSkeleton must return expected posts newest-first; got {doc}"
    );
    for forbidden in forbidden_posts {
        assert!(
            !actual_posts.contains(forbidden),
            "forbidden post {forbidden:?} must not appear in feed skeleton; got {doc}"
        );
    }
    doc.get("cursor")
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// Assert an invalid feed request fails closed with the expected HTTP status,
/// one of the allowed error codes, zero feed items, and no cursor.
pub fn assert_error_refusal_has_zero_items(
    response: &HttpResponse,
    expected_status: u16,
    allowed_errors: &[&str],
    context: &str,
) {
    assert_eq!(
        response.status, expected_status,
        "{context}: expected HTTP {expected_status}; got HTTP {} body: {:?}",
        response.status, response.body
    );
    let doc = response.json();
    let error_code = doc
        .get("error")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("{context}: error response must carry error field; got {doc}"));
    assert!(
        allowed_errors.contains(&error_code),
        "{context}: expected error in {allowed_errors:?}, got {error_code:?} ({doc})"
    );
    let feed_items = doc
        .get("feed")
        .and_then(Value::as_array)
        .map_or(0, Vec::len);
    assert_eq!(
        feed_items, 0,
        "{context}: error response must contain zero feed items; got {doc}"
    );
    assert!(
        !response.body.contains(ONBOARDING_POST_URI),
        "{context}: error response must never leak onboarding post; got {doc}"
    );
    assert!(
        doc.get("cursor").is_none() || doc.get("cursor").is_some_and(Value::is_null),
        "{context}: error response must not return a cursor; got {doc}"
    );
}
