# Algorithm & Data Structure Fitness Review

**Target:** Whole repository (`/Users/jeffbailey/Projects/foss/leading/openlore`)
Config: fitness-config.toml
Effective weights: architecture=14 security=14 algorithms=10 data=10 performance=10 reliability=10 testing=10 accessibility=8 process=8 maintainability=6

## Summary

Overall fitness score: 5.3 / 10 (mean of Algorithm Choice, Data Structure Selection, Complexity Awareness, Concurrency Safety, Edge Case Handling, Correctness Patterns; status Needs Attention)

| Dimension | Score | Key Finding |
|-----------|-------|-------------|
| Algorithm Choice | 4/10 | `max_cross_project_span` discards subject counts and hardcodes `2` for any author spanning >= 2 projects |
| Data Structure Selection | 6/10 | Unbounded per-DID in-memory maps in `openlore-review-app` (`ShareAllowance`, `VerifyAttempts`, `ScanBudget.started`) |
| Complexity Awareness | 4/10 | Factorial `O(k! / (k - d)!)` path explosion in `traverse_graph` recursive CTE; `O(N^2)` `is_self_retracted` scans across full claim snapshots |
| Concurrency Safety | 8/10 | Strong lock/async discipline overall; minor accounting drift in `PageReads::refund` and missing drop guard in `run_scan` |
| Edge Case Handling | 4/10 | `author_did LIKE '<bare>%'` causes valid `did:web` prefix collisions; `traverse_graph` ignores `max_depth == 0`; `confidence_bucket(NaN)` returns `Triangulated` |
| Correctness Patterns | 6/10 | `scoring::score` weight depends on input slice order (`distinct_author_ranks`); `ranked.sort_by` uses non-total `partial_cmp` |

## Detailed Findings

### Finding 1: `traverse_graph` recursive CTE has factorial `O(k! / (k - d)!)` path explosion and duplicates edges
- **Severity:** HIGH
- **Confidence:** 10/10
- **Dimension:** Complexity Awareness
- **Location:** crates/adapter-duckdb/src/graph_query.rs:453-508
- **Description:** The `WITH RECURSIVE` walk joins `edges_base eb JOIN walk w ON eb.subject = w.subject` while tracking `visited` per path (`w.visited NOT LIKE '%|' || eb.claim_cid || '|%'`) rather than globally per node/edge. Because all `k` claims on the same `subject` form a clique under `eb.subject = w.subject`, depth `d` enumerates every `d`-permutation of those claims (`P(k, d) = k! / (k - d)!`), and `omitted_sql` runs one level deeper (`P(k, d + 1)`). Every edge is also emitted repeatedly across depths, and `omitted_edge_count` counts paths rather than distinct edges beyond `max_depth`.
- **Evidence:**
```sql
         walk(object, subject, author_did, claim_cid, confidence, depth, visited) AS (
           SELECT object, subject, author_did, claim_cid, confidence, 1 AS depth,
                  '|' || claim_cid || '|' AS visited
           FROM edges_base
           WHERE {seed_where_own}
           UNION ALL
           SELECT eb.object, eb.subject, eb.author_did, eb.claim_cid, eb.confidence,
                  w.depth + 1 AS depth, w.visited || eb.claim_cid || '|' AS visited
           FROM edges_base eb
           JOIN walk w ON eb.subject = w.subject
           WHERE w.depth + 1 <= ?
             AND w.visited NOT LIKE '%|' || eb.claim_cid || '|%'
         )
```
- **Reproduction:** Executed the exact CTE from `graph_query.rs:454-508` over 10 claims on a single subject (`github:org/popular`) with `max_depth = 4`:
```text
TRAV_SQL: claims=10 max_depth=4 rows_returned=5860 distinct_cids=10 omitted_edge_count=30240
```
- **Impact:** On a popular repository with 15-20 claims and `--depth 4` or `--depth 5`, `traverse_graph` and `omitted_sql` explode to millions of intermediate rows (`P(20, 5) = 1,860,480`), exhausting memory/CPU while returning thousands of duplicate `GraphEdge` entries and a wildly inflated `omitted_edge_count`.
- **Remediation:** Traverse bipartite hops cleanly in Rust (or deduplicate visited nodes/edges per BFS level with `SELECT DISTINCT` on `(subject, object)` frontier expansion) so each edge is visited at most once at its minimum depth (`O(V + E)`), and count distinct edges at `depth == max_depth + 1` for `omitted_edge_count`.

