# Performance and Scalability Review

**Target:** `/Users/jeffbailey/Projects/foss/leading/openlore` (whole repository)
Config: fitness-config.toml
Effective weights: architecture=14 security=14 algorithms=10 data=10 performance=10 reliability=10 testing=10 accessibility=8 process=8 maintainability=6

## Summary

Overall fitness score: 3.8 / 10 (mean of Algorithmic Efficiency, Database Design, Caching Strategy, Scalability Readiness, Resource Utilization, Data Pipeline Efficiency; capped at 4.0 due to CRITICAL findings) — Critical

| Dimension | Score | Key Finding |
|-----------|-------|-------------|
| Algorithmic Efficiency | 4/10 | O(n^2) self-retraction scans over the full claim corpus on every `getFeedSkeleton` and `queryLabels` request; unbounded per-DID maps in `openlore-review-app` |
| Database Design | 2/10 | Unbounded full-table loads of `indexed_claims` and `indexed_claim_references` (no `LIMIT`) on every `getFeedSkeleton` and `queryLabels` HTTP request while holding the global DuckDB mutex |
| Caching Strategy | 4/10 | Zero caching of P-256 signed labels in `openlore-labeler` (re-signs every label in the DB per request) or viewer DID documents in `getFeedSkeleton` JWT verification |
| Scalability Readiness | 4/10 | `openlore-review-app` runs synchronous DuckDB queries on a single-threaded Tokio runtime with an unbounded `accept_loop` (no connection limit or HTTP timeouts); serial Bluesky post fetches in `ingest_pass` |
| Resource Utilization | 4/10 | `peer_resolve` builds a new `reqwest::blocking::Client` with no timeout on every authenticated `getFeedSkeleton` request inside `spawn_blocking`, risking blocking-thread exhaustion; `GithubAdapter` rebuilds `reqwest::Client` per request |
| Data Pipeline Efficiency | 5/10 | Every ingest pass re-lists all records for all configured DIDs and executes per-claim fsynced JSON writes and per-claim DuckDB transactions even for unchanged CIDs |

## Detailed Findings

### Finding 1: Unbounded full-table loads of `indexed_claims` and `indexed_claim_references` on hot HTTP paths
- **Severity:** CRITICAL
- **Confidence:** 10/10
- **Dimension:** Database Design
- **Location:** crates/adapter-index-store/src/lib.rs:707-759
- **Description:** On two public HTTP hot paths—`GET /xrpc/app.bsky.feed.getFeedSkeleton` (`crates/openlore-indexer/src/feed_handler.rs:106-110`) and `GET /xrpc/com.atproto.label.queryLabels` (`crates/openlore-labeler/src/http.rs:105-110`)—the store calls `read_claims_with_references`, which loads every row of both `indexed_claims` and `indexed_claim_references` into memory with no `WHERE` filter and no `LIMIT`. Both tables grow monotonically with indexed authors and claims, and the entire read executes while holding the process-wide `Mutex<Connection>`.
- **Evidence:**
  ```rust
  // crates/adapter-index-store/src/lib.rs:714-734
  let mut claim_stmt = conn
      .prepare(
          "SELECT author_did, cid, subject, predicate, object, confidence, \
                  composed_at, verified_against, COALESCE(provenance, 'app-signed') \
           FROM indexed_claims \
           ORDER BY cid",
      )
  ...
  let mut ref_stmt = conn
      .prepare(
          "SELECT referencing_cid, referenced_cid, ref_type \
           FROM indexed_claim_references",
      )
  ```
- **Impact:** Memory allocation, CPU decoding, and DuckDB lock hold time scale linearly with total network claims on every feed or labeler request. At tens of thousands of claims, concurrent requests will contend on `IndexStoreAdapter::conn`, exceed the 5 s `REQUEST_TIMEOUT` (returning 503 `IndexBusy`), or exceed the container/DuckDB memory cap.
- **Remediation:** Push filtering and pagination into SQL or materialize compact projections at ingest/refresh time:
  1. For `getFeedSkeleton`, filter `indexed_claims` to `provenance = 'self-attested'` and maintain or cache an in-memory `Arc<EligibleSelfClaims>` refreshed only when an ingest pass commits, rather than scanning both full tables per request.
  2. For `queryLabels`, filter by `uriPatterns` (pushing exact DIDs and `starts_with` prefixes into `WHERE author_did ...`) and apply keyset cursor + `LIMIT` in SQL, or serve from a pre-materialized label snapshot refreshed on index fingerprint change.

