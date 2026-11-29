# Maintainability & Understandability Fitness Review

**Target:** `/Users/jeffbailey/Projects/foss/leading/openlore` (whole repository); Rust (primary), TypeScript, JavaScript, Python; 558 source files, 267,974 non-blank LOC (includes vendored `htmx.min.js` copies served at runtime); excluded: `target/`, docs/markdown, JSON/CSV/SQL/Terraform/shell assets, 2 generated files skipped by `metrics.py`.
Config: fitness-config.toml
Effective weights: architecture=14 security=14 algorithms=10 data=10 performance=10 reliability=10 testing=10 accessibility=8 process=8 maintainability=6

## Summary

Overall fitness score: 5.0 / 10 (mean of Structural Complexity, Understandability, Technical Debt Indicators, Coupling and Dependency Depth, Code Smell Density) — Needs Attention

| Dimension | Score | Key Finding |
|-----------|-------|-------------|
| Structural Complexity | 3/10 | Multiple Severe production functions (`dispatch` 510 LOC, `claim_counter::run` 188 LOC, `claim_add::run` 184 LOC, `get_claim` 131 LOC / CC 26, `parse_rfc3339_utc_ms` CC 35) and extreme monolithic files (`tests/acceptance/support/mod.rs` 18,661 LOC, `xtask/src/check_arch.rs` 7,126 LOC). |
| Understandability | 6/10 | Strong domain naming and ADR rationale throughout, offset by stale scaffold header comments contradicting shipped code and oversized monolithic test-support, CLI dispatch, and architecture-check files. |
| Technical Debt Indicators | 5/10 | Zero TODO/FIXME/HACK markers, but 14 crate/module-wide `#![allow(dead_code)]` blanket suppressions in production crates, 106 acceptance-test `unused_imports` suppressions, duplicated CLI sign/publish and DuckDB query blocks, and two divergent vendored `htmx.min.js` copies. |
| Coupling and Dependency Depth | 6/10 | Zero cycles and strict hexagonal layering enforced by `xtask check-arch`, but `crates/ports` acts as a god-interface hub imported by 28/31 workspace crates (90.3% fan-in). |
| Code Smell Density | 5/10 | ~2.3 verified smells per 1,000 non-blank LOC (3.4 raw before discounting doc-comment false positives), with 5 impl blocks over the 500 LOC Finding threshold (`StoreReadPort` 753 LOC, `StoragePort` 570 LOC) and an 18,661-LOC test-support god module. |

## Detailed Findings

### Finding 1: Monolithic Acceptance Test Support Module (18,661 Non-Blank LOC) and Wildcard Imports
- **Severity:** HIGH
- **Confidence:** 10/10
- **Dimension:** Structural Complexity
- **Location:** tests/acceptance/support/mod.rs:7611
- **Description:** `tests/acceptance/support/mod.rs` has grown to 18,661 non-blank LOC (19,682 physical lines) exposing 466 top-level `pub` items (338 functions, 78 constants, 35 structs). Because ~90 acceptance test files pull it in via `mod support; #[allow(unused_imports)] use support::*;`, it also causes 106 `#[allow(unused_imports)]` suppressions and houses Severe functions such as `start_inner_with_env` (222 LOC, 11 parameters, CC 21) and `ViewerServer` (535 LOC).
- **Evidence:** `tests/acceptance/support/mod.rs` measures 18,661 non-blank LOC (9.3× the 2,000 LOC Severe file threshold); `start_inner_with_env` at `tests/acceptance/support/mod.rs:7611` takes 11 parameters (> 8 Severe) and spans 222 LOC; `tests/acceptance/owner_only_signing.rs:41` exemplifies the 4-line wildcard `#[allow(unused_imports)] use support::*;` boilerplate repeated across acceptance tests.
- **Impact:** Slow incremental test compilation (every acceptance binary compiles `mod support`), high cognitive load when finding or modifying helpers, and accidental name collisions masked by wildcard imports.
- **Remediation:** Move shared acceptance harnesses into a dedicated workspace dev-crate (extending `crates/test-support`) split by bounded context (`cli_harness`, `viewer_server`, `federation_fixtures`, `scoring_fixtures`), replace wildcard `use support::*;` with explicit imports, and replace the 11 parameters of `start_inner_with_env` with a `ViewerServerConfig` builder struct.