### Finding 2: `max_cross_project_span` discards actual subject counts and hardcodes `2`
- **Severity:** HIGH
- **Confidence:** 10/10
- **Dimension:** Algorithm Choice
- **Location:** crates/scoring/src/score.rs:338-350
- **Description:** `triangulated_author_objects` (`crates/scoring/src/score.rs:223-237`) computes the set of distinct subjects per `(author_did, object)`, then discards `subjects.len()` and returns only a `BTreeSet<(String, String)>` of pairs with `len >= 2`. `max_cross_project_span` then hardcodes `2` whenever any contributing author is in that set, contradicting its doc comment ("how many distinct subjects the most-spanning author reaches for this object") and the CLI output (`crates/cli/src/render/score.rs:140-141`: `"also-claimed-by: {} spans {} projects"`).
- **Evidence:**
```rust
fn max_cross_project_span(
    pairing_claims: &[&AttributedClaim],
    triangulated: &BTreeSet<(String, String)>,
    object: &str,
) -> u32 {
    let any_triangulates = pairing_claims
        .iter()
        .any(|c| triangulated.contains(&(c.author_did.0.clone(), object.to_string())));
    if any_triangulates {
        2
    } else {
        1
    }
}
```
- **Reproduction:** Ran `scoring::score` with 4 claims by `did:plc:alice` on 4 distinct subjects (`github:org/repo1`..`repo4`) for `org.openlore.philosophy.memory-safety`:
```text
REPRO1_SPAN: distinct_subjects=4 cross_project_span=2
```
- **Impact:** Any author who asserts a philosophy across 3 or more projects is silently reported as spanning `2 projects` in `WeightedPairing.cross_project_span` and in `openlore graph query --weighted` output.
- **Remediation:** Return `BTreeMap<(String, String), u32>` from `triangulated_author_objects` (storing `subjects.len() as u32` per `(author_did, object)`), keep the triangulation bonus check at `span >= 2`, and have `max_cross_project_span` return the maximum span across `pairing_claims` (defaulting to `1`).

### Finding 3: Contributor `LIKE '<bare_did>%'` query causes valid DID prefix collisions and unescaped wildcard matching
- **Severity:** HIGH
- **Confidence:** 10/10
- **Dimension:** Edge Case Handling
- **Location:** crates/adapter-duckdb/src/graph_query.rs:115-132
- **Description:** To match both bare DIDs and `#fragment`-suffixed own DIDs, `DimensionFilter::Contributor` (`graph_query.rs:115-118, 131`) and `seed_predicate` (`graph_query.rs:609-613`) build `author_did LIKE ?` with `format!("{}%", bare_did(&did.0))`. Because no `#` delimiter is required after the prefix, any valid DID whose string starts with the queried DID (e.g. `did:web:foo.com` when querying `did:web:foo.co`, or `did:web:example.com:sub` when querying `did:web:example.com`) is silently returned as if authored by the queried contributor. Additionally, `_` and `%` in DIDs are not escaped for `LIKE`. Also in `traverse_graph` (`graph_query.rs:463-467`), `max_depth == 0` is not checked on the base arm, so a 0-depth walk still returns all depth-1 edges.
- **Evidence:**
```rust
DimensionFilter::Contributor(_) => (
    "c.author_did LIKE ?".to_string(),
    "pc.author_did LIKE ?".to_string(),
),
...
DimensionFilter::Contributor(did) => vec![format!("{}%", bare_did(&did.0))],
```
- **Reproduction:** Executed the exact SQL predicates from `graph_query.rs:115-131` and `463-477`:
```text
DID_PREFIX: queried=did:web:foo.co matched_authors=['did:web:foo.com', 'did:web:foo.co']
TRAV_DEPTH0: max_depth=0 rows_returned=10
```
- **Impact:** Querying `--contributor did:web:foo.co` or traversing from `did:web:foo.co` silently mixes in claims authored by `did:web:foo.com` (violating author attribution / anti-merging), and `TraversalBound { max_depth: 0 }` returns depth-1 edges instead of an empty traversal.
- **Remediation:** Replace `author_did LIKE '<bare>%'` with `split_part(author_did, '#', 1) = ?` (or `(author_did = ? OR author_did LIKE ? ESCAPE '\')` with escaped `<bare>#%`), and guard the base arm of `traverse_graph` with `WHERE {seed_where_own} AND 1 <= ?` (or return an empty `TraversalResult` when `bound.max_depth == 0`).