### Finding 2: Missing HTTP timeout and per-request blocking client construction on `getFeedSkeleton` JWT verification
- **Severity:** CRITICAL
- **Confidence:** 10/10
- **Dimension:** Resource Utilization
- **Location:** crates/adapter-atproto-did/src/peer_resolve.rs:445-467
- **Description:** Every authenticated `GET /xrpc/app.bsky.feed.getFeedSkeleton` request calls `verify_service_jwt` (`crates/adapter-atproto-did/src/feed_auth.rs:57`), which invokes `tokio::task::spawn_blocking(move || resolve_peer_did(&iss_for_resolve))`. Both `fetch_did_document_url` (`peer_resolve.rs:445-467`) and `fetch_did_document` (`peer_resolve.rs:472-501`) construct a new `reqwest::blocking::Client::builder().build()` on every call with neither `.timeout(...)` nor `.connect_timeout(...)`. (The async `fetch_plc_did_document` at `peer_resolve.rs:269-277` similarly creates a new `reqwest::Client` per call with no timeout.) Because Tokio's `spawn_blocking` threads cannot be cancelled when the outer `tokio::time::timeout` in `dispatch_skeleton` (`crates/adapter-xrpc-query-server/src/feed.rs:122`) expires, stalled upstream responses hold blocking threads until OS TCP timeouts fire.
- **Evidence:**
  ```rust
  // crates/adapter-atproto-did/src/peer_resolve.rs:445-451
  fn fetch_did_document_url(peer_did: &Did, url: &str) -> Result<serde_json::Value, IdentityError> {
      let response = reqwest::blocking::Client::builder()
          .build()
          .map_err(|err| fail(peer_did, format!("build HTTP client: {err}")))?
          .get(url)
          .send()
          .map_err(|err| fail(peer_did, format!("DID document fetch from {url}: {err}")))?;
  ```
- **Impact:** A slow `plc.directory` response or a viewer presenting a `did:web:` JWT pointing to a tarpit server can stall blocking threads for minutes, exhausting Tokio's blocking pool and starving all `searchClaims` and `getFeedSkeleton` queries. Constructing a fresh client per request also defeats HTTP keep-alive and TLS session reuse.
- **Remediation:** Replace the blocking client in `feed_auth.rs` with the existing async, SSRF-guarded, timeout-bounded `reqwest::Client` pattern from `crates/adapter-atproto-did/src/identity_lookup.rs:60-67` (shared once per adapter with `connect_timeout` and `timeout`, e.g., 5 s), and add explicit timeouts plus a shared `OnceLock<reqwest::blocking::Client>` for any remaining blocking CLI callers.

### Finding 3: O(n^2) self-retraction scans over the full claim corpus on `getFeedSkeleton` and `queryLabels`
- **Severity:** HIGH
- **Confidence:** 10/10
- **Dimension:** Algorithmic Efficiency
- **Location:** crates/appview-domain/src/feed.rs:415-423
- **Description:** `claim_domain::is_self_retracted` (`crates/claim-domain/src/retraction.rs:43-47`) scans the entire `claims: &[ClaimLineage]` slice linearly on every call. On hot HTTP request paths, both `EligibleSelfClaims::from_indexed` (`crates/appview-domain/src/feed.rs:415-423`, calling `is_self_retracted` at line 471) and `EligibleLabelState::from_indexed` (`crates/labeler-domain/src/lib.rs:701-754`, calling `is_self_retracted` at line 723 and running a second full linear scan over `claims` at lines 748-754 for every retracted claim) invoke this scan inside a loop over all indexed claims. The input size `n` grows with the total number of claims in `index.duckdb`. (The same O(n^2) pattern also occurs in `crates/appview-domain/src/retraction.rs:128`, `crates/review-domain/src/published.rs:132`, and `crates/scraper-domain/src/people/inference.rs:107-108`.)
- **Evidence:**
  ```rust
  // crates/appview-domain/src/feed.rs:415-417
  for ((claim, author), lineage) in claims.iter().zip(&normalized_authors).zip(&lineages) {
      if !is_active_self_attested_claim(claim, lineage, &lineages) {
          continue;
      }
  // crates/claim-domain/src/retraction.rs:43-47
  pub fn is_self_retracted(target: &ClaimLineage<'_>, claims: &[ClaimLineage<'_>]) -> bool {
      claims
          .iter()
          .any(|marker| is_own_retraction_marker(marker, target))
  }
  ```