### Finding 2: Monolithic 510-LOC CLI `dispatch` Function with Repetitive Verb Boilerplate
- **Severity:** HIGH
- **Confidence:** 10/10
- **Dimension:** Structural Complexity
- **Location:** crates/cli/src/lib.rs:521
- **Description:** `dispatch` spans 510 LOC (lines 521–1030), over 5× the 100 LOC Severe threshold. It handles offline commands (`ui`, `key`, `philosophy list`, `philosophy show`) with early `if let` branches, then runs a 400-line `match cli.command` where ~25 verb arms repeat the exact same `match verbs::*::run(...) { Ok(outcome) => { print!("{}", outcome.stdout); outcome.exit_code } Err(err) => { eprintln!("openlore ...: {err:#}"); 1 } }` pattern, ending with an `unreachable!()` arm for the already-handled offline commands.
- **Evidence:** `crates/cli/src/lib.rs:521-1030` (510 LOC, nesting 5); e.g. `crates/cli/src/lib.rs:614-632`, `crates/cli/src/lib.rs:633-650`, and `crates/cli/src/lib.rs:970-992` duplicate the same outcome-printing and error-formatting match; `crates/cli/src/lib.rs:1023-1028` requires an `unreachable!()` guard because offline commands were peeled off earlier.
- **Impact:** Every new CLI subcommand adds ~15–20 lines to an already 510-line function and risks drifting error formatting or forgetting an early-dispatch guard.
- **Remediation:** Extract a generic helper `fn finish_verb(label: &str, result: anyhow::Result<VerbOutcome>) -> i32` (or implement a shared `VerbOutcome` trait/struct) and split offline command routing into `fn try_dispatch_offline(paths: &OpenLorePaths, cmd: &Command) -> Option<i32>`, reducing `dispatch` to ~60 lines.

### Finding 3: Monolithic 7,126-LOC Architecture Checker (`xtask/src/check_arch.rs`)
- **Severity:** HIGH
- **Confidence:** 10/10
- **Dimension:** Structural Complexity
- **Location:** xtask/src/check_arch.rs:4922
- **Description:** `xtask/src/check_arch.rs` packs 7,126 non-blank LOC (4,648 production LOC + 2,478 inline test LOC) into a single file. `run()` sequentially invokes 37 `scan_*` functions and manually extends `rendered` 37 times.
- **Evidence:** `xtask/src/check_arch.rs` measures 7,126 non-blank LOC (3.5× the 2,000 LOC Severe file threshold); `xtask/src/check_arch.rs:4922-5022` lists 37 manual `let *_findings = scan_*(&workspace_root)?;` calls followed by 37 manual `rendered.extend(...)` calls.
- **Impact:** Adding or modifying an architectural invariant requires navigating a 7,683-line file and wiring the new scanner in two separate places in `run()`, increasing merge conflicts and review friction.
- **Remediation:** Split `xtask/src/check_arch.rs` into a `xtask/src/check_arch/` directory grouped by domain (`dep_graph.rs`, `sql_guards.rs`, `indexer_rules.rs`, `review_app_rules.rs`, `signing_rules.rs`) and register scanners in a declarative slice `&[fn(&Path) -> Result<Vec<String>>]` iterated by `run()`.