### Finding 4: `O(N^2)` linear scan for `is_self_retracted` across full indexed claim snapshots
- **Severity:** MEDIUM
- **Confidence:** 10/10
- **Dimension:** Complexity Awareness
- **Location:** crates/claim-domain/src/retraction.rs:43-47
- **Description:** `claim_domain::is_self_retracted(target, claims)` performs an `O(N)` linear scan over `claims`. Callers invoke it inside a loop over all `N` claims in the snapshot: `EligibleLabelState::from_indexed` (`crates/labeler-domain/src/lib.rs:701-755`, which also performs a second `O(N)` scan at lines 748-754 for every retracted claim to compute `retraction_cts`), `EligibleSelfClaims::from_indexed` (`crates/appview-domain/src/feed.rs:415-423, 471`), `crates/appview-domain/src/retraction.rs:128`, and `crates/scraper-domain/src/people/inference.rs:107`.
- **Evidence:**
```rust
pub fn is_self_retracted(target: &ClaimLineage<'_>, claims: &[ClaimLineage<'_>]) -> bool {
    claims
        .iter()
        .any(|marker| is_own_retraction_marker(marker, target))
}
```
And in `crates/labeler-domain/src/lib.rs:701-754`:
```rust
        for (claim, lineage) in claims.iter().zip(&lineages) {
            ...
            let retracted = is_self_retracted(lineage, &lineages);
            ...
                let retraction_cts = claims
                    .iter()
                    .zip(&lineages)
                    .filter(|(_, marker)| is_own_retraction_marker(marker, lineage))
                    .map(|(marker_claim, _)| marker_claim.composed_at)
                    .max()
                    .unwrap_or(claim.composed_at);
```
- **Impact:** As the network index grows to thousands or tens of thousands of claims, label materialization and feed-skeleton claim filtering degrade quadratically (`10,000` claims = `100,000,000` lineage comparisons per snapshot).
- **Remediation:** Add a `RetractionIndex` (e.g. `HashSet<(&str, &str)>` or `BTreeMap<(&str, &str), DateTime<Utc>>` keyed by `(author_did, retracted_cid)`) built once in `O(N)` time in `claim-domain`, and query it in `O(1)` / `O(log N)` per claim across `labeler-domain`, `appview-domain`, and `scraper-domain`.

### Finding 5: Unbounded per-DID in-memory maps on the long-lived `openlore-review-app` server
- **Severity:** MEDIUM
- **Confidence:** 10/10
- **Dimension:** Data Structure Selection
- **Location:** crates/openlore-review-app/src/limiter.rs:37-71
- **Description:** Three long-lived in-memory rate-limit maps in `openlore-review-app` insert an entry per `owner_did` and never evict expired entries belonging to other DIDs (nor cap total tracked DIDs):
  1. `ShareAllowance(Mutex<HashMap<String, Vec<u64>>>)` (`crates/openlore-review-app/src/limiter.rs:37-71`) never prunes other DIDs and leaves empty `Vec`s after `refund`.
  2. `VerifyAttempts(Mutex<HashMap<String, Vec<Instant>>>)` (`crates/openlore-review-app/src/routes/github.rs:45-67`) only retains timestamps inside the calling DID's `Vec` and never removes empty or expired entries of other DIDs.
  3. `ScanBudget.started: BTreeMap<String, Vec<u64>>` (`crates/review-domain/src/budget.rs:77-133`) only removes/prunes the calling `owner_did`'s entry, never sweeping other DIDs whose 24-hour window has elapsed.
  By contrast, `PageReads::admit` (`crates/openlore-review-app/src/wiring.rs:878-881`) prunes all expired DIDs and `RateLimiter` (`crates/adapter-xrpc-query-server/src/rate_limit.rs:245-311`) enforces `MAX_TRACKED_CLIENTS`.