- **Impact:** CPU work grows quadratically (`O(n^2)`) with total indexed claims on every feed and labeler request. At 10,000 claims, each request performs ~10^8 lineage comparisons before assembling a single page.
- **Remediation:** Add an O(n) precomputed index in `claim-domain` (e.g., `SelfRetractionIndex` wrapping `HashSet<(&str, &str)>` of `(author_did, retracted_cid)`, or `HashMap<(&str, &str), DateTime<Utc>>` for latest retraction timestamp in `labeler-domain`) built in one pass over `claims`, reducing per-claim lookup to O(1) and total complexity from O(n^2) to O(n).

### Finding 4: Zero caching of signed labels in `openlore-labeler` and viewer DID keys in `getFeedSkeleton`
- **Severity:** HIGH
- **Confidence:** 10/10
- **Dimension:** Caching Strategy
- **Location:** crates/openlore-labeler/src/http.rs:105-120
- **Description:** On every `GET /xrpc/com.atproto.label.queryLabels`, `handle_query_labels` reads all claims and calls `materialize_labels` (`crates/labeler-domain/src/lib.rs:783-799`), which DAG-CBOR-encodes, SHA-256 hashes, and P-256 ECDSA-signs **every** eligible label in the entire database before `query_labels` filters by `uriPatterns` and paginates by `limit`—with no caching between requests. Likewise, `verify_service_jwt` (`crates/adapter-atproto-did/src/feed_auth.rs:57`) re-fetches the viewer's DID document over HTTPS on every authenticated `getFeedSkeleton` request with no TTL cache, and `feed_handler.rs:113` rebuilds `EligibleSelfClaims` on every request even though `index.duckdb` only updates between ingest passes.
- **Evidence:**
  ```rust
  // crates/openlore-labeler/src/http.rs:105-120
  let claims = match reads.read_claims_snapshot() { ... };
  let signed_labels = match materialize_labels(config.did(), &claims, signing_key) { ... };
  let page = query_labels(&signed_labels, &parsed_request);
  ```
- **Impact:** Re-signing every label in the corpus on every `queryLabels` call turns a paginated lookup (even `limit=1` for one DID) into O(total_labels) P-256 ECDSA operations, dominating CPU as authors grow. Uncached DID resolution on `getFeedSkeleton` adds external HTTPS round-trips to every feed page load and risks rate-limiting by `plc.directory`.
- **Remediation:**
  1. In `openlore-labeler`, cache the materialized `Vec<SignedLabel>` keyed by the read-only index fingerprint (`IndexStoreAdapter::fingerprint`) or file mtime/size, or filter/paginate `EligibleLabelState` *before* calling `sign_label` so only the returned page (`<= 250` labels) is signed.
  2. In `feed_auth.rs`, add a bounded LRU/TTL cache (e.g., max 4,096 DIDs, 5–15 min TTL with jitter) for resolved `#atproto` verification keys, and cache `Arc<EligibleSelfClaims>` in `openlore-indexer` invalidated on ingest pass completion.