### Finding 4: Crate-Wide Blanket `#![allow(dead_code)]` Suppressions Across 14 Production Crates
- **Severity:** HIGH
- **Confidence:** 10/10
- **Dimension:** Technical Debt Indicators
- **Location:** crates/appview-domain/src/lib.rs:41
- **Description:** Fourteen production crates carry crate-wide or module-wide `#![allow(dead_code)]` attributes (plus 7 files in `crates/test-support` and 18+ in `tests/`, totaling 42 file/crate-wide `#![allow(...)]` directives). Most have no justification comment or carry stale scaffold comments ("scaffolds; usage lands in subsequent DELIVER steps") long after the features shipped.
- **Evidence:** Production crate-wide suppressions include `crates/appview-domain/src/lib.rs:41`, `crates/claim-domain/src/lib.rs:16`, `crates/cli/src/lib.rs:13`, `crates/ports/src/lib.rs:16`, `crates/lexicon/src/lib.rs:15`, `crates/adapter-duckdb/src/lib.rs:38`, `crates/adapter-index-store/src/lib.rs:30`, `crates/adapter-atproto-did/src/lib.rs:65`, `crates/adapter-atproto-ingest/src/lib.rs:27`, `crates/adapter-atproto-pds/src/lib.rs:66`, `crates/adapter-github/src/lib.rs:41`, `crates/adapter-system-clock/src/lib.rs:15`, and `crates/openlore-indexer/src/run.rs:23`.
- **Impact:** Completely disables the Rust compiler's dead-code diagnostics across nearly half of the workspace, allowing unused helpers, obsolete structs, and orphaned scaffold seams to accumulate silently.
- **Remediation:** Remove `#![allow(dead_code)]` from each production crate one at a time, delete genuinely unused code, and place targeted `#[allow(dead_code)]` with a concrete reason only on intentional probe/test seams.

### Finding 5: Duplicated Sign-Persist-Publish Workflow Across Long CLI Verb Functions
- **Severity:** HIGH
- **Confidence:** 9/10
- **Dimension:** Technical Debt Indicators
- **Location:** crates/cli/src/verbs/claim_counter.rs:74
- **Description:** Three CLI signing verbs exceed the 100 LOC Severe function threshold (`claim_counter::run` 188 LOC / CC 22, `claim_add::run` 184 LOC, `sign_batch::sign_candidate_via_slice01` 159 LOC / CC 24) and duplicate the same ~65-line sign → persist → publish-prompt → publish-and-render sequence.
- **Evidence:** `crates/cli/src/verbs/claim_add.rs:194-276` and `crates/cli/src/verbs/claim_counter.rs:188-255` repeat identical `sign_permitted`, `writeln!("Computing claim CID ...")`, `wiring.storage.write_signed_claim`, `claims_dir().join(...)`, `prompt_line` for `y/Y/yes/YES`, `drop(stdout); drop(stdin)`, and `claim_publish::publish_signed_claim` success/error rendering; `crates/cli/src/verbs/sign_batch.rs:283-441` follows the same flow.
- **Impact:** Any change to the ADR-003 two-prompt signing/publishing UX, error exit codes, or local artifact confirmation format must be applied in three separate places and risks silent divergence.
- **Remediation:** Extract a shared helper `crates/cli/src/verbs/sign_flow.rs::sign_persist_and_maybe_publish(wiring, permit, unsigned, publish_prompt, stdin, stdout)` and have `claim_add`, `claim_counter`, and `sign_batch` delegate to it.

### Finding 6: Oversized `DuckDb` Port Implementations and Duplicated Claim Query in `get_claim`
- **Severity:** HIGH
- **Confidence:** 9/10
- **Dimension:** Code Smell Density
- **Location:** crates/adapter-duckdb/src/store_read.rs:316
- **Description:** `impl StoreReadPort` (`crates/adapter-duckdb/src/store_read.rs:251`, 753 LOC) and `impl StoragePort` (`crates/adapter-duckdb/src/lib.rs:400`, 570 LOC) both exceed the 500 LOC class/impl Finding threshold. Inside `StoreReadPort`, `get_claim` spans 131 LOC (Severe > 100) with CC 26 (Severe > 25) and duplicates the exact 7-column `SELECT` and row-decoding block for `claims` and `peer_claims`. Similarly, `store_peer_claim` at `crates/adapter-duckdb/src/peer_storage.rs:72` spans 134 LOC with 7 parameters (> 5 Finding).
- **Evidence:** `crates/adapter-duckdb/src/store_read.rs:321-351` and `crates/adapter-duckdb/src/store_read.rs:365-403` execute identical 7-column queries and tuple decoders differing only in table name (`claims` vs `peer_claims`). `crates/adapter-duckdb/src/peer_storage.rs:72-80` takes 7 parameters (`&self`, `peer_did`, `unsigned`, `cid`, `artifact`, `fetched_from_pds`, `fetched_at`).
- **Impact:** Schema additions to claim rows require editing duplicated SQL and positional column indices in multiple places inside a 753-line impl block.
- **Remediation:** Extract a shared helper `fetch_claim_row(conn, table, cid)` (decoding into a named struct rather than a 7-tuple), split `StoreReadPort` read queries into domain submodules (own claims, peer claims, counter threads), and group `store_peer_claim` inputs into a `PeerClaimWrite<'_>` parameter struct.