- **Evidence:**
```rust
#[derive(Default)]
pub(crate) struct ShareAllowance(Mutex<HashMap<String, Vec<u64>>>);
...
        let spent = spend_share(recent, now)?;
        posted.insert(owner_did.to_string(), spent);
```
- **Impact:** Over the lifetime of a long-running `openlore-review-app` instance, every distinct DID that attempts verification, scanning, or sharing permanently retains heap memory until restart.
- **Remediation:** Prune expired entries across all keys on write (matching `PageReads::admit`) and enforce a maximum map capacity with oldest-entry eviction (matching `RateLimiter::make_room`).

### Finding 6: `scoring::score` weight depends on input slice order and sorts floats with non-total `partial_cmp`
- **Severity:** MEDIUM
- **Confidence:** 10/10
- **Dimension:** Correctness Patterns
- **Location:** crates/scoring/src/score.rs:258-264
- **Description:** `distinct_author_ranks` (`crates/scoring/src/score.rs:322-333`) assigns 1-based author ranks by first appearance in `pairing_claims`. Because each claim's subtotal multiplies `claim.confidence` by `1.0 + author_distinct_bonus * (rank - 1)`, swapping the order of two claims by different authors with different confidences changes the pairing's total `weight`. When fed from DuckDB (`crates/adapter-duckdb/src/graph_query.rs:185`: `ORDER BY subject, source_table, cid`), an author's multiplier depends on whether the claim is in `claims` (`'Own'`) vs `peer_claims` (`'Peer'`) and its content-hash CID rather than any domain ordering. In addition, `ranked.sort_by` (`crates/scoring/src/score.rs:136-142`) uses `b.weight.partial_cmp(&a.weight).unwrap_or(Ordering::Equal)`, which violates strict weak ordering if a raw `f64` `AttributedClaim.confidence` is `NaN`.
- **Evidence:**
```rust
fn distinct_author_ranks(pairing_claims: &[&AttributedClaim]) -> BTreeMap<String, usize> {
    let mut ranks: BTreeMap<String, usize> = BTreeMap::new();
    let mut next_rank = 1usize;
    for claim in pairing_claims {
        ranks.entry(claim.author_did.0.clone()).or_insert_with(|| {
            let rank = next_rank;
            next_rank += 1;
            rank
        });
    }
    ranks
}
```
- **Reproduction:** Ran `scoring::score` on the same two claims `[A(0.9), B(0.2)]` vs `[B(0.2), A(0.9)]`:
```text
REPRO2_ORDER: weight([A,B])=1.1500 weight([B,A])=1.3250
```
- **Impact:** The same logical set of claims yields different adherence weights depending on input ordering (or local vs peer table placement), breaking permutation invariance. A `NaN` confidence in `AttributedClaim` can also cause non-deterministic sort order or a comparator panic.
- **Remediation:** Define a canonical, domain-meaningful rank order (e.g., sort distinct authors by earliest `composed_at` then `author_did`, or apply a symmetric multi-author factor independent of author numbering) so `score` is invariant to input permutation, and use `b.weight.total_cmp(&a.weight)` in `ranked.sort_by`.

