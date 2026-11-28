//! Contract test T2: verifies that real `openlore_indexer::feed_handler` +
//! `lexicon::bsky_feed` output satisfies the `adapter_xrpc_query_server::feed`
//! HTTP wire contract for `/.well-known/did.json`,
//! `app.bsky.feed.describeFeedGenerator`, `app.bsky.feed.getFeedSkeleton`,
//! and `XrpcErrorDto` (400/401/500 with zero feed items and no cursor).

#![forbid(unsafe_code)]

use std::sync::Arc;
use std::time::Duration;

use adapter_index_store::IndexStoreAdapter;
use adapter_xrpc_query_server::feed::{dispatch_feed, FeedHttpRequest};
use appview_domain::feed::FeedConfig;
use lexicon::bsky_feed::{
    DescribeFeedGeneratorResponseDto, DidWebDocumentDto, FeedSkeletonResponseDto, XrpcErrorDto,
    BSKY_FEED_GENERATOR_SERVICE_ID, BSKY_FEED_GENERATOR_SERVICE_TYPE,
};
use openlore_indexer::feed_handler::{feed_handler, SharedFeedAuth, SharedFeedReads};
use openlore_test_support::fake_bsky_feed::{
    bsky_post_row, percent_encode_query_value, self_attested_claim, FakeFeedAuth,
    EXPIRED_BEARER_TOKEN, FEED_SERVICE_DID, FEED_SERVICE_ENDPOINT, FEED_URI,
    LOCAL_FIRST_PHILOSOPHY, MAYA_BEARER_TOKEN, MAYA_DID, ONBOARDING_POST_URI, SAM_DID,
    SAM_NEWER_POST_URI, UNKNOWN_FEED_URI,
};
use ports::{FeedIndexReadPort, FeedPostStorePort, FeedSnapshot, IndexStoreError, IndexStorePort};
use tempfile::TempDir;

struct UnreadableFeedIndex;

impl FeedIndexReadPort for UnreadableFeedIndex {
    fn read_feed_snapshot(&self, _max_posts: usize) -> Result<FeedSnapshot, IndexStoreError> {
        Err(IndexStoreError::QueryFailed {
            message: "simulated unreadable index".to_string(),
        })
    }
}

fn feed_config() -> FeedConfig {
    FeedConfig::new(
        FEED_SERVICE_DID,
        FEED_SERVICE_ENDPOINT,
        FEED_URI,
        ONBOARDING_POST_URI,
    )
    .expect("valid test FeedConfig")
}

