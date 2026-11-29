# Project Fitness Report

**Target:** .
Config: fitness-config.toml
Effective weights: architecture=14 security=14 algorithms=10 data=10 performance=10 reliability=10 testing=10 accessibility=8 process=8 maintainability=6
**Date:** 2026-11-28
**Scope:** Whole repository

## Overall Score: 4.0 / 10 (Critical)

Arithmetic: (14*6.6 + 14*6.8 + 10*6.7 + 10*6.2 + 10*3.8 + 10*5.3 + 10*7.2 + 8*6.4 + 8*4.0 + 6*5.0) / 100 = 592.8 / 100 = 5.93, capped at 4.0 for a CRITICAL finding
Averaged: Architecture, Security, Reliability, Testing, Performance, Algorithms, Data, Accessibility, Process, Maintainability. N/A: none.

| Domain | Score | Status |
|--------|-------|--------|
| Architecture | 6.6/10 | Needs Attention |
| Security | 6.8/10 | Needs Attention |
| Reliability | 6.7/10 | Needs Attention |
| Testing | 6.2/10 | Needs Attention |
| Performance | 3.8/10 | Critical |
| Algorithms | 5.3/10 | Needs Attention |
| Data | 7.2/10 | Needs Attention |
| Accessibility | 6.4/10 | Needs Attention |
| Process | 4.0/10 | Critical |
| Maintainability | 5.0/10 | Needs Attention |

## Top 10 Action Items (Priority Order)

1. [CRITICAL] Full-table scan in `read_claims_with_references` (no `WHERE`/`LIMIT`, holding global DuckDB `Mutex<Connection>`) on every `getFeedSkeleton` and `queryLabels` request (Performance) - crates/adapter-index-store/src/lib.rs:707
2. [CRITICAL] Per-call `reqwest::blocking::Client` built with no timeout in `fetch_did_document_url`/`fetch_did_document` inside `spawn_blocking` on authenticated `getFeedSkeleton`, risking Tokio blocking-pool exhaustion; async DID/PDS clients also omit overall timeouts (Performance, Reliability) - crates/adapter-atproto-did/src/peer_resolve.rs:445
3. [CRITICAL] Missing `LICENSE` file in repository root despite declaring `MIT OR Apache-2.0` across `README.md`, `Cargo.toml`, and `atproto/package.json` (Process) - README.md:255
4. [HIGH] Unauthenticated SSRF in `openlore-review-app` OAuth HTTP client (`RustlsHttpClient` lacks `net_guard::GuardedResolver`, `https_only(true)`, and `redirect::Policy::none()`) (Security) - crates/adapter-atproto-oauth/src/lib.rs:232
5. [HIGH] Inconsistent HTTP/XRPC error contract across sibling endpoints in `adapter-xrpc-query-server` (`searchClaims` returns headerless plain text and snake_case JSON vs PascalCase `XrpcErrorDto` in `feed.rs:239` and `openlore-labeler/src/http.rs:90`) (Architecture) - crates/adapter-xrpc-query-server/src/dispatch.rs:152
6. [HIGH] `crates/ports` is a 90.3% fan-in god-hub (28/31 workspace crates) bundling 26 unrelated bounded contexts and re-exporting `claim_domain`/`lexicon` wholesale (Architecture, Maintainability) - crates/ports/src/lib.rs:40
7. [HIGH] `openlore-review-app` HTTP server spawns unbounded concurrent connections with no `Semaphore`, `header_read_timeout`, or `SIGTERM` graceful shutdown inside a 192 MB / 128-PID container, while running synchronous DuckDB queries on a current-thread Tokio runtime (Reliability, Performance) - crates/openlore-review-app/src/http.rs:323
8. [HIGH] 27 of 28 GitHub Actions jobs omit `timeout-minutes` (inheriting 360-min default), and workspace tests are forced single-threaded (`--test-threads=1`) by an obsolete `OPENLORE_TEST_NOW` workaround (Reliability, Testing) - .github/workflows/ci.yml:36
9. [HIGH] `traverse_graph` recursive CTE causes factorial `O(k! / (k - d)!)` path explosion, duplicate `GraphEdge` output, and inflated `omitted_edge_count` (and ignores `max_depth == 0`) (Algorithms) - crates/adapter-duckdb/src/graph_query.rs:453
10. [HIGH] Unescaped `LIKE '<bare_did>%'` contributor filter over-matches prefix-sharing DIDs (e.g., `did:web:foo.co` matches `did:web:foo.com`) and treats `%`/`_` as wildcards (Algorithms, Data) - crates/adapter-duckdb/src/graph_query.rs:115