### Finding 7: Monolithic `crates/ports` God-Interface Crate (90.3% Fan-In)
- **Severity:** MEDIUM
- **Confidence:** 9/10
- **Dimension:** Coupling and Dependency Depth
- **Location:** crates/ports/src/lib.rs:16
- **Description:** `crates/ports` is imported in `[dependencies]` by 28 of the other 31 workspace crates (90.3% fan-in, exceeding the 70% god-module threshold). It aggregates 26 files (5,744 non-blank LOC) across five distinct composition roots (`cli`, `openlore-indexer`, `openlore-indexer-lambda`, `openlore-review-app`, `openlore-labeler`), including `crates/ports/src/review.rs` (976 LOC) used only by the hosted review app.
- **Evidence:** Workspace Cargo dependency graph shows `ports` has runtime fan-in 28/31 (90.3%); `crates/ports/src/` contains 26 modules totaling 5,744 non-blank LOC spanning unrelated subsystems (`review.rs` 976 LOC, `store_read.rs` 550 LOC, `github.rs` 503 LOC, `graph.rs` 439 LOC, `index_object.rs` 149 LOC, `labeler.rs` 13 LOC).
- **Impact:** Modifying a port trait for one composition root (e.g., adding a method in `review.rs` or `index_object.rs`) invalidates the compilation cache for 28 crates across the entire workspace.
- **Remediation:** Split subsystem-specific ports out of `crates/ports` (starting with `review-ports` for `review.rs` and `indexer-ports` for `index_store.rs`/`index_object.rs`/`feed_index.rs`), keeping `crates/ports` focused on core claim/identity/clock traits.

### Finding 8: Hand-Rolled High-Complexity RFC3339 Parser Despite Workspace `chrono` Dependency
- **Severity:** MEDIUM
- **Confidence:** 9/10
- **Dimension:** Structural Complexity
- **Location:** crates/adapter-atproto-ingest/src/lib.rs:444
- **Description:** `parse_rfc3339_utc_ms` (70 LOC, CC 35 — Severe > 25) and `days_from_civil` manually parse RFC3339 byte offsets, fractional milliseconds, timezone offsets, and civil-date arithmetic, even though `chrono` is already pinned in `Cargo.toml:86` (`[workspace.dependencies]`).
- **Evidence:** `crates/adapter-atproto-ingest/src/lib.rs:444-520` implements manual byte-index checks (`bytes[4] != b'-'`, etc.), fractional digit weighting, timezone sign parsing, and Howard Hinnant's calendar formula, while `Cargo.toml:86` already provides `chrono = { version = "0.4", ... }`.
- **Impact:** High branch density (CC 35) in custom date/time parsing increases edge-case bug risk (e.g., leap-year day validation allows `2026-02-31` because `day` is only checked against `1..=31` at line 463).
- **Remediation:** Depend on `chrono = { workspace = true }` in `crates/adapter-atproto-ingest/Cargo.toml` and replace `parse_rfc3339_utc_ms` + `days_from_civil` with `chrono::DateTime::parse_from_rfc3339(raw.trim()).ok().map(|dt| dt.timestamp_millis())`.

### Finding 9: Two Divergent Vendored Copies of `htmx.min.js`
- **Severity:** MEDIUM
- **Confidence:** 10/10
- **Dimension:** Technical Debt Indicators
- **Location:** crates/review-domain/src/views/htmx.min.js:1
- **Description:** The repository vendors two different minified builds of `htmx.min.js` in two separate crates (`crates/adapter-http-viewer/assets/htmx.min.js` at 50,917 bytes, version 2.0.4, SHA-256 `e209dda5...`; and `crates/review-domain/src/views/htmx.min.js` at 36,716 bytes, SHA-256 `e484d917...`).
- **Evidence:** `crates/adapter-http-viewer/assets/htmx.min.js:1` (50,917 bytes, `version:"2.0.4"`) and `crates/review-domain/src/views/htmx.min.js:1` (36,716 bytes) have different sizes and SHA-256 checksums.
- **Impact:** Security patches or version upgrades to HTMX must be applied in two locations, and the local viewer and hosted review app run different HTMX builds.
- **Remediation:** Standardize on one pinned `htmx.min.js` version (or share a single asset crate/constant) and verify both surfaces against the same checksum.

