//! `feed_handler` — read-only Bluesky Custom Feed Generator HTTP orchestration
//! (D2, D3, D5, D8, K1-K4).
//!
//! Holds ONLY `FeedIndexReadPort` and `FeedAuthPort`: structurally incapable of
//! writing to `index.duckdb`, purging authors, or signing claims. Enforced by
//! `xtask check-arch`'s `feed_handler_read_only_and_self_attested_only` rule.

use std::sync::Arc;

use adapter_xrpc_query_server::feed::{
    FeedHandler, FeedHandlerError, FeedSkeletonFuture, FeedSkeletonQuery,
};
use appview_domain::feed::{
    build_feed_skeleton, describe_feed_generator, did_web_document, EligibleSelfClaims, FeedConfig,
    FeedCursor, FeedError, FeedLimit, FeedPost, FeedRequest, FeedUri, ViewerIdentity,
};
use appview_domain::BareDid;
use lexicon::bsky_feed::{
    DescribeFeedGeneratorResponseDto, DidWebDocumentDto, DidWebServiceDto, FeedDescriptorDto,
    FeedSkeletonResponseDto, SkeletonFeedPostDto, GET_FEED_SKELETON_NSID,
};
use ports::{FeedAuthError, FeedAuthPort, FeedIndexReadPort};

/// Shared read-only feed snapshot handle: the process's one index handle seen
/// exclusively through [`FeedIndexReadPort`].
pub type SharedFeedReads = Arc<dyn FeedIndexReadPort + Send + Sync>;

/// Shared ATProto service-auth JWT verifier handle.
pub type SharedFeedAuth = Arc<dyn FeedAuthPort + Send + Sync>;

/// Maximum recent public Bluesky posts loaded per snapshot query.
const MAX_FEED_SNAPSHOT_POSTS: usize = 5_000;

/// Wire the read-only [`FeedHandler`] for `XrpcQueryServer::with_feed`.
#[must_use]
pub fn feed_handler(
    reads: SharedFeedReads,
    auth: SharedFeedAuth,
    config: FeedConfig,
) -> FeedHandler {
    let did_doc_dto = project_did_web(&config);
    let describe_dto = project_describe(&config);
    let config = Arc::new(config);

    FeedHandler {
        did_web: Arc::new(move || did_doc_dto.clone()),
        describe: Arc::new(move || describe_dto.clone()),
        skeleton: Arc::new(move |query: FeedSkeletonQuery| -> FeedSkeletonFuture {
            let reads = Arc::clone(&reads);
            let auth = Arc::clone(&auth);
            let config = Arc::clone(&config);
            Box::pin(async move { handle_get_feed_skeleton(reads, auth, config, query).await })
        }),
    }
}

async fn handle_get_feed_skeleton(
    reads: SharedFeedReads,
    auth: SharedFeedAuth,
    config: Arc<FeedConfig>,
    query: FeedSkeletonQuery,
) -> Result<FeedSkeletonResponseDto, FeedHandlerError> {
    // 1. Validate query parameters before touching auth or storage (C2, L5).
    let feed_uri = FeedUri::parse(&query.feed).map_err(|err| match err {
        FeedError::UnknownFeed { .. } => FeedHandlerError::UnknownFeed(err.to_string()),
        _ => FeedHandlerError::UnknownFeed(err.to_string()),
    })?;
    if feed_uri != *config.feed_uri() {
        return Err(FeedHandlerError::UnknownFeed(
            FeedError::UnknownFeed {
                uri: feed_uri.as_str().to_string(),
            }
            .to_string(),
        ));
    }
    let limit = match query.limit {
        Some(raw) => FeedLimit::try_new(raw)
            .map_err(|err| FeedHandlerError::InvalidRequest(err.to_string()))?,
        None => FeedLimit::DEFAULT,
    };
    let cursor = match query.cursor.as_deref() {
        Some(raw) => Some(
            FeedCursor::parse(raw)
                .map_err(|err| FeedHandlerError::InvalidRequest(err.to_string()))?,
        ),
        None => None,
    };

    // 2. Verify optional Bearer service-auth JWT (absent -> Unauthenticated cold-start;
    //    present but invalid/expired -> fail-closed HTTP 401 with zero items).
    let viewer = match query.bearer_token.as_deref() {
        None => ViewerIdentity::Unauthenticated,
        Some(token) => {
            let verified_did = auth
                .verify_service_jwt(token, &config.service_did().0, GET_FEED_SKELETON_NSID)
                .await
                .map_err(|err| match err {
                    FeedAuthError::Expired => FeedHandlerError::ExpiredToken(err.to_string()),
                    FeedAuthError::Invalid => FeedHandlerError::AuthMissing(err.to_string()),
                })?;
            ViewerIdentity::Authenticated(BareDid::of(&verified_did.0))
        }
    };

    // 3. Read one atomic point-in-time snapshot off the async executor (D8).
    let snapshot =
        tokio::task::spawn_blocking(move || reads.read_feed_snapshot(MAX_FEED_SNAPSHOT_POSTS))
            .await
            .map_err(|_| FeedHandlerError::IndexUnavailable)?
            .map_err(|_| FeedHandlerError::IndexUnavailable)?;

    // 4. Pure-core trust witness + deterministic feed assembly (D3, C1).
    let eligible = EligibleSelfClaims::from_indexed(&snapshot.claims);
    let posts: Vec<FeedPost> = snapshot
        .posts
        .iter()
        .filter_map(|row| FeedPost::from_row(row).ok())
        .collect();
    let request = FeedRequest {
        feed: feed_uri,
        viewer,
        limit,
        cursor,
    };
    let skeleton =
        build_feed_skeleton(&request, &eligible, &posts, &config).map_err(|err| match err {
            FeedError::UnknownFeed { .. } => FeedHandlerError::UnknownFeed(err.to_string()),
            other => FeedHandlerError::InvalidRequest(other.to_string()),
        })?;

    Ok(FeedSkeletonResponseDto {
        cursor: skeleton.cursor.map(|c| c.encode()),
        feed: skeleton
            .feed
            .into_iter()
            .map(|uri| SkeletonFeedPostDto {
                post: uri.as_str().to_string(),
            })
            .collect(),
    })
}

fn project_did_web(config: &FeedConfig) -> DidWebDocumentDto {
    let doc = did_web_document(config);
    DidWebDocumentDto {
        context: doc.context,
        id: doc.id,
        service: doc
            .service
            .into_iter()
            .map(|svc| DidWebServiceDto {
                id: svc.id,
                service_type: svc.service_type,
                service_endpoint: svc.service_endpoint,
            })
            .collect(),
    }
}

fn project_describe(config: &FeedConfig) -> DescribeFeedGeneratorResponseDto {
    let desc = describe_feed_generator(config);
    DescribeFeedGeneratorResponseDto {
        did: desc.did,
        feeds: desc
            .feeds
            .into_iter()
            .map(|uri| FeedDescriptorDto {
                uri: uri.as_str().to_string(),
            })
            .collect(),
    }
}