### Finding 5: Full reprocessing of all DIDs and per-claim fsynced writes on every ingest pass
- **Severity:** HIGH
- **Confidence:** 9/10
- **Dimension:** Data Pipeline Efficiency
- **Location:** crates/openlore-indexer/src/ingest_pass.rs:465-488
- **Description:** Each scheduled ingest pass resolves every configured DID afresh, lists all pages of `org.openlore.claim` from the beginning (no repo `rev` or CID watermark), re-verifies every record, and calls `IndexStoreAdapter::upsert` (`crates/adapter-index-store/src/lib.rs:591-611`) for every admitted claim—including unchanged CIDs already present in `index.duckdb`. Each `upsert` serializes JSON, writes `<cid>.json.tmp` + `fsync` + atomic rename (`write_artifact`, lines 332-354), and executes a separate DuckDB transaction (two `DELETE`s, one `INSERT ... ON CONFLICT DO UPDATE`, child `INSERT`s, and `COMMIT`).
- **Evidence:**
  ```rust
  // crates/openlore-indexer/src/ingest_pass.rs:636-652
  for (rkey, decoded) in bound.own {
      ...
      let outcome = ingest_repo_record(&record, &rkey, repo_did, origin, key.as_ref());
      ...
      record_outcome(wiring, repo_did, &rkey, outcome, tally)
  ```
  ```rust
  // crates/adapter-index-store/src/lib.rs:591-610
  fn upsert(&self, claim: &IndexedClaim) -> Result<(), IndexStoreError> {
      self.write_artifact(claim)?;
      ...
      let mut conn = self.lock()?;
      let transaction = conn.transaction()...;
      replace_claim_rows(&transaction, claim, &signed_record_path)?;
      transaction.commit()...
  }
  ```
- **Impact:** Pass runtime, network bandwidth, and disk fsync I/O scale with total historical claims across all configured DIDs rather than with newly published claims. As the corpus grows, passes will approach `pass_deadline` (`PassDeadlineExceeded`), and per-claim `UPDATE` of `indexed_at = now()` mutates the DuckDB file on every run.
- **Remediation:** Skip `write_artifact` and DB `upsert` when a verified CID is already present in `indexed_claims` (content-addressed CIDs are immutable for `(author_did, subject, predicate, object, confidence, composed_at)`), batch new claims per DID into a single DuckDB transaction, and track per-DID repo `rev` or latest cursor to avoid re-fetching unchanged repos.

### Finding 6: `openlore-review-app` has no connection cap, no HTTP timeouts, and blocks a single-threaded Tokio runtime with synchronous DuckDB calls
- **Severity:** HIGH
- **Confidence:** 10/10
- **Dimension:** Scalability Readiness
- **Location:** crates/openlore-review-app/src/http.rs:323-338
- **Description:** Unlike `adapter-xrpc-query-server` and `openlore-labeler`, `openlore-review-app`'s `accept_loop` (`http.rs:323-338`) spawns an unbounded `tokio::spawn` task per accepted TCP connection with no `Semaphore`, no `header_read_timeout`, and no request timeout. In addition, `crates/openlore-review-app/src/wiring.rs:411` runs the entire server on a single-threaded runtime (`tokio::runtime::Builder::new_current_thread()`), while page handlers such as `queue_page` (`crates/openlore-review-app/src/routes/review.rs:48-96`) execute ~9 sequential synchronous DuckDB queries directly on the async thread without `spawn_blocking` (including duplicate `github_accounts` and `imports` reads already performed inside `owner_queue`).
- **Evidence:**
  ```rust
  // crates/openlore-review-app/src/http.rs:323-338
  async fn accept_loop(listener: TcpListener, app: Arc<App>, kind: Listener) -> std::io::Result<()> {
      loop {
          let (stream, _) = listener.accept().await?;
          let app = app.clone();
          tokio::spawn(async move {
              ...
              let _ = http1::Builder::new()
                  .serve_connection(TokioIo::new(stream), service)
                  .await;
          });
      }
  }
  ```
- **Impact:** Any slow DuckDB query or background scan write stalls the single Tokio worker thread for all concurrent browser sessions; slowloris or idle keep-alive clients can accumulate unbounded open sockets and tasks.
- **Remediation:** Add a `Semaphore` connection cap (e.g., 64–256), `TokioTimer::new()` + `.header_read_timeout(Duration::from_secs(10))`, and a per-request timeout matching `adapter-xrpc-query-server`. Move `ReviewStore` calls onto `spawn_blocking` (or a multi-threaded runtime with `spawn_blocking`) and consolidate redundant `queue_page` reads into one transaction/query.

