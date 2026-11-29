# Software Architecture Fitness Review

**Target:** Whole repository (`/Users/jeffbailey/Projects/foss/leading/openlore`)
Config: fitness-config.toml
Effective weights: architecture=14 security=14 algorithms=10 data=10 performance=10 reliability=10 testing=10 accessibility=8 process=8 maintainability=6

## Summary

Overall fitness score: 6.6 / 10 — Needs Attention (mean of Coupling, Cohesion, Layering, Modularity, Naming, API Design, Maintainability; CRITICAL cap not applied)

| Dimension | Score | Status | Key Finding |
|-----------|-------|--------|-------------|
| Coupling | 6/10 | Needs Attention | `crates/ports` has 90.3% fan-in (28/31 crates) mixing 26 bounded contexts; `adapter-github` exposes a thread-local side channel and two `Mutex` side-channel methods |
| Cohesion | 6/10 | Needs Attention | `xtask/src/check_arch.rs` is 7,683 lines in one file and `crates/cli/src/lib.rs:521` `dispatch` is 510 lines; `percent_decode`/`hex_nibble` reimplemented across 6 crates |
| Layering | 8/10 | Healthy | Pure-core crates have zero I/O deps and 5 isolated composition roots; minor leaks via `take_last_auth_report()`, `ports::duckdb_caps`, and runtime `proptest` deps |
| Modularity | 7/10 | Needs Attention | Clear workspace crate boundaries and transport-free dispatchers, but `openlore-indexer-lambda` depends on `openlore-indexer` and `ports` re-exports `claim_domain`/`lexicon` wholesale |
| Naming | 7/10 | Needs Attention | Strong domain vocabulary overall; `crates/ports` mixes `get_`/`read_`/`lookup_`/`fetch_`/bare-noun retrieval names and `person`/`account` on `GithubPort` |
| API Design | 6/10 | Needs Attention | Sibling XRPC endpoints inside `adapter-xrpc-query-server` return incompatible error contracts (plain text + snake_case JSON vs `XrpcErrorDto` PascalCase JSON) |
| Maintainability | 6/10 | Needs Attention | Zero `TODO`/`FIXME`/`todo!` in prod code and 90+ ADRs, but 11 prod functions >= 100 lines, 8 crates with unjustified `#![allow(dead_code)]`, and 40+ stale `SCAFFOLD: true` comments |

Dependency graph: 32 Rust workspace crates (0 runtime cycles; hubs > 70% fan-in: `ports` at 28/31 = 90.3%; max fan-in 28 on `ports`, max fan-out 15 on `cli`) plus 3 TypeScript modules in `atproto/` (`import_graph.py`: 3 modules, 0 cycles, 0 hubs, max fan-in 1, max fan-out 1, 0 files over 500 lines).
Candidates dropped below confidence 7: 1 (`crates/cli/src/verbs/search.rs:192` inline `HttpIndexQueryAdapter::for_url` construction — confidence 6 because `cli` is the composition root).

## Detailed Findings

### Finding 1: Inconsistent HTTP/XRPC error contract across sibling endpoints in `adapter-xrpc-query-server`
- **Severity:** HIGH
- **Confidence:** 9/10
- **Dimension:** API Design
- **Location:** crates/adapter-xrpc-query-server/src/dispatch.rs:152
- **Description:** The two sibling XRPC endpoints served by `adapter-xrpc-query-server` return incompatible error shapes and content types. `/xrpc/org.openlore.appview.searchClaims` (`dispatch.rs`) returns headerless plain text for 400, 404, 408, 413, and generic 500 responses, and snake_case JSON without a `message` field (`{"error":"index_unavailable"}`, `{"error":"index_busy"}`) for 500/503. Meanwhile its sibling `/xrpc/app.bsky.feed.getFeedSkeleton` (`feed.rs`) and the labeler endpoint `/xrpc/com.atproto.label.queryLabels` (`openlore-labeler/src/http.rs`) return standard ATProto `XrpcErrorDto` JSON (`{"error":"PascalCase","message":"..."}`) with `content-type: application/json`.
- **Evidence:** In `crates/adapter-xrpc-query-server/src/dispatch.rs:28-31` and `crates/adapter-xrpc-query-server/src/dispatch.rs:152-199`, `text_answer` sets `headers: Vec::new()` (no `content-type`) for `not_found` (404), `too_large` (413), `bad_request` (400), `request_timeout` (408), and `internal_error` (500), while `index_unavailable` and `index_busy` return `{"error":"index_unavailable"}` / `{"error":"index_busy"}`. In the same crate at `crates/adapter-xrpc-query-server/src/feed.rs:239-260`, `error_answer` and `index_busy_answer` serialize `XrpcErrorDto { error: "IndexUnavailable", message: ... }` as JSON, matching `crates/openlore-labeler/src/http.rs:90-116`.
- **Impact:** Any ATProto/XRPC client consuming multiple OpenLore XRPC endpoints must special-case error parsing per endpoint: decoding `XrpcErrorDto` fails on `searchClaims` 4xx/500 responses because the body is plain text or lacks `message`, and error-code matching breaks between `index_unavailable` and `IndexUnavailable`. Verified by reading `dispatch.rs:73-199`, `feed.rs:239-265`, and `openlore-labeler/src/http.rs:78-121` end to end.
- **Remediation:** Standardize `dispatch.rs` error helpers (`bad_request`, `not_found`, `too_large`, `request_timeout`, `index_unavailable`, `index_busy`, `internal_error`) to emit `XrpcErrorDto` with `content-type: application/json` and consistent PascalCase error codes, or extract a shared XRPC error-response helper in `lexicon` / a small shared HTTP-XRPC crate.