### Finding 7: `PageReads::refund` truncates concurrent users' timestamps and `run_scan` lacks a slot-release drop guard
- **Severity:** LOW
- **Confidence:** 9/10
- **Dimension:** Concurrency Safety
- **Location:** crates/openlore-review-app/src/wiring.rs:897-905
- **Description:** In `PageReads::refund` (`crates/openlore-review-app/src/wiring.rs:897-905`), refunding `unused` requests for `owner_did` calls `app.truncate(app.len().saturating_sub(given_back))`. If user B admitted requests after user A, truncating the tail of `app` deletes user B's newer timestamps while leaving user A's older timestamps in `app`, causing the app-wide hourly budget to expire prematurely. Separately, `run_scan` (`crates/openlore-review-app/src/scan.rs:257-272`) calls `app.scan_limiter.release(&owner_did)` only on normal completion; a panic or task cancellation permanently leaks the owner's running slot (`AlreadyScanning` forever) and one global concurrency slot.
- **Evidence:**
```rust
    pub(crate) fn refund(&self, owner_did: &str, unused: usize) {
        let mut spent = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let PageRequestTimes { by_owner, app } = &mut *spent;
        if let Some(times) = by_owner.get_mut(owner_did) {
            let given_back = unused.min(times.len());
            times.truncate(times.len() - given_back);
            app.truncate(app.len().saturating_sub(given_back));
        }
    }
```
- **Impact:** Under concurrent page actions, app-wide rate-limit accounting drifts slightly in favor of earlier expiration; on a scan task panic, that DID cannot start another scan until process restart.
- **Remediation:** Derive `app` timestamps from `by_owner` (or remove matching timestamps from `app` when refunding), and wrap `app.scan_limiter.release(&owner_did)` in an RAII `Drop` guard inside `run_scan`.

### Finding 8: `confidence_bucket(f64::NAN)` maps `NaN` to `Triangulated`, and `parse_rfc3339_ms` accepts invalid calendar dates
- **Severity:** LOW
- **Confidence:** 10/10
- **Dimension:** Edge Case Handling
- **Location:** crates/claim-domain/src/confidence.rs:34-44
- **Description:** `confidence_bucket` (`crates/claim-domain/src/confidence.rs:34-44`) is documented as total for raw `f64` values, but uses a chain of `<` checks (`< 0.3`, `< 0.7`, `< 0.9`, `else => Triangulated`). Because all `<` comparisons with `f64::NAN` evaluate to `false`, `NaN` falls into the `else` branch and returns `ConfidenceBucket::Triangulated` — the highest confidence tier. Separately, `parse_rfc3339_ms` (`crates/adapter-atproto-ingest/src/lib.rs:462-468`) checks `!(1..=31).contains(&day)` without per-month day validation, so invalid dates like `2026-02-30T00:00:00Z` are accepted and silently rolled into March.
- **Evidence:**
```rust
pub fn confidence_bucket(numeric: f64) -> ConfidenceBucket {
    if numeric < 0.3 {
        ConfidenceBucket::Speculative
    } else if numeric < 0.7 {
        ConfidenceBucket::Weighted
    } else if numeric < 0.9 {
        ConfidenceBucket::WellEvidenced
    } else {
        ConfidenceBucket::Triangulated
    }
}
```
- **Reproduction:** Called `claim_domain::confidence_bucket(f64::NAN)`:
```text
REPRO3_NAN: confidence_bucket(NaN)=Triangulated
```
- **Impact:** Any corrupted or unvalidated `NaN` float reaching display code renders as the highest confidence bucket (`Triangulated`) instead of the lowest (`Speculative`), and malformed remote ATProto timestamps with impossible calendar days are silently shifted rather than rejected.
- **Remediation:** Guard `if numeric.is_nan() || numeric < 0.3` in `confidence_bucket`, and validate `day <= days_in_month(year, month)` in `parse_rfc3339_ms`.

## Dimension Breakdown