## Domain Details

### Architecture
Score 6.6/10. Report: docs/architecture-review.md
- Dimensions: Coupling 6/10, Cohesion 6/10, Layering 8/10, Modularity 7/10, Naming 7/10, API Design 6/10, Maintainability 6/10.
- Key findings:
  - [HIGH] Inconsistent HTTP/XRPC error contract across sibling endpoints (`crates/adapter-xrpc-query-server/src/dispatch.rs:152`).
  - [HIGH] `crates/ports` 90.3% fan-in god-hub mixing 26 bounded contexts (`crates/ports/src/lib.rs:40`).
  - [HIGH] Hidden temporal coupling / thread-local side channel `LAST_AUTH_REPORT` bypassing `GithubPort` (`crates/adapter-github/src/lib.rs:89`).
  - [MEDIUM] Test dependencies (`proptest`, `ed25519-dalek`) in unconditional `[dependencies]` of pure-core crates (`crates/claim-domain/Cargo.toml:41`, `crates/appview-domain/Cargo.toml:44-46`); composition root `openlore-indexer-lambda` depends directly on sibling composition root `openlore-indexer` (`crates/openlore-indexer-lambda/Cargo.toml:29`).

### Security
Score 6.8/10. Report: docs/security-review.md
- Dimensions: Input Validation 4/10, Authentication/Authorization 8/10, Data Protection 9/10, Dependency Security 6/10, Error Handling/Logging 6/10, Cryptography 8/10.
- Key findings:
  - [HIGH] Unauthenticated SSRF in `openlore-review-app` OAuth HTTP client lacking `GuardedResolver`, `https_only(true)`, and `redirect::Policy::none()` (`crates/adapter-atproto-oauth/src/lib.rs:232-244`).
  - [MEDIUM] Third-party GitHub Actions pinned to mutable tags/branches in privileged `release.yml` and `nightly.yml` (`.github/workflows/release.yml:225-226`, `.github/workflows/nightly.yml:73-74`).
  - [MEDIUM] Internal `JoinError`/serde/transport error strings returned in public XRPC responses (`crates/adapter-xrpc-query-server/src/dispatch.rs:98,110,122,135`).
  - [MEDIUM] `Origin` and CSRF 403 denials not logged to `LogEvent` (`crates/openlore-review-app/src/routes/signin.rs:143-165`).

### Reliability
Score 6.7/10. Report: docs/reliability-review.md
- Dimensions: Observability 6/10, Availability Design 6/10, Timeout/Retry Hygiene 5/10, CI/CD Maturity 7/10, Incident Readiness 8/10, Capacity Planning 7/10, Container/Deploy Hygiene 8/10.
- Key findings:
  - [HIGH] 27 of 28 GitHub Actions jobs omit `timeout-minutes` (`.github/workflows/ci.yml:36`).
  - [HIGH] Outbound ATProto DID and PDS HTTP clients omit read/overall timeouts (`crates/adapter-atproto-did/src/peer_resolve.rs:269`, `crates/adapter-atproto-pds/src/lib.rs:362`).
  - [HIGH] `openlore-review-app` spawns unbounded concurrent connections without a semaphore or `header_read_timeout` (`crates/openlore-review-app/src/http.rs:323`).
  - [HIGH] No `SIGTERM` graceful shutdown or in-flight request draining in `openlore-review-app`, `openlore-indexer`, or `openlore-labeler` (`crates/openlore-review-app/src/http.rs:306`).

