//! Acceptance tests for the Bluesky Custom Feed Generator.
//!
//! Drives the real `XrpcQueryServer::with_feed` HTTP surface over a real
//! temporary `index.duckdb` (`IndexStoreAdapter`), verifying feed discovery
//! metadata, personalized newest-first matching with self-exclusion and
//! non-overlapping peer exclusion, and fail-closed invalid-request refusals.

#![forbid(unsafe_code)]

use std::net::SocketAddr;
use std::sync::Arc;

use adapter_index_store::IndexStoreAdapter;
use adapter_xrpc_query_server::XrpcQueryServer;
use appview_domain::feed::FeedConfig;
use openlore_indexer::events::{Events, StdoutEvents};
use openlore_indexer::feed_handler::{feed_handler, SharedFeedAuth, SharedFeedReads};
use openlore_indexer::run::search_answers;
use openlore_indexer::search_handler::SharedIndexReads;
use openlore_test_support::fake_bsky_feed::{
    assert_describe_lists_single_feed, assert_did_web_advertises_feed_generator,
    assert_error_refusal_has_zero_items, assert_skeleton_posts_in_order_excluding, bsky_post_row,
    http_get, percent_encode_query_value, self_attested_claim, FakeFeedAuth, HttpResponse,
    EXPIRED_BEARER_TOKEN, FEED_SERVICE_DID, FEED_SERVICE_ENDPOINT, FEED_URI, JORDAN_DID,
    JORDAN_POST_URI, LOCAL_FIRST_PHILOSOPHY, MAYA_BEARER_TOKEN, MAYA_DID, MAYA_OWN_POST_URI,
    MEMORY_SAFETY_PHILOSOPHY, ONBOARDING_POST_URI, SAM_DID, SAM_NEWER_POST_URI, SAM_OLDER_POST_URI,
    UNKNOWN_FEED_URI,
};
use ports::{FeedPostStorePort, IndexStorePort};
use tempfile::TempDir;

/// Running real `XrpcQueryServer::with_feed` bound to an ephemeral loopback
/// port over a real temporary `index.duckdb` seeded with claims and public
/// Bluesky posts.
struct FeedTestHarness {
    _temp_dir: TempDir,
    addr: SocketAddr,
}

impl FeedTestHarness {
    /// Provision a real temporary `index.duckdb` seeded with:
    /// - Maya and Sam holding active self-attested `local-first` claims
    /// - Jordan holding an active self-attested `memory-safety` claim (non-overlapping)
    /// - Recent public Bluesky posts by Sam (older + newer), Maya (own post), and Jordan
    ///
    /// Wires the real `feed_handler` with `FakeFeedAuth` onto
    /// `XrpcQueryServer::with_feed` bound to an ephemeral loopback port.
    async fn start_with_maya_sam_and_jordan() -> Self {
        let temp_dir = TempDir::new().expect("create temp dir for index.duckdb");
        let index_path = temp_dir.path().join("index.duckdb");
        let store = Arc::new(IndexStoreAdapter::open(&index_path).expect("open real index.duckdb"));

        let maya_claim = self_attested_claim(
            "bafyreimaya000000000000000000000000000000000000000000000001",
            MAYA_DID,
            "github:maya/local-notes",
            LOCAL_FIRST_PHILOSOPHY,
            1_730_000_001_000,
        );
        let sam_claim = self_attested_claim(
            "bafyreisam0000000000000000000000000000000000000000000000001",
            SAM_DID,
            "github:sam/offline-sync",
            LOCAL_FIRST_PHILOSOPHY,
            1_730_000_002_000,
        );
        let jordan_claim = self_attested_claim(
            "bafyreijordan000000000000000000000000000000000000000000001",
            JORDAN_DID,
            "github:jordan/safe-parser",
            MEMORY_SAFETY_PHILOSOPHY,
            1_730_000_003_000,
        );
        store.upsert(&maya_claim).expect("seed Maya claim");
        store.upsert(&sam_claim).expect("seed Sam claim");
        store.upsert(&jordan_claim).expect("seed Jordan claim");

        let posts = vec![
            bsky_post_row(SAM_OLDER_POST_URI, SAM_DID, 1_730_000_100_000)
                .expect("valid Sam older post"),
            bsky_post_row(SAM_NEWER_POST_URI, SAM_DID, 1_730_000_200_000)
                .expect("valid Sam newer post"),
            bsky_post_row(JORDAN_POST_URI, JORDAN_DID, 1_730_000_250_000)
                .expect("valid Jordan post"),
            bsky_post_row(MAYA_OWN_POST_URI, MAYA_DID, 1_730_000_300_000)
                .expect("valid Maya own post"),
        ];
        store
            .upsert_bsky_posts(&posts)
            .expect("seed indexed_bsky_posts in real index.duckdb");

        let auth = FakeFeedAuth::new()
            .with_valid_token(MAYA_BEARER_TOKEN, MAYA_DID)
            .expect("register Maya token")
            .with_expired_token(EXPIRED_BEARER_TOKEN);

        let feed_config = FeedConfig::new(
            FEED_SERVICE_DID,
            FEED_SERVICE_ENDPOINT,
            FEED_URI,
            ONBOARDING_POST_URI,
        )
        .expect("valid test FeedConfig");

        let search_reads: SharedIndexReads = Arc::clone(&store) as SharedIndexReads;
        let feed_reads: SharedFeedReads = Arc::clone(&store) as SharedFeedReads;
        let feed_auth: SharedFeedAuth = Arc::new(auth) as SharedFeedAuth;
        let events = Events::new(Arc::new(StdoutEvents));
        let query_handler = search_answers(search_reads, &events);
        let feed = feed_handler(feed_reads, feed_auth, feed_config);
        let bind_addr: SocketAddr = "127.0.0.1:0".parse().expect("loopback addr");
        let server = XrpcQueryServer::bind(bind_addr, query_handler)
            .expect("bind real XrpcQueryServer")
            .with_feed(feed);
        let addr = server.local_addr();

        tokio::task::spawn(async move {
            let _ = server.serve().await;
        });

        Self {
            _temp_dir: temp_dir,
            addr,
        }
    }