### Finding 7: `GithubAdapter` constructs a new `reqwest::Client` per request and runs 8 repo-harvest probes serially
- **Severity:** MEDIUM
- **Confidence:** 10/10
- **Dimension:** Resource Utilization
- **Location:** crates/adapter-github/src/lib.rs:607-610
- **Description:** `GithubAdapter` holds no `reqwest::Client` field; every `send_get` call (`crates/adapter-github/src/lib.rs:608`) calls `client::build_client()`, creating a fresh connection pool and TLS configuration for a single request and dropping it immediately. Furthermore, `harvest_repo` (`crates/adapter-github/src/lib.rs:302-365`) issues up to 8 independent GitHub REST GETs serially (`Cargo.lock`, `/tags`, `CHANGELOG.md`, `/readme`, `docs`, `.github/workflows`, `tests`) for every repo scanned.
- **Evidence:**
  ```rust
  // crates/adapter-github/src/lib.rs:607-610
  async fn send_get(&self, url: &str) -> Result<reqwest::Response, GithubError> {
      let client = client::build_client()
          .map_err(|e| GithubError::Network(format!("could not build HTTP client: {e}")))?;
      let response = self.send_get_once(&client, url).await?;
  ```
- **Impact:** Each harvested repo pays up to 8 full TCP+TLS handshakes and 8 sequential RTTs (~1–2 s extra latency per repo), slowing `openlore-review-app` background scans (which iterate over up to `SCAN_REPO_CAP` repos) and CLI `scrape` runs.
- **Remediation:** Store one `reqwest::Client` on `GithubAdapter` at construction time so keep-alive connections and TLS sessions are reused, and run the independent `harvest_repo` probes concurrently with `tokio::try_join!` (or replace the root-level file existence probes with a single `GET /repos/{owner}/{repo}/contents/` directory listing).

### Finding 8: Unbounded in-memory per-DID maps in `openlore-review-app`
- **Severity:** MEDIUM
- **Confidence:** 9/10
- **Dimension:** Algorithmic Efficiency
- **Location:** crates/openlore-review-app/src/limiter.rs:37
- **Description:** Three long-lived in-memory rate-limit maps in `openlore-review-app`—`ShareAllowance(Mutex<HashMap<String, Vec<u64>>>)` (`limiter.rs:37`), `VerifyAttempts(Mutex<HashMap<String, Vec<Instant>>>)` (`crates/openlore-review-app/src/routes/github.rs:45`), and `ScanBudget.started: BTreeMap<String, Vec<u64>>` (`crates/review-domain/src/budget.rs:79`)—never evict entries for inactive DIDs and have no maximum capacity bound. Each only prunes timestamps for the currently acting `owner_did`, unlike `ScopeLocks` (`wiring.rs:834`) and `PageReads` (`wiring.rs:878`) which call `.retain(...)` across the whole map.
- **Evidence:**
  ```rust
  // crates/openlore-review-app/src/limiter.rs:37,52-58
  pub(crate) struct ShareAllowance(Mutex<HashMap<String, Vec<u64>>>);
  ...
  let spent = spend_share(recent, now)?;
  posted.insert(owner_did.to_string(), spent);
  ```
- **Impact:** Memory grows monotonically over the lifetime of the `openlore-review-app` process with every distinct DID that attempts verification, scanning, or sharing.
- **Remediation:** Prune expired entries across all keys periodically or when the map exceeds a capacity threshold (e.g., `MAX_TRACKED_CLIENTS` pattern from `adapter-xrpc-query-server/src/rate_limit.rs:295-311`).

### Finding 9: Serial Bluesky post fetches inside the sequential ingest gate loop
- **Severity:** MEDIUM
- **Confidence:** 9/10
- **Dimension:** Scalability Readiness
- **Location:** crates/openlore-indexer/src/ingest_pass.rs:653-655
- **Description:** Although `ingest_pass.rs:465-469` fetches claim repositories concurrently via `.buffered(wiring.max_concurrent_fetches)`, `gate_fetch` (`ingest_pass.rs:653-655`) calls `sync_bsky_posts_for_author` (`ingest_pass.rs:667-707`) synchronously via `runtime.block_on(...)` inside the sequential per-DID gate loop. Each self-attested author triggers a blocking HTTP fetch of up to 50 Bluesky posts under `per_did_time_budget` before the next DID can be gated.
- **Evidence:**
  ```rust
  // crates/openlore-indexer/src/ingest_pass.rs:653-655, 674-684
  if has_self_attested {
      sync_bsky_posts_for_author(wiring, runtime, source.base(), repo_did);
  }
  ...
  let fetched = runtime.block_on(async {
      tokio::time::timeout_at(deadline, wiring.bsky_post_listing.list_bsky_posts_from(...)).await
  });
  ```