### Finding 2: `crates/ports` is a 90.3% fan-in god-hub mixing 26 bounded contexts and adapter technology naming
- **Severity:** HIGH
- **Confidence:** 9/10
- **Dimension:** Coupling
- **Location:** crates/ports/src/lib.rs:40
- **Description:** `crates/ports` is imported by 28 of the 31 other workspace crates (90.3% fan-in). Rather than being a small stable leaf of core domain traits, it aggregates 26 submodules (6,298 lines, 59 traits, 146 public structs/enums) spanning unrelated bounded contexts—including 1,103 lines / 24 traits exclusively for the hosted review app (`review.rs`), GitHub scraper DTOs (`github.rs`, 545 lines, 0 traits), S3 index object contracts (`index_object.rs`), labeler ports (`labeler.rs`), and even DuckDB-specific resource-cap configuration (`duckdb_caps.rs`). It also re-exports `claim_domain` and `lexicon` wholesale (`crates/ports/src/lib.rs:671-672`).
- **Evidence:** Workspace Cargo dependency graph shows `ports` has fan-in = 28 (90.3%). `crates/ports/src/review.rs:1-1103` defines 24 traits and 39 types used only by the 4 review-app crates (`review-domain`, `adapter-atproto-oauth`, `adapter-review-store`, `openlore-review-app`). `crates/ports/src/duckdb_caps.rs:11-25` defines `pub enum DuckDbCap` inside `ports`. `crates/openlore-review-app/src/routes/review.rs:8` reaches into `ports::claim_domain::authority::*` via the re-export.
- **Impact:** Any edit to a review-app port trait, DuckDB cap, or S3 object DTO triggers recompilation across up to 28 crates (including unrelated pure-core crates like `scoring`, `viewer-domain`, `publish-domain`, and `labeler-domain`), eroding the modular-monolith compile-time isolation and leaking infrastructure naming (`DuckDbCap`) into the shared ports layer. Verified from `crates/*/Cargo.toml` and `crates/ports/src/`.
- **Remediation:** Split feature-specific port traits into bounded-context port crates (starting with `review-ports` for the 1,103-line `review.rs`, and moving `DuckDbCap` to a small shared adapter config crate or `adapter-duckdb` / `adapter-index-store` common module). Remove the `pub use claim_domain; pub use lexicon;` re-exports from `crates/ports/src/lib.rs:671-672` so consumers declare direct dependencies.