### Algorithm Choice (4/10)
- **Evidence:**
  - Sound: `crates/appview-domain/src/suggest.rs:55-73` uses classic two-row `O(len(a) * len(b))` Levenshtein DP with deterministic lexicographic tiebreak; `crates/claim-domain/src/canonicalize.rs:96-101` implements RFC 8949 length-first lexicographic map key ordering; `crates/appview-domain/src/feed.rs:545-678` implements clean keyset pagination with `FeedCursor` and cold-start injection; `crates/review-domain/src/reconcile.rs:43-77` implements idempotent set-based reconciliation; `crates/adapter-xrpc-query-server/src/rate_limit.rs:245-311` implements token-bucket rate limiting with bounded capacity.
  - Issues found: Finding 2 (`crates/scoring/src/score.rs:338-350`) discards subject counts and hardcodes `cross_project_span = 2` for any triangulating author.
- **Recommendations:** Return actual subject counts from `triangulated_author_objects` and propagate the true max span through `WeightedPairing`.

### Data Structure Selection (6/10)
- **Evidence:**
  - Sound: Consistent use of `BTreeMap`/`BTreeSet` wherever iteration order affects output (`crates/scoring/src/score.rs:206-237`, `crates/labeler-domain/src/lib.rs:689-778`, `crates/appview-domain/src/feed.rs:388-428`, `crates/scraper-domain/src/people/inference.rs:140-217`); `HashSet` used for membership lookups (`crates/viewer-domain/src/search.rs:167-169`, `crates/adapter-duckdb/src/store_read.rs:893-941`); `RateLimiter` (`crates/adapter-xrpc-query-server/src/rate_limit.rs:245-311`) bounds memory to `MAX_TRACKED_CLIENTS`; `ScopeLocks` (`crates/openlore-review-app/src/wiring.rs:834`) prunes idle locks via `Arc::strong_count`.
  - Issues found: Finding 5 (`crates/openlore-review-app/src/limiter.rs:37-71`, `crates/openlore-review-app/src/routes/github.rs:45-67`, `crates/review-domain/src/budget.rs:77-133`) leaves three long-lived per-DID maps unbounded.
- **Recommendations:** Sweep expired entries across all DIDs and cap map cardinality on `ShareAllowance`, `VerifyAttempts`, and `ScanBudget.started`.

### Complexity Awareness (4/10)
- **Evidence:**
  - Sound: `crates/appview-domain/src/suggest.rs:55-73` uses `O(min)` rolling rows without per-character allocations; `crates/review-domain/src/reconcile.rs:43-77` indexes `derived_keys` once in a `BTreeSet`; `crates/scraper-domain/src/people/overlap.rs:31-60` pre-indexes `other_repos_by_person` in one pass.
  - Issues found: Finding 1 (`crates/adapter-duckdb/src/graph_query.rs:453-508`) has factorial `O(k! / (k - d)!)` blowup in `traverse_graph`; Finding 4 (`crates/claim-domain/src/retraction.rs:43-47`, `crates/labeler-domain/src/lib.rs:701-755`, `crates/appview-domain/src/feed.rs:415-423`) runs `O(N^2)` scans over full claim snapshots.
- **Recommendations:** Replace per-path CTE permutation walks in `traverse_graph` with global visited-set BFS (`O(V + E)`), and introduce an `O(N)` `RetractionIndex` in `claim-domain`.

### Concurrency Safety (8/10)
- **Evidence:**
  - Sound: No `std::sync::Mutex` is held across `.await`; `SharedConn` (`crates/adapter-duckdb/src/conn.rs:45-202`) cleanly coordinates the idle reaper thread and last-handle drop via `AtomicUsize` + `Weak`; `IndexHolder` (`crates/openlore-indexer-lambda/src/index_holder.rs:169-201`) uses `RwLock<Arc<HeldIndex>>` for lock-free reads during reload; `PassRunner` (`crates/openlore-indexer/src/pass_runner.rs:142-276`) serializes passes with `catch_unwind` and poison recovery; `ScopeLocks` (`crates/openlore-review-app/src/wiring.rs:806-846`) uses per-DID `tokio::sync::Mutex` with bounded wait; `OpenloreInstance` (`atproto/src/instance.ts:152-181`) guards check-then-commit with `blockConcurrencyWhile` and a single atomic multi-key `storage.put`.
  - Issues found: Finding 7 (`crates/openlore-review-app/src/wiring.rs:897-905`, `crates/openlore-review-app/src/scan.rs:257-272`).