- **Impact:** Total ingest pass duration grows linearly with the number of self-attested authors, defeating `max_concurrent_fetches` concurrency; a slow PDS on `list_bsky_posts_from` stalls gating for all remaining authors.
- **Remediation:** Run `list_bsky_posts_from` concurrently inside `fetch_repo` (or in a second `.buffered(wiring.max_concurrent_fetches)` stream after gating) so network waits overlap across authors.

### Finding 10: Full-table Levenshtein scan in `IndexStoreAdapter::objects_near` on every zero-hit object search
- **Severity:** MEDIUM
- **Confidence:** 9/10
- **Dimension:** Database Design
- **Location:** crates/adapter-index-store/src/lib.rs:677-701
- **Description:** Whenever a public `POST /xrpc/org.openlore.appview.searchClaims` with `dimension: Object` returns zero rows (`crates/openlore-indexer/src/search_handler.rs:189-192`), `objects_near` executes `SELECT DISTINCT object FROM indexed_claims WHERE abs(length(object) - length($1)) <= $2` followed by `levenshtein(object, $1)` while holding the global DuckDB `Mutex<Connection>`. The `abs(length(...))` expression cannot use `idx_indexed_object` and forces a full scan of `indexed_claims`.
- **Evidence:**
  ```rust
  // crates/adapter-index-store/src/lib.rs:688-691
  "SELECT object FROM (SELECT DISTINCT object FROM indexed_claims \
     WHERE abs(length(object) - length($1)) <= $2) \
   WHERE levenshtein(object, $1) <= $2 \
   ORDER BY levenshtein(object, $1), object LIMIT {NEAR_OBJECTS_CAP}"
  ```
- **Impact:** Any unindexed/typo object search (or automated probe traffic) triggers a full-table scan under the single DuckDB connection lock, degrading latency for concurrent searches as `indexed_claims` grows.
- **Remediation:** Cache the small distinct set of indexed philosophy `object` strings in memory (refreshed on ingest pass completion) and compute `near_match_suggestion` in Rust without touching DuckDB on zero-hit searches.

### Finding 11: Missing whole-request timeout and per-call client construction in `adapter-atproto-pds`
- **Severity:** LOW
- **Confidence:** 9/10
- **Dimension:** Resource Utilization
- **Location:** crates/adapter-atproto-pds/src/lib.rs:362-364
- **Description:** In `adapter-atproto-pds`, `publish_claim` (`crates/adapter-atproto-pds/src/lib.rs:362-364`) constructs a new `reqwest::Client` per call with only `.connect_timeout(10s)` and no overall `.timeout(...)`; `peer_read::build_client` (`crates/adapter-atproto-pds/src/peer_read.rs:144-147`) likewise sets only `.connect_timeout(10s)`. Because these are CLI paths rather than multi-tenant service hot paths, severity is LOW.
- **Evidence:**
  ```rust
  // crates/adapter-atproto-pds/src/lib.rs:362-364
  let client = reqwest::Client::builder()
      .connect_timeout(std::time::Duration::from_secs(10))
      .build()
  ```
- **Impact:** A PDS that accepts a TCP connection and stalls before sending the response body can hang `openlore publish` or `openlore peer pull` indefinitely.
- **Remediation:** Add `.timeout(Duration::from_secs(30))` to both builders and reuse a `reqwest::Client` stored on the PDS adapter.

