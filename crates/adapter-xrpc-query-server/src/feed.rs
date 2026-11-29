//! `feed` — Bluesky Custom Feed Generator HTTP surface (`FeedRoute`, `FeedHandler`,
//! and transport-free `dispatch_feed`) isolated from the search surface (D2).
//!
//! Serves three read-only GET routes:
//! - `GET /.well-known/did.json`
//! - `GET /xrpc/app.bsky.feed.describeFeedGenerator`
//! - `GET /xrpc/app.bsky.feed.getFeedSkeleton`
//!
//! Keeping this module separate from `PublicRoute`, `Handlers`, and `dispatch`
//! leaves `openlore-indexer-lambda` and `public_surface_properties` completely
//! untouched (`UnchangedCompatible`).

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use lexicon::bsky_feed::{
    DescribeFeedGeneratorResponseDto, DidWebDocumentDto, FeedSkeletonResponseDto, XrpcErrorDto,
    DESCRIBE_FEED_GENERATOR_NSID, DID_WEB_WELL_KNOWN_PATH, GET_FEED_SKELETON_NSID,
};

use crate::PublicAnswer;

const JSON_CONTENT: (&str, &str) = ("content-type", "application/json");

/// Closed route table for the Bluesky Custom Feed Generator HTTP surface.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FeedRoute {
    /// `GET /.well-known/did.json`
    DidWeb,
    /// `GET /xrpc/app.bsky.feed.describeFeedGenerator`
    DescribeFeedGenerator,
    /// `GET /xrpc/app.bsky.feed.getFeedSkeleton`
    GetFeedSkeleton,
    /// Any other method or path.
    NotFeed,
}

/// Match an HTTP method and path against the Bluesky Custom Feed Generator routes.
#[must_use]
pub fn feed_route(method: &str, path: &str) -> FeedRoute {
    if method != "GET" {
        return FeedRoute::NotFeed;
    }
    if path == DID_WEB_WELL_KNOWN_PATH {
        return FeedRoute::DidWeb;
    }
    match path.strip_prefix("/xrpc/") {
        Some(nsid) if nsid == DESCRIBE_FEED_GENERATOR_NSID => FeedRoute::DescribeFeedGenerator,
        Some(nsid) if nsid == GET_FEED_SKELETON_NSID => FeedRoute::GetFeedSkeleton,
        _ => FeedRoute::NotFeed,
    }
}

/// Transport-free HTTP request for [`dispatch_feed`].
pub struct FeedHttpRequest<'a> {
    pub method: &'a str,
    pub path: &'a str,
    pub query: Option<&'a str>,
    pub authorization: Option<&'a str>,
    pub time_allowed: Duration,
}

/// Parsed query + optional Bearer token for `app.bsky.feed.getFeedSkeleton`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FeedSkeletonQuery {
    pub feed: String,
    pub limit: Option<u32>,
    pub cursor: Option<String>,
    pub bearer_token: Option<String>,
}

/// Typed failure modes returned by a [`FeedHandler`], mapped to fail-closed
/// HTTP 400/401/500 XRPC JSON error envelopes carrying zero feed items and no cursor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FeedHandlerError {
    UnknownFeed(String),
    InvalidRequest(String),
    AuthMissing(String),
    ExpiredToken(String),
    IndexUnavailable,
}

/// Future returned by the async `getFeedSkeleton` callback.
pub type FeedSkeletonFuture =
    Pin<Box<dyn Future<Output = Result<FeedSkeletonResponseDto, FeedHandlerError>> + Send>>;

/// Wired read-only feed callbacks passed to `XrpcQueryServer::with_feed`.
#[derive(Clone)]
pub struct FeedHandler {
    pub did_web: Arc<dyn Fn() -> DidWebDocumentDto + Send + Sync>,
    pub describe: Arc<dyn Fn() -> DescribeFeedGeneratorResponseDto + Send + Sync>,
    pub skeleton: Arc<dyn Fn(FeedSkeletonQuery) -> FeedSkeletonFuture + Send + Sync>,
}

/// Transport-free dispatcher for the Bluesky Custom Feed Generator routes.
pub async fn dispatch_feed(request: FeedHttpRequest<'_>, handler: &FeedHandler) -> PublicAnswer {
    match feed_route(request.method, request.path) {
        FeedRoute::DidWeb => serialize_json(200, &(handler.did_web)()),
        FeedRoute::DescribeFeedGenerator => serialize_json(200, &(handler.describe)()),
        FeedRoute::GetFeedSkeleton => dispatch_skeleton(request, handler).await,
        FeedRoute::NotFeed => serialize_json(
            404,
            &XrpcErrorDto {
                error: "NotFound".to_string(),
                message: "not found".to_string(),
            },
        ),
    }
}

async fn dispatch_skeleton(request: FeedHttpRequest<'_>, handler: &FeedHandler) -> PublicAnswer {
    let bearer_token = match extract_bearer_token(request.authorization) {
        Ok(token) => token,
        Err(err) => return error_answer(err),
    };
    let query = match parse_skeleton_query(request.query, bearer_token) {
        Ok(query) => query,
        Err(err) => return error_answer(err),
    };
    let fut = (handler.skeleton)(query);
    match tokio::time::timeout(request.time_allowed, fut).await {
        Ok(Ok(skeleton)) => serialize_json(200, &skeleton),
        Ok(Err(err)) => error_answer(err),
        Err(_elapsed) => index_busy_answer(),
    }
}

