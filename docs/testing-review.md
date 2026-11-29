# Software Testing Fitness Report

**Target:** `/Users/jeffbailey/Projects/foss/leading/openlore` (whole repository; polyglot Rust hexagonal modular monolith — CLI, hosted HTTP/Lambda web services, DuckDB data pipeline, and Cloudflare Worker TypeScript service)
Config: fitness-config.toml
Effective weights: architecture=14 security=14 algorithms=10 data=10 performance=10 reliability=10 testing=10 accessibility=8 process=8 maintainability=6

## Summary

Overall fitness score: 6.2 / 10 — Needs Attention (mean of Test Pyramid Balance, Test Quality, Coverage Strategy, Performance Testing, Debugging Support, CI Integration; CRITICAL cap not applied)

| Dimension | Score | Key Finding |
|-----------|-------|-------------|
| Test Pyramid Balance | 6/10 | 40.0% acceptance/E2E tests (1,270/3,173) split across 133 `[[test]]` binaries (100 in `crates/cli`) linking DuckDB, with no fast/slow CI stage split |
| Test Quality | 8/10 | Strong behavior-describing names, AAA/GWT structure, `proptest!` laws, and state-delta assertions; minor fixed-`sleep()` synchronization in timing tests |
| Coverage Strategy | 7/10 | All 31 crates tested and bug fixes carry regression tests, but no coverage tool/threshold exists, `ClientKey::parse` error paths are untested, and `atproto/` has no TS unit tests |
| Performance Testing | 3/10 | Documented latency targets and a past N+1 query 503 regression, yet zero benchmarks (`criterion`/`divan`) or load-test scripts |
| Debugging Support | 7/10 | Strong `thiserror`/`anyhow` context, `test-support` factories, and indexer `pass_id` JSON logs, but `openlore-labeler` has no `tracing_subscriber` and HTTP services lack request correlation IDs |
| CI Integration | 6/10 | Comprehensive PR/main gates and real-I/O moto/container smokes, but entire suite runs with `--test-threads=1` due to an obsolete workaround and lacks job-level `timeout-minutes` |

Test inventory: `python3 /Users/jeffbailey/.agents/skills/review-testing/scripts/count-tests.py --all /Users/jeffbailey/Projects/foss/leading/openlore` — **3,173 Rust tests** across **362 files** (`cargo test` pattern count, no read-only collector; parametrized/`proptest!` blocks count once): **1,384 unit** (43.6%, `crates/*/src` + `xtask/src`), **519 integration/contract** (16.4%, `crates/*/tests` + `xtask/tests`), **1,270 acceptance/E2E** (40.0%, `tests/acceptance` + `tests/common`); plus **57 non-executable Gherkin scenarios** in **5 `.feature` files** (`docs/feature/*/discuss/`; no cucumber runner) and **1 shell contract test** (`atproto/scripts/contract-roundtrip.sh`, 0 TypeScript unit tests in `atproto/src/`).

## Detailed Findings

### Finding 1: Entire CI workspace test suite forced single-threaded (`--test-threads=1`) by an obsolete workaround
- **Severity:** HIGH
- **Confidence:** 10/10
- **Dimension:** CI Integration
- **Location:** .github/workflows/ci.yml:174 (also .github/workflows/release.yml:119)
- **Description:** Both CI and release workflows run the entire 3,173-test Rust workspace with `--test-threads=1`, completely disabling parallel test execution across all crates and acceptance suites. The inline comment attributes this to an `OPENLORE_TEST_NOW` environment-variable race in `adapter-system-clock`, but that workaround is obsolete for two independent reasons: (1) `cargo nextest` runs every test in its own OS process, so process-global environment variables cannot race across tests; and (2) `crates/adapter-system-clock/src/lib.rs:87` already serializes its two env-mutating tests behind `static ENV_LOCK: Mutex<()>`.
- **Evidence:**
  ```yaml
  # .github/workflows/ci.yml:169-174
  - name: cargo nextest run --workspace
    # --test-threads=1 works around the OPENLORE_TEST_NOW env-var race in
    # adapter-system-clock tests. See file header comment.
    run: cargo nextest run --workspace --test-threads=1 --no-fail-fast
  ```
- **Impact:** Every push, pull request, and release runs 3,173 tests (including 1,270 subprocess/DuckDB/HTTP acceptance tests) sequentially on a multi-core runner, multiplying CI wall-clock time and slowing developer feedback loops.
- **Remediation:** Remove `--test-threads=1` from `.github/workflows/ci.yml:174` and `.github/workflows/release.yml:119` (letting `nextest` default to `num-cpus`). If any individual test still relies on shared ports or state, isolate that specific test via `.config/nextest.toml` test groups rather than serializing the entire workspace.