### Algorithmic Efficiency (4/10)
- **Evidence:** `crates/appview-domain/src/feed.rs:415-423,471`, `crates/labeler-domain/src/lib.rs:701-754`, `crates/claim-domain/src/retraction.rs:43-47`, `crates/openlore-review-app/src/limiter.rs:37`, `crates/openlore-review-app/src/routes/github.rs:45`, `crates/review-domain/src/budget.rs:79`, `crates/scoring/src/score.rs:123-145`, `crates/appview-domain/src/compose.rs:33-54`, `crates/adapter-xrpc-query-server/src/rate_limit.rs:245-311`.
- **Issues found:** O(n^2) self-retraction scans over the full claim corpus on `getFeedSkeleton` and `queryLabels` (Finding 3); unbounded per-DID rate-limit maps in `openlore-review-app` (Finding 8). Core scoring (`scoring/src/score.rs`), search composition (`compose.rs`), and the XRPC rate limiter (`rate_limit.rs`) are cleanly O(n log n) and bounded.
- **Recommendations:** Replace `is_self_retracted` linear scans in loops with a single-pass `HashSet<(author_did, retracted_cid)>` index; add map eviction/capacity caps to `ShareAllowance`, `VerifyAttempts`, and `ScanBudget`.

### Database Design (2/10)
- **Evidence:** `crates/adapter-index-store/src/lib.rs:374-431,677-759`, `crates/adapter-index-store/src/schema.rs:47-108`, `crates/adapter-review-store/src/schema.rs:21-168`, `crates/adapter-duckdb/src/graph_query.rs:153-226`.
- **Issues found:** Unbounded full-table loads of `indexed_claims` and `indexed_claim_references` on every `getFeedSkeleton` and `queryLabels` request under the global DuckDB mutex (Finding 1); full-table Levenshtein scan in `objects_near` on every 0-hit object search (Finding 10). By contrast, `select_rows` properly bounds search reads (`LIMIT 1001`) and batches reference hydration in one join query without N+1 queries, and `indexed_claims`/`indexed_bsky_posts` define appropriate indexes.
- **Recommendations:** Eliminate full-table loads from `read_feed_snapshot` and `read_claims_snapshot` via SQL filtering/pagination or ingest-refreshed snapshots; serve `objects_near` from an in-memory distinct-object cache.

### Caching Strategy (4/10)
- **Evidence:** `crates/openlore-labeler/src/http.rs:105-120`, `crates/labeler-domain/src/lib.rs:783-799`, `crates/adapter-atproto-did/src/feed_auth.rs:57`, `crates/openlore-indexer/src/feed_handler.rs:113`, `crates/openlore-indexer-lambda/src/search.rs:120-146`, `crates/openlore-indexer/src/ingest_pass.rs:821-857`.
- **Issues found:** `openlore-labeler` recomputes and P-256-signs every label in the DB on every `queryLabels` request with no caching; `getFeedSkeleton` re-fetches viewer DID documents over HTTPS and rebuilds `EligibleSelfClaims` on every request (Finding 4). Positive examples exist elsewhere: `openlore-indexer-lambda` caches the S3 index in `/tmp` with ETag freshness TTL, and `AuthorKeys` memoizes resolved keys within a pass.
- **Recommendations:** Cache materialized signed labels keyed by index fingerprint (or sign only the paginated slice); add a bounded TTL cache for viewer DID verification keys and cache `Arc<EligibleSelfClaims>` across feed requests.

### Scalability Readiness (4/10)
- **Evidence:** `crates/openlore-review-app/src/http.rs:323-338`, `crates/openlore-review-app/src/wiring.rs:410-415`, `crates/openlore-review-app/src/routes/review.rs:48-96`, `crates/openlore-indexer/src/ingest_pass.rs:465-469,653-655`, `crates/adapter-xrpc-query-server/src/lib.rs:330-369`, `crates/openlore-labeler/src/http.rs:291-373`, `atproto/src/instance.ts:101-182`.
- **Issues found:** `openlore-review-app` runs synchronous DuckDB queries on a single-threaded Tokio runtime with an unbounded `accept_loop` and no HTTP timeouts (Finding 6); `sync_bsky_posts_for_author` executes serially inside the ingest gate loop (Finding 9); `GithubAdapter::harvest_repo` also runs 8 independent probes serially (filed under Finding 7). Positive patterns: `adapter-xrpc-query-server` and `openlore-labeler` bound concurrent connections (`Semaphore(64)`) and header timeouts, `openlore-indexer-lambda` scales to zero cleanly, and `atproto` uses per-instance Durable Objects.
- **Recommendations:** Add connection limits, HTTP timeouts, and `spawn_blocking` DB offloading to `openlore-review-app`; parallelize `sync_bsky_posts_for_author` with `.buffered(max_concurrent_fetches)`.