/// Extract the optional `Bearer <token>` from an `Authorization` header.
/// Absent header -> `Ok(None)` (unauthenticated cold-start).
/// Present but malformed or empty -> `Err(FeedHandlerError::AuthMissing)`.
fn extract_bearer_token(header: Option<&str>) -> Result<Option<String>, FeedHandlerError> {
    let Some(raw) = header else {
        return Ok(None);
    };
    let trimmed = raw.trim();
    let Some((scheme, token)) = trimmed.split_once(' ') else {
        return Err(FeedHandlerError::AuthMissing(
            "Authorization header must use Bearer <jwt> format".to_string(),
        ));
    };
    let token = token.trim();
    if !scheme.eq_ignore_ascii_case("bearer") || token.is_empty() {
        return Err(FeedHandlerError::AuthMissing(
            "Authorization header must carry a non-empty Bearer token".to_string(),
        ));
    }
    Ok(Some(token.to_string()))
}

/// Parse `feed`, optional `limit`, and optional `cursor` from raw URL query string.
fn parse_skeleton_query(
    raw_query: Option<&str>,
    bearer_token: Option<String>,
) -> Result<FeedSkeletonQuery, FeedHandlerError> {
    let mut feed: Option<String> = None;
    let mut limit: Option<u32> = None;
    let mut cursor: Option<String> = None;

    if let Some(q) = raw_query {
        for pair in q.split('&').filter(|segment| !segment.is_empty()) {
            let (raw_key, raw_val) = pair.split_once('=').unwrap_or((pair, ""));
            let key = percent_decode(raw_key).ok_or_else(|| {
                FeedHandlerError::InvalidRequest(
                    "malformed percent-encoding in query key".to_string(),
                )
            })?;
            let val = percent_decode(raw_val).ok_or_else(|| {
                FeedHandlerError::InvalidRequest(format!(
                    "malformed percent-encoding in query parameter `{key}`"
                ))
            })?;
            match key.as_str() {
                "feed" => feed = Some(val),
                "limit" => {
                    let parsed = val.parse::<u32>().map_err(|_| {
                        FeedHandlerError::InvalidRequest(format!(
                            "invalid limit {val:?}: expected integer in 1..=100"
                        ))
                    })?;
                    limit = Some(parsed);
                }
                "cursor" => cursor = Some(val),
                _ => {}
            }
        }
    }

    let feed = feed.filter(|f| !f.is_empty()).ok_or_else(|| {
        FeedHandlerError::InvalidRequest("missing required `feed` query parameter".to_string())
    })?;

    Ok(FeedSkeletonQuery {
        feed,
        limit,
        cursor,
        bearer_token,
    })
}

/// Decode RFC 3986 percent-encoded UTF-8 query components (plus `+` as space).
fn percent_decode(raw: &str) -> Option<String> {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' => {
                if i + 2 >= bytes.len() {
                    return None;
                }
                let hi = hex_nibble(bytes[i + 1])?;
                let lo = hex_nibble(bytes[i + 2])?;
                out.push((hi << 4) | lo);
                i += 3;
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8(out).ok()
}

fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn error_answer(err: FeedHandlerError) -> PublicAnswer {
    let (status, error, message) = match err {
        FeedHandlerError::UnknownFeed(msg) => (400, "UnknownFeed", msg),
        FeedHandlerError::InvalidRequest(msg) => (400, "InvalidRequest", msg),
        FeedHandlerError::AuthMissing(msg) => (401, "AuthMissing", msg),
        FeedHandlerError::ExpiredToken(msg) => (401, "ExpiredToken", msg),
        FeedHandlerError::IndexUnavailable => {
            (500, "IndexUnavailable", "index unavailable".to_string())
        }
    };
    serialize_json(
        status,
        &XrpcErrorDto {
            error: error.to_string(),
            message,
        },
    )
}

fn index_busy_answer() -> PublicAnswer {
    let body = serde_json::to_vec(&XrpcErrorDto {
        error: "IndexBusy".to_string(),
        message: "index busy".to_string(),
    })
    .unwrap_or_else(|_| br#"{"error":"IndexBusy","message":"index busy"}"#.to_vec());
    PublicAnswer {
        status: 503,
        headers: vec![JSON_CONTENT, ("retry-after", "1")],
        body: body.into(),
    }
}

fn serialize_json<T: serde::Serialize>(status: u16, value: &T) -> PublicAnswer {
    match serde_json::to_vec(value) {
        Ok(json) => PublicAnswer {
            status,
            headers: vec![JSON_CONTENT],
            body: json.into(),
        },
        Err(err) => PublicAnswer {
            status: 500,
            headers: vec![JSON_CONTENT],
            body: Bytes::from(format!(
                r#"{{"error":"InternalServerError","message":"serialize response: {err}"}}"#
            )),
        },
    }
}
