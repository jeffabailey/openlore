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
    app_signed_claim, assert_describe_lists_single_feed, assert_did_web_advertises_feed_generator,
    assert_error_refusal_has_zero_items, assert_skeleton_page_and_cursor,
    assert_skeleton_posts_in_order_excluding, bsky_post_row, foreign_repo_claim, http_get,
    http_get_with_raw_auth, percent_encode_query_value, retraction_claim, self_attested_claim,
    FakeFeedAuth, HttpResponse, ALEX_BEARER_TOKEN, ALEX_DID, ALEX_POST_URI, EXPIRED_BEARER_TOKEN,
    FEED_SERVICE_DID, FEED_SERVICE_ENDPOINT, FEED_URI, JORDAN_DID, JORDAN_EQUAL_TS_POST_URI,
    JORDAN_POST_URI, LOCAL_FIRST_PHILOSOPHY, MAYA_BEARER_TOKEN, MAYA_DID, MAYA_OWN_POST_URI,
    MEMORY_SAFETY_PHILOSOPHY, ONBOARDING_POST_URI, SAM_CONCURRENT_NEW_POST_URI, SAM_DID,
    SAM_EARLIEST_POST_URI, SAM_NEWER_POST_URI, SAM_OLDER_POST_URI, UNKNOWN_FEED_URI,
};
use ports::{FeedPostRow, FeedPostStorePort, IndexStorePort, IndexedClaim};
use tempfile::TempDir;

/// Running real `XrpcQueryServer::with_feed` bound to an ephemeral loopback
/// port over a real temporary `index.duckdb` seeded with claims and public
/// Bluesky posts.
struct FeedTestHarness {
    _temp_dir: TempDir,
    store: Arc<IndexStoreAdapter>,
    addr: SocketAddr,
}