### Resource Utilization (4/10)
- **Evidence:** `crates/adapter-atproto-did/src/peer_resolve.rs:269-277,445-501`, `crates/adapter-github/src/lib.rs:302-365,607-610`, `crates/adapter-atproto-pds/src/lib.rs:362-364`, `crates/adapter-atproto-pds/src/peer_read.rs:144-147`, `crates/adapter-atproto-did/src/identity_lookup.rs:60-67`, `crates/adapter-atproto-ingest/src/lib.rs:120-135`.
- **Issues found:** Per-request `reqwest::blocking::Client` construction with zero timeout inside `spawn_blocking` on `getFeedSkeleton` auth (Finding 2); per-request `reqwest::Client` construction in `GithubAdapter::send_get` (Finding 7); missing whole-request timeout in `adapter-atproto-pds` (Finding 11). Positive patterns: `IdentityLookup` and `AtProtoIngestAdapter` reuse shared clients with explicit timeouts and SSRF guards, DuckDB memory/thread caps are enforced and verified by probes, and HTTP request bodies are strictly capped.
- **Recommendations:** Share one timeout-bounded async `reqwest::Client` per adapter across `adapter-atproto-did`, `adapter-github`, and `adapter-atproto-pds`, and remove un-cancellable timeout-less blocking HTTP calls from async request paths.

### Data Pipeline Efficiency (5/10)
- **Evidence:** `crates/openlore-indexer/src/ingest_pass.rs:450-496,617-707`, `crates/adapter-index-store/src/lib.rs:332-354,591-611,813-925`, `crates/openlore-indexer-lambda/src/pass.rs:161-213`.
- **Issues found:** Full reprocessing of all configured DIDs and all historical claims on every ingest pass, with per-claim fsynced JSON artifact rewrites and per-claim DuckDB transactions (Finding 5). Positive patterns: upserts are idempotent by CID, per-DID fetch failures are isolated as skips without aborting the pass, per-DID and per-pass deadlines are enforced, and `openlore-indexer-lambda` skips S3 publish when the store fingerprint is unchanged.
- **Recommendations:** Skip artifact/DB writes for unchanged CIDs already indexed, batch new claims per DID into a single transaction, and adopt incremental repo `rev`/cursor tracking.

## Top Action Items (by impact)

1. [CRITICAL] Eliminate unbounded full-table loads in `read_claims_with_references` on `getFeedSkeleton` and `queryLabels` by pushing filters/pagination to SQL or caching ingest-refreshed projections -- crates/adapter-index-store/src/lib.rs:707
2. [CRITICAL] Replace per-request timeout-less `reqwest::blocking::Client` in `peer_resolve` / `feed_auth` with a shared async client with explicit connect/request timeouts and a bounded DID-key TTL cache -- crates/adapter-atproto-did/src/peer_resolve.rs:446
3. [HIGH] Replace O(n^2) `is_self_retracted` loops in `feed.rs` and `labeler-domain` with a single-pass `HashSet<(author_did, cid)>` index, and cache or paginate-before-signing in `openlore-labeler` -- crates/appview-domain/src/feed.rs:415
4. [HIGH] Add a connection semaphore, HTTP header/request timeouts, and `spawn_blocking` DB offloading to `openlore-review-app` -- crates/openlore-review-app/src/http.rs:323
5. [HIGH] Skip unchanged CIDs, batch per-DID DuckDB upserts, and parallelize `sync_bsky_posts_for_author` in `openlore-indexer` ingest passes -- crates/openlore-indexer/src/ingest_pass.rs:636

## Reference

Based on [Fundamentals of Software Performance](https://jeffbailey.us/blog/2025/12/16/fundamentals-of-software-performance/), [Fundamentals of Software Scalability](https://jeffbailey.us/blog/2025/12/22/fundamentals-of-software-scalability/), [Fundamentals of Software Caching](https://jeffbailey.us/blog/2025/12/24/fundamentals-of-software-caching/) and guidance from https://jeffbailey.us/categories/fundamentals/