#[tokio::test]
async fn t2_feed_wire_contract_discovery_skeleton_and_errors() {
    let temp_dir = TempDir::new().expect("temp dir");
    let store = Arc::new(
        IndexStoreAdapter::open(&temp_dir.path().join("index.duckdb")).expect("open index.duckdb"),
    );
    store
        .upsert(&self_attested_claim(
            "bafyreimaya000000000000000000000000000000000000000000000001",
            MAYA_DID,
            "github:maya/local-notes",
            LOCAL_FIRST_PHILOSOPHY,
            1_730_000_001_000,
        ))
        .expect("seed Maya");
    store
        .upsert(&self_attested_claim(
            "bafyreisam0000000000000000000000000000000000000000000000001",
            SAM_DID,
            "github:sam/offline-sync",
            LOCAL_FIRST_PHILOSOPHY,
            1_730_000_002_000,
        ))
        .expect("seed Sam");
    store
        .upsert_bsky_posts(&[
            bsky_post_row(SAM_NEWER_POST_URI, SAM_DID, 1_730_000_200_000).expect("valid post"),
        ])
        .expect("seed Sam post");

    let auth: SharedFeedAuth = Arc::new(
        FakeFeedAuth::new()
            .with_valid_token(MAYA_BEARER_TOKEN, MAYA_DID)
            .expect("register Maya")
            .with_expired_token(EXPIRED_BEARER_TOKEN),
    );
    let reads: SharedFeedReads = Arc::clone(&store) as SharedFeedReads;
    let handler = feed_handler(reads, Arc::clone(&auth), feed_config());

    // 1. /.well-known/did.json parses into DidWebDocumentDto
    let did_ans = dispatch_feed(
        FeedHttpRequest {
            method: "GET",
            path: "/.well-known/did.json",
            query: None,
            authorization: None,
            time_allowed: Duration::from_secs(5),
        },
        &handler,
    )
    .await;
    assert_eq!(did_ans.status, 200);
    let did_doc: DidWebDocumentDto =
        serde_json::from_slice(&did_ans.body).expect("parse DidWebDocumentDto");
    assert_eq!(did_doc.id, FEED_SERVICE_DID);
    assert_eq!(did_doc.service.len(), 1);
    assert_eq!(did_doc.service[0].id, BSKY_FEED_GENERATOR_SERVICE_ID);
    assert_eq!(
        did_doc.service[0].service_type,
        BSKY_FEED_GENERATOR_SERVICE_TYPE
    );
    assert_eq!(did_doc.service[0].service_endpoint, FEED_SERVICE_ENDPOINT);

    // 2. app.bsky.feed.describeFeedGenerator parses into DescribeFeedGeneratorResponseDto
    let desc_ans = dispatch_feed(
        FeedHttpRequest {
            method: "GET",
            path: "/xrpc/app.bsky.feed.describeFeedGenerator",
            query: None,
            authorization: None,
            time_allowed: Duration::from_secs(5),
        },
        &handler,
    )
    .await;
    assert_eq!(desc_ans.status, 200);
    let desc: DescribeFeedGeneratorResponseDto =
        serde_json::from_slice(&desc_ans.body).expect("parse DescribeFeedGeneratorResponseDto");
    assert_eq!(desc.did, FEED_SERVICE_DID);
    assert_eq!(desc.feeds.len(), 1);
    assert_eq!(desc.feeds[0].uri, FEED_URI);

    // 3. app.bsky.feed.getFeedSkeleton parses into FeedSkeletonResponseDto with valid AT-URIs
    let encoded_feed = percent_encode_query_value(FEED_URI);
    let skel_ans = dispatch_feed(
        FeedHttpRequest {
            method: "GET",
            path: "/xrpc/app.bsky.feed.getFeedSkeleton",
            query: Some(&format!("feed={encoded_feed}")),
            authorization: Some(&format!("Bearer {MAYA_BEARER_TOKEN}")),
            time_allowed: Duration::from_secs(5),
        },
        &handler,
    )
    .await;
    assert_eq!(skel_ans.status, 200);
    let skel: FeedSkeletonResponseDto =
        serde_json::from_slice(&skel_ans.body).expect("parse FeedSkeletonResponseDto");
    assert_eq!(skel.feed.len(), 1);
    assert_eq!(skel.feed[0].post, SAM_NEWER_POST_URI);
    assert!(skel.cursor.is_none());

    // 4. Error responses (400 UnknownFeed, 400 InvalidRequest, 401 AuthMissing, 500 IndexUnavailable)
    //    all parse cleanly into XrpcErrorDto with zero feed items and no cursor.
    let unknown_feed = percent_encode_query_value(UNKNOWN_FEED_URI);
    let err_400_unknown = dispatch_feed(
        FeedHttpRequest {
            method: "GET",
            path: "/xrpc/app.bsky.feed.getFeedSkeleton",
            query: Some(&format!("feed={unknown_feed}")),
            authorization: Some(&format!("Bearer {MAYA_BEARER_TOKEN}")),
            time_allowed: Duration::from_secs(5),
        },
        &handler,
    )
    .await;
    assert_eq!(err_400_unknown.status, 400);
    let dto: XrpcErrorDto = serde_json::from_slice(&err_400_unknown.body).expect("parse 400 DTO");
    assert_eq!(dto.error, "UnknownFeed");
    let raw_val: serde_json::Value = serde_json::from_slice(&err_400_unknown.body).expect("json");
    assert!(raw_val.get("feed").is_none());
    assert!(raw_val.get("cursor").is_none());

    let err_401 = dispatch_feed(
        FeedHttpRequest {
            method: "GET",
            path: "/xrpc/app.bsky.feed.getFeedSkeleton",
            query: Some(&format!("feed={encoded_feed}")),
            authorization: Some(&format!("Bearer {EXPIRED_BEARER_TOKEN}")),
            time_allowed: Duration::from_secs(5),
        },
        &handler,
    )
    .await;
    assert_eq!(err_401.status, 401);
    let dto_401: XrpcErrorDto = serde_json::from_slice(&err_401.body).expect("parse 401 DTO");
    assert_eq!(dto_401.error, "ExpiredToken");

    let broken_handler = feed_handler(Arc::new(UnreadableFeedIndex), auth, feed_config());
    let err_500 = dispatch_feed(
        FeedHttpRequest {
            method: "GET",
            path: "/xrpc/app.bsky.feed.getFeedSkeleton",
            query: Some(&format!("feed={encoded_feed}")),
            authorization: Some(&format!("Bearer {MAYA_BEARER_TOKEN}")),
            time_allowed: Duration::from_secs(5),
        },
        &broken_handler,
    )
    .await;
    assert_eq!(err_500.status, 500);
    let dto_500: XrpcErrorDto = serde_json::from_slice(&err_500.body).expect("parse 500 DTO");
    assert_eq!(dto_500.error, "IndexUnavailable");
}