impl FeedTestHarness {
    async fn start_with_seed(claims: &[IndexedClaim], posts: &[FeedPostRow]) -> Self {
        let temp_dir = TempDir::new().expect("create temp dir for index.duckdb");
        let index_path = temp_dir.path().join("index.duckdb");
        let store = Arc::new(IndexStoreAdapter::open(&index_path).expect("open real index.duckdb"));

        for claim in claims {
            store.upsert(claim).expect("seed indexed_claims");
        }
        store
            .upsert_bsky_posts(posts)
            .expect("seed indexed_bsky_posts in real index.duckdb");

        let auth = FakeFeedAuth::new()
            .with_valid_token(MAYA_BEARER_TOKEN, MAYA_DID)
            .expect("register Maya token")
            .with_valid_token(ALEX_BEARER_TOKEN, ALEX_DID)
            .expect("register Alex token")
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
            store,
            addr,
        }
    }

    /// Provision a real temporary `index.duckdb` seeded with:
    /// - Maya and Sam holding active self-attested `local-first` claims
    /// - Jordan holding an active self-attested `memory-safety` claim (non-overlapping)
    /// - Recent public Bluesky posts by Sam (older + newer), Maya (own post), and Jordan
    ///
    /// Wires the real `feed_handler` with `FakeFeedAuth` onto
    /// `XrpcQueryServer::with_feed` bound to an ephemeral loopback port.
    async fn start_with_maya_sam_and_jordan() -> Self {
        let claims = vec![
            self_attested_claim(
                "bafyreimaya000000000000000000000000000000000000000000000001",
                MAYA_DID,
                "github:maya/local-notes",
                LOCAL_FIRST_PHILOSOPHY,
                1_730_000_001_000,
            ),
            self_attested_claim(
                "bafyreisam0000000000000000000000000000000000000000000000001",
                SAM_DID,
                "github:sam/offline-sync",
                LOCAL_FIRST_PHILOSOPHY,
                1_730_000_002_000,
            ),
            self_attested_claim(
                "bafyreijordan000000000000000000000000000000000000000000001",
                JORDAN_DID,
                "github:jordan/safe-parser",
                MEMORY_SAFETY_PHILOSOPHY,
                1_730_000_003_000,
            ),
        ];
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
        Self::start_with_seed(&claims, &posts).await
    }

    fn ingest_claim(&self, claim: &IndexedClaim) {
        self.store
            .upsert(claim)
            .expect("ingest claim into live index.duckdb");
    }

    fn ingest_posts(&self, posts: &[FeedPostRow]) {
        self.store
            .upsert_bsky_posts(posts)
            .expect("ingest posts into live index.duckdb");
    }

    async fn get(&self, path_and_query: &str, bearer: Option<&str>) -> HttpResponse {
        let addr = self.addr;
        let path = path_and_query.to_string();
        let token = bearer.map(str::to_string);
        tokio::task::spawn_blocking(move || http_get(addr, &path, token.as_deref()))
            .await
            .expect("HTTP request task joined")
    }

    async fn get_with_raw_auth(
        &self,
        path_and_query: &str,
        authorization: Option<&str>,
    ) -> HttpResponse {
        let addr = self.addr;
        let path = path_and_query.to_string();
        let auth = authorization.map(str::to_string);
        tokio::task::spawn_blocking(move || http_get_with_raw_auth(addr, &path, auth.as_deref()))
            .await
            .expect("HTTP request task joined")
    }

    async fn get_skeleton(
        &self,
        bearer: Option<&str>,
        limit: Option<u32>,
        cursor: Option<&str>,
    ) -> HttpResponse {
        let encoded_feed = percent_encode_query_value(FEED_URI);
        let mut path = format!("/xrpc/app.bsky.feed.getFeedSkeleton?feed={encoded_feed}");
        if let Some(limit) = limit {
            path.push_str(&format!("&limit={limit}"));
        }
        if let Some(cursor) = cursor {
            let encoded_cursor = percent_encode_query_value(cursor);
            path.push_str(&format!("&cursor={encoded_cursor}"));
        }
        self.get(&path, bearer).await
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

/// Trust invariant (P2, P5, L1/F139, mutant N1, risk Y6): only active published
/// self-attested philosophy claims admit a developer into personalized or
/// cold-start feeds. CLI app-signed claims, foreign-repo third-party claims,
/// and unindexed private suggestions never cause a developer to appear.
#[tokio::test]
async fn s2_third_party_app_signed_and_unpublished_claims_never_place_developer_in_feed() {
    let claims = vec![
        self_attested_claim(
            "bafyreimaya-local-first-0000000000000000000000000000000001",
            MAYA_DID,
            "github:maya/local-notes",
            LOCAL_FIRST_PHILOSOPHY,
            1_730_000_001_000,
        ),
        self_attested_claim(
            "bafyreimaya-mem-safety-00000000000000000000000000000000002",
            MAYA_DID,
            "github:maya/safe-runtime",
            MEMORY_SAFETY_PHILOSOPHY,
            1_730_000_002_000,
        ),
        self_attested_claim(
            "bafyreisam-local-first-00000000000000000000000000000000001",
            SAM_DID,
            "github:sam/offline-sync",
            LOCAL_FIRST_PHILOSOPHY,
            1_730_000_003_000,
        ),
        // Alex holds a CLI AppSigned claim for memory-safety (must be excluded).
        app_signed_claim(
            "bafyreialex-app-signed-00000000000000000000000000000000001",
            ALEX_DID,
            "github:alex/cli-signed-repo",
            MEMORY_SAFETY_PHILOSOPHY,
            1_730_000_004_000,
        ),
        // Alex holds a foreign-repo third-party claim for local-first (verified_against != author_did; must be excluded).
        foreign_repo_claim(
            "bafyreialex-foreign-repo-000000000000000000000000000000001",
            ALEX_DID,
            SAM_DID,
            "github:alex/third-party-claim",
            LOCAL_FIRST_PHILOSOPHY,
            1_730_000_005_000,
        ),
    ];
    // Alex's Bluesky post is the newest in the index so any provenance leak surfaces immediately.
    let posts = vec![
        bsky_post_row(SAM_OLDER_POST_URI, SAM_DID, 1_730_000_100_000)
            .expect("valid Sam older post"),
        bsky_post_row(SAM_NEWER_POST_URI, SAM_DID, 1_730_000_200_000)
            .expect("valid Sam newer post"),
        bsky_post_row(MAYA_OWN_POST_URI, MAYA_DID, 1_730_000_300_000).expect("valid Maya own post"),
        bsky_post_row(ALEX_POST_URI, ALEX_DID, 1_730_000_400_000).expect("valid Alex post"),
    ];
    let harness = FeedTestHarness::start_with_seed(&claims, &posts).await;

    // Personalized read as Maya: Sam appears newest-first; Alex and Maya's own post are excluded.
    let personalized = harness
        .get_skeleton(Some(MAYA_BEARER_TOKEN), None, None)
        .await;
    assert_skeleton_posts_in_order_excluding(
        &personalized,
        &[SAM_NEWER_POST_URI, SAM_OLDER_POST_URI],
        &[ALEX_POST_URI, MAYA_OWN_POST_URI],
    );

    // Cold-start read (logged-out): onboarding post + active self-attested developers only; Alex excluded.
    let logged_out = harness.get_skeleton(None, None, None).await;
    assert_skeleton_posts_in_order_excluding(
        &logged_out,
        &[
            ONBOARDING_POST_URI,
            MAYA_OWN_POST_URI,
            SAM_NEWER_POST_URI,
            SAM_OLDER_POST_URI,
        ],
        &[ALEX_POST_URI],
    );

    // Cold-start read as authenticated zero-claim viewer (Alex): Alex still never leaks into fallback.
    let zero_claim_viewer = harness
        .get_skeleton(Some(ALEX_BEARER_TOKEN), None, None)
        .await;
    assert_skeleton_posts_in_order_excluding(
        &zero_claim_viewer,
        &[
            ONBOARDING_POST_URI,
            MAYA_OWN_POST_URI,
            SAM_NEWER_POST_URI,
            SAM_OLDER_POST_URI,
        ],
        &[ALEX_POST_URI],
    );
}

/// Soft-retraction trust invariant (P2, P6, L1/F139, L4/F156, mutant N2, risk Y4):
/// a peer who shares a philosophy via a single self-attested claim appears before
/// retraction, ignores third-party Retracts attempts, and stops appearing in all
/// subsequent personalized refreshes, next-page requests (including equal-millisecond
/// bursts), and cold-start reads once their own same-author Retracts claim is ingested.
#[tokio::test]
async fn s2_soft_retracted_sole_shared_claim_excludes_peer_from_subsequent_reads_and_pages() {
    const SAM_SOLE_CLAIM_CID: &str = "bafyreisam-sole-local-first-000000000000000000000000000001";

    let claims = vec![
        self_attested_claim(
            "bafyreimaya-local-first-0000000000000000000000000000000001",
            MAYA_DID,
            "github:maya/local-notes",
            LOCAL_FIRST_PHILOSOPHY,
            1_730_000_001_000,
        ),
        self_attested_claim(
            "bafyreimaya-mem-safety-00000000000000000000000000000000002",
            MAYA_DID,
            "github:maya/safe-runtime",
            MEMORY_SAFETY_PHILOSOPHY,
            1_730_000_002_000,
        ),
        self_attested_claim(
            SAM_SOLE_CLAIM_CID,
            SAM_DID,
            "github:sam/offline-sync",
            LOCAL_FIRST_PHILOSOPHY,
            1_730_000_003_000,
        ),
        self_attested_claim(
            "bafyreijordan-mem-safety-000000000000000000000000000000001",
            JORDAN_DID,
            "github:jordan/safe-parser",
            MEMORY_SAFETY_PHILOSOPHY,
            1_730_000_004_000,
        ),
    ];
    // Jordan and Sam share an equal-millisecond post timestamp (1_730_000_100_000) to exercise
    // deterministic tie-breaking alongside mid-pagination retraction (Y4).
    let posts = vec![
        bsky_post_row(SAM_OLDER_POST_URI, SAM_DID, 1_730_000_100_000)
            .expect("valid Sam older post"),
        bsky_post_row(JORDAN_EQUAL_TS_POST_URI, JORDAN_DID, 1_730_000_100_000)
            .expect("valid Jordan equal-ts post"),
        bsky_post_row(SAM_NEWER_POST_URI, SAM_DID, 1_730_000_200_000)
            .expect("valid Sam newer post"),
        bsky_post_row(JORDAN_POST_URI, JORDAN_DID, 1_730_000_250_000)
            .expect("valid Jordan newer post"),
        bsky_post_row(MAYA_OWN_POST_URI, MAYA_DID, 1_730_000_300_000).expect("valid Maya own post"),
    ];
    let harness = FeedTestHarness::start_with_seed(&claims, &posts).await;

    // Step 1: Before retraction, Maya fetches page 1 (limit=2); Sam appears on page 1 with a cursor.
    let page1 = harness
        .get_skeleton(Some(MAYA_BEARER_TOKEN), Some(2), None)
        .await;
    let page1_cursor = assert_skeleton_page_and_cursor(
        &page1,
        &[JORDAN_POST_URI, SAM_NEWER_POST_URI],
        &[MAYA_OWN_POST_URI],
    )
    .expect("page 1 must return a cursor while older posts remain");

    // Step 2: A third-party Retracts claim authored by Jordan targeting Sam's claim must NOT silence Sam.
    harness.ingest_claim(&retraction_claim(
        "bafyreijordan-third-party-retract-sam-000000000000000000001",
        JORDAN_DID,
        SAM_SOLE_CLAIM_CID,
        "github:sam/offline-sync",
        LOCAL_FIRST_PHILOSOPHY,
        1_730_000_005_000,
    ));
    let after_third_party_retract = harness
        .get_skeleton(Some(MAYA_BEARER_TOKEN), Some(10), None)
        .await;
    assert_skeleton_posts_in_order_excluding(
        &after_third_party_retract,
        &[
            JORDAN_POST_URI,
            SAM_NEWER_POST_URI,
            SAM_OLDER_POST_URI,
            JORDAN_EQUAL_TS_POST_URI,
        ],
        &[MAYA_OWN_POST_URI],
    );

    // Step 3: Ingest Sam's own same-author Retracts claim targeting Sam's sole shared claim.
    harness.ingest_claim(&retraction_claim(
        "bafyreisam-self-retract-00000000000000000000000000000000002",
        SAM_DID,
        SAM_SOLE_CLAIM_CID,
        "github:sam/offline-sync",
        LOCAL_FIRST_PHILOSOPHY,
        1_730_000_006_000,
    ));

    // Step 4: Maya requests page 2 using page 1's cursor: Sam's older post is excluded cleanly;
    // only Jordan's remaining equal-timestamp post is returned with no cursor remaining.
    let page2 = harness
        .get_skeleton(Some(MAYA_BEARER_TOKEN), Some(2), Some(&page1_cursor))
        .await;
    let page2_cursor = assert_skeleton_page_and_cursor(
        &page2,
        &[JORDAN_EQUAL_TS_POST_URI],
        &[SAM_OLDER_POST_URI, SAM_NEWER_POST_URI, JORDAN_POST_URI],
    );
    assert!(
        page2_cursor.is_none(),
        "page 2 must terminate cleanly with no cursor after Sam's posts are excluded; got {page2_cursor:?}"
    );

    // Step 5: Maya refreshes from the top: Sam no longer appears in personalized feed.
    let refreshed = harness
        .get_skeleton(Some(MAYA_BEARER_TOKEN), Some(10), None)
        .await;
    assert_skeleton_posts_in_order_excluding(
        &refreshed,
        &[JORDAN_POST_URI, JORDAN_EQUAL_TS_POST_URI],
        &[SAM_NEWER_POST_URI, SAM_OLDER_POST_URI, MAYA_OWN_POST_URI],
    );

    // Step 6: Cold-start fallback after Sam's retraction also excludes Sam (zero remaining active claims).
    let cold_start = harness.get_skeleton(None, Some(10), None).await;
    assert_skeleton_posts_in_order_excluding(
        &cold_start,
        &[
            ONBOARDING_POST_URI,
            MAYA_OWN_POST_URI,
            JORDAN_POST_URI,
            JORDAN_EQUAL_TS_POST_URI,
        ],
        &[SAM_NEWER_POST_URI, SAM_OLDER_POST_URI],
    );
}

/// Cold-start fallback and multi-page onboarding (P3, P7, L1/F139, L4/F156, mutant N6, risk Y1):
/// logged-out viewers and authenticated zero-claim viewers receive a non-personalized
/// newest-first fallback of recent posts from active self-attested developers only,
/// with the configured onboarding post emitted once at index 0 on page 1 and never
/// repeated on subsequent pages (including `limit=1` onboarding-only page 1), while
/// unattested developers are strictly excluded across every page.
#[tokio::test]
async fn s3_logged_out_and_zero_claim_viewers_page_cold_start_fallback_with_onboarding_once() {
    let claims = vec![
        self_attested_claim(
            "bafyreimaya-s3-cold-00000000000000000000000000000000000001",
            MAYA_DID,
            "github:maya/local-notes",
            LOCAL_FIRST_PHILOSOPHY,
            1_730_000_001_000,
        ),
        self_attested_claim(
            "bafyreisam-s3-cold-000000000000000000000000000000000000001",
            SAM_DID,
            "github:sam/offline-sync",
            LOCAL_FIRST_PHILOSOPHY,
            1_730_000_002_000,
        ),
        self_attested_claim(
            "bafyreijordan-s3-cold-00000000000000000000000000000000001",
            JORDAN_DID,
            "github:jordan/safe-parser",
            MEMORY_SAFETY_PHILOSOPHY,
            1_730_000_003_000,
        ),
        // Alex holds only non-self-attested claims (zero active self-attested claims).
        app_signed_claim(
            "bafyreialex-s3-app-00000000000000000000000000000000000001",
            ALEX_DID,
            "github:alex/cli-signed-repo",
            LOCAL_FIRST_PHILOSOPHY,
            1_730_000_004_000,
        ),
        foreign_repo_claim(
            "bafyreialex-s3-foreign-0000000000000000000000000000000001",
            ALEX_DID,
            SAM_DID,
            "github:alex/third-party-claim",
            MEMORY_SAFETY_PHILOSOPHY,
            1_730_000_005_000,
        ),
    ];
    let posts = vec![
        bsky_post_row(SAM_OLDER_POST_URI, SAM_DID, 1_730_000_100_000)
            .expect("valid Sam older post"),
        bsky_post_row(SAM_NEWER_POST_URI, SAM_DID, 1_730_000_200_000)
            .expect("valid Sam newer post"),
        bsky_post_row(JORDAN_POST_URI, JORDAN_DID, 1_730_000_250_000).expect("valid Jordan post"),
        bsky_post_row(MAYA_OWN_POST_URI, MAYA_DID, 1_730_000_300_000).expect("valid Maya own post"),
        // Alex's post is newest so any unattested leak surfaces immediately.
        bsky_post_row(ALEX_POST_URI, ALEX_DID, 1_730_000_400_000).expect("valid Alex post"),
    ];
    let harness = FeedTestHarness::start_with_seed(&claims, &posts).await;

    // 1. Logged-out viewer starting with limit=1 (onboarding-only page 1) then paging to end.
    let lo_page1 = harness.get_skeleton(None, Some(1), None).await;
    let lo_cursor1 =
        assert_skeleton_page_and_cursor(&lo_page1, &[ONBOARDING_POST_URI], &[ALEX_POST_URI])
            .expect("logged-out page 1 (limit=1) must return a cursor while fallback posts remain");

    let lo_page2 = harness.get_skeleton(None, Some(1), Some(&lo_cursor1)).await;
    let lo_cursor2 = assert_skeleton_page_and_cursor(
        &lo_page2,
        &[MAYA_OWN_POST_URI],
        &[ONBOARDING_POST_URI, ALEX_POST_URI],
    )
    .expect("logged-out page 2 must return a cursor while older posts remain");

    let lo_page3 = harness.get_skeleton(None, Some(2), Some(&lo_cursor2)).await;
    let lo_cursor3 = assert_skeleton_page_and_cursor(
        &lo_page3,
        &[JORDAN_POST_URI, SAM_NEWER_POST_URI],
        &[ONBOARDING_POST_URI, MAYA_OWN_POST_URI, ALEX_POST_URI],
    )
    .expect("logged-out page 3 must return a cursor while Sam's older post remains");

    let lo_page4 = harness.get_skeleton(None, Some(2), Some(&lo_cursor3)).await;
    let lo_cursor4 = assert_skeleton_page_and_cursor(
        &lo_page4,
        &[SAM_OLDER_POST_URI],
        &[
            ONBOARDING_POST_URI,
            MAYA_OWN_POST_URI,
            JORDAN_POST_URI,
            SAM_NEWER_POST_URI,
            ALEX_POST_URI,
        ],
    );
    assert!(
        lo_cursor4.is_none(),
        "logged-out final page must terminate with cursor absent; got {lo_cursor4:?}"
    );

    // 2. Authenticated zero-claim viewer (Alex) paging with limit=2: onboarding once on page 1,
    //    never repeated on page 2+, Alex's own unattested post excluded on every page.
    let zc_page1 = harness
        .get_skeleton(Some(ALEX_BEARER_TOKEN), Some(2), None)
        .await;
    let zc_cursor1 = assert_skeleton_page_and_cursor(
        &zc_page1,
        &[ONBOARDING_POST_URI, MAYA_OWN_POST_URI],
        &[ALEX_POST_URI],
    )
    .expect("zero-claim page 1 must return a cursor while older posts remain");

    let zc_page2 = harness
        .get_skeleton(Some(ALEX_BEARER_TOKEN), Some(2), Some(&zc_cursor1))
        .await;
    let zc_cursor2 = assert_skeleton_page_and_cursor(
        &zc_page2,
        &[JORDAN_POST_URI, SAM_NEWER_POST_URI],
        &[ONBOARDING_POST_URI, MAYA_OWN_POST_URI, ALEX_POST_URI],
    )
    .expect("zero-claim page 2 must return a cursor while Sam's older post remains");

    let zc_page3 = harness
        .get_skeleton(Some(ALEX_BEARER_TOKEN), Some(2), Some(&zc_cursor2))
        .await;
    let zc_cursor3 = assert_skeleton_page_and_cursor(
        &zc_page3,
        &[SAM_OLDER_POST_URI],
        &[
            ONBOARDING_POST_URI,
            MAYA_OWN_POST_URI,
            JORDAN_POST_URI,
            SAM_NEWER_POST_URI,
            ALEX_POST_URI,
        ],
    );
    assert!(
        zc_cursor3.is_none(),
        "zero-claim final page must terminate with cursor absent; got {zc_cursor3:?}"
    );
}

/// Multi-page personalized pagination (P3, P8, L2/F145, L3/F151, L4/F156, mutants N5 & N7, risk Y4):
/// paging newest-first across equal-millisecond ties spanning a page boundary and an exact
/// page-size multiple terminates cleanly with `cursor: None` and zero duplicates; ingesting
/// a brand-new post between page 1 and page 2 neither duplicates nor skips older posts, and
/// a top refresh places the newly arrived post at the newest-first head.
#[tokio::test]
async fn s3_personalized_pagination_advances_newest_first_across_ties_exact_multiples_and_new_posts(
) {
    let claims = vec![
        self_attested_claim(
            "bafyreimaya-s3-page-lf-0000000000000000000000000000000001",
            MAYA_DID,
            "github:maya/local-notes",
            LOCAL_FIRST_PHILOSOPHY,
            1_730_000_001_000,
        ),
        self_attested_claim(
            "bafyreimaya-s3-page-ms-0000000000000000000000000000000002",
            MAYA_DID,
            "github:maya/safe-runtime",
            MEMORY_SAFETY_PHILOSOPHY,
            1_730_000_002_000,
        ),
        self_attested_claim(
            "bafyreisam-s3-page-lf-00000000000000000000000000000000001",
            SAM_DID,
            "github:sam/offline-sync",
            LOCAL_FIRST_PHILOSOPHY,
            1_730_000_003_000,
        ),
        self_attested_claim(
            "bafyreijordan-s3-page-ms-00000000000000000000000000000001",
            JORDAN_DID,
            "github:jordan/safe-parser",
            MEMORY_SAFETY_PHILOSOPHY,
            1_730_000_004_000,
        ),
    ];
    // Exactly 4 matching peer posts (exact multiple of limit=2), with an equal-millisecond tie
    // (1_730_000_100_000) split directly across the page 1 / page 2 boundary.
    let posts = vec![
        bsky_post_row(SAM_EARLIEST_POST_URI, SAM_DID, 1_730_000_050_000)
            .expect("valid Sam earliest post"),
        bsky_post_row(JORDAN_EQUAL_TS_POST_URI, JORDAN_DID, 1_730_000_100_000)
            .expect("valid Jordan equal-ts post"),
        bsky_post_row(SAM_OLDER_POST_URI, SAM_DID, 1_730_000_100_000)
            .expect("valid Sam equal-ts post"),
        bsky_post_row(JORDAN_POST_URI, JORDAN_DID, 1_730_000_250_000).expect("valid Jordan post"),
        // Maya's own post is excluded in personalized mode.
        bsky_post_row(MAYA_OWN_POST_URI, MAYA_DID, 1_730_000_300_000).expect("valid Maya own post"),
    ];
    let harness = FeedTestHarness::start_with_seed(&claims, &posts).await;

    // Pass 1: Exact page-size multiple (4 posts, limit=2) with equal-timestamp tie across boundary.
    let page1 = harness
        .get_skeleton(Some(MAYA_BEARER_TOKEN), Some(2), None)
        .await;
    let cursor1 = assert_skeleton_page_and_cursor(
        &page1,
        &[JORDAN_POST_URI, SAM_OLDER_POST_URI],
        &[MAYA_OWN_POST_URI, ONBOARDING_POST_URI],
    )
    .expect("page 1 must return a cursor when 2 older posts remain");

    let page2 = harness
        .get_skeleton(Some(MAYA_BEARER_TOKEN), Some(2), Some(&cursor1))
        .await;
    let cursor2 = assert_skeleton_page_and_cursor(
        &page2,
        &[JORDAN_EQUAL_TS_POST_URI, SAM_EARLIEST_POST_URI],
        &[
            JORDAN_POST_URI,
            SAM_OLDER_POST_URI,
            MAYA_OWN_POST_URI,
            ONBOARDING_POST_URI,
        ],
    );
    assert!(
        cursor2.is_none(),
        "exact page-size multiple must terminate cleanly on page 2 with cursor absent; got {cursor2:?}"
    );

    // Pass 2: Concurrent new post arrives after page 1 is fetched; page 2 with page 1's cursor
    // advances cleanly with zero duplicates or skips, and a top refresh places the new post first.
    let page1_again = harness
        .get_skeleton(Some(MAYA_BEARER_TOKEN), Some(2), None)
        .await;
    let cursor_before_new = assert_skeleton_page_and_cursor(
        &page1_again,
        &[JORDAN_POST_URI, SAM_OLDER_POST_URI],
        &[MAYA_OWN_POST_URI],
    )
    .expect("page 1 must return a cursor before concurrent ingest");

    harness.ingest_posts(&[
        bsky_post_row(SAM_CONCURRENT_NEW_POST_URI, SAM_DID, 1_730_000_350_000)
            .expect("valid concurrent new post"),
    ]);

    let page2_after_new = harness
        .get_skeleton(Some(MAYA_BEARER_TOKEN), Some(2), Some(&cursor_before_new))
        .await;
    let cursor_after_new = assert_skeleton_page_and_cursor(
        &page2_after_new,
        &[JORDAN_EQUAL_TS_POST_URI, SAM_EARLIEST_POST_URI],
        &[
            SAM_CONCURRENT_NEW_POST_URI,
            JORDAN_POST_URI,
            SAM_OLDER_POST_URI,
            MAYA_OWN_POST_URI,
        ],
    );
    assert!(
        cursor_after_new.is_none(),
        "page 2 after concurrent new post must terminate cleanly with cursor absent; got {cursor_after_new:?}"
    );

    let refreshed = harness
        .get_skeleton(Some(MAYA_BEARER_TOKEN), Some(10), None)
        .await;
    let refreshed_cursor = assert_skeleton_page_and_cursor(
        &refreshed,
        &[
            SAM_CONCURRENT_NEW_POST_URI,
            JORDAN_POST_URI,
            SAM_OLDER_POST_URI,
            JORDAN_EQUAL_TS_POST_URI,
            SAM_EARLIEST_POST_URI,
        ],
        &[MAYA_OWN_POST_URI, ONBOARDING_POST_URI],
    );
    assert!(
        refreshed_cursor.is_none(),
        "full top refresh must terminate with cursor absent; got {refreshed_cursor:?}"
    );
}

struct RawAuthInvalidCase<'a> {
    label: &'a str,
    path: String,
    authorization: Option<&'a str>,
    expected_status: u16,
    allowed_errors: &'a [&'a str],
}