### Finding 10: Redundant 23-Variant Same-Origin Guard Duplication in Review App Router
- **Severity:** MEDIUM
- **Confidence:** 9/10
- **Dimension:** Structural Complexity
- **Location:** crates/openlore-review-app/src/routes/signin.rs:109
- **Description:** `handle` (76 LOC, CC 24 — over Finding threshold > 15) duplicates all 23 state-changing `PageRoute` variants twice: once with `if same_origin => ...` guards (lines 112–142) and a second time in a 23-variant `|` fallback arm returning `forbidden()` (lines 143–165).
- **Evidence:** `crates/openlore-review-app/src/routes/signin.rs:111-165` repeats every POST `PageRoute` variant verbatim to enforce `same_origin`.
- **Impact:** Adding a new POST route requires updating two separate match lists in `handle`; omitting the variant from the guard or fallback silently breaks or duplicates CSRF origin enforcement.
- **Remediation:** Add `fn requires_same_origin(self) -> bool` on `PageRoute`, return `forbidden()` early with `if route.requires_same_origin() && !same_origin { return forbidden(); }`, and collapse `handle` to a single flat `match route`.

### Finding 11: Stale Scaffold Comments Contradicting Shipped Production Code
- **Severity:** LOW
- **Confidence:** 9/10
- **Dimension:** Understandability
- **Location:** Cargo.toml:8
- **Description:** Several top-level files retain early RED-baseline scaffold comments claiming crates only contain panic-stubs or that live paths will land in future steps, contradicting the implemented codebase.
- **Evidence:** `Cargo.toml:8-9` ("RED-baseline scaffold (step 01-01): every crate exposes panic-stubs"); `crates/appview-domain/src/lib.rs:39-41` (`// SCAFFOLD: true`, `// scaffolds; usage lands in subsequent DELIVER steps`); `crates/claim-domain/src/lib.rs:16` (`// scaffolds; usage lands in subsequent DELIVER steps`); `crates/adapter-github/src/lib.rs:41` (`// ... live paths land Phase 03/04`); `crates/openlore-indexer/src/run.rs:23` (`// some scaffold seams (serve/stats) land in Phase 03/04`).
- **Impact:** Misleads new contributors and automated agents reading crate headers into thinking shipped modules are still unimplemented stubs.
- **Remediation:** Remove obsolete `SCAFFOLD: true` and `step 01-01` / `Phase 03/04` comments from `Cargo.toml` and crate roots when cleaning up `#![allow(dead_code)]`.

### Structural Complexity (3/10)
- Evidence: `crates/cli/src/lib.rs:521` (`dispatch`, 510 LOC), `crates/cli/src/verbs/claim_counter.rs:74` (188 LOC, CC 22), `crates/cli/src/verbs/claim_add.rs:99` (184 LOC), `crates/cli/src/verbs/sign_batch.rs:283` (159 LOC, CC 24), `crates/adapter-duckdb/src/store_read.rs:316` (`get_claim`, 131 LOC, CC 26), `crates/adapter-duckdb/src/peer_storage.rs:72` (`store_peer_claim`, 134 LOC, 7 params), `crates/adapter-atproto-ingest/src/lib.rs:444` (`parse_rfc3339_utc_ms`, CC 35), `tests/acceptance/support/mod.rs:7611` (`start_inner_with_env`, 222 LOC, 11 params; file 18,661 non-blank LOC), `xtask/src/check_arch.rs:4922` (file 7,126 non-blank LOC).
- Issues found: While ~94% of the 10,186 functions are <= 50 LOC, multiple production functions exceed Severe LOC (> 100) and CC (> 25) thresholds, and 49 files exceed 1,000 non-blank LOC (several > 2,000 Severe). Note that three `metrics.py` extremes were confirmed as brace-parser false positives by reading: `xtask/tests/scale_to_zero_ci.rs:586` is 140 LOC (not 2,338 — raw HCL strings with `${...}` skewed brace counting), `crates/review-domain/src/views/repos.rs:368` `choose_form` has real control-flow nesting 2 (not 8 — `maud::html!` tag braces), and `xtask/src/check_arch.rs:4922` `run` has real branching CC 2 (not 41 — 39 linear `?` operators).
- Recommendations: Refactor `cli::dispatch`, extract the shared CLI sign/publish helper, replace `parse_rfc3339_utc_ms` with `chrono`, and split `tests/acceptance/support/mod.rs` and `xtask/src/check_arch.rs`.