### Testing
Score 6.2/10. Report: docs/testing-review.md
- Dimensions: Test Pyramid Balance 6/10, Test Quality 8/10, Coverage Strategy 7/10, Performance Testing 3/10, Debugging Support 7/10, CI Integration 6/10.
- Key findings:
  - [HIGH] Entire CI workspace test suite forced single-threaded (`--test-threads=1`) by an obsolete `OPENLORE_TEST_NOW` workaround (`.github/workflows/ci.yml:174`, `.github/workflows/release.yml:119`).
  - [HIGH] No benchmark (`criterion`/`divan`) or load-testing suite despite documented latency targets and a past N+1 503 regression (`Cargo.toml`).
  - [MEDIUM] `ClientKey::parse` OAuth signing-key rejection paths have zero unit tests (`crates/adapter-atproto-oauth/src/lib.rs:93-109`); no code coverage measurement in CI; 133 separate `[[test]]` binaries (100 in `crates/cli`) cause runner disk pressure (`crates/cli/Cargo.toml:1-1560`).

### Performance
Score 3.8/10. Report: docs/performance-review.md
- Dimensions: Algorithmic Efficiency 4/10, Database Design 2/10, Caching Strategy 4/10, Scalability Readiness 4/10, Resource Utilization 4/10, Data Pipeline Efficiency 5/10.
- Key findings:
  - [CRITICAL] `read_claims_with_references` full-table scan under global DuckDB `Mutex<Connection>` on every `getFeedSkeleton` and `queryLabels` request (`crates/adapter-index-store/src/lib.rs:707-759`).
  - [CRITICAL] `fetch_did_document_url` builds a new `reqwest::blocking::Client` with no timeout per call inside `spawn_blocking` on every authenticated `getFeedSkeleton` (`crates/adapter-atproto-did/src/peer_resolve.rs:445-467`, `crates/adapter-atproto-did/src/feed_auth.rs:57`).
  - [HIGH] O(n^2) `is_self_retracted` scans on every `getFeedSkeleton` and `queryLabels` (`crates/appview-domain/src/feed.rs:415-423`, `crates/labeler-domain/src/lib.rs:701-754`).
  - [HIGH] `materialize_labels` re-signs every eligible label with P-256 ECDSA on every `queryLabels` request with zero caching (`crates/openlore-labeler/src/http.rs:105-120`).
  - [HIGH] Every ingest pass re-lists all DIDs and performs per-claim fsynced JSON writes and DuckDB transactions even for unchanged CIDs (`crates/openlore-indexer/src/ingest_pass.rs:465-488`).

### Algorithms
Score 5.3/10. Report: docs/algorithms-review.md
- Dimensions: Algorithm Choice 4/10, Data Structure Selection 6/10, Complexity Awareness 4/10, Concurrency Safety 8/10, Edge Case Handling 4/10, Correctness Patterns 6/10.
- Key findings:
  - [HIGH] `traverse_graph` recursive CTE causes factorial `O(k! / (k - d)!)` path explosion, duplicate edges, and inflated `omitted_edge_count` (`crates/adapter-duckdb/src/graph_query.rs:453-508`).
  - [HIGH] `max_cross_project_span` hardcodes `2`, silently under-reporting authors spanning 3+ projects (`crates/scoring/src/score.rs:338-350`).
  - [HIGH] Unescaped `LIKE '<bare_did>%'` over-matches prefix-sharing DIDs and `traverse_graph` ignores `max_depth == 0` (`crates/adapter-duckdb/src/graph_query.rs:115-132`).
  - [MEDIUM] `distinct_author_ranks` assigns multipliers in input slice order, making `scoring::score` order-dependent (`crates/scoring/src/score.rs:258-264`); unbounded per-DID maps in `openlore-review-app` (`crates/openlore-review-app/src/limiter.rs:37-71`).