/// Fail-closed invalid request refusals (P3, P8, L3/F151, L5/F160..F163, mutant N4, risk Y1):
/// unknown feed URI (including logged-out), missing feed parameter, malformed/empty/non-canonical
/// cursor, out-of-range or non-numeric limit, and invalid/expired/malformed Authorization headers
/// all return clean HTTP 400/401 XRPC JSON errors with zero feed items, no cursor, and no
/// onboarding post leak.
#[tokio::test]
async fn s3_invalid_feed_requests_fail_closed_with_zero_items_and_no_onboarding_leak() {
    let harness = FeedTestHarness::start_with_maya_sam_and_jordan().await;
    let valid_feed = percent_encode_query_value(FEED_URI);
    let unknown_feed = percent_encode_query_value(UNKNOWN_FEED_URI);
    let non_canonical_cursor =
        percent_encode_query_value(&format!("+1730000100000::{SAM_OLDER_POST_URI}"));
    let maya_auth = format!("Bearer {MAYA_BEARER_TOKEN}");
    let expired_auth = format!("Bearer {EXPIRED_BEARER_TOKEN}");

    let cases = [
        RawAuthInvalidCase {
            label: "L5/F160 + N4 unknown feed URI while logged out",
            path: format!("/xrpc/app.bsky.feed.getFeedSkeleton?feed={unknown_feed}"),
            authorization: None,
            expected_status: 400,
            allowed_errors: &["UnknownFeed"],
        },
        RawAuthInvalidCase {
            label: "L5/F160 missing feed query parameter",
            path: "/xrpc/app.bsky.feed.getFeedSkeleton?limit=5".to_string(),
            authorization: None,
            expected_status: 400,
            allowed_errors: &["InvalidRequest"],
        },
        RawAuthInvalidCase {
            label: "L5/F161 + N4 malformed cursor while logged out",
            path: format!(
                "/xrpc/app.bsky.feed.getFeedSkeleton?feed={valid_feed}&cursor=not-a-valid-cursor"
            ),
            authorization: None,
            expected_status: 400,
            allowed_errors: &["InvalidRequest"],
        },
        RawAuthInvalidCase {
            label: "L5/F161 empty-string cursor",
            path: format!("/xrpc/app.bsky.feed.getFeedSkeleton?feed={valid_feed}&cursor="),
            authorization: Some(&maya_auth),
            expected_status: 400,
            allowed_errors: &["InvalidRequest"],
        },
        RawAuthInvalidCase {
            label: "L3/F151 + L5/F161 non-canonical cursor timestamp",
            path: format!(
                "/xrpc/app.bsky.feed.getFeedSkeleton?feed={valid_feed}&cursor={non_canonical_cursor}"
            ),
            authorization: Some(&maya_auth),
            expected_status: 400,
            allowed_errors: &["InvalidRequest"],
        },
        RawAuthInvalidCase {
            label: "L5/F162 limit=0 out of range",
            path: format!("/xrpc/app.bsky.feed.getFeedSkeleton?feed={valid_feed}&limit=0"),
            authorization: None,
            expected_status: 400,
            allowed_errors: &["InvalidRequest"],
        },
        RawAuthInvalidCase {
            label: "L5/F162 limit=101 out of range",
            path: format!("/xrpc/app.bsky.feed.getFeedSkeleton?feed={valid_feed}&limit=101"),
            authorization: Some(&maya_auth),
            expected_status: 400,
            allowed_errors: &["InvalidRequest"],
        },
        RawAuthInvalidCase {
            label: "L5/F162 non-numeric limit",
            path: format!("/xrpc/app.bsky.feed.getFeedSkeleton?feed={valid_feed}&limit=abc"),
            authorization: Some(&maya_auth),
            expected_status: 400,
            allowed_errors: &["InvalidRequest"],
        },
        RawAuthInvalidCase {
            label: "L5/F163 forged Bearer JWT",
            path: format!("/xrpc/app.bsky.feed.getFeedSkeleton?feed={valid_feed}"),
            authorization: Some("Bearer forged.invalid.jwt"),
            expected_status: 401,
            allowed_errors: &["AuthMissing", "ExpiredToken"],
        },
        RawAuthInvalidCase {
            label: "L5/F163 expired Bearer JWT",
            path: format!("/xrpc/app.bsky.feed.getFeedSkeleton?feed={valid_feed}"),
            authorization: Some(&expired_auth),
            expected_status: 401,
            allowed_errors: &["ExpiredToken", "AuthMissing"],
        },
        RawAuthInvalidCase {
            label: "L5/F163 non-Bearer Authorization scheme",
            path: format!("/xrpc/app.bsky.feed.getFeedSkeleton?feed={valid_feed}"),
            authorization: Some("Basic dXNlcjpwYXNz"),
            expected_status: 401,
            allowed_errors: &["AuthMissing"],
        },
        RawAuthInvalidCase {
            label: "L5/F163 empty Bearer token",
            path: format!("/xrpc/app.bsky.feed.getFeedSkeleton?feed={valid_feed}"),
            authorization: Some("Bearer "),
            expected_status: 401,
            allowed_errors: &["AuthMissing"],
        },
    ];

    for case in &cases {
        let response = harness
            .get_with_raw_auth(&case.path, case.authorization)
            .await;
        assert_error_refusal_has_zero_items(
            &response,
            case.expected_status,
            case.allowed_errors,
            case.label,
        );
    }
}