### Finding 2: No benchmark or load-testing suite despite documented latency targets and a past N+1 regression
- **Severity:** HIGH
- **Confidence:** 9/10
- **Dimension:** Performance Testing
- **Location:** Cargo.toml (no `criterion`/`divan` dev-dependency or `[[bench]]`); `grep -rn "criterion\|divan\|#\[bench\]\|k6\|locust\|artillery\|gatling" Cargo.toml crates/ tests/ .github/ scripts/` returned no matches; targets documented at docs/architecture/bluesky-claim-review-app/architecture-design.md:257 and past regression at docs/evolution/fix-search-references-n-plus-1-evolution.md:7
- **Description:** OpenLore operates multiple HTTP/Lambda services (`openlore-indexer`, `openlore-review-app`, `openlore-indexer-lambda`, `openlore-labeler`, `adapter-http-viewer`) over DuckDB and states explicit latency budgets (under 100 ms HTML+htmx response, 60 s p90 for 10-repo scans, under 3 s publish, 250 ms adapter probe budget). It has already experienced a production-relevant N+1 DuckDB query regression that caused HTTP 503 `index_busy` timeouts on >1,000 matching claims. Yet no microbenchmark harness or load-test script exists to measure P50/P95/P99 latency or detect regressions.
- **Evidence:** `docs/evolution/fix-search-references-n-plus-1-evolution.md:7` records: *"On CI, AS-53 (a search matching more than 1000 claims) got 503 `index_busy`. The store read each row's references with its own DuckDB statement, so 1001 rows took 1001 extra queries"*. Neither `Cargo.toml` nor `.github/workflows/` defines any benchmark or load-test job.
- **Impact:** Query, serialization, or template rendering regressions on large claim sets (>1,000 claims) or concurrent HTTP traffic will not be detected until they trigger hard 503 timeouts in production or late acceptance runs.
- **Remediation:** Add `criterion` benchmarks for `IndexStoreAdapter::search_claims` (at 100 / 1,000 / 10,000 seeded claims with references), `claim_domain` DAG-CBOR canonicalization/signing, and `viewer_domain` HTML rendering, plus a scheduled or pre-release `k6`/`oha` smoke load script against `openlore-indexer` and `openlore-review-app` asserting P95 latency against the documented budgets.

### Finding 3: `ClientKey::parse` OAuth signing-key rejection paths have zero unit tests
- **Severity:** MEDIUM
- **Confidence:** 9/10
- **Dimension:** Coverage Strategy
- **Location:** crates/adapter-atproto-oauth/src/lib.rs:93-109
- **Description:** `ClientKey::parse` validates the confidential-client ES256 private JWK used for ATProto OAuth `private_key_jwt` authentication and defines four explicit failure variants (`ClientKeyError::NotAJwk`, `MissingKeyId`, `NotEs256`, `NotPrivate`). Only the happy path is exercised (`crates/adapter-atproto-oauth/src/probe.rs:108`); `grep -rn "ClientKeyError\|NotAJwk\|MissingKeyId\|NotEs256\|NotPrivate" crates/ tests/ xtask/` confirms zero tests exercise any of the four error variants.
- **Evidence:**
  ```rust
  // crates/adapter-atproto-oauth/src/lib.rs:93-108
  pub fn parse(text: &str) -> Result<Self, ClientKeyError> {
      let jwk: Jwk = serde_json::from_str(text.trim()).map_err(|_| ClientKeyError::NotAJwk)?;
      if jwk.prm.kid.is_none() { return Err(ClientKeyError::MissingKeyId); }
      let Key::Ec(ec) = &jwk.key else { return Err(ClientKeyError::NotEs256); };
      if ec.crv != EcCurves::P256 { return Err(ClientKeyError::NotEs256); }
      if ec.d.is_none() { return Err(ClientKeyError::NotPrivate); }
      let secret = SecretKey::try_from(ec).map_err(|_| ClientKeyError::NotEs256)?;
      Ok(Self { jwk, secret })
  }
  ```