### Data
Score 7.2/10. Report: docs/data-review.md
- Dimensions: Schema Design 6/10, Migration Safety 8/10, Data Integrity 7/10, Query Correctness 7/10, Data Modeling 7/10, Pipeline Quality 8/10.
- Key findings:
  - [MEDIUM] Unescaped `LIKE '<bare>%'` contributor filter over-matches prefix-sharing DIDs (`crates/adapter-duckdb/src/graph_query.rs:115`).
  - [MEDIUM] No foreign key constraints on the 11 owner-scoped child tables in `review-app.duckdb` (`crates/adapter-review-store/src/schema.rs:28`) and missing `CHECK` constraints on bounded/enum columns (`crates/adapter-review-store/src/schema.rs:42`).
  - [MEDIUM] `V1_TO_V2` `ALTER TABLE ADD COLUMN` omits `IF NOT EXISTS`, v1 bootstrap runs outside a transaction, and `schema_version` lacks a PK (`crates/adapter-review-store/src/schema.rs:169`).
  - [MEDIUM] No cleanup/retention sweep for expired `web_sessions`, `plans`, `oauth_auth_requests`, or `scan_runs` (`crates/adapter-review-store/src/expiry.rs:9`).

### Accessibility
Score 6.4/10. Report: docs/accessibility-review.md
- Dimensions: Semantic HTML 5/10, Keyboard Navigation 6/10, Screen Reader Support 5/10, Color/Contrast 7/10, Progressive Enhancement 9/10, Responsive Design 6/10, Usability Heuristics 7/10.
- Key findings:
  - [HIGH] Missing `lang` attribute on `<html>` across `viewer-domain` routes (`crates/viewer-domain/src/common.rs:262`).
  - [HIGH] Single-character triage shortcuts (`a/e/n/j/k`) lack modifier-key guards (hijacking `Ctrl+A`/`Cmd+A`) and a disable/remap control (`crates/review-domain/src/views/mod.rs:190-201`).
  - [HIGH] Form validation `<p role="alert">` messages not linked to inputs via `aria-describedby` / `aria-invalid="true"` (`crates/review-domain/src/views/queue.rs:588-595`).
  - [HIGH] Missing `<meta name="viewport">` in `viewer-domain` and `atproto` card (`crates/viewer-domain/src/common.rs:323-331`, `atproto/src/card.ts:83-85`).

### Process
Score 4.0/10. Report: docs/process-review.md
- Dimensions: Documentation Quality 6/10, Development Workflow 9/10, Code Review Practices 4/10, Dependency Management 6/10, Project Organization 8/10, Portability 7/10, Technical Leadership Signals 8/10.
- Key findings:
  - [CRITICAL] Missing `LICENSE` file despite declaring `MIT OR Apache-2.0` (`README.md:255`, `Cargo.toml:71`, `atproto/package.json:6`).
  - [HIGH] `Cargo.lock` is gitignored and absent for a 5-binary Rust workspace (`.gitignore:4`).
  - [MEDIUM] Missing `CONTRIBUTING.md`, stale `0.1.0` version output in `README.md:34` (actual `0.2.0`), and hardcoded author home paths in architecture docs (`docs/product/architecture/brief.md:27`).

### Maintainability
Score 5.0/10. Report: docs/maintainability-review.md
- Dimensions: Structural Complexity 3/10, Understandability 6/10, Technical Debt Indicators 5/10, Coupling and Dependency Depth 6/10, Code Smell Density 5/10.
- Key findings:
  - [HIGH] Monolithic 18,661-LOC `tests/acceptance/support/mod.rs:7611`, 510-LOC `crates/cli/src/lib.rs:521` `dispatch`, and 7,126-LOC `xtask/src/check_arch.rs:4922`.
  - [HIGH] Crate/module-wide `#![allow(dead_code)]` suppressions across 14 production crates (`crates/appview-domain/src/lib.rs:41`).
  - [HIGH] Duplicated ~65-line sign-persist-publish workflow across 3 CLI verbs (`crates/cli/src/verbs/claim_counter.rs:74`) and oversized DuckDB impl blocks (`crates/adapter-duckdb/src/store_read.rs:316`).

## References

Based on guidance from [Fundamentals](https://jeffbailey.us/categories/fundamentals/). Each domain skill scores from its own `references/rubric.md`.