### Understandability (6/10)
- Evidence: Strong domain naming and ADR/invariant comments across `crates/claim-domain/`, `crates/scoring/`, `crates/cli/src/verbs/`, and `crates/review-domain/src/views/handle.js:1-105`; stale scaffold headers at `Cargo.toml:8-9`, `crates/appview-domain/src/lib.rs:39-41`, `crates/claim-domain/src/lib.rs:16`, `crates/adapter-github/src/lib.rs:41`, `crates/openlore-indexer/src/run.rs:23`.
- Issues found: Core domain modules read cleanly with clear "why" comments, but stale scaffold headers contradict shipped code, and monolithic files (`tests/acceptance/support/mod.rs`, `xtask/src/check_arch.rs`, `crates/cli/src/lib.rs:521`) impede navigation.
- Recommendations: Remove stale scaffold comments during `#![allow(dead_code)]` cleanup and decompose monolithic files into focused modules.

### Technical Debt Indicators (5/10)
- Evidence: 0 untracked TODO/FIXME/HACK/XXX markers; 14 production crate-wide `#![allow(dead_code)]` directives (`crates/appview-domain/src/lib.rs:41`, `crates/cli/src/lib.rs:13`, etc.); 115 item-level `#[allow(...)]` suppressions (106 in `tests/acceptance/*.rs` from wildcard `use support::*;`); duplicated sign/publish logic (`crates/cli/src/verbs/claim_add.rs:194-276` vs `crates/cli/src/verbs/claim_counter.rs:188-255`); duplicated SQL row decode (`crates/adapter-duckdb/src/store_read.rs:321-403`); two divergent vendored `htmx.min.js` files (`crates/adapter-http-viewer/assets/htmx.min.js:1` vs `crates/review-domain/src/views/htmx.min.js:1`).
- Issues found: Blanket dead-code suppressions, repeated CLI/SQL blocks, and divergent vendored HTMX assets accumulate silent maintenance drag despite zero TODO/FIXME markers.
- Recommendations: Eliminate crate-wide `#![allow(dead_code)]`, deduplicate the CLI sign/publish flow and DuckDB claim query, and unify vendored `htmx.min.js`.

### Coupling and Dependency Depth (6/10)
- Evidence: Cargo runtime `[dependencies]` graph across 32 workspace crates shows 0 cycles and strict hexagonal boundaries enforced by `xtask/src/check_arch.rs`, but `crates/ports` has runtime fan-in 28/31 (90.3%) across 26 files / 5,744 non-blank LOC (`crates/ports/src/review.rs` alone is 976 LOC). `atproto/` TypeScript graph (`index.ts` -> `instance.ts` -> `card.ts`) has 0 cycles and clean linear depth.
- Issues found: `crates/ports` exceeds the 70% god-module fan-in threshold by bundling port traits for five separate composition roots into a single shared crate.
- Recommendations: Split composition-root-specific port traits (`review.rs`, indexer/Lambda ports) into dedicated port crates so changes localize to the relevant service.

### Code Smell Density (5/10)
- Evidence: `metrics.py` reports 917 raw smells (3.4 per 1,000 non-blank LOC: 618 long functions, 5 large impl blocks, 294 heuristic commented-out blocks). Spot-checking (`crates/scraper-domain/src/people/mod.rs:5`) shows the commented-out heuristic matches Rust `//!` doc-comment lists; excluding those leaves ~623 verified smells (~2.3 per 1,000 non-blank LOC), including 5 impl blocks over 500 LOC (`crates/adapter-duckdb/src/store_read.rs:251` `StoreReadPort` at 753 LOC, `crates/test-support/src/fake_github.rs:481` `FakeGithub` at 691 LOC, `crates/adapter-duckdb/src/lib.rs:400` `StoragePort` at 570 LOC, `crates/test-support/src/fake_github_accounts.rs:448` `FakeGithubAccounts` at 542 LOC, `tests/acceptance/support/mod.rs:7445` `ViewerServer` at 535 LOC).
- Issues found: God test-support module (`tests/acceptance/support/mod.rs`), oversized DuckDB adapter impls, and duplicated CLI verb workflows.
- Recommendations: Split `tests/acceptance/support/mod.rs` and `StoreReadPort`/`StoragePort`, and extract shared CLI verb and DuckDB row-decoding helpers.