- **Impact:** A regression in JWK validation (e.g., accepting a key without `kid` or a non-P-256 curve, or misclassifying a public-only JWK) would surface only at deployment or during an OAuth handshake instead of failing fast with the expected operator error.
- **Remediation:** Add unit tests in `crates/adapter-atproto-oauth/src/lib.rs` calling `ClientKey::parse` with: malformed JSON (`NotAJwk`), valid P-256 JWK with `kid` removed (`MissingKeyId`), RSA/P-384 JWK (`NotEs256`), public-only P-256 JWK without `d` (`NotPrivate`), and a corrupted `d` scalar (`NotEs256`).

### Finding 4: No code coverage measurement or CI coverage threshold configured
- **Severity:** MEDIUM
- **Confidence:** 10/10
- **Dimension:** Coverage Strategy
- **Location:** .github/workflows/ci.yml (no coverage step); `grep -rn "llvm-cov\|tarpaulin\|grcov\|codecov\|coveralls\|--cov" .github/ Cargo.toml xtask/ scripts/` returned nothing
- **Description:** The repository has no line or branch coverage tooling (`cargo-llvm-cov`, `cargo-tarpaulin`, or `grcov`) configured locally or in CI. While `nightly.yml:43-47` runs advisory mutation testing (`cargo-mutants` with `continue-on-error: true`), it covers only 1 of 31 workspace crates (`claim-domain`).
- **Evidence:** Zero references to any Rust or TypeScript coverage tool across `.github/workflows/`, `Cargo.toml`, `xtask/`, and `scripts/`.
- **Impact:** Untested branches in security-sensitive adapters (such as `ClientKey::parse` above) and newly added crates go unnoticed during review because no coverage delta or threshold is reported.
- **Remediation:** Add a `cargo-llvm-cov` job (or nightly/PR report) scoped to critical crates (`claim-domain`, `review-domain`, `adapter-atproto-oauth`, `net-guard`, `openlore-labeler`, `adapter-review-store`) with a baseline branch/line threshold enforced in CI.

### Finding 5: 133 separate `[[test]]` binaries (100 in `crates/cli`) and unseparated CI stages cause disk exhaustion and slow feedback
- **Severity:** MEDIUM
- **Confidence:** 9/10
- **Dimension:** Test Pyramid Balance
- **Location:** crates/cli/Cargo.toml:1-1560 (100 `[[test]]` entries) and .github/workflows/ci.yml:134-174
- **Description:** Acceptance/E2E tests make up 40.0% of all Rust tests (1,270 of 3,173), and are split across 133 separate Cargo `[[test]]` targets (100 in `crates/cli/Cargo.toml` alone). Because each `[[test]]` target compiles and links its own binary statically against DuckDB, tokio, and atrium, the test artifacts outgrew the ~14 GB free on `ubuntu-latest` (causing `ENOSPC`/`SIGBUS` during linking) and require deleting 25–30 GB of runner SDKs in `ci.yml:137-143`. Additionally, `ci.yml` runs all unit, integration, and subprocess acceptance tests in a single `test` job instead of a fast unit-test stage first.
- **Evidence:** `grep -c '^\[\[test\]\]' crates/cli/Cargo.toml` returns `100` (133 workspace-wide). `.github/workflows/ci.yml:134-136` notes: *"The workspace's test binaries (each linking DuckDB) outgrew the ~14 GB free on ubuntu-latest: rustc hit ENOSPC and ld died with SIGBUS."*
- **Impact:** High link time, large CI cache footprint, brittle runner disk-space workarounds, and delayed unit-test feedback when a pure-domain test breaks.
- **Remediation:** Consolidate `crates/cli` acceptance test files into a small number of shared `[[test]]` binary entrypoints (e.g., grouping by feature area via `mod` declarations in 4–6 harness roots), and split `.github/workflows/ci.yml` into a fast `unit-tests` job (`cargo nextest run --workspace --lib`) before the slower `acceptance-tests` job.

### Finding 6: No job-level `timeout-minutes` configured on CI test workflows
- **Severity:** MEDIUM
- **Confidence:** 10/10
- **Dimension:** CI Integration
- **Location:** .github/workflows/ci.yml:129-174 and .github/workflows/nightly.yml:28-62
- **Description:** None of the 12 jobs in `ci.yml` (only the single `lambda-smoke` step at `ci.yml:664` sets `timeout-minutes: 15`) and neither of the 2 jobs in `nightly.yml` configure `timeout-minutes`. GitHub Actions defaults to 360 minutes (6 hours) per job.
- **Evidence:** `grep -rn "timeout-minutes" .github/workflows/` returns only `.github/workflows/publish-contract.yml:60` (`45`) and `.github/workflows/ci.yml:664` (`15`, step-level).
- **Impact:** A deadlocked subprocess acceptance test, hung moto container, or stalled DuckDB lock in `test` or `rio-object-store` can hang for 6 hours, consuming runner minutes and blocking merges/releases.
- **Remediation:** Add explicit job-level `timeout-minutes` to every job in `.github/workflows/ci.yml` (e.g., `15` for commit-stage jobs, `30` for `test` and `rio-object-store`, `25` for build/image jobs) and `.github/workflows/nightly.yml` (`45` for `mutants`, `15` for `live-contract-smoke`).