### Finding 3: Hidden temporal coupling and thread-local side channel bypassing `GithubPort`
- **Severity:** HIGH
- **Confidence:** 9/10
- **Dimension:** Coupling
- **Location:** crates/adapter-github/src/lib.rs:89
- **Description:** `adapter-github` and `GithubPort` communicate response metadata through three separate mutable side channels instead of returning it in port return types: (1) a thread-local `LAST_AUTH_REPORT` cell (`take_last_auth_report()`) called directly by CLI verbs, bypassing `Box<dyn GithubPort>`; (2) a `Mutex<Option<RateBudget>>` read via `GithubPort::last_rate_budget()`; and (3) a `Mutex<Option<(String, GithubAccountProfile)>>` read via `GithubPort::resolved_account(user)`, which relies on callers invoking it immediately after `resolve_target(user)` before any other call clears the slot.
- **Evidence:** `crates/adapter-github/src/lib.rs:88-110` defines `thread_local! { static LAST_AUTH_REPORT: Cell<Option<AuthReport>> }` and `pub fn take_last_auth_report()`, called directly by `crates/cli/src/verbs/scrape_github.rs:171`, `crates/cli/src/verbs/scrape_github.rs:276`, and `crates/cli/src/verbs/scrape_person.rs:84`. `crates/ports/src/lib.rs:644-656` declares `last_rate_budget` and `resolved_account`, implemented with `std::sync::Mutex` fields at `crates/adapter-github/src/lib.rs:139`, `crates/adapter-github/src/lib.rs:145`, and `crates/adapter-github/src/lib.rs:483-501`, and consumed by `crates/cli/src/verbs/scrape_github.rs:182` and `crates/openlore-review-app/src/scan.rs:699`.
- **Impact:** Calling `adapter_github::take_last_auth_report()` directly couples CLI verbs to the concrete adapter (fakes behind `Box<dyn GithubPort>` cannot populate it without reaching into the adapter crate) and silently loses data if execution ever moves onto a multi-threaded Tokio runtime. Meanwhile, `resolved_account` / `last_rate_budget` create an implicit call-order race whenever `Arc<dyn GithubPort>` is shared concurrently (as in `openlore-review-app` scans). Verified by tracing all callers and implementations across `crates/adapter-github`, `crates/cli`, and `crates/openlore-review-app`.
- **Remediation:** Return `Option<GithubAccountProfile>` inside `TargetKind::User` (or a `ResolvedTarget` struct) from `GithubPort::resolve_target`, and include `Option<RateBudget>` / `AuthReport` in harvest response structs (e.g., `HarvestOutput { signals, auth_report, rate_budget }`). Delete `LAST_AUTH_REPORT`, `take_last_auth_report`, `resolved_account`, and `last_rate_budget`.