    async fn get(&self, path_and_query: &str, bearer: Option<&str>) -> HttpResponse {
        let addr = self.addr;
        let path = path_and_query.to_string();
        let token = bearer.map(str::to_string);
        tokio::task::spawn_blocking(move || http_get(addr, &path, token.as_deref()))
            .await
            .expect("HTTP request task joined")
    }
}

/// Walking skeleton: a Bluesky developer with an active self-attested
/// philosophy claim opens the single OpenLore custom feed and sees matching
/// peers' recent public Bluesky posts ordered newest-first, excluding own
/// posts and excluding attested peers who share zero philosophies, with feed
/// discovery metadata served end-to-end.
///
/// Covers: P1, P4, L2 (public-port representative observation).
#[tokio::test]
async fn s1_developer_sees_matching_peer_posts_newest_first_excluding_own_with_discovery_metadata()
{
    let harness = FeedTestHarness::start_with_maya_sam_and_jordan().await;

    let did_doc = harness.get("/.well-known/did.json", None).await;
    assert_did_web_advertises_feed_generator(&did_doc, FEED_SERVICE_DID, FEED_SERVICE_ENDPOINT);

    let describe = harness
        .get("/xrpc/app.bsky.feed.describeFeedGenerator", None)
        .await;
    assert_describe_lists_single_feed(&describe, FEED_SERVICE_DID, FEED_URI);

    let encoded_feed = percent_encode_query_value(FEED_URI);
    let skeleton = harness
        .get(
            &format!("/xrpc/app.bsky.feed.getFeedSkeleton?feed={encoded_feed}"),
            Some(MAYA_BEARER_TOKEN),
        )
        .await;
    assert_skeleton_posts_in_order_excluding(
        &skeleton,
        &[SAM_NEWER_POST_URI, SAM_OLDER_POST_URI],
        &[MAYA_OWN_POST_URI, JORDAN_POST_URI],
    );
}

struct InvalidFeedCase<'a> {
    label: &'a str,
    path: String,
    bearer: Option<&'a str>,
    expected_status: u16,
    allowed_errors: &'a [&'a str],
}

/// Law L5 (F160, F161, F162, F163; mutant N4): invalid feed requests fail
/// closed with HTTP 400/401 JSON errors carrying zero feed items and no cursor.
#[tokio::test]
async fn s1_invalid_feed_requests_are_refused_with_zero_items() {
    let harness = FeedTestHarness::start_with_maya_sam_and_jordan().await;
    let valid_feed = percent_encode_query_value(FEED_URI);
    let unknown_feed = percent_encode_query_value(UNKNOWN_FEED_URI);

    let cases = [
        InvalidFeedCase {
            label: "L5/F160 unknown feed URI",
            path: format!("/xrpc/app.bsky.feed.getFeedSkeleton?feed={unknown_feed}"),
            bearer: Some(MAYA_BEARER_TOKEN),
            expected_status: 400,
            allowed_errors: &["UnknownFeed"],
        },
        InvalidFeedCase {
            label: "L5/F161 malformed cursor",
            path: format!(
                "/xrpc/app.bsky.feed.getFeedSkeleton?feed={valid_feed}&cursor=not-a-valid-cursor"
            ),
            bearer: Some(MAYA_BEARER_TOKEN),
            expected_status: 400,
            allowed_errors: &["InvalidRequest"],
        },
        InvalidFeedCase {
            label: "L5/F162 limit=0 out of range",
            path: format!("/xrpc/app.bsky.feed.getFeedSkeleton?feed={valid_feed}&limit=0"),
            bearer: Some(MAYA_BEARER_TOKEN),
            expected_status: 400,
            allowed_errors: &["InvalidRequest"],
        },
        InvalidFeedCase {
            label: "L5/F162 limit=101 out of range",
            path: format!("/xrpc/app.bsky.feed.getFeedSkeleton?feed={valid_feed}&limit=101"),
            bearer: Some(MAYA_BEARER_TOKEN),
            expected_status: 400,
            allowed_errors: &["InvalidRequest"],
        },
        InvalidFeedCase {
            label: "L5/F163 invalid Bearer JWT",
            path: format!("/xrpc/app.bsky.feed.getFeedSkeleton?feed={valid_feed}"),
            bearer: Some("forged.invalid.jwt"),
            expected_status: 401,
            allowed_errors: &["AuthMissing", "ExpiredToken"],
        },
        InvalidFeedCase {
            label: "L5/F163 expired Bearer JWT",
            path: format!("/xrpc/app.bsky.feed.getFeedSkeleton?feed={valid_feed}"),
            bearer: Some(EXPIRED_BEARER_TOKEN),
            expected_status: 401,
            allowed_errors: &["ExpiredToken", "AuthMissing"],
        },
    ];

    for case in &cases {
        let response = harness.get(&case.path, case.bearer).await;
        assert_error_refusal_has_zero_items(
            &response,
            case.expected_status,
            case.allowed_errors,
            case.label,
        );
    }
}