### Finding 7: `openlore-labeler` emits `tracing::info!` without initializing a subscriber, and HTTP services lack request correlation IDs
- **Severity:** MEDIUM
- **Confidence:** 9/10
- **Dimension:** Debugging Support
- **Location:** crates/openlore-labeler/src/main.rs:61; absence of `request_id`/`x-request-id` across `crates/openlore-review-app/src/`, `crates/adapter-xrpc-query-server/src/`, `crates/openlore-labeler/src/`, `crates/adapter-http-viewer/src/`
- **Description:** `openlore-labeler` calls `tracing::info!(%bound, did = %labeler_did, "openlore-labeler listening")` in `main()`, but neither `main.rs` nor `crates/openlore-labeler/Cargo.toml` includes or initializes `tracing_subscriber`, so all `tracing` events are silently dropped at runtime. More broadly, while `openlore-indexer` stamps ingest events with `pass_id` (`crates/openlore-indexer/src/events.rs:76`), none of the HTTP services (`openlore-review-app`, `adapter-xrpc-query-server`, `openlore-labeler`, `adapter-http-viewer`) generate or propagate an HTTP request/correlation ID (`x-request-id` / `request_id`).
- **Evidence:** `crates/openlore-labeler/src/main.rs:61` invokes `tracing::info!` with no subscriber setup in `main()` (lines 44–69); `grep -rn "x-request-id\|request_id\|correlation" crates/openlore-review-app/src/ crates/adapter-xrpc-query-server/src/ crates/openlore-labeler/src/ crates/adapter-http-viewer/src/` returned no matches.
- **Impact:** `openlore-labeler` starts silently with no structured startup or request logs, and diagnosing concurrent HTTP errors in `openlore-review-app` or `openlore-indexer` requires manually correlating timestamps across log lines.
- **Remediation:** Initialize a JSON `tracing_subscriber` (or shared structured `Events` writer) in `crates/openlore-labeler/src/main.rs:44` and add a request-ID middleware/field (`x-request-id`) stamped onto structured error and access logs in `openlore-review-app`, `adapter-xrpc-query-server`, and `openlore-labeler`.

### Finding 8: Fixed `std::thread::sleep` synchronization in timeout/concurrency tests risks timing flakes
- **Severity:** LOW
- **Confidence:** 8/10
- **Dimension:** Test Quality
- **Location:** crates/adapter-xrpc-query-server/tests/serve_bounds.rs:149 (also line 209) and tests/acceptance/indexer_deployment_passes.rs:718
- **Description:** Several concurrency and timeout integration/acceptance tests use fixed `std::thread::sleep(...)` calls (e.g., 100 ms, 200 ms, 500 ms) to wait for a background request or server task to reach a blocking state before asserting latency bounds (`took < Duration::from_millis(500)`).
- **Evidence:**
  ```rust
  // crates/adapter-xrpc-query-server/tests/serve_bounds.rs:208-218
  let search = std::thread::spawn(move || exchange(addr, &search_request(None)));
  std::thread::sleep(Duration::from_millis(200));
  let asked = Instant::now();
  let (health, _) = exchange(addr, &health_request(None));
  assert!(took < Duration::from_millis(500), ...);
  ```
- **Impact:** Under heavy CPU contention on shared CI runners (especially once parallel test execution is re-enabled), fixed sleeps can fire too early (testing the wrong race window) or inflate wall-clock assertions into intermittent flakes.
- **Remediation:** Replace synchronization `sleep()` calls in `serve_bounds.rs` (`healthz_answers_while_a_search_is_blocked_in_the_store` and `a_slow_request_body_is_refused_within_the_bound`) with a `std::sync::mpsc::channel` or `tokio::sync::Notify` signal emitted by the stub handler when it enters the blocked state.