- **Recommendations:** Align `PageReads::refund` with the refunding owner's timestamps and add a `Drop` guard to `run_scan` so scan slots are always released.

### Edge Case Handling (4/10)
- **Evidence:**
  - Sound: `Confidence::try_new` rejects `NaN`, infinities, and out-of-range values; `normalize_reason` (`crates/claim-domain/src/normalize.rs:37-39`) NFC-normalizes Unicode; `adapter-atproto-ingest/src/lib.rs:446` checks `s.is_ascii() && s.len() >= 20` before byte slicing; `store_read.rs:898` short-circuits empty `IN ()` queries; `FeedLimit` and `FeedCursor` validate bounds at construction.
  - Issues found: Finding 3 (`crates/adapter-duckdb/src/graph_query.rs:115-132, 463-467, 609-613`) causes valid DID prefix collisions and ignores `max_depth == 0`; Finding 8 (`crates/claim-domain/src/confidence.rs:34-44`, `crates/adapter-atproto-ingest/src/lib.rs:462-468`) maps `NaN` to `Triangulated` and accepts impossible calendar dates.
- **Recommendations:** Use exact bare-DID matching (`split_part(author_did, '#', 1) = ?`), guard `max_depth == 0`, handle `NaN` explicitly in `confidence_bucket`, and validate days per month in `parse_rfc3339_ms`.

### Correctness Patterns (6/10)
- **Evidence:**
  - Sound: Strong type-level invariants (`WeightedPairing::new` non-empty decomposition, `EligibleSelfClaims` private witness, `GraphEdge` non-`Option` `claim_cid`/`author_did`), deterministic `BTreeMap`/`BTreeSet` outputs, atomic temp+fsync+rename writes (`crates/cli/src/orientation.rs:150-175`), idempotent DO writes (`atproto/src/instance.ts:165-180`), and extensive `proptest` suites.
  - Issues found: Finding 6 (`crates/scoring/src/score.rs:136-142, 258-264, 322-333`) makes computed weights depend on input slice order and uses non-total `partial_cmp` in `sort_by`.
- **Recommendations:** Make `scoring::score` permutation-invariant by deriving author rank from a canonical domain order (or a symmetric multi-author bonus) and switch `ranked.sort_by` to `f64::total_cmp`.

## Top Action Items (up to 5, by impact)

1. [HIGH] Replace per-path permutation walk in `traverse_graph` recursive CTE with deduplicated `O(V + E)` BFS and guard `max_depth == 0` -- crates/adapter-duckdb/src/graph_query.rs:453-508
2. [HIGH] Fix `max_cross_project_span` to return actual distinct subject counts instead of hardcoded `2` -- crates/scoring/src/score.rs:338-350
3. [HIGH] Replace `author_did LIKE '<bare>%'` with exact bare-DID matching (`split_part(author_did, '#', 1) = ?`) to prevent `did:web` prefix collisions -- crates/adapter-duckdb/src/graph_query.rs:115-132
4. [MEDIUM] Build an `O(N)` `RetractionIndex` in `claim-domain` to eliminate `O(N^2)` `is_self_retracted` scans in `labeler-domain`, `appview-domain`, and `scraper-domain` -- crates/claim-domain/src/retraction.rs:43-47
5. [MEDIUM] Evict expired DIDs and cap cardinality in `ShareAllowance`, `VerifyAttempts`, and `ScanBudget.started`, and make `scoring::score` permutation-invariant -- crates/openlore-review-app/src/limiter.rs:37-71

## Reference

Based on [Fundamentals of Algorithms](https://jeffbailey.us/blog/2025/12/04/fundamentals-of-algorithms/), [Fundamental Algorithmic Patterns](https://jeffbailey.us/blog/2025/12/12/fundamental-algorithmic-patterns/), [Fundamental Data Structures](https://jeffbailey.us/blog/2025/12/10/fundamental-data-structures/), and guidance from https://jeffbailey.us/categories/fundamentals/