## Action Items (up to 5, by impact)

1. [HIGH] Split `tests/acceptance/support/mod.rs` (18,661 non-blank LOC) into domain-scoped dev-crate modules and replace wildcard `use support::*;` imports -- tests/acceptance/support/mod.rs:7611
2. [HIGH] Remove crate-wide `#![allow(dead_code)]` blanket suppressions across the 14 production crates and delete stale scaffold comments -- crates/appview-domain/src/lib.rs:41
3. [HIGH] Refactor 510-LOC `dispatch` with a shared verb-outcome helper and extract the duplicated sign-persist-publish workflow shared by `claim_add`, `claim_counter`, and `sign_batch` -- crates/cli/src/lib.rs:521
4. [HIGH] Split `xtask/src/check_arch.rs` (7,126 non-blank LOC) into domain submodules and a declarative scanner registry -- xtask/src/check_arch.rs:4922
5. [MEDIUM] Extract `crates/ports/src/review.rs` and indexer-specific ports out of `crates/ports` (90.3% fan-in) and replace hand-rolled `parse_rfc3339_utc_ms` with `chrono` -- crates/ports/src/lib.rs:16

## Metrics Summary

Measured with scripts/metrics.py (ast, brace (approximate)); values marked (read) were verified by reading the code to filter brace-parser artifacts (raw HCL strings, `maud::html!` macros, `?` chains, and `#![allow(...)]` inner attributes). Targets from the rubric's threshold table.

| Metric | Observed | Target / Finding | Status |
|--------|----------|------------------|--------|
| Max LOC per function | 510 (read) (`crates/cli/src/lib.rs:521`; raw tool max 2338 at `xtask/tests/scale_to_zero_ci.rs:586` is 140 LOC on read) | <= 30 / > 50 | Severe (> 100) |
| Max cyclomatic complexity | 35 (read) (`crates/adapter-atproto-ingest/src/lib.rs:444`; raw tool max 41 at `xtask/src/check_arch.rs:4922` is CC 2 excluding `?`) | <= 10 / > 15 | Severe (> 25) |
| Max nesting depth | 6 (read) (`crates/test-support/src/fake_github_accounts.rs:1004`; raw tool max 8 at `crates/review-domain/src/views/repos.rs:368` is nesting 2 inside `maud::html!`) | <= 3 / > 4 | Finding (> 4) |
| Max parameters | 11 (`tests/acceptance/support/mod.rs:7611`; production max 7 at `crates/adapter-duckdb/src/peer_storage.rs:72`) | <= 4 / > 5 | Severe (> 8) |
| Largest class (Rust `impl` block) | 753 (`crates/adapter-duckdb/src/store_read.rs:251`, `StoreReadPort`) | <= 300 / > 500 | Finding (> 500) |
| Largest file (non-blank LOC) | 18,661 (`tests/acceptance/support/mod.rs`; production max 7,126 in `xtask/src/check_arch.rs`, 2,135 in `crates/adapter-index-store/src/lib.rs`) | <= 500 / > 1000 | Severe (> 2000) |
| Untracked TODO/FIXME/HACK | 0 | < 5 / >= 5 | Healthy |
| Lint/type suppressions | 115 item-level `#[allow(...)]` + 42 crate/file-wide `#![allow(...)]` (read) (14 in production crates) | justified / blanket or >= 5 unjustified | Finding (blanket) |

## Reference

Based on [Fundamentals of Maintainability](https://jeffbailey.us/blog/2026/02/22/fundamentals-of-maintainability/) and guidance from https://jeffbailey.us/categories/fundamentals/