### Finding 9: `atproto/` Cloudflare Worker TypeScript source has no unit tests
- **Severity:** LOW
- **Confidence:** 9/10
- **Dimension:** Coverage Strategy
- **Location:** atproto/package.json:8-12 and atproto/src/index.ts:39-65
- **Description:** The `atproto/` Cloudflare Worker contains 366 lines of TypeScript (`index.ts`, `instance.ts`, `card.ts`) implementing write-token authentication (`isWrite`, `bearerTokenOf`, `isOwnerToken`), route parsing (`routeOf`), and HTML escaping/rendering (`card.ts`), with zero unit tests. It is only exercised end-to-end by `atproto/scripts/contract-roundtrip.sh`, which runs under `publish-contract.yml` on `push` to `main` only (not on pull requests).
- **Evidence:** `atproto/package.json:8-12` defines only `dev`, `typecheck`, and `contract` scripts; no test runner or `*.test.ts` files exist in `atproto/`.
- **Impact:** Edge cases in `bearerTokenOf` (e.g., extra whitespace, lowercase `bearer`, empty token), `isWrite` (`HEAD`, `DELETE`, `OPTIONS`), `routeOf`, and HTML escaping in `card.ts` cannot be tested quickly without spinning up `wrangler dev` and building the release `openlore` binary.
- **Remediation:** Add `node --test` (or Vitest) unit tests for `isWrite`, `bearerTokenOf`, `routeOf`, and `card.ts` HTML escaping, and wire `npm test` into `publish-contract.yml` (and `ci.yml` on `pull_request` when `atproto/**` changes).

---

### Test Pyramid Balance (6/10)
**Evidence:** `count-tests.py --all` reports 3,173 Rust test declarations across 362 files (`cargo test` pattern count): 1,384 unit (43.6%), 519 integration/contract (16.4%), 1,270 acceptance/E2E (40.0%), plus 57 non-executable Gherkin spec scenarios in `docs/feature/`. `crates/cli/Cargo.toml` alone defines 100 separate `[[test]]` binaries (133 workspace-wide).
**Strengths:** All three pyramid levels exist and test the right scopes (pure domain units, real-adapter contracts, subprocess walking skeletons); every workspace crate has tests.
**Gaps:** Acceptance tests nearly equal unit tests in count (40.0% vs 43.6%); 100 separate DuckDB-linking `[[test]]` binaries in `crates/cli` exhaust CI runner disk space (`ci.yml:134-143`); unit and acceptance suites are not separated into fast/slow CI stages.

### Test Quality (8/10)
**Evidence:** Sampled `tests/acceptance/bluesky_labeler_walking_skeleton.rs`, `tests/acceptance/publish_roundtrip.rs`, `crates/adapter-atproto-oauth/src/{client,write,probe}.rs`, `crates/net-guard/src/lib.rs`, `crates/adapter-system-clock/src/lib.rs`, and `crates/adapter-xrpc-query-server/tests/serve_bounds.rs`.
**Strengths:** Consistently behavior-describing test names, clear Given-When-Then / AAA layout, specific assertions with `WHAT/WHY/HOW` diagnostic messages, extensive `proptest!` property tests, state-delta assertions (`assert_state_delta`), `TempDir` isolation, and live-network tests properly gated behind `#[ignore]`.
**Gaps:** Fixed `std::thread::sleep` synchronization in concurrency/timeout tests (`serve_bounds.rs:149,209`, `indexer_deployment_passes.rs:718`), `unsafe` process-global `OPENLORE_TEST_NOW` env-var seam in `adapter-system-clock`, and unpinned `PROPTEST_SEED` in CI.

### Coverage Strategy (7/10)
**Evidence:** All 31 crates have tests; `git log --grep="^fix" --stat` shows recent bug fixes (`43ddb82`, `a0ffb32`, `82192b7`, `df1371d`, `62f457a`, `05e229c`) consistently include regression tests; `CODING_STANDARDS.md:10-14` mandates test-backed demos and mutation testing; `nightly.yml:43-47` runs weekly `cargo-mutants` on `claim-domain`.
**Gaps:** No line/branch coverage tool (`cargo-llvm-cov`/`tarpaulin`) or CI coverage gate; `ClientKey::parse` rejection branches (`crates/adapter-atproto-oauth/src/lib.rs:93-109`) have zero unit tests; `atproto/src/*.ts` has zero unit tests; mutation testing is advisory-only and covers only 1 of 31 crates.