### Finding 4: Test framework `proptest` shipped as an unconditional runtime dependency of pure-core crates
- **Severity:** MEDIUM
- **Confidence:** 9/10
- **Dimension:** Layering
- **Location:** crates/claim-domain/Cargo.toml:41
- **Description:** `claim-domain` (fan-in 64.5%) and `appview-domain` (fan-in 22.6%) declare `proptest` in `[dependencies]` rather than `[dev-dependencies]` or an optional Cargo feature, and `appview-domain` also pulls `ed25519-dalek` in `[dependencies]` solely for its `proptest_strategies` module.
- **Evidence:** `crates/claim-domain/Cargo.toml:23-41` pins `proptest = { workspace = true }` under `[dependencies]` with a comment noting "A future cleanup step may feature-gate this once we want to trim release-build deps further." `crates/appview-domain/Cargo.toml:28-46` repeats the pattern for `proptest` and `ed25519-dalek`.
- **Impact:** Every production binary (`cli`, `openlore-indexer`, `openlore-indexer-lambda`, `openlore-labeler`, `openlore-review-app`) compiles and links `proptest` and its transitive dependency tree (`rand`, `regex-syntax`, etc.) into release artifacts, and exposes test-only strategy generators in the production public API of pure-core crates. Verified by reading `Cargo.toml` manifests across all 5 composition roots and tracing transitive deps through `claim-domain`.
- **Remediation:** Gate `proptest` (and `appview-domain`'s test-only `ed25519-dalek`) behind an optional feature (e.g., `test-strategies = ["dep:proptest"]`) and `#[cfg(any(test, feature = "test-strategies"))]`, then enable `features = ["test-strategies"]` only in `[dev-dependencies]` of test crates and `test-support`.

### Finding 5: Monolithic 7,683-line `xtask/src/check_arch.rs` and 510-line `dispatch` in `crates/cli/src/lib.rs`
- **Severity:** MEDIUM
- **Confidence:** 9/10
- **Dimension:** Cohesion
- **Location:** xtask/src/check_arch.rs:1
- **Description:** Two central orchestration/tooling files have grown far beyond single-responsibility bounds. `xtask/src/check_arch.rs` is 7,683 lines (~4,900 production lines + ~2,700 test lines) combining 20+ independent architectural rules, three separate AST/token literal collectors (`StringLiteralCollector`, `ProductionLiteralCollector`, `MacroAwareLiteralCollector`), and all rule tests in one file. `crates/cli/src/lib.rs` is 1,448 lines (~1,097 prod lines), with `fn dispatch` alone spanning 510 lines (lines 521–1030) to handle XDG paths, 4 pre-wiring special-case verbs, wiring construction, probe gauntlet, bootstrap check, and every CLI verb match arm.
- **Evidence:** `xtask/src/check_arch.rs` has 7,683 lines (`fn run` at `xtask/src/check_arch.rs:4922`, `mod tests` at line 5025, `mod review_app_rule_tests` at line 6749, `mod indexer_origin_rule_tests` at line 7026, `mod search_handler_read_only_tests` at line 7108). `crates/cli/src/lib.rs:521` `pub fn dispatch(cli: Cli) -> i32` runs 510 lines; additional prod functions over 100 lines include `crates/cli/src/verbs/claim_counter.rs:74` (188 lines), `crates/cli/src/verbs/claim_add.rs:99` (184 lines), and `crates/adapter-duckdb/src/store_read.rs:316` (`get_claim`, 131 lines, nesting depth 6).
- **Impact:** Every new architectural invariant or CLI subcommand edits the same giant file, increasing merge friction and cognitive load; in `check_arch.rs`, three overlapping AST/token scanners already exist because helpers are hard to discover across 5,000 production lines. Verified by inspecting symbol outlines and line counts in `xtask/src/check_arch.rs` and `crates/cli/src/lib.rs`.
- **Remediation:** Split `xtask/src/check_arch.rs` into a `xtask/src/check_arch/` module tree grouped by invariant domain (`graph.rs`, `sql.rs`, `capability.rs`, `review_app.rs`, `indexer.rs`, `ast_helpers.rs`) with one shared production-literal collector. Decompose `crates/cli/src/lib.rs:521` `dispatch` by grouping offline/pre-wiring verbs and delegating each subcommand family (`claim`, `peer`, `philosophy`, `scrape`) to a per-group dispatch function.

### Finding 6: Composition root `openlore-indexer-lambda` depends directly on sibling composition root `openlore-indexer`
- **Severity:** MEDIUM
- **Confidence:** 8/10
- **Dimension:** Modularity
- **Location:** crates/openlore-indexer-lambda/Cargo.toml:29
- **Description:** Rather than extracting shared indexer application logic into a library crate, `openlore-indexer-lambda` (the fourth composition root) depends directly on `openlore-indexer` (the second composition root, which is itself a binary+lib daemon crate).
- **Evidence:** `crates/openlore-indexer-lambda/Cargo.toml:29` lists `openlore-indexer = { path = "../openlore-indexer" }`, and 8 files under `crates/openlore-indexer-lambda/src/` import from 8 internal `pub mod`s of `openlore_indexer` (`crates/openlore-indexer/src/lib.rs:11-22`: `config`, `events`, `health`, `ingest_pass`, `run`, `runner_contract`, `search_handler`). Meanwhile `crates/openlore-indexer/Cargo.toml:44` depends on `clap` and compiles self-hosted daemon modules (`control`, `serve`) that Lambda never executes.
- **Impact:** Changes to self-hosted daemon CLI flags or wiring in `openlore-indexer` force rebuilds of the AWS Lambda binary and blur the boundary between reusable application orchestration and host-specific composition roots. Verified from `crates/openlore-indexer-lambda/Cargo.toml`, `crates/openlore-indexer/Cargo.toml`, and `grep` of `openlore_indexer::` imports.
- **Remediation:** Extract the shared indexer orchestration modules (`config`, `events`, `health`, `ingest_pass`, `pass_runner`, `probe_gauntlet`, `runner_contract`, `search_handler`, `feed_handler`) into a library crate (e.g., `indexer-app`), leaving `openlore-indexer` (self-hosted CLI/daemon) and `openlore-indexer-lambda` (AWS Lambda) as thin sibling composition roots.

### Finding 7: Unjustified crate-wide `#![allow(dead_code)]` across 8 production crates and 40+ stale `SCAFFOLD: true` comments
- **Severity:** MEDIUM
- **Confidence:** 9/10
- **Dimension:** Maintainability
- **Location:** crates/ports/src/lib.rs:16
- **Description:** Eight production crate roots/modules disable Rust's `dead_code` lint globally with `#![allow(dead_code)]` and no justification comment, left over from initial RED-baseline scaffolding. Alongside this, 40+ stale `SCAFFOLD: true` and "`todo!()` stub" doc comments remain in files whose implementations are already live.
- **Evidence:** Unjustified crate/module-wide `#![allow(dead_code)]` appears in `crates/ports/src/lib.rs:16`, `crates/cli/src/lib.rs:13`, `crates/lexicon/src/lib.rs:15`, `crates/lexicon/src/appview_query.rs:25`, `crates/adapter-duckdb/src/lib.rs:38`, `crates/adapter-index-store/src/lib.rs:30`, `crates/adapter-atproto-ingest/src/lib.rs:27`, and `crates/adapter-system-clock/src/lib.rs:15`. Stale scaffold comments contradicting live code appear in `Cargo.toml:8-9`, `crates/ports/src/lib.rs:12-14`, `crates/cli/src/verbs/peer_remove.rs:28` ("the verb body is a `todo!()` stub" above a live 200-line implementation at line 69), and `crates/adapter-duckdb/src/graph_query.rs:29`.
- **Impact:** Crate-wide `#![allow(dead_code)]` silently hides unused functions, fields, and error variants across core crates (`ports`, `lexicon`, `cli`, `adapter-duckdb`, `adapter-index-store`), while misleading `SCAFFOLD: true` / `todo!()` headers confuse onboarding developers and agents reading the codebase. Verified directly in the cited files.
- **Remediation:** Remove crate-wide `#![allow(dead_code)]` attributes, delete genuinely unused items (or add targeted `#[allow(dead_code)]` with a justifying comment where required), and strip obsolete `SCAFFOLD: true` / `todo!()` comments from implemented modules.

### Finding 8: Duplicated `percent_decode` and `hex_nibble` implementations across 6 crates
- **Severity:** LOW
- **Confidence:** 9/10
- **Dimension:** Maintainability
- **Location:** crates/openlore-labeler/src/http.rs:164
- **Description:** Identical URL query percent-decoding and hex-nibble parsing functions are copy-pasted across multiple HTTP adapters and composition roots—including two identical copies of `hex_nibble` inside the same `openlore-labeler` crate.
- **Evidence:** `percent_decode` is implemented identically in `crates/adapter-xrpc-query-server/src/feed.rs:202-228` and `crates/openlore-labeler/src/http.rs:164-190` (with a third variant `percent_decode_form` at `crates/adapter-http-viewer/src/lib.rs:2076`). `hex_nibble` is duplicated 7 times across `crates/openlore-labeler/src/lib.rs:65`, `crates/openlore-labeler/src/http.rs:192`, `crates/adapter-xrpc-query-server/src/feed.rs:230`, `crates/adapter-atproto-did/src/lib.rs:574`, `crates/adapter-atproto-did/src/peer_resolve.rs:365`, `crates/cli/src/wiring.rs:607`, and `crates/cli/src/verbs/peer_pull.rs:477`.
- **Impact:** Bug fixes or edge-case hardening in percent-decoding (e.g., invalid UTF-8 or `+` handling) must be applied in multiple places. Verified by reading `feed.rs:202-237`, `openlore-labeler/src/http.rs:164-199`, and `openlore-labeler/src/lib.rs:65-72`.
- **Remediation:** Deduplicate `hex_nibble` inside `openlore-labeler` immediately, and consolidate shared URL query parsing / hex decoding into a tiny pure utility module or existing pure dependency (`url` is already in workspace dependencies).

### Finding 9: Inconsistent retrieval verbs and `person`/`account` naming in `crates/ports`
- **Severity:** LOW
- **Confidence:** 8/10
- **Dimension:** Naming
- **Location:** crates/ports/src/lib.rs:597
- **Description:** Port trait retrieval methods mix `get_*` (8 methods), `read_*` (9), `lookup_*` (1), `fetch_*` (1), and bare nouns (`github_accounts`, `github_link`, `pending_suggestions`, `latest_scan`) for analogous read operations. Within `GithubPort` itself, three sibling user-profile reads mix `person` and `account` (`read_person`, `read_account`, `read_person_by_id`) even though `read_account` and `read_person_by_id` both return `GithubAccountProfile`.
- **Evidence:** `crates/ports/src/lib.rs:597-611` defines `read_person(&self, user: &str) -> Result<PersonProfile, GithubError>`, `read_account(&self, login: &str) -> Result<GithubAccountProfile, GithubError>`, and `read_person_by_id(&self, user_id: u64) -> Result<GithubAccountProfile, GithubError>`. Across `crates/ports/src/`, single-record lookups use `get_by_cid`, `get_record`, `get_peer_claim_by_cid`, `read_signed_claim`, and `lookup_subscription`.
- **Impact:** Minor discoverability friction when implementing or consuming port traits; readers must check return types to distinguish `read_person` (`PersonProfile`) from `read_person_by_id` (`GithubAccountProfile`). Verified in `crates/ports/src/lib.rs` and `crates/ports/src/review.rs`.
- **Remediation:** Rename `read_person_by_id` to `read_account_by_id` (matching its `GithubAccountProfile` return type and sibling `read_account`) and document a single port-trait verb convention (`read_`/`list_`/`query_`/`write_`) in `CODING_STANDARDS.md`.

### Coupling (6/10)
- **Evidence:** 32 Rust crates (0 runtime cycles) and 3 `atproto/` TS modules (0 cycles); `ports` fan-in = 28/31 (90.3%) at `crates/ports/src/lib.rs:40`; thread-local side channel at `crates/adapter-github/src/lib.rs:89` and `Mutex` side channels at `crates/ports/src/lib.rs:644-656`.
- **Issues found:** `ports` acts as a multi-context 90.3% fan-in hub; `adapter-github` uses a thread-local side channel bypassed directly by CLI verbs plus two `Mutex`-backed temporal-coupling methods on `GithubPort`; `openlore-indexer-lambda` depends on `openlore-indexer`.
- **Recommendations:** Split bounded-context ports (starting with `review-ports`), return auth/rate-budget/resolved-account metadata explicitly in `GithubPort` return types, and extract a shared `indexer-app` crate.

### Cohesion (6/10)
- **Evidence:** Pure domain crates (`claim-domain`, `scoring`, `appview-domain`, `viewer-domain`, `publish-domain`, `labeler-domain`, `review-domain`) and `atproto/src/` (3 files, max 182 lines) are tightly focused; `xtask/src/check_arch.rs` (7,683 lines), `crates/cli/src/lib.rs:521` (`dispatch`, 510 lines), `crates/ports/src/review.rs` (1,103 lines), and `crates/openlore-review-app/src/routes/review.rs` (1,028 lines) accumulate many concerns.
- **Issues found:** Monolithic architecture-checker file with 3 separate literal collectors; 510-line CLI dispatcher; duplicated `percent_decode` and `hex_nibble` across 6 crates.
- **Recommendations:** Modularize `xtask/src/check_arch.rs` by rule family and break `cli::dispatch` into per-command-group dispatchers.

### Layering (8/10)
- **Evidence:** Zero I/O crates in all 10 pure-core crates (`claim-domain`, `lexicon`, `ports`, `scoring`, `scraper-domain`, `appview-domain`, `viewer-domain`, `publish-domain`, `review-domain`, `labeler-domain`); 5 composition roots isolate capabilities by dependency absence (`xtask/src/check_arch.rs:961`). Minor leaks at `crates/cli/src/verbs/scrape_github.rs:171`, `crates/ports/src/duckdb_caps.rs:11`, and `crates/claim-domain/Cargo.toml:41`.
- **Issues found:** Direct `adapter_github::take_last_auth_report()` calls from CLI verbs; `DuckDbCap` in `ports`; `proptest` in pure-core runtime `[dependencies]`.
- **Recommendations:** Remove the thread-local bypass, move `DuckDbCap` out of `ports`, and feature-gate `proptest`.

### Modularity (7/10)
- **Evidence:** Shallow directory nesting (<= 4 levels), strong crate boundaries, transport-free HTTP dispatchers (`adapter-xrpc-query-server/src/dispatch.rs:73`, `openlore-labeler/src/http.rs:78`), and full fake support in `crates/test-support/`. Deductions at `crates/ports/src/lib.rs:671-672`, `crates/openlore-indexer/src/lib.rs:11-22`, and `crates/openlore-indexer-lambda/Cargo.toml:29`.
- **Issues found:** Wide `ports` root with wholesale `claim_domain`/`lexicon` re-exports; `openlore-indexer-lambda` reaching into 8 `pub mod` internals of sibling composition root `openlore-indexer`.
- **Recommendations:** Extract `indexer-app` with a narrow public facade and drop transitive re-exports from `ports`.

### Naming (7/10)
- **Evidence:** Ubiquitous domain terminology is consistent and truthful across crates and ADRs; inconsistencies at `crates/ports/src/lib.rs:597-611` (`read_person`, `read_account`, `read_person_by_id`) and mixed retrieval prefixes (`get_`, `read_`, `lookup_`, `fetch_`, bare nouns) across `crates/ports/src/`.
- **Issues found:** Mixed retrieval verbs and `person`/`account` drift on `GithubPort`.
- **Recommendations:** Rename `read_person_by_id` to `read_account_by_id` and standardize port read verbs.

### API Design (6/10)
- **Evidence:** Strong typed contracts (`thiserror` enums, `ProbeOutcome`, `XrpcErrorDto` on feed/labeler, fail-closed auth in `atproto/src/index.ts:39-85`). Divergence at `crates/adapter-xrpc-query-server/src/dispatch.rs:152-199` vs `crates/adapter-xrpc-query-server/src/feed.rs:239-260` and `crates/openlore-labeler/src/http.rs:90-116`. Also `openlore-labeler/src/http.rs:43-54` returns `404 NotFound` rather than `405 Method Not Allowed` for non-GET methods on valid routes.
- **Issues found:** Incompatible error shapes (plain text + snake_case JSON without `message` vs PascalCase `XrpcErrorDto` JSON) across sibling XRPC endpoints in the same crate; hidden call-order contract on `GithubPort::resolved_account`.
- **Recommendations:** Unify all XRPC endpoints onto `XrpcErrorDto` JSON responses and eliminate side-channel call-order contracts on `GithubPort`.

### Maintainability (6/10)
- **Evidence:** Zero `TODO`/`FIXME`/`HACK`/`todo!`/`unimplemented!` in production crates, 90+ ADRs under `docs/adrs/`, automated architecture checks, and extensive acceptance/property tests. Debt at `xtask/src/check_arch.rs:1` (7,683 lines), `crates/cli/src/lib.rs:521` (510 lines), `crates/adapter-duckdb/src/store_read.rs:316` (131 lines, depth 6), 8 crates with `#![allow(dead_code)]`, 40+ stale `SCAFFOLD: true` comments, and duplicated `percent_decode`/`hex_nibble`.
- **Issues found:** Long orchestration functions, unjustified crate-wide `dead_code` suppressions, stale scaffold doc comments contradicting live code, and small utility duplication.
- **Recommendations:** Remove crate-wide `#![allow(dead_code)]` and stale `SCAFFOLD: true` comments, modularize `check_arch.rs` and `cli::dispatch`, and feature-gate `proptest`.

## Top Action Items (by impact)

1. [HIGH] Unify `/xrpc/org.openlore.appview.searchClaims` error responses onto `XrpcErrorDto` JSON matching sibling XRPC endpoints -- crates/adapter-xrpc-query-server/src/dispatch.rs:152 (API Design)
2. [HIGH] Replace `adapter-github`'s `LAST_AUTH_REPORT` thread-local and `GithubPort`'s `resolved_account`/`last_rate_budget` side channels with explicit return fields -- crates/adapter-github/src/lib.rs:89 (Coupling)
3. [HIGH] Split `crates/ports` by bounded context (extract `review-ports`, move `DuckDbCap` out of `ports`, remove wholesale `claim_domain`/`lexicon` re-exports) -- crates/ports/src/lib.rs:40 (Coupling)
4. [MEDIUM] Feature-gate `proptest` (and test-only `ed25519-dalek` in `appview-domain`) out of pure-core runtime `[dependencies]` -- crates/claim-domain/Cargo.toml:41 (Layering)
5. [MEDIUM] Split `xtask/src/check_arch.rs` (7,683 lines) into rule modules, decompose `cli::dispatch` (510 lines), and remove unjustified crate-wide `#![allow(dead_code)]` and stale `SCAFFOLD: true` markers -- xtask/src/check_arch.rs:1 (Maintainability)

## Reference

Based on [Fundamentals of Software Architecture](https://jeffbailey.us/blog/2025/10/19/fundamentals-of-software-architecture/), [Fundamentals of Software Design](https://jeffbailey.us/blog/2025/11/05/fundamentals-of-software-design/), [Fundamentals of API Design and Contracts](https://jeffbailey.us/blog/2026/01/16/fundamentals-of-api-design-and-contracts/), and guidance from https://jeffbailey.us/categories/fundamentals/