### Performance Testing (3/10)
**Evidence:** Applicable because OpenLore runs multiple HTTP/Lambda services and a DuckDB query pipeline with stated latency targets (`docs/architecture/bluesky-claim-review-app/architecture-design.md:257`, `docs/product/architecture/brief.md:1190`) and a documented N+1 timeout regression (`docs/evolution/fix-search-references-n-plus-1-evolution.md:7`). `grep` found zero `criterion`/`divan`/`#[bench]` benchmarks or load-testing scripts (`k6`/`locust`/`artillery`/`gatling`).
**Strengths:** `serve_bounds.rs` asserts `/healthz` latency under store contention (< 500 ms) and `ci.yml:634-637` checks container SIGTERM shutdown under 3 s.
**Gaps:** No benchmarks for DuckDB search/upsert scaling or DAG-CBOR signing, no load tests modeling concurrent users, no P50/P95/P99 baselines, and no CI performance regression detection.

### Debugging Support (7/10)
**Evidence:** `crates/openlore-indexer/src/events.rs:74-78` stamps JSON events with `pass_id`; `crates/openlore-review-app/src/wiring.rs:380-397` emits structured JSON events; `crates/test-support` provides 16 files (23,696 lines) of reusable factories and fake servers; `Cargo.toml:121-127` preserves line tables for backtraces.
**Strengths:** Rich `thiserror`/`anyhow` error context, exemplary test failure messages and state-delta diffs, and thorough fake boundary harnesses for minimal bug reproduction.
**Gaps:** `crates/openlore-labeler/src/main.rs:61` calls `tracing::info!` with no `tracing_subscriber` initialized (silent no-op), and none of the HTTP services generate or log request correlation IDs (`x-request-id`).

### CI Integration (6/10)
**Evidence:** Inspected all 6 workflows in `.github/workflows/` (`ci.yml`, `nightly.yml`, `publish-contract.yml`, `release.yml`, `formula-smoke.yml`, `deploy-pds-check.yml`) and `.githooks/pre-commit`.
**Strengths:** Parallel commit-stage gates (`fmt`, `clippy`, `cargo-deny`, `check-arch`, `check-probes`, `msrv`), strict named-test PASS checking for `rio-object-store` against pinned `moto`, `release-guard` and container `serve-smoke`/`lambda-smoke` gates, `Swatinem/rust-cache@v2`, and `concurrency` cancellation.
**Gaps:** `--test-threads=1` serializes all 3,173 tests in `ci.yml:174` and `release.yml:119` for an obsolete env-var race; no job-level `timeout-minutes` in `ci.yml` or `nightly.yml`; no fast unit vs slow acceptance stage split; no JUnit/PR test summary; `publish-contract.yml` only triggers on `push` to `main`.

## Action Items (up to 5, by impact)

1. **[HIGH]** Remove `--test-threads=1` from `cargo nextest run --workspace` so the 3,173-test suite runs in parallel across runner cores -- `.github/workflows/ci.yml:174` and `.github/workflows/release.yml:119`
2. **[HIGH]** Add `criterion` benchmarks for `IndexStoreAdapter::search_claims` (100/1k/10k claims) and a scheduled `k6`/`oha` load check against `openlore-indexer` and `openlore-review-app` -- `Cargo.toml`
3. **[MEDIUM]** Consolidate `crates/cli`'s 100 `[[test]]` acceptance binaries into grouped harnesses and split CI into a fast `cargo nextest run --workspace --lib` stage before acceptance tests, adding job-level `timeout-minutes` to every job -- `crates/cli/Cargo.toml:1` and `.github/workflows/ci.yml:129-174`
4. **[MEDIUM]** Add unit tests covering all four `ClientKeyError` rejection branches of `ClientKey::parse` (`NotAJwk`, `MissingKeyId`, `NotEs256`, `NotPrivate`) and configure `cargo-llvm-cov` in CI -- `crates/adapter-atproto-oauth/src/lib.rs:93-109`
5. **[MEDIUM]** Initialize a structured `tracing_subscriber` in `openlore-labeler` and propagate `x-request-id` correlation IDs in HTTP service logs -- `crates/openlore-labeler/src/main.rs:61`

## Reference

Checks from `review-testing/references/checklist.md`; scores from `review-testing/references/rubric.md`. Based on [Fundamentals of Software Testing](https://jeffbailey.us/blog/2025/11/30/fundamentals-of-software-testing/) and [Fundamentals of Software Quality Assurance](https://jeffbailey.us/blog/2025/12/16/fundamentals-of-software-quality-assurance/).
