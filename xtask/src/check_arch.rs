//! `cargo xtask check-arch` — enforces hexagonal dependency invariants.
//!
//! Pure core: [`check_workspace`] takes an in-memory [`Workspace`] graph
//! (`name -> direct-deps`) plus the rule set and returns a `Vec<Violation>`.
//! No I/O, no `cargo_metadata` types — that's what makes the inner-TDD
//! unit tests trivial to write with hand-constructed fixtures.
//!
//! Effect shell: [`load_workspace`] shells out to `cargo metadata` (via the
//! `cargo_metadata` crate) and projects it into the pure `Workspace` shape.
//! [`run`] composes the two and renders violations to stderr.
//!
//! Invariants enforced (per `docs/feature/openlore-foundation/design/
//! component-boundaries.md` §Cross-component invariants, ADR-009 D-11):
//!
//! 1. `claim-domain` MUST NOT transitively depend on any banned I/O crate
//!    (`tokio`, `reqwest`, `duckdb`, `keyring`, any `atrium-*`).
//! 2. `lexicon` — same ban list. `scraper-domain` (slice-02 pure derivation,
//!    WD-56/WD-65) — same ban list; its only non-`ports` dep is the pure
//!    `serde_yaml_ng` parser (allowlisted). `scoring` (slice-04 pure
//!    closed-form weight, WD-71/WD-82/ADR-022) — same ban list; its only
//!    non-pure-core deps are `ports` + `claim-domain` + pure `chrono`/`serde`.
//!    `appview-domain` (slice-05 pure ingest-gate + anti-merging search,
//!    WD-103/WD-104/ADR-026/I-AV-1/I-AV-2) — same ban list; its only
//!    non-pure-core deps are `claim-domain` + pure `chrono`/`serde`.
//!    `publish-domain` (serverless-philosophy-federation pure publish core,
//!    ADR-062) — same ban list; its only deps are `claim-domain` + `lexicon`
//!    + `ports` + pure `serde_json`.
//! 3. `ports` MAY depend on `async-trait` (the `PdsPort` trait is
//!    inherently async per ADR-004) but MUST NOT depend on a tokio
//!    runtime or any other I/O crate.
//! 4. No `adapter-*` crate transitively depends on another `adapter-*`.
//! 5. Only the `cli` crate depends on `adapter-*` crates. (`xtask` and
//!    `openlore-test-support` are first-party tooling, not shipped — they
//!    are exempt by name.)
//! 6. The `atproto/` Worker's npm tree (`package.json` + `package-lock.json`)
//!    MUST NOT contain any `@ipld/*`, `multiformats` or `cbor*` package — it
//!    is an opaque byte store; Rust `claim-domain` is the sole canonicalizer
//!    (ADR-062 §1/§2; [`classify_atproto_npm_manifest`]).
//! 7. `publish_write_capability_isolated`: only the `openlore publish` verb
//!    (and the wiring it calls) may reference the write-capable `PublishPort`
//!    (`publish_port_for`, `for_owner`, `dyn PublishPort`); every other verb
//!    and read path uses the read-only `InstanceReadPort` (ADR-062 §6, D-7;
//!    [`classify_publish_write_capability`]). The cross-instance `peer pull`
//!    (US-SF-006) is held tighter still: it may reach a peer's instance ONLY
//!    through `wiring::instance_reader_for` — it names no instance write
//!    method and never constructs the HTTP adapter itself.
//! 8. `contribution_links_append_only`: no production SQL literal in
//!    `adapter-duckdb` deletes, drops, truncates or bare-`UPDATE`s the
//!    `contribution_links` table — only the snapshot upsert's `DO UPDATE`
//!    arm may refresh a row (DDD-5 / DDD-16;
//!    [`classify_contribution_links_literal`]).
//! 9. `adapter_github_holds_no_storage_port`: `adapter-github` names no
//!    storage / identity / publish port (DDD-16 / I-SCR-1;
//!    [`classify_adapter_github_port_reference`]).
//! 10. `aws_sdk_only_in_lambda_edge`: only `openlore-indexer-lambda` and
//!     `adapter-s3-index-object` may reach `aws-*` or `lambda_*` crates, dev edges
//!     included (D-STZ-3 / ADR-023; [`check_aws_sdk_only_in_lambda_edge`]).
//! 11. `indexer_holds_no_signing_or_local_store` and
//!     `indexer_lambda_holds_no_signing_or_local_store` also read each root's
//!     production code: no signing capability is named, and a verify-only
//!     construction is (D-STZ-50; [`scan_indexer_family_holds_no_signing`]).
//! 12. `lambda_no_publish_is_read_only`: the no-publish arm names the read port
//!     and no write capability (D-STZ-44; [`scan_lambda_no_publish_is_read_only`]).

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::{Path, PathBuf};

use syn::visit::Visit;

/// Banned I/O crates the pure core (claim-domain / lexicon / ports)
/// MUST NOT pull in transitively. `atrium-*` is matched by prefix.
const BANNED_IO_CRATES: &[&str] = &["tokio", "reqwest", "duckdb", "keyring"];
const BANNED_IO_PREFIXES: &[&str] = &["atrium-"];

/// Pure-core allowlist (WD-35 / ADR-015): dependencies explicitly
/// adjudicated as PURE — no I/O, no async runtime — and therefore
/// permitted inside `claim-domain` / `lexicon`. The ban list above is a
/// deny-list, so a non-I/O crate is permitted by default; this constant
/// is the EXPLICIT record of that adjudication so a reviewer sees WD-35
/// was honored and a future tightening of the rule (deny-by-default)
/// keeps these names allowed. `is_banned` skips any allowlisted name
/// even if a future prefix/name rule would otherwise match it. It does
/// NOT loosen the rule for I/O crates — only these audited pure crates.
///
/// - `unicode-normalization`: NFC normalization of `--reason` text
///   (`claim-domain::normalize_reason`); Servo's pure NFC crate.
/// - `serde-saphyr`: pure YAML parse of the embedded `signal_predicate_mapping`
///   SSOT snapshot in `scraper-domain` (WD-65 / Q-DELIVER-1). Safe Rust over a
///   pure-Rust parser (replaced `serde_yaml_ng`, 2026-10-13); no I/O, no async
///   runtime.
/// - `maud` / `maud_macros`: pure compile-time HTML template macro used by the
///   slice-06 `viewer-domain` read-only viewer core (ADR-029). The macro expands
///   to string building at compile time — no I/O, no async runtime.
const PURE_CORE_ALLOWED_CRATES: &[&str] = &[
    "unicode-normalization",
    "serde-saphyr",
    "maud",
    "maud_macros",
];

/// `ports` is async-shaped (PdsPort) so `async-trait` is the one allowed
/// async dep; the runtime itself (tokio) and HTTP/DB I/O crates remain
/// banned. Per component-boundaries.md §`crates/ports`.
const PORTS_BANNED_IO_CRATES: &[&str] = &["tokio", "reqwest", "duckdb", "keyring"];
const PORTS_BANNED_IO_PREFIXES: &[&str] = &["atrium-"];

/// Workspace member crates that are first-party tooling, not shipped
/// product. They're allowed to depend on adapter-* crates because they
/// don't compose runtime behavior.
const ADAPTER_DEPENDENT_EXEMPT_MEMBERS: &[&str] = &["xtask", "openlore-test-support"];

/// The shipped composition roots, per ADR-009/023. The ONLY crates allowed to
/// depend on `adapter-*` at runtime. Slice-05 (ADR-023) adds the SECOND root,
/// `openlore-indexer` (the network indexer binary): invariant 5 (I-3) covers
/// BOTH. The disjointness of the two roots' adapter sets — neither wires the
/// other's — is enforced separately by
/// [`check_indexer_capability_boundary`] (I-AV-5 + the I-3 second axis).
///
/// bluesky-claim-review-app (ADR-072) adds the THIRD root, the hosted
/// `openlore-review-app`; its adapter set is kept disjoint from the other two
/// by [`check_review_app_capability_boundary`].
///
/// scale-to-zero-hosting (ADR-090) adds the FOURTH root, the Lambda
/// `openlore-indexer-lambda`; its forbidden set is kept by
/// [`check_indexer_capability_boundary`] too.
/// bluesky-philosophy-labeler (ADR-001) adds the FIFTH root, `openlore-labeler`,
/// isolating the `#atproto_label` signing key outside `openlore-indexer` (Core-3 / ADR-023).
const COMPOSITION_ROOTS: &[&str] = &[
    "cli",
    "openlore-indexer",
    "openlore-review-app",
    "openlore-indexer-lambda",
    "openlore-labeler",
];

/// The user's CLI composition root, per ADR-009. Named separately because the
/// indexer capability-boundary rule keys on it specifically (the `cli`-side I-3
/// axis: the CLI links the index-query CLIENT, never the indexer's server).
const COMPOSITION_ROOT: &str = "cli";

/// Pure in-memory view of the workspace dep graph. `members` is the set
/// of workspace-member package names; `deps` maps every package name
/// (workspace member or external) to its direct dependencies' names.
/// The reachability walk treats the graph as directed.
#[derive(Debug, Clone, Default)]
pub struct Workspace {
    pub members: BTreeSet<String>,
    pub deps: BTreeMap<String, BTreeSet<String>>,
}

impl Workspace {
    /// Returns the set of crate names transitively reachable from `root`
    /// (excluding `root` itself). Missing nodes are treated as leaves —
    /// the graph projection from `cargo_metadata` always includes every
    /// node it references, so a missing node means an external crate we
    /// don't care to descend into; that's safe for the ban-list check
    /// because the *name* is what we match on at every edge.
    pub fn transitive_deps(&self, root: &str) -> BTreeSet<String> {
        let mut seen: BTreeSet<String> = BTreeSet::new();
        let mut queue: VecDeque<String> = VecDeque::new();
        if let Some(direct) = self.deps.get(root) {
            for d in direct {
                if seen.insert(d.clone()) {
                    queue.push_back(d.clone());
                }
            }
        }
        while let Some(node) = queue.pop_front() {
            if let Some(children) = self.deps.get(&node) {
                for c in children {
                    if seen.insert(c.clone()) {
                        queue.push_back(c.clone());
                    }
                }
            }
        }
        seen
    }
}

/// A single architecture-invariant violation. The pure core returns a
/// `Vec<Violation>` and never panics; the effect shell renders them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Violation {
    pub package: String,
    pub forbidden: String,
    pub rule: &'static str,
}

impl Violation {
    pub fn render(&self) -> String {
        format!(
            "forbidden dep: `{}` transitively depends on `{}` ({})",
            self.package, self.forbidden, self.rule
        )
    }
}

/// True if `dep` matches any banned name or banned prefix. Pure-core
/// allowlisted crates (WD-35) are exempt: an explicitly-adjudicated pure
/// dep is never reported as banned, even if a future rule would match it.
fn is_banned(dep: &str, names: &[&str], prefixes: &[&str]) -> Option<String> {
    if PURE_CORE_ALLOWED_CRATES.contains(&dep) {
        return None;
    }
    if names.contains(&dep) {
        return Some(dep.to_string());
    }
    for p in prefixes {
        if dep.starts_with(p) {
            return Some(dep.to_string());
        }
    }
    None
}

/// True if the package name is an `adapter-*` workspace crate (by name
/// convention, matches component-boundaries.md §Crate layout).
fn is_adapter_crate(name: &str) -> bool {
    name.starts_with("adapter-")
}

/// Pure check: invariant 1+2 — pure-core crates have NO transitive I/O.
fn check_pure_core_no_io(
    workspace: &Workspace,
    package: &str,
    rule: &'static str,
) -> Vec<Violation> {
    if !workspace.members.contains(package) {
        // Crate not in workspace; nothing to check (skip silently rather
        // than fail — keeps the check robust to incremental workspace
        // changes).
        return Vec::new();
    }
    let transitive = workspace.transitive_deps(package);
    transitive
        .iter()
        .filter_map(|d| is_banned(d, BANNED_IO_CRATES, BANNED_IO_PREFIXES))
        .map(|forbidden| Violation {
            package: package.to_string(),
            forbidden,
            rule,
        })
        .collect()
}

/// Pure check: invariant 3 — `ports` and `review-ports` MAY depend on
/// async-trait but NOT on tokio runtime or any other I/O crate.
fn check_ports_async_trait_only(workspace: &Workspace) -> Vec<Violation> {
    let mut violations = Vec::new();
    for pkg in ["ports", "review-ports"] {
        if !workspace.members.contains(pkg) {
            continue;
        }
        let transitive = workspace.transitive_deps(pkg);
        violations.extend(
            transitive
                .iter()
                .filter_map(|d| is_banned(d, PORTS_BANNED_IO_CRATES, PORTS_BANNED_IO_PREFIXES))
                .map(|forbidden| Violation {
                    package: pkg.to_string(),
                    forbidden,
                    rule: "ports MAY depend on async-trait but NOT on a tokio runtime or any other I/O crate",
                }),
        );
    }
    violations
}

/// Pure check: invariant 4 — no `adapter-*` depends on another `adapter-*`.
fn check_no_adapter_depends_on_adapter(workspace: &Workspace) -> Vec<Violation> {
    let mut violations = Vec::new();
    for member in workspace.members.iter().filter(|m| is_adapter_crate(m)) {
        let transitive = workspace.transitive_deps(member);
        for dep in transitive {
            if is_adapter_crate(&dep) && dep != *member {
                violations.push(Violation {
                    package: member.clone(),
                    forbidden: dep,
                    rule: "no adapter-* may depend on another adapter-*",
                });
            }
        }
    }
    violations
}

/// Pure check: invariant 5 (I-3) — only a composition root (`cli` OR the
/// slice-05 `openlore-indexer`, ADR-023) depends on `adapter-*` crates. `xtask`
/// and `openlore-test-support` are exempt (first-party tooling, not shipped).
/// The two roots' adapter sets are kept DISJOINT by
/// [`check_indexer_capability_boundary`] (this rule only governs WHO may touch
/// `adapter-*`; that rule governs WHICH adapters each root may touch).
fn check_only_cli_depends_on_adapters(workspace: &Workspace) -> Vec<Violation> {
    let mut violations = Vec::new();
    for member in &workspace.members {
        if COMPOSITION_ROOTS.contains(&member.as_str())
            || ADAPTER_DEPENDENT_EXEMPT_MEMBERS.contains(&member.as_str())
            || is_adapter_crate(member)
        {
            continue;
        }
        let transitive = workspace.transitive_deps(member);
        for dep in transitive {
            if is_adapter_crate(&dep) {
                violations.push(Violation {
                    package: member.clone(),
                    forbidden: dep,
                    rule: "only a composition root (`cli` / `openlore-indexer` / `openlore-review-app` / `openlore-indexer-lambda`) may depend on `adapter-*` crates (I-3)",
                });
            }
        }
    }
    violations
}

// -----------------------------------------------------------------------------
// Anti-merging rule — `no_cross_table_join_elides_author` (WD-30 / I-FED-1)
// -----------------------------------------------------------------------------
//
// Structural enforcement layer 2 of 3 (layer 1 = `FederatedRow.author_did`
// non-Option from 01-01; layer 3 = integration test
// `federation_attribution_preserved`, Phase 05). Per component-boundaries.md
// §xtask and data-models.md §"Cross-store query examples": any SQL string
// literal in `adapter-duckdb` that mentions BOTH the standalone `claims` table
// AND the `peer_claims` table MUST also project `author_did` in its SELECT
// list, else the query could silently MERGE attribution across stores
// (KPI-FED-1 / KPI-FED-2 regression). The classifier is a pure word-boundary
// regex pass over a single literal; the effect shell extracts literals with
// `syn` (so comments are never matched).

/// A cross-store SQL literal that elides `author_did` — the anti-merging
/// violation. Carries an excerpt for the error message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SqlAntiMergingViolation {
    /// First ~80 chars of the offending literal, for the operator's error.
    pub excerpt: String,
}

/// True if `haystack` contains `needle` as a whole word (the chars on either
/// side, if any, are not `[A-Za-z0-9_]`). Distinguishes the `claims` table
/// from the `peer_claims` substring and from `claim_references` etc.
fn contains_word(haystack: &str, needle: &str) -> bool {
    let bytes = haystack.as_bytes();
    let nlen = needle.len();
    let mut start = 0;
    while let Some(pos) = haystack[start..].find(needle) {
        let at = start + pos;
        let before_ok = at == 0 || !is_word_byte(bytes[at - 1]);
        let after_idx = at + nlen;
        let after_ok = after_idx >= bytes.len() || !is_word_byte(bytes[after_idx]);
        if before_ok && after_ok {
            return true;
        }
        start = at + 1;
    }
    false
}

/// True for ASCII word characters (`[A-Za-z0-9_]`) — the boundary alphabet
/// for SQL identifiers.
fn is_word_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// Pure classifier for the anti-merging rule. Given one SQL string literal,
/// return `Some(violation)` iff it references BOTH the `claims` table AND the
/// `peer_claims` table but does NOT mention `author_did`. Otherwise `None`
/// (single-table query, or cross-table query that projects attribution).
///
/// Word-boundary matching ensures `peer_claims` (which contains the substring
/// `claims`) does NOT count as a `claims`-table mention on its own.
pub fn classify_sql_literal(literal: &str) -> Option<SqlAntiMergingViolation> {
    let mentions_peer_claims = contains_word(literal, "peer_claims");
    let mentions_own_claims = contains_word(literal, "claims");
    // `contains_word("...peer_claims...", "claims")` is false (the `_` before
    // `claims` is a word byte), so `mentions_own_claims` is only true for a
    // standalone `claims` table reference. A cross-store query is one that
    // names both tables.
    let is_cross_store = mentions_peer_claims && mentions_own_claims;
    if !is_cross_store {
        return None;
    }
    if contains_word(literal, "author_did") {
        return None;
    }
    Some(SqlAntiMergingViolation {
        excerpt: excerpt_of(literal),
    })
}

/// First non-empty line (trimmed) of a literal, capped at 80 chars — enough
/// for an operator to locate the offending query.
fn excerpt_of(literal: &str) -> String {
    let first = literal
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("");
    if first.len() > 80 {
        format!("{}…", &first[..80])
    } else {
        first.to_string()
    }
}

// -----------------------------------------------------------------------------
// Anti-merging rule — index-store extension (WD-120 / I-AV-2)
// -----------------------------------------------------------------------------
//
// Structural enforcement layer of the slice-05 3-layer anti-merging defense
// (TYPE layer = `IndexedClaim.author_did` non-Option from 01-02; BEHAVIORAL
// layer = AV-9/AV-2/AVC-2 in later phases). Per data-models.md §"Read-side
// query shapes" / §"FORBIDDEN pattern" + ADR-025: the slice-05 index store is a
// SINGLE `indexed_claims` table — unlike the slice-03/04 CROSS-STORE
// `claims`+`peer_claims` rule above, the index-store risk is a SINGLE-TABLE
// AGGREGATE (`GROUP BY` / `COUNT` / `SUM` / `AVG` across authors) that DROPS
// `author_did`, fabricating a faceless "network consensus" row (WD-103).
//
// The aggregation MUST happen in the PURE `appview-domain` core (Rust); the
// index-store SQL stays per-claim + attribution-projecting. This classifier is
// a pure word-boundary pass over a single literal; the effect shell
// (`scan_adapter_index_store_sql`) extracts literals with `syn` so comments are
// never matched.

/// An index-store SQL literal that aggregates over `indexed_claims` without
/// projecting `author_did` — the index-store anti-merging violation. Carries an
/// excerpt for the operator's error.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndexStoreAntiMergingViolation {
    /// First ~80 chars of the offending literal, for the operator's error.
    pub excerpt: String,
}

/// True if `haystack` contains any of the aggregation tokens that, over the
/// `indexed_claims` table, would merge across authors: a `GROUP BY` clause or a
/// `COUNT(` / `SUM(` / `AVG(` aggregate function call. Case-insensitive (SQL
/// keywords are case-insensitive); the function-call tokens keep the `(` so a
/// column literally named `count` is not mistaken for the aggregate.
fn mentions_aggregation(literal: &str) -> bool {
    let upper = literal.to_ascii_uppercase();
    // Normalize internal whitespace so `GROUP   BY` / `GROUP\nBY` still match.
    let collapsed: String = upper.split_whitespace().collect::<Vec<_>>().join(" ");
    collapsed.contains("GROUP BY")
        || upper.contains("COUNT(")
        || upper.contains("SUM(")
        || upper.contains("AVG(")
}

/// Pure classifier for the index-store anti-merging rule. Given one SQL string
/// literal, return `Some(violation)` iff it AGGREGATES over `indexed_claims`
/// (mentions the `indexed_claims` table AND an aggregation construct) but does
/// NOT mention `author_did`. Otherwise `None` (a per-claim attributed read, a
/// non-aggregating statement, or one that does project `author_did`).
///
/// Word-boundary matching on `indexed_claims` ensures the child tables
/// `indexed_claim_evidence` / `indexed_claim_references` (which do NOT contain
/// `indexed_claims` as a whole word) are not mistaken for the parent table.
pub fn classify_index_store_sql_literal(literal: &str) -> Option<IndexStoreAntiMergingViolation> {
    if !contains_word(literal, "indexed_claims") {
        return None;
    }
    if !mentions_aggregation(literal) {
        return None;
    }
    if contains_word(literal, "author_did") {
        return None;
    }
    Some(IndexStoreAntiMergingViolation {
        excerpt: excerpt_of(literal),
    })
}

// -----------------------------------------------------------------------------
// Autoconfirm release-build guard rule (D-D20)
// -----------------------------------------------------------------------------
//
// WD-21 forbids a `--yes` flag in production. The test escape hatch
// `OPENLORE_TEST_AUTOCONFIRM` (crates/cli/src/verbs/peer_remove.rs) MUST NOT
// compile into release builds. Source-level contract (acceptable per task /
// component-boundaries.md): every occurrence of the `OPENLORE_TEST_AUTOCONFIRM`
// token must sit inside a `#[cfg(...)]`-gated item. A leak into an ungated item
// would ship the env-var read in a release binary.

/// The build-time-gated escape-hatch token D-D20 requires to be cfg-guarded.
const AUTOCONFIRM_TOKEN: &str = "OPENLORE_TEST_AUTOCONFIRM";

/// A leaked autoconfirm token — present in source but NOT behind a `#[cfg]`
/// gate, so it would compile into a release binary (D-D20 violation).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AutoconfirmGuardViolation {
    /// The line (trimmed) where the ungated token appears.
    pub line: String,
}

/// Pure classifier for the autoconfirm release-build guard (D-D20). Given the
/// full source text of `peer_remove.rs`, return `Some(violation)` iff the
/// `OPENLORE_TEST_AUTOCONFIRM` token appears inside an item that is NOT
/// cfg-gated (and would therefore compile into a release binary).
///
/// Delegates to the shared [`classify_cfg_gated_token`] brace-depth pass.
pub fn classify_autoconfirm_guard(source: &str) -> Option<AutoconfirmGuardViolation> {
    classify_cfg_gated_token(source, AUTOCONFIRM_TOKEN)
        .map(|line| AutoconfirmGuardViolation { line })
}

/// Pure, token-generic release-build cfg-gate classifier. Returns `Some(line)`
/// iff `token` appears (as a substring of a line) inside an item that is NOT
/// `#[cfg(...)]`-gated (and would therefore compile into a release binary);
/// `None` when every occurrence sits inside a cfg-gated item (or the token never
/// appears).
///
/// Approach: brace-depth tracking. At top level (depth 0) an attribute run is
/// accumulated; when the item's body opens (`{`, depth 0→1) the gate state for
/// that whole item is fixed from the run (any `#[cfg(...)]` ⇒ gated). The gate
/// stays in force for every line until the body closes back to depth 0. A token
/// seen while the enclosing item is ungated is a violation; a token at top level
/// with no enclosing gated item is also a violation. Shared by the D-D20
/// autoconfirm guard and the I-AV-6 pubkey-seam guard so the gating logic lives
/// in exactly one place.
fn classify_cfg_gated_token(source: &str, token: &str) -> Option<String> {
    if !source.contains(token) {
        return None;
    }

    let mut depth: i32 = 0;
    // Gate state of the top-level item currently open (depth >= 1). `None`
    // when at depth 0 (between items).
    let mut item_gated: Option<bool> = None;
    // Whether any `#[cfg(...)]` was seen in the attribute run preceding the
    // next top-level item.
    let mut pending_cfg = false;

    for raw in source.lines() {
        let line = raw.trim();

        if line.is_empty() || line.starts_with("//") {
            continue;
        }

        // Accumulate cfg attributes at top level before an item opens.
        if depth == 0 && (line.starts_with("#[") || line.starts_with("#![")) {
            if line.contains("cfg(") {
                pending_cfg = true;
            }
            continue;
        }

        // Token check uses the gate state currently in force: inside an open
        // item, that item's `item_gated`; at top level (e.g. a `const` or
        // `static` on one line), the pending attribute run's cfg state.
        if line.contains(token) {
            let gated = match item_gated {
                Some(g) => g,
                None => pending_cfg,
            };
            if !gated {
                return Some(line.to_string());
            }
        }

        // Update brace depth from this line. When we transition 0→>=1, the
        // top-level item just opened: freeze its gate state from pending_cfg.
        let opens = line.matches('{').count() as i32;
        let closes = line.matches('}').count() as i32;
        let was_top = depth == 0;
        depth += opens - closes;
        if was_top && depth > 0 {
            item_gated = Some(pending_cfg);
        }
        // Reset the gate state ONLY when an item actually CLOSED (a `}` brought
        // depth back to 0) — NOT on lines that merely stay at depth 0 (e.g. a
        // multi-line `fn(...)` signature, where the `#[cfg]` attribute precedes
        // the opening `{` across several depth-0 lines). Resetting on every
        // depth-0 line would drop a pending cfg gate before the item opens,
        // misclassifying a correctly-gated multi-line-signature item as ungated.
        if depth <= 0 && closes > 0 {
            depth = 0;
            item_gated = None;
            pending_cfg = false;
        } else if depth < 0 {
            depth = 0;
        }
    }

    None
}

// -----------------------------------------------------------------------------
// Pubkey-seam release-build guard rule (I-AV-6 / ADR-026)
// -----------------------------------------------------------------------------
//
// The slice-03 `OPENLORE_PEER_PUBKEY_HEX_<did>` env seam is RETAINED for tests
// but RELEASE-FORBIDDEN: production verification resolves + decodes the author's
// REAL PLC `z6Mk...` key (the pure `claim_domain::decode_ed25519_multibase`),
// never a key handed in via the environment. AV-4 (step 03-04) runs the REAL
// decode with the seam UNSET. Source-level contract (mirrors D-D20): every
// occurrence of the `OPENLORE_PEER_PUBKEY_HEX_` token must sit inside a
// `#[cfg(...)]`-gated item; an ungated occurrence would ship the env-var read in
// a release binary.

/// The release-forbidden pubkey-seam env-var PREFIX. The full var name appends a
/// per-DID suffix (`format!("OPENLORE_PEER_PUBKEY_HEX_{}", did)`), so the rule
/// keys on the prefix the source literal carries.
const PUBKEY_SEAM_TOKEN: &str = "OPENLORE_PEER_PUBKEY_HEX_";

/// A leaked pubkey-seam token — present in source but NOT behind a `#[cfg]` gate,
/// so it would compile into a release binary (I-AV-6 violation).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PubkeySeamViolation {
    /// The line (trimmed) where the ungated token appears.
    pub line: String,
}

/// Pure classifier for the pubkey-seam release-build guard (I-AV-6 / ADR-026).
/// Given the full source text of the verify-only adapter, return
/// `Some(violation)` iff the `OPENLORE_PEER_PUBKEY_HEX_` token appears inside an
/// item that is NOT cfg-gated (and would therefore ship the env-seam read in a
/// release binary). Mirrors [`classify_autoconfirm_guard`].
pub fn classify_pubkey_seam_guard(source: &str) -> Option<PubkeySeamViolation> {
    classify_cfg_gated_token(source, PUBKEY_SEAM_TOKEN).map(|line| PubkeySeamViolation { line })
}

// -----------------------------------------------------------------------------
// Indexer capability-boundary rule — `indexer_holds_no_signing_or_local_store`
// (I-AV-5 / ADR-023) + the I-3 extension to BOTH composition roots
// -----------------------------------------------------------------------------
//
// The `openlore-indexer` binary is the SECOND composition root and is
// signing-INCAPABLE + holds NO local store (ADR-023). Encoded as the ABSENCE of
// two dep classes in the indexer's transitive dep graph: the user's local-store
// adapter (`adapter-duckdb`, the `StoragePort` impl) and any PDS-write surface
// (`adapter-atproto-pds`, which carries `create_record`/`put_record`). The
// indexer MAY depend on `adapter-atproto-did` (the verify-only
// `IdentityResolvePort` resolve path — resolve/verify-only, no signing).
//
// The rule also extends I-3 to the second composition-root axis: the `cli` crate
// must link NO HTTP server (`adapter-xrpc-query-server`) and none of the
// indexer-side store/ingest crates — the two roots wire disjoint adapter sets,
// neither wires the other's.

/// The indexer composition-root crate name.
const INDEXER_ROOT: &str = "openlore-indexer";

/// The Lambda composition-root crate name (ADR-090, D-STZ-1).
const INDEXER_LAMBDA_ROOT: &str = "openlore-indexer-lambda";

/// The one adapter that links the AWS SDK (ADR-090, D-STZ-3).
const INDEXER_LAMBDA_ADAPTER: &str = "adapter-s3-index-object";

/// Dep classes the signing-incapable, store-less indexer MUST NOT reach (I-AV-5
/// / ADR-023): the user's local store (`StoragePort` impl) + any PDS-write
/// surface. `adapter-atproto-did` is intentionally NOT here — the indexer wires
/// it ONLY for the verify-only `IdentityResolvePort` (resolve/verify-only).
/// `adapter-github` too (C-OOS-8, UC-7): the indexer never asks GitHub and
/// never judges authority — each reader labels index rows from its own checks.
const INDEXER_FORBIDDEN_DEPS: &[&str] = &[
    "adapter-duckdb",
    "adapter-atproto-pds",
    "adapter-atproto-oauth",
    "adapter-github",
    "labeler-domain",
    "openlore-labeler",
];

/// Indexer-side adapters the `cli` composition root MUST NOT link (I-3 second
/// axis): the HTTP query server + the indexer's store/ingest crates + the Lambda
/// root and its adapter (ADR-090). The CLI links the index-query CLIENT
/// (`adapter-index-query`) instead — that is permitted (NOT on this list).
const CLI_FORBIDDEN_INDEXER_DEPS: &[&str] = &[
    "adapter-xrpc-query-server",
    "adapter-index-store",
    "adapter-atproto-ingest",
    INDEXER_LAMBDA_ADAPTER,
    INDEXER_LAMBDA_ROOT,
];

/// Pure dep-graph check (I-AV-5 + I-3 extension): the `openlore-indexer` crate's
/// transitive dep graph excludes the signing/local-store deps, AND the `cli`
/// crate links no indexer-side server/store/ingest crate. Returns one
/// [`Violation`] per offending edge; empty vec = compliant. A missing root crate
/// is silently skipped (robust to incremental workspace changes — the rule only
/// fires when the root is actually present).
pub fn check_indexer_capability_boundary(workspace: &Workspace) -> Vec<Violation> {
    let mut violations = Vec::new();

    if workspace.members.contains(INDEXER_ROOT) {
        let transitive = workspace.transitive_deps(INDEXER_ROOT);
        for forbidden in INDEXER_FORBIDDEN_DEPS {
            if transitive.contains(*forbidden) {
                violations.push(Violation {
                    package: INDEXER_ROOT.to_string(),
                    forbidden: (*forbidden).to_string(),
                    rule: "openlore-indexer MUST NOT depend on the signing identity / \
                           local store / PDS-write surface / GitHub (I-AV-5 / ADR-023 / \
                           C-OOS-8)",
                });
            }
        }
    }

    if workspace.members.contains(INDEXER_LAMBDA_ROOT) {
        let transitive = workspace.transitive_deps(INDEXER_LAMBDA_ROOT);
        for forbidden in INDEXER_FORBIDDEN_DEPS {
            if transitive.contains(*forbidden) {
                violations.push(Violation {
                    package: INDEXER_LAMBDA_ROOT.to_string(),
                    forbidden: (*forbidden).to_string(),
                    rule: "indexer_lambda_holds_no_signing_or_local_store: \
                           openlore-indexer-lambda MUST NOT depend on the signing identity / \
                           local store / PDS-write surface / GitHub (ADR-090 / D-STZ-50)",
                });
            }
        }
    }

    if workspace.members.contains(COMPOSITION_ROOT) {
        let transitive = workspace.transitive_deps(COMPOSITION_ROOT);
        for forbidden in CLI_FORBIDDEN_INDEXER_DEPS {
            if transitive.contains(*forbidden) {
                violations.push(Violation {
                    package: COMPOSITION_ROOT.to_string(),
                    forbidden: (*forbidden).to_string(),
                    rule: "cli MUST NOT link the indexer's HTTP server / store / ingest \
                           crates or the Lambda root and its adapter (I-3: disjoint \
                           composition roots)",
                });
            }
        }
    }

    violations
}

// -----------------------------------------------------------------------------
// AWS boundary rule — `aws_sdk_only_in_lambda_edge` (D-STZ-3 / ADR-023 / P-2)
// -----------------------------------------------------------------------------
//
// The AWS SDK and the Lambda runtime live at one edge: the Lambda root and its
// adapter. No other member may reach them, dev edges included, so the self-host
// binary and the CLI cannot link them by accident.

/// The members allowed to reach `aws-*` and `lambda_*`.
const AWS_EDGE_MEMBERS: &[&str] = &[INDEXER_LAMBDA_ROOT, INDEXER_LAMBDA_ADAPTER];

/// Crate-name prefixes of the AWS SDK and the Lambda runtime.
const AWS_EDGE_PREFIXES: &[&str] = &["aws-", "lambda_", "lambda-"];

/// Pure dep-graph check: one [`Violation`] for each `aws-*` or `lambda_*` crate a
/// member outside the Lambda edge reaches. Empty vec = compliant.
pub fn check_aws_sdk_only_in_lambda_edge(workspace: &Workspace) -> Vec<Violation> {
    workspace
        .members
        .iter()
        .filter(|member| !AWS_EDGE_MEMBERS.contains(&member.as_str()))
        .flat_map(|member| {
            workspace
                .transitive_deps(member)
                .into_iter()
                .filter(|dep| AWS_EDGE_PREFIXES.iter().any(|p| dep.starts_with(p)))
                .map(|dep| Violation {
                    package: member.clone(),
                    forbidden: dep,
                    rule: "aws_sdk_only_in_lambda_edge: only openlore-indexer-lambda and \
                           adapter-s3-index-object may reach aws-* or lambda_* crates \
                           (D-STZ-3 / ADR-023)",
                })
        })
        .collect()
}

// -----------------------------------------------------------------------------
// Rust-version rule — `rust_version_1_94_only_on_lambda_crates` (D-STZ-35 / DV-STZ-3)
// -----------------------------------------------------------------------------
//
// The AWS SDK needs 1.94.1, so the two crates at the AWS edge declare it. Everything
// else inherits the workspace's 1.91, which keeps the CLI's source install on 1.91.

/// The workspace's MSRV, set once in `[workspace.package]`.
const WORKSPACE_RUST_VERSION: &str = "1.91";

/// What the AWS edge needs.
const AWS_EDGE_RUST_VERSION: &str = "1.94.1";

/// What a manifest's table says about `rust-version`.
#[derive(Debug, PartialEq, Eq)]
enum RustVersionDeclaration {
    Inherited,
    Pinned(String),
    Missing,
}

/// One manifest line's `rust-version` declaration, if it holds one.
fn rust_version_on_line(line: &str) -> Option<RustVersionDeclaration> {
    let (key, value) = line.split_once('=')?;
    let value = value.trim();
    match key.trim() {
        // Cargo refuses `false` here, so the key alone means inherited.
        "rust-version.workspace" => Some(RustVersionDeclaration::Inherited),
        "rust-version" if value.replace(' ', "") == "{workspace=true}" => {
            Some(RustVersionDeclaration::Inherited)
        }
        "rust-version" => Some(RustVersionDeclaration::Pinned(
            value.trim_matches('"').to_string(),
        )),
        _ => None,
    }
}

/// Reads `rust-version` from one table, by lines. A form this does not recognise reads
/// as [`RustVersionDeclaration::Missing`], which the rule refuses, so it fails closed.
fn rust_version_declared_in(manifest: &str, table: &str) -> RustVersionDeclaration {
    let header = format!("[{table}]");
    manifest
        .lines()
        .map(|line| line.split('#').next().unwrap_or_default().trim())
        .skip_while(|line| *line != header)
        .skip(1)
        .take_while(|line| !line.starts_with('['))
        .find_map(rust_version_on_line)
        .unwrap_or(RustVersionDeclaration::Missing)
}

fn rust_version_finding(
    subject: &str,
    declared: &RustVersionDeclaration,
    required: &RustVersionDeclaration,
) -> String {
    format!(
        "{subject}: declares {declared:?}, needs {required:?} \
         (rust_version_1_94_only_on_lambda_crates, D-STZ-35 / DV-STZ-3)"
    )
}

/// The workspace floor itself: at 1.94.1 every inheriting member would rise with it.
fn classify_workspace_rust_version(root_manifest: &str) -> Option<String> {
    let declared = rust_version_declared_in(root_manifest, "workspace.package");
    let required = RustVersionDeclaration::Pinned(WORKSPACE_RUST_VERSION.to_string());
    (declared != required)
        .then(|| rust_version_finding("[workspace.package]", &declared, &required))
}

fn classify_member_rust_version(member: &str, manifest: &str) -> Option<String> {
    let declared = rust_version_declared_in(manifest, "package");
    let required = if AWS_EDGE_MEMBERS.contains(&member) {
        RustVersionDeclaration::Pinned(AWS_EDGE_RUST_VERSION.to_string())
    } else {
        RustVersionDeclaration::Inherited
    };
    (declared != required).then(|| rust_version_finding(member, &declared, &required))
}

/// Effect shell: the root manifest and every member's own, as `cargo metadata` lists
/// the members. Cargo resolves inheritance away, so the text is what tells a member
/// that inherits from one that spells out the same version.
pub fn scan_member_rust_versions(workspace_root: &Path) -> anyhow::Result<Vec<String>> {
    let root_manifest = workspace_root.join("Cargo.toml");
    let metadata = cargo_metadata::MetadataCommand::new()
        .manifest_path(&root_manifest)
        .no_deps()
        .exec()
        .map_err(|e| anyhow::anyhow!("cargo metadata failed: {e}"))?;

    let mut findings: Vec<String> =
        classify_workspace_rust_version(&std::fs::read_to_string(&root_manifest)?)
            .into_iter()
            .collect();
    for package in metadata.workspace_packages() {
        let manifest = std::fs::read_to_string(&package.manifest_path)?;
        findings.extend(classify_member_rust_version(&package.name, &manifest));
    }
    Ok(findings)
}

// -----------------------------------------------------------------------------
// Viewer capability-boundary rule — `viewer_holds_no_signing_surface`
// (I-VIEW-3 / ADR-028/030)
// -----------------------------------------------------------------------------
//
// The slice-06 `adapter-http-viewer` is the read-only `openlore ui` viewer's
// HTTP shell. It holds a `Box<dyn StoreReadPort>` (no write/sign method) and
// NOTHING that can sign or publish: the signing key never enters the viewer
// process (I-VIEW-3). Encoded as the ABSENCE of the signing-identity + PDS-write
// surfaces from the adapter's transitive dep graph. Additionally, `cli` is the
// ONLY crate that may link the viewer adapter (the viewer capability invariant);
// no pure core / other adapter / the indexer root may reach it.

/// The viewer HTTP-shell adapter crate name.
const VIEWER_ADAPTER: &str = "adapter-http-viewer";

/// Dep classes the read-only viewer adapter MUST NOT reach (I-VIEW-3 / I-NS-1):
/// the signing identity adapter + any PDS-write surface, AND the indexer-side
/// SERVER / store / ingest crates (slice-08; ADR-036/037). The viewer reads a
/// read-only store, queries a READ-ONLY network index, and renders HTML — it
/// cannot sign, publish, resolve peers, NOR host/build the index. `adapter-duckdb`
/// is intentionally NOT here: the viewer's read-only `StoreReadPort` is implemented
/// in `adapter-duckdb`, but the viewer ADAPTER crate links only `ports` +
/// `viewer-domain` + the pure `appview-domain`/`scraper-domain` cores (the cli
/// wires the concrete `DuckDbStoreReadAdapter`), so `adapter-http-viewer` never
/// reaches `adapter-duckdb` directly. `adapter-index-query` (the read-only index
/// CLIENT) is ALSO intentionally NOT here — the viewer MAY hold the read-only
/// `IndexQueryPort` for the `/search` route (the cli wires the concrete
/// `HttpIndexQueryAdapter` and passes it in as `Arc<dyn IndexQueryPort>`), so the
/// viewer adapter links only the trait (via `ports`), never the client adapter
/// directly. What it must NOT reach is the indexer's SERVER/store/ingest surface
/// (`adapter-xrpc-query-server`, `adapter-index-store`, `adapter-atproto-ingest`) —
/// the viewer is a query CLIENT, never the indexer itself (I-NS-1 / disjoint roots).
const VIEWER_FORBIDDEN_DEPS: &[&str] = &[
    "adapter-atproto-did",
    "adapter-atproto-pds",
    "adapter-xrpc-query-server",
    "adapter-index-store",
    "adapter-atproto-ingest",
];

/// Pure dep-graph check (I-VIEW-3 + the viewer capability invariant): the
/// `adapter-http-viewer` crate's transitive dep graph excludes the signing
/// identity + PDS-write surfaces, AND only the `cli` composition root links the
/// viewer adapter. Returns one [`Violation`] per offending edge; empty vec =
/// compliant. A missing viewer adapter crate is silently skipped (robust to
/// incremental workspace changes).
pub fn check_viewer_capability_boundary(workspace: &Workspace) -> Vec<Violation> {
    let mut violations = Vec::new();

    if workspace.members.contains(VIEWER_ADAPTER) {
        let transitive = workspace.transitive_deps(VIEWER_ADAPTER);
        for forbidden in VIEWER_FORBIDDEN_DEPS {
            if transitive.contains(*forbidden) {
                violations.push(Violation {
                    package: VIEWER_ADAPTER.to_string(),
                    forbidden: (*forbidden).to_string(),
                    rule: "adapter-http-viewer MUST NOT depend on the signing identity / \
                           PDS-write surface NOR the indexer SERVER/store/ingest crates — \
                           the viewer holds no signing key and is a read-only query CLIENT, \
                           never the indexer (I-VIEW-3 / I-NS-1)",
                });
            }
        }
    }

    // Only `cli` may link the viewer adapter (the viewer capability invariant).
    // Every other member (pure cores, other adapters, the indexer root, but NOT
    // the exempt tooling) that reaches `adapter-http-viewer` is a violation.
    for member in &workspace.members {
        if member == COMPOSITION_ROOT
            || member == VIEWER_ADAPTER
            || ADAPTER_DEPENDENT_EXEMPT_MEMBERS.contains(&member.as_str())
        {
            continue;
        }
        if workspace.transitive_deps(member).contains(VIEWER_ADAPTER) {
            violations.push(Violation {
                package: member.clone(),
                forbidden: VIEWER_ADAPTER.to_string(),
                rule: "only `cli` may link `adapter-http-viewer` (the viewer capability \
                       invariant — the viewer is the single read-only surface)",
            });
        }
    }

    violations
}

/// Pure entry point — given a workspace shape, return every violation.
/// Empty vec = healthy.
pub fn check_workspace(workspace: &Workspace) -> Vec<Violation> {
    let mut violations = Vec::new();
    violations.extend(check_pure_core_no_io(
        workspace,
        "claim-domain",
        "claim-domain MUST NOT transitively depend on tokio/reqwest/duckdb/keyring/atrium-*",
    ));
    violations.extend(check_pure_core_no_io(
        workspace,
        "lexicon",
        "lexicon MUST NOT transitively depend on tokio/reqwest/duckdb/keyring/atrium-*",
    ));
    violations.extend(check_pure_core_no_io(
        workspace,
        "scraper-domain",
        "scraper-domain MUST NOT transitively depend on tokio/reqwest/duckdb/keyring/atrium-* (WD-56/I-2)",
    ));
    violations.extend(check_pure_core_no_io(
        workspace,
        "scoring",
        "scoring MUST NOT transitively depend on tokio/reqwest/duckdb/keyring/atrium-* (WD-71/WD-82/ADR-022/I-GRAPH-1)",
    ));
    violations.extend(check_pure_core_no_io(
        workspace,
        "appview-domain",
        "appview-domain MUST NOT transitively depend on tokio/reqwest/duckdb/keyring/atrium-* (WD-103/WD-104/ADR-026/I-AV-1/I-AV-2)",
    ));
    violations.extend(check_pure_core_no_io(
        workspace,
        "viewer-domain",
        "viewer-domain MUST NOT transitively depend on tokio/reqwest/duckdb/keyring/atrium-* (ADR-029; pure read-only view-model + maud HTML, allowed deps: maud + ports + the pure appview-domain/scoring cores)",
    ));
    violations.extend(check_pure_core_no_io(
        workspace,
        "publish-domain",
        "publish-domain MUST NOT transitively depend on tokio/reqwest/duckdb/keyring/atrium-* (ADR-062; the pure publish core — manifest marker, display projection, round-trip CID verdict)",
    ));
    violations.extend(check_pure_core_no_io(
        workspace,
        "review-domain",
        "review-domain MUST NOT transitively depend on tokio/reqwest/duckdb/keyring/atrium-* (ADR-072; the pure review/consent core)",
    ));
    violations.extend(check_pure_core_no_io(
        workspace,
        "labeler-domain",
        "labeler-domain MUST NOT transitively depend on tokio/reqwest/duckdb/keyring/atrium-* (ADR-001; the pure Bluesky philosophy labeler core)",
    ));
    violations.extend(check_ports_async_trait_only(workspace));
    violations.extend(check_no_adapter_depends_on_adapter(workspace));
    violations.extend(check_only_cli_depends_on_adapters(workspace));
    // Slice-05 (I-AV-5 / ADR-023 + I-3 extension): the indexer capability
    // boundary — `openlore-indexer` holds no signing/local-store; both
    // composition roots wire disjoint adapter sets.
    violations.extend(check_indexer_capability_boundary(workspace));
    // scale-to-zero-hosting (D-STZ-3): the AWS SDK stays at the Lambda edge.
    violations.extend(check_aws_sdk_only_in_lambda_edge(workspace));
    // Slice-06 (I-VIEW-3 / ADR-028/030): the viewer capability boundary —
    // `adapter-http-viewer` holds no signing/PDS surface; only `cli` links it.
    violations.extend(check_viewer_capability_boundary(workspace));
    // bluesky-claim-review-app (ADR-072): the third root's disjoint adapters.
    violations.extend(check_review_app_capability_boundary(workspace));
    // bluesky-philosophy-labeler (ADR-001 / Core-3 / ADR-023): the fifth root's
    // strict read-only boundary and signing-key isolation from openlore-indexer.
    violations.extend(check_labeler_capability_boundary(workspace));
    violations
}

/// Effect shell: load real workspace via `cargo metadata`, project into
/// the pure `Workspace` shape. Uses the resolved dep graph
/// (`metadata.resolve`) so transitive dep names match what actually
/// compiles, not just what's declared in Cargo.toml.
pub fn load_workspace() -> anyhow::Result<Workspace> {
    use cargo_metadata::MetadataCommand;

    let metadata = MetadataCommand::new()
        .exec()
        .map_err(|e| anyhow::anyhow!("cargo metadata failed: {e}"))?;

    // Build pkg-id -> name map so we can translate resolve.nodes ids to
    // human names (cargo_metadata's resolve graph speaks in PackageIds).
    let id_to_name: BTreeMap<String, String> = metadata
        .packages
        .iter()
        .map(|p| (p.id.repr.clone(), p.name.to_string()))
        .collect();

    let members: BTreeSet<String> = metadata
        .workspace_members
        .iter()
        .filter_map(|id| id_to_name.get(&id.repr).cloned())
        .collect();

    let mut deps: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    if let Some(resolve) = metadata.resolve {
        for node in resolve.nodes {
            let name = match id_to_name.get(&node.id.repr) {
                Some(n) => n.clone(),
                None => continue,
            };
            let direct: BTreeSet<String> = node
                .dependencies
                .iter()
                .filter_map(|dep_id| id_to_name.get(&dep_id.repr).cloned())
                .collect();
            deps.insert(name, direct);
        }
    }

    Ok(Workspace { members, deps })
}

/// Locate the workspace root by walking up from the current dir looking for a
/// `Cargo.toml` that declares `[workspace]`. xtask is always invoked from
/// somewhere inside the workspace.
fn locate_workspace_root() -> anyhow::Result<PathBuf> {
    let mut dir = std::env::current_dir()?;
    loop {
        let manifest = dir.join("Cargo.toml");
        if manifest.is_file() {
            let body = std::fs::read_to_string(&manifest)?;
            if body.contains("[workspace]") {
                return Ok(dir);
            }
        }
        if !dir.pop() {
            return Err(anyhow::anyhow!("no workspace Cargo.toml found"));
        }
    }
}

/// `syn` visitor that collects every string-literal value in a source file.
/// Used by the anti-merging rule so it scans REAL string literals (SQL) and
/// never matches `claims`/`peer_claims` mentions inside comments.
struct StringLiteralCollector {
    literals: Vec<String>,
}

impl<'ast> Visit<'ast> for StringLiteralCollector {
    fn visit_lit_str(&mut self, lit: &'ast syn::LitStr) {
        self.literals.push(lit.value());
        syn::visit::visit_lit_str(self, lit);
    }
}

/// Effect shell for the anti-merging rule: scan `adapter-duckdb` source for
/// SQL string literals and classify each. Returns one rendered violation per
/// offending literal. A missing crate dir is treated as "nothing to scan"
/// (the rule is for slice-03 onward; absence is not a failure).
fn scan_adapter_duckdb_sql(workspace_root: &Path) -> anyhow::Result<Vec<String>> {
    let src_dir = workspace_root.join("crates/adapter-duckdb/src");
    if !src_dir.is_dir() {
        return Ok(Vec::new());
    }
    let mut findings = Vec::new();
    for entry in walkdir::WalkDir::new(&src_dir)
        .into_iter()
        .filter_map(|e| e.ok())
    {
        let path = entry.path();
        if !(path.is_file() && path.extension().is_some_and(|e| e == "rs")) {
            continue;
        }
        let src = std::fs::read_to_string(path)?;
        let file = match syn::parse_file(&src) {
            Ok(f) => f,
            Err(e) => return Err(anyhow::anyhow!("syn parse {}: {e}", path.display())),
        };
        let mut collector = StringLiteralCollector {
            literals: Vec::new(),
        };
        collector.visit_file(&file);
        for literal in &collector.literals {
            if let Some(v) = classify_sql_literal(literal) {
                findings.push(format!(
                    "{}: SQL literal joins `claims`+`peer_claims` without \
                     projecting `author_did` (I-FED-1 / no_cross_table_join_elides_author): {}",
                    path.display(),
                    v.excerpt
                ));
            }
        }
    }
    Ok(findings)
}

/// Effect shell for the index-store anti-merging rule (slice-05): scan
/// `adapter-index-store` source for SQL string literals and classify each with
/// [`classify_index_store_sql_literal`]. Returns one rendered violation per
/// offending literal. A missing crate dir is treated as "nothing to scan" (the
/// rule is for slice-05 onward; absence is not a failure). Mirrors
/// [`scan_adapter_duckdb_sql`] — the SAME `no_cross_table_join_elides_author`
/// anti-merging pass, extended to the SINGLE-`indexed_claims`-table store.
fn scan_adapter_index_store_sql(workspace_root: &Path) -> anyhow::Result<Vec<String>> {
    let src_dir = workspace_root.join("crates/adapter-index-store/src");
    if !src_dir.is_dir() {
        return Ok(Vec::new());
    }
    let mut findings = Vec::new();
    for entry in walkdir::WalkDir::new(&src_dir)
        .into_iter()
        .filter_map(|e| e.ok())
    {
        let path = entry.path();
        if !(path.is_file() && path.extension().is_some_and(|e| e == "rs")) {
            continue;
        }
        let src = std::fs::read_to_string(path)?;
        let file = match syn::parse_file(&src) {
            Ok(f) => f,
            Err(e) => return Err(anyhow::anyhow!("syn parse {}: {e}", path.display())),
        };
        let mut collector = StringLiteralCollector {
            literals: Vec::new(),
        };
        collector.visit_file(&file);
        for literal in &collector.literals {
            if let Some(v) = classify_index_store_sql_literal(literal) {
                findings.push(format!(
                    "{}: SQL literal aggregates over `indexed_claims` without \
                     projecting `author_did` (I-AV-2 / no_cross_table_join_elides_author): {}",
                    path.display(),
                    v.excerpt
                ));
            }
        }
    }
    Ok(findings)
}

/// Effect shell for the autoconfirm guard (D-D20): read `peer_remove.rs` and
/// verify the `OPENLORE_TEST_AUTOCONFIRM` token is cfg-gated. A missing file is
/// "nothing to check" (slice-03 verb may not exist yet in older trees).
fn scan_autoconfirm_guard(workspace_root: &Path) -> anyhow::Result<Vec<String>> {
    let path = workspace_root.join("crates/cli/src/verbs/peer_remove.rs");
    if !path.is_file() {
        return Ok(Vec::new());
    }
    let src = std::fs::read_to_string(&path)?;
    Ok(match classify_autoconfirm_guard(&src) {
        Some(v) => vec![format!(
            "{}: `OPENLORE_TEST_AUTOCONFIRM` token is NOT behind a `#[cfg(...)]` \
             gate — it would ship in a release binary (D-D20): {}",
            path.display(),
            v.line
        )],
        None => Vec::new(),
    })
}

/// The verify-only adapter source files the pubkey-seam guard scans (I-AV-6 /
/// ADR-026). Covers BOTH the slice-05 verify-only `IdentityResolvePort`
/// production resolve+decode path (`lib.rs`) AND `peer_resolve.rs` — the home of
/// the slice-03 `OPENLORE_PEER_PUBKEY_HEX_<did>` seam plus the slice-05
/// `resolve_verification_key` dispatcher's seam read.
///
/// BROADENED (ADR-026): the seam is RELEASE-FORBIDDEN. It is RETAINED for the
/// slice-03 + slice-05 debug acceptance tests, but every `OPENLORE_PEER_PUBKEY_HEX_`
/// read MUST be `#[cfg(debug_assertions)]`-gated so it compiles ONLY in debug/test
/// builds, never release (where resolution falls through to the REAL PLC `z6Mk...`
/// decode). An UNGATED read ANYWHERE in `adapter-atproto-did` — `lib.rs` OR
/// `peer_resolve.rs` — would ship the verification-bypass seam in a release binary
/// and fails the rule. The earlier `lib.rs`-only narrowing existed only to dodge
/// the then-ungated `peer_resolve.rs` seam; that seam is now gated, so the scan
/// covers it too.
const PUBKEY_SEAM_GUARDED_SOURCES: &[&str] = &[
    "crates/adapter-atproto-did/src/lib.rs",
    "crates/adapter-atproto-did/src/peer_resolve.rs",
];

/// Effect shell for the pubkey-seam release-build guard (I-AV-6 / ADR-026): scan
/// the verify-only resolve+decode path for an UNGATED `OPENLORE_PEER_PUBKEY_HEX_`
/// read. A missing file is "nothing to scan". Reads the source as text (not
/// `syn`) because the rule is brace-depth / cfg-attribute aware, like the
/// autoconfirm guard — comments are stripped by the classifier's own line filter.
///
/// Public so the broadened-scope integration test (`xtask/tests/pubkey_seam.rs`)
/// can drive it against a temp workspace-root and assert `peer_resolve.rs` is in
/// scope (the load-bearing scope axis of this rule).
pub fn scan_pubkey_seam_guard(workspace_root: &Path) -> anyhow::Result<Vec<String>> {
    let mut findings = Vec::new();
    for rel in PUBKEY_SEAM_GUARDED_SOURCES {
        let path = workspace_root.join(rel);
        if !path.is_file() {
            continue;
        }
        let src = std::fs::read_to_string(&path)?;
        if let Some(v) = classify_pubkey_seam_guard(&src) {
            findings.push(format!(
                "{}: `OPENLORE_PEER_PUBKEY_HEX_` seam read is NOT behind a `#[cfg(...)]` \
                 gate — it would ship in a release binary (I-AV-6 / ADR-026): {}",
                path.display(),
                v.line
            ));
        }
    }
    Ok(findings)
}

// -----------------------------------------------------------------------------
// Viewer active-set-read fault-injection seam release-build guard
// (slice-16 / US-SF-001 / Theme E / C-7 / ADR-053 §Earned-Trust)
// -----------------------------------------------------------------------------
//
// The viewer fault-injection env seams exist ONLY to let acceptance scenarios
// INDUCE a mid-request read failure and observe the production graceful-degrade
// path:
//   - slice-16 `OPENLORE_VIEWER_FAIL_ACTIVE_SET_READ`: a `/search` active-set read
//     failure → empty set → all-NetworkUnfollowed (the slice-08 status quo).
//   - slice-17 `OPENLORE_VIEWER_FAIL_PEER_CLAIMS_COUNT`: a `GET /` peer-claims count
//     read failure → `.ok() → None → MISSING_COUNT_MARKER "—"` (ADR-054 D2; the other
//     two counts still render, the page stays 200, never a 5xx / fabricated 0).
//   - slice-18 `OPENLORE_VIEWER_FAIL_COUNTERED_COUNT`: a `GET /` + `GET /claims`
//     countered-own-claims count read failure → `.ok() → None → render_countered(None)
//     → "(— countered)"` (ADR-055 D4; the own-claims count + the `/claims` list rows
//     still render, the page stays 200, never a 5xx / fabricated "(0 countered)").
//   - slice-20 `OPENLORE_VIEWER_FAIL_OWN_DIDS_READ` + `OPENLORE_VIEWER_FAIL_CACHED_PEER_DIDS_READ`:
//     a `/search` own-DID / cached-peer-DID presence read failure → `unwrap_or_default()
//     → empty set` → that arm (`You` / `UnsubscribedCache`) degrades INDEPENDENTLY to
//     `NetworkUnfollowed` while the other arms still resolve (ADR-057 D4 — the OQ-1
//     escalation: the real-binary subprocess harness cannot inject a per-read `Err` via a
//     fake `StoreReadPort`, so each read gets its own DISTINCT cfg-gated fault token).
// Exactly like the ADR-026 pubkey seam, EACH fault injector is RELEASE-FORBIDDEN:
// every read of EACH token MUST sit behind a `#[cfg(debug_assertions)]` gate so it
// compiles ONLY in debug/test builds and can NEVER force a degrade in a release
// binary. An UNGATED read in the viewer would ship a fault-injection backdoor — a
// guard violation.

/// The release-forbidden viewer fault-injection env-var tokens — EACH must sit
/// behind a `#[cfg(debug_assertions)]` gate. The active-set-read token is slice-16;
/// the peer-claims-count token is slice-17 (ADR-054 D2); the countered-own-count token is
/// slice-18 (ADR-055 D4); the countered-PEER-count token is slice-19 (ADR-056 D4 — a 4th
/// DISTINCT token so the PEER count fails INDEPENDENTLY of the slice-18 own count). New
/// per-count/per-read fault seams append their token here so the ONE guard covers them all.
const VIEWER_FAIL_SEAM_TOKENS: &[&str] = &[
    "OPENLORE_VIEWER_FAIL_ACTIVE_SET_READ",
    "OPENLORE_VIEWER_FAIL_PEER_CLAIMS_COUNT",
    "OPENLORE_VIEWER_FAIL_COUNTERED_COUNT",
    "OPENLORE_VIEWER_FAIL_COUNTERED_PEER_COUNT",
    "OPENLORE_VIEWER_FAIL_OWN_DIDS_READ",
    "OPENLORE_VIEWER_FAIL_CACHED_PEER_DIDS_READ",
    "OPENLORE_VIEWER_FAIL_IDENTITY_LINKS",
];

/// The viewer source file the fault-seam guard scans.
const VIEWER_FAIL_SEAM_GUARDED_SOURCES: &[&str] = &["crates/adapter-http-viewer/src/lib.rs"];

/// Effect shell for the viewer fault-seam release-build guard (slice-16 / ADR-053 +
/// slice-17 / ADR-054): scan the viewer for an UNGATED read of ANY
/// [`VIEWER_FAIL_SEAM_TOKENS`] entry. Reuses the cfg-attribute-aware
/// [`classify_cfg_gated_token`] (same brace-depth / `#[cfg(...)]` discipline as the
/// pubkey + autoconfirm guards) once per token. A missing file is "nothing to scan".
pub fn scan_viewer_fail_seam_guard(workspace_root: &Path) -> anyhow::Result<Vec<String>> {
    let mut findings = Vec::new();
    for rel in VIEWER_FAIL_SEAM_GUARDED_SOURCES {
        let path = workspace_root.join(rel);
        if !path.is_file() {
            continue;
        }
        let src = std::fs::read_to_string(&path)?;
        for token in VIEWER_FAIL_SEAM_TOKENS {
            if let Some(line) = classify_cfg_gated_token(&src, token) {
                findings.push(format!(
                    "{}: `{token}` fault-injection seam read is NOT behind a `#[cfg(...)]` gate \
                     — it would ship a degrade backdoor in a release binary (slice-16 / ADR-053 \
                     + slice-17 / ADR-054 + slice-18 / ADR-055 §Earned-Trust): {}",
                    path.display(),
                    line
                ));
            }
        }
    }
    Ok(findings)
}

// ---------------------------------------------------------------------------
// review_app_test_fault_seam (review-app-repos-and-accounts, DWD-RRA-16)
// ---------------------------------------------------------------------------
// `REVIEW_APP_TEST_FAULT` lets the MG-3 acceptance scenario cut the v1 -> v2
// store update off just before COMMIT. A release binary refuses to start with
// the variable set (config.rs `TestFaultInRelease`), and must not even know
// the fault names: every occurrence of a fault name sits behind a
// `#[cfg(...)]` gate, like the viewer fault seams above.

/// The fault names the review app's development build honours, each with
/// the store variant it maps to (review R7): a release build must not even
/// hold the variant. `refuse_*` name a scan write the store refuses: every
/// time it is called (fix-repos-read-truthful S1), or — `*_after_first` —
/// every time after the run's first mark (fix-repos-read-across-resume S1).
const REVIEW_APP_TEST_FAULT_TOKENS: &[&str] = &[
    "migrate_before_commit",
    "StopBeforeCommit",
    "refuse_mark_repo_read",
    "RefuseMarkRepoRead",
    "refuse_mark_repo_read_after_first",
    "RefuseMarkRepoReadAfterFirst",
    "refuse_record_account_checks",
    "RefuseRecordAccountChecks",
];

/// The source trees the review-app test-fault guard scans.
const REVIEW_APP_TEST_FAULT_GUARDED_DIRS: &[&str] = &[
    "crates/openlore-review-app/src",
    "crates/adapter-review-store/src",
];

/// Effect shell for the review-app test-fault release-build guard: every
/// source under [`REVIEW_APP_TEST_FAULT_GUARDED_DIRS`] with an UNGATED
/// [`REVIEW_APP_TEST_FAULT_TOKENS`] entry. A missing tree is "nothing to scan".
pub fn scan_review_app_test_fault_guard(workspace_root: &Path) -> anyhow::Result<Vec<String>> {
    let mut findings = Vec::new();
    for dir in REVIEW_APP_TEST_FAULT_GUARDED_DIRS {
        for path in rust_sources_under(&workspace_root.join(dir)) {
            let src = std::fs::read_to_string(&path)?;
            for token in REVIEW_APP_TEST_FAULT_TOKENS {
                if let Some(line) = classify_cfg_gated_token(&src, token) {
                    findings.push(format!(
                        "{}: test fault `{token}` is NOT behind a `#[cfg(...)]` gate — a \
                         release binary would honour REVIEW_APP_TEST_FAULT \
                         (review_app_test_fault_seam, DWD-RRA-16): {}",
                        path.display(),
                        line
                    ));
                }
            }
        }
    }
    Ok(findings)
}

/// The `atproto/` Worker's npm manifests the no-IPLD/CBOR guard reads
/// (serverless-philosophy-federation, ADR-062 §1/§2).
const ATPROTO_NPM_MANIFESTS: &[&str] = &["atproto/package.json", "atproto/package-lock.json"];

/// Pure rule (ADR-062): the `atproto/` Worker is an OPAQUE byte store — the
/// Rust `claim-domain` is the SOLE canonicalizer, so the Worker must never
/// be able to decode, re-encode or CID a record. Returns every banned
/// package named anywhere in an npm manifest (`package.json` dependency keys
/// or `package-lock.json` `node_modules/<name>` keys, transitive included):
/// any `@ipld/*`, `multiformats`, or `cbor*` package. Sorted, de-duplicated.
pub fn classify_atproto_npm_manifest(manifest_text: &str) -> Vec<String> {
    json_object_keys(manifest_text)
        .iter()
        .map(|key| npm_package_name_of(key))
        .filter(|name| is_banned_atproto_package(name))
        .map(str::to_string)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

/// Every JSON object key (a string literal followed by `:`) in `text`.
fn json_object_keys(text: &str) -> Vec<String> {
    let bytes = text.as_bytes();
    let mut keys = Vec::new();
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] != b'"' {
            index += 1;
            continue;
        }
        let start = index + 1;
        let mut end = start;
        while end < bytes.len() && bytes[end] != b'"' {
            end += if bytes[end] == b'\\' { 2 } else { 1 };
        }
        let end = end.min(bytes.len());
        let after = text[end.saturating_add(1).min(text.len())..].trim_start();
        if after.starts_with(':') {
            keys.push(text[start..end].to_string());
        }
        index = end + 1;
    }
    keys
}

/// `node_modules/a/node_modules/@scope/b` → `@scope/b`; a bare name is itself.
fn npm_package_name_of(key: &str) -> &str {
    key.rsplit_once("node_modules/")
        .map_or(key, |(_, name)| name)
}

fn is_banned_atproto_package(name: &str) -> bool {
    name.starts_with("@ipld/") || name == "multiformats" || name.starts_with("cbor")
}

/// Effect shell for the `atproto/` no-IPLD/CBOR guard: read the Worker's
/// `package.json` + `package-lock.json` and report every banned package. A
/// missing manifest is "nothing to scan".
pub fn scan_atproto_npm_dependencies(workspace_root: &Path) -> anyhow::Result<Vec<String>> {
    let mut findings = Vec::new();
    for rel in ATPROTO_NPM_MANIFESTS {
        let path = workspace_root.join(rel);
        if !path.is_file() {
            continue;
        }
        let text = std::fs::read_to_string(&path)?;
        findings.extend(
            classify_atproto_npm_manifest(&text)
                .into_iter()
                .map(|name| {
                    format!(
                "{}: the atproto/ Worker depends on `{name}` — it must stay an OPAQUE byte \
                 store with no IPLD/CBOR/multiformats codec; Rust claim-domain is the SOLE \
                 canonicalizer (ADR-062 §1/§2)",
                path.display()
            )
                }),
        );
    }
    Ok(findings)
}

// -----------------------------------------------------------------------------
// `publish_write_capability_isolated` (serverless-philosophy-federation,
// ADR-062 §6 Earned-Trust STRUCTURAL layer, D-7 / DV-4)
// -----------------------------------------------------------------------------
//
// The instance capability is split by SUBTYPE (01-01): the READ-ONLY
// `InstanceReadPort` (probe / manifest / record reads) and its write-capable
// extension `PublishPort` (`put_record`). This rule is the structural half:
// ONLY the `openlore publish` verb module may name / construct / wire the
// write-capable port (`wiring::publish_port_for`, the owner-authed
// `HttpPublishAdapter::for_owner`, `dyn PublishPort`), plus the composition
// root that DEFINES that wiring. `verbs/peer_pull.rs`, the viewer, the card /
// read paths and every other crate must reach an instance ONLY through the
// read-only port. The crates that DEFINE the trait (`ports`) and implement it
// (`adapter-publish-http`) are out of scope.

/// The identifiers that name, construct or wire the write-capable publish
/// capability.
const PUBLISH_WRITE_CAPABILITY_TOKENS: &[&str] = &["publish_port_for", "for_owner", "PublishPort"];

/// The cross-instance pull verb (US-SF-006, ADR-062 §4/§6): it reads a PEER's
/// instance, so beyond the write-port tokens it may name no instance write
/// method and may not construct the HTTP adapter directly — its instance
/// transport can only be the read-only port handed out by
/// `wiring::instance_reader_for`.
const PEER_PULL_SOURCE: &str = "crates/cli/src/verbs/peer_pull.rs";

/// The extra identifiers forbidden in [`PEER_PULL_SOURCE`].
const PEER_PULL_INSTANCE_WRITE_TOKENS: &[&str] =
    &["put_record", "commit_manifest_entry", "HttpPublishAdapter"];

/// The ONLY sources (workspace-relative) allowed to reference a
/// [`PUBLISH_WRITE_CAPABILITY_TOKENS`] entry: the `openlore publish` verb and
/// the composition-root wiring it calls.
const PUBLISH_WRITE_CAPABILITY_ALLOWED_SOURCES: &[&str] = &[
    "crates/cli/src/verbs/publish.rs",
    "crates/cli/src/wiring.rs",
];

/// The crates that DEFINE the capability (trait + adapter) — not consumers,
/// so not scanned.
const PUBLISH_WRITE_CAPABILITY_DEFINING_CRATES: &[&str] =
    &["crates/ports/", "crates/adapter-publish-http/"];

/// Pure rule: every reference to the write-capable publish capability in
/// `source` (workspace-relative `rel_path`) that is NOT in an allowed or
/// defining source, as `line N: <code>` findings. Comment lines are ignored
/// (a doc mention is not a wiring).
pub fn classify_publish_write_capability(rel_path: &str, source: &str) -> Vec<String> {
    if !publish_write_capability_in_scope(rel_path) {
        return Vec::new();
    }
    let forbidden = forbidden_publish_tokens(rel_path);
    source
        .lines()
        .enumerate()
        .filter(|(_, line)| !line.trim_start().starts_with("//"))
        .filter_map(|(index, line)| {
            forbidden
                .iter()
                .find(|token| contains_word(line, token))
                .map(|token| format!("line {}: `{token}` in `{}`", index + 1, line.trim()))
        })
        .collect()
}

/// The write-capability tokens forbidden in `rel_path`: the write-port tokens
/// everywhere, plus the instance write methods / direct adapter construction
/// in the cross-instance pull verb.
fn forbidden_publish_tokens(rel_path: &str) -> Vec<&'static str> {
    let peer_pull_extra: &[&str] = if rel_path.replace('\\', "/") == PEER_PULL_SOURCE {
        PEER_PULL_INSTANCE_WRITE_TOKENS
    } else {
        &[]
    };
    PUBLISH_WRITE_CAPABILITY_TOKENS
        .iter()
        .chain(peer_pull_extra)
        .copied()
        .collect()
}

/// Is `rel_path` a CONSUMER of the instance capability that the rule polices
/// (i.e. neither an allowed publish source nor a defining crate)?
fn publish_write_capability_in_scope(rel_path: &str) -> bool {
    let rel_path = rel_path.replace('\\', "/");
    !PUBLISH_WRITE_CAPABILITY_ALLOWED_SOURCES.contains(&rel_path.as_str())
        && !PUBLISH_WRITE_CAPABILITY_DEFINING_CRATES
            .iter()
            .any(|prefix| rel_path.starts_with(prefix))
}

/// Effect shell for `publish_write_capability_isolated`: walk every
/// `crates/*/src/**/*.rs` under `workspace_root` and report each reference to
/// the write-capable publish capability outside the `openlore publish` verb.
pub fn scan_publish_write_capability(workspace_root: &Path) -> anyhow::Result<Vec<String>> {
    let crates_dir = workspace_root.join("crates");
    if !crates_dir.is_dir() {
        return Ok(Vec::new());
    }
    let mut findings = Vec::new();
    for entry in walkdir::WalkDir::new(&crates_dir).sort_by_file_name() {
        let entry = entry?;
        let path = entry.path();
        let rel_path = path
            .strip_prefix(workspace_root)
            .unwrap_or(path)
            .to_string_lossy()
            .replace('\\', "/");
        let is_crate_source = rel_path.split('/').nth(2) == Some("src");
        if !entry.file_type().is_file() || !rel_path.ends_with(".rs") || !is_crate_source {
            continue;
        }
        let source = std::fs::read_to_string(path)?;
        findings.extend(
            classify_publish_write_capability(&rel_path, &source)
                .into_iter()
                .map(|finding| {
                    format!(
                        "{rel_path}: {finding} — only the `openlore publish` verb may wire the \
                         write-capable PublishPort; every other verb and read path reaches an \
                         instance through the read-only InstanceReadPort \
                         (publish_write_capability_isolated, ADR-062 §6 / D-7)"
                    )
                }),
        );
    }
    Ok(findings)
}

// `contribution_links_append_only` + `adapter_github_holds_no_storage_port`
// (contributor-philosophy-inference DDD-5 / DDD-16).
//
// The `contribution_links` table is append-only: a link is added or refreshed
// by the snapshot upsert (`INSERT … ON CONFLICT … DO UPDATE`) and never
// deleted, dropped, truncated or rewritten by a bare `UPDATE`. And the
// GitHub adapter — the scraper's only network edge — names no storage or
// identity port, so a scrape can never write or sign on its own.

/// The append-only table the rule guards.
const CONTRIBUTION_LINKS_TABLE: &str = "contribution_links";

/// Statements that remove link rows or the table itself.
const DESTRUCTIVE_SQL_KEYWORDS: &[&str] = &["DELETE", "DROP", "TRUNCATE"];

/// Ports that store, sign or publish — or write or purge an identity-link
/// check (UC-8: the verb records, the adapter only reads) — none may appear
/// in `adapter-github`.
const STORAGE_AND_IDENTITY_PORTS: &[&str] = &[
    "StoragePort",
    "PeerStoragePort",
    "StoreReadPort",
    "IndexStorePort",
    "ContributionLinkPort",
    "IdentityPort",
    "IdentityResolvePort",
    "PdsPort",
    "PublishPort",
    "IdentityLinkCheckWritePort",
    "IdentityLinkCheckPurgePort",
];

/// Pure rule: `Some(excerpt)` iff one SQL literal names `contribution_links`
/// together with a `DELETE` / `DROP` / `TRUNCATE`, or with an `UPDATE` that
/// is not the upsert's `DO UPDATE` arm.
pub fn classify_contribution_links_literal(literal: &str) -> Option<String> {
    if !contains_word(literal, CONTRIBUTION_LINKS_TABLE) {
        return None;
    }
    let words: Vec<String> = literal
        .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .filter(|word| !word.is_empty())
        .map(str::to_ascii_uppercase)
        .collect();
    let destructive = words
        .iter()
        .any(|word| DESTRUCTIVE_SQL_KEYWORDS.contains(&word.as_str()));
    let bare_update = words
        .iter()
        .enumerate()
        .any(|(index, word)| word == "UPDATE" && (index == 0 || words[index - 1] != "DO"));
    (destructive || bare_update).then(|| excerpt_of(literal))
}

/// `syn` visitor collecting string literals of PRODUCTION code only: items
/// gated `#[cfg(test)]` (and `#[test]` fns) are skipped, so a test fixture
/// that resets the table is not a violation.
#[derive(Default)]
struct ProductionLiteralCollector {
    literals: Vec<String>,
    /// The literals of each macro call (nested calls' included), in order.
    macro_groups: Vec<Vec<String>>,
}

fn is_test_only(attrs: &[syn::Attribute]) -> bool {
    attrs.iter().any(|attr| {
        attr.path().is_ident("test")
            || (attr.path().is_ident("cfg")
                && attr
                    .parse_args::<syn::Ident>()
                    .is_ok_and(|ident| ident == "test"))
    })
}

impl<'ast> Visit<'ast> for ProductionLiteralCollector {
    fn visit_item_mod(&mut self, item: &'ast syn::ItemMod) {
        if !is_test_only(&item.attrs) {
            syn::visit::visit_item_mod(self, item);
        }
    }

    fn visit_item_fn(&mut self, item: &'ast syn::ItemFn) {
        if !is_test_only(&item.attrs) {
            syn::visit::visit_item_fn(self, item);
        }
    }

    fn visit_lit_str(&mut self, lit: &'ast syn::LitStr) {
        self.literals.push(lit.value());
    }

    /// Doc comments are prose, never SQL or a predicate: skipped. Every other
    /// attribute (`#[serde(rename = "…")]`, …) is read.
    fn visit_attribute(&mut self, attr: &'ast syn::Attribute) {
        if !attr.path().is_ident("doc") {
            syn::visit::visit_attribute(self, attr);
        }
    }

    /// A macro body (`format!`, `concat!`, `vec!`, …) is opaque tokens to
    /// syn; read it as comma-separated expressions so its literals count. A
    /// body that is no expression list (`json!({…})`, a `macro_rules!`
    /// transcriber) is walked token by token instead — every string literal
    /// still counts (fail closed). The call's literals are also kept as one
    /// group, so a predicate split across one call's literals is caught.
    fn visit_macro(&mut self, mac: &'ast syn::Macro) {
        let first = self.literals.len();
        let args = mac.parse_body_with(
            syn::punctuated::Punctuated::<syn::Expr, syn::Token![,]>::parse_terminated,
        );
        match args {
            Ok(args) => args.iter().for_each(|arg| self.visit_expr(arg)),
            Err(_) => self.literals.extend(string_literals_of(mac.tokens.clone())),
        }
        self.macro_groups.push(self.literals[first..].to_vec());
    }
}

/// Is `group` the `[doc = "…"]` body of a doc attribute (a `///` comment
/// inside a macro body)? Doc prose is skipped, as in parsed code.
fn is_doc_attribute_body(group: &proc_macro2::Group) -> bool {
    group.delimiter() == proc_macro2::Delimiter::Bracket
        && matches!(
            group.stream().into_iter().next(),
            Some(proc_macro2::TokenTree::Ident(ident)) if ident == "doc"
        )
}

/// Every string literal (normal or raw, decoded) of a token stream,
/// descending into delimited groups; doc attributes skipped.
fn string_literals_of(tokens: proc_macro2::TokenStream) -> Vec<String> {
    tokens
        .into_iter()
        .flat_map(|tree| match tree {
            proc_macro2::TokenTree::Group(group) if is_doc_attribute_body(&group) => Vec::new(),
            proc_macro2::TokenTree::Group(group) => string_literals_of(group.stream()),
            proc_macro2::TokenTree::Literal(literal) => match syn::Lit::new(literal) {
                syn::Lit::Str(string) => vec![string.value()],
                _ => Vec::new(),
            },
            proc_macro2::TokenTree::Ident(_) | proc_macro2::TokenTree::Punct(_) => Vec::new(),
        })
        .collect()
}

/// Every `.rs` file under `dir` (sorted), or none when `dir` is absent.
fn rust_sources_under(dir: &Path) -> Vec<PathBuf> {
    if !dir.is_dir() {
        return Vec::new();
    }
    walkdir::WalkDir::new(dir)
        .sort_by_file_name()
        .into_iter()
        .filter_map(Result::ok)
        .map(walkdir::DirEntry::into_path)
        .filter(|path| path.is_file() && path.extension().is_some_and(|e| e == "rs"))
        .collect()
}

/// Effect shell for `contribution_links_append_only`: classify every
/// production SQL literal of `adapter-duckdb`.
pub fn scan_contribution_links_append_only(workspace_root: &Path) -> anyhow::Result<Vec<String>> {
    let mut findings = Vec::new();
    for path in rust_sources_under(&workspace_root.join("crates/adapter-duckdb/src")) {
        let source = std::fs::read_to_string(&path)?;
        let file = syn::parse_file(&source)
            .map_err(|e| anyhow::anyhow!("syn parse {}: {e}", path.display()))?;
        let mut collector = ProductionLiteralCollector::default();
        collector.visit_file(&file);
        findings.extend(
            collector
                .literals
                .iter()
                .filter_map(|literal| classify_contribution_links_literal(literal))
                .map(|excerpt| {
                    format!(
                        "{}: SQL deletes, drops, truncates or bare-updates `contribution_links`, \
                         which is append-only — only the snapshot upsert may write it \
                         (contribution_links_append_only, DDD-5 / DDD-16): {excerpt}",
                        path.display()
                    )
                }),
        );
    }
    Ok(findings)
}

/// Pure rule: every non-comment line of an `adapter-github` source naming a
/// storage / identity port, as `line N: <code>` findings.
pub fn classify_adapter_github_port_reference(source: &str) -> Vec<String> {
    source
        .lines()
        .enumerate()
        .filter(|(_, line)| !line.trim_start().starts_with("//"))
        .filter_map(|(index, line)| {
            STORAGE_AND_IDENTITY_PORTS
                .iter()
                .find(|port| contains_word(line, port))
                .map(|port| format!("line {}: `{port}` in `{}`", index + 1, line.trim()))
        })
        .collect()
}

/// Effect shell for `adapter_github_holds_no_storage_port`.
pub fn scan_adapter_github_port_references(workspace_root: &Path) -> anyhow::Result<Vec<String>> {
    let mut findings = Vec::new();
    for path in rust_sources_under(&workspace_root.join("crates/adapter-github/src")) {
        let source = std::fs::read_to_string(&path)?;
        findings.extend(
            classify_adapter_github_port_reference(&source)
                .into_iter()
                .map(|finding| {
                    format!(
                        "{}: {finding} — adapter-github may name no storage / identity port; \
                         a scrape reads GitHub and nothing else \
                         (adapter_github_holds_no_storage_port, DDD-16 / I-SCR-1)",
                        path.display()
                    )
                }),
        );
    }
    Ok(findings)
}

// -----------------------------------------------------------------------------
// Identity-link check rules (github-did-identity-link, ADR-085 §7 Enforcement)
// -----------------------------------------------------------------------------
//
// * `identity_link_checks_insert_only`: no production SQL updates, deletes or
//   truncates `identity_link_checks` outside the purge adapter — a check is a
//   recorded observation, and "latest" is a read, never an overwrite. Checked
//   per literal and per file, so SQL split across literals is caught too.
// * `identity_link_readers_hold_no_write_handle`: the `identity list` module
//   names no check-write or purge port (type, method or wiring slot), no
//   store, no `IdentityPort`, no `GithubPort` and not the whole `Wiring`; the
//   `infer people` module names no check-write or purge port, method or slot
//   (its `--sign` path holds signing by design). Neither — nor `identity
//   verify` — glob-imports, which would hide a forbidden name. The viewer
//   (`crates/adapter-http-viewer/src/**`, github-did-identity-link slice 4,
//   C-VL-1) names no check-write, purge or signing handle; its `GithubPort`
//   stays allowed (`POST /scrape` uses it).
// * `identity_link_purge_only_in_forget_verb`: the purge port, its method and
//   its wiring slot are named only by the `identity forget` verb, besides the
//   port's definition, its adapter and the composition root.
// * `identity_verify_holds_no_storage_or_signing_handle`: the `identity
//   verify` module reads lineage through `LinkLineageReadPort` only — it names
//   no `StoragePort`, no `IdentityPort` / signing or publish entry point, no
//   purge and not the whole `Wiring` (C-GDL-6). Its check-write and GitHub
//   handles are by design (it appends re-checks from fresh reads).

/// The insert-only check table.
const IDENTITY_LINK_CHECKS_TABLE: &str = "identity_link_checks";

/// The one source allowed to delete checks (`identity forget`'s purge).
const IDENTITY_LINK_PURGE_SOURCE: &str = "crates/adapter-duckdb/src/identity_link_purge.rs";

/// Statements that rewrite or remove check rows.
const CHECK_REWRITING_SQL_KEYWORDS: &[&str] = &["UPDATE", "DELETE", "TRUNCATE"];

/// Does `literal` hold an `UPDATE` (an upsert's `DO UPDATE` included),
/// `DELETE` or `TRUNCATE` keyword (any case)?
fn holds_rewriting_keyword(literal: &str) -> bool {
    literal
        .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .map(str::to_ascii_uppercase)
        .any(|word| CHECK_REWRITING_SQL_KEYWORDS.contains(&word.as_str()))
}

/// Pure rule: `Some(excerpt)` iff one SQL literal names `identity_link_checks`
/// together with an `UPDATE` (an upsert's `DO UPDATE` included), `DELETE` or
/// `TRUNCATE`.
pub fn classify_identity_link_checks_literal(literal: &str) -> Option<String> {
    (contains_word(literal, IDENTITY_LINK_CHECKS_TABLE) && holds_rewriting_keyword(literal))
        .then(|| excerpt_of(literal))
}

/// Pure rule over one file's production literals: `Some(excerpt)` iff some
/// literal names `identity_link_checks` and some literal (the same or
/// another) holds a rewriting keyword — SQL assembled from split literals
/// (`concat!`, `format!`, a table-name const) cannot slip past the
/// per-literal rule. The excerpt is the first rewriting literal.
pub fn classify_identity_link_checks_source(literals: &[String]) -> Option<String> {
    let names_the_table = literals
        .iter()
        .any(|literal| contains_word(literal, IDENTITY_LINK_CHECKS_TABLE));
    let rewriting = literals
        .iter()
        .find(|literal| holds_rewriting_keyword(literal));
    names_the_table
        .then_some(rewriting)
        .flatten()
        .map(|literal| excerpt_of(literal))
}

/// Production string literals of one Rust source (test modules skipped),
/// with each macro call's literals grouped.
fn production_literals(path: &Path) -> anyhow::Result<ProductionLiteralCollector> {
    let source = std::fs::read_to_string(path)?;
    let file = syn::parse_file(&source)
        .map_err(|e| anyhow::anyhow!("syn parse {}: {e}", path.display()))?;
    let mut collector = ProductionLiteralCollector::default();
    collector.visit_file(&file);
    Ok(collector)
}

/// Effect shell for `identity_link_checks_insert_only`: every production SQL
/// literal under `crates/*/src`, the purge adapter excepted.
pub fn scan_identity_link_checks_insert_only(workspace_root: &Path) -> anyhow::Result<Vec<String>> {
    let purge_source = workspace_root.join(IDENTITY_LINK_PURGE_SOURCE);
    let mut findings = Vec::new();
    for path in rust_sources_under(&workspace_root.join("crates")) {
        if path == purge_source || !path.components().any(|c| c.as_os_str() == "src") {
            continue;
        }
        let literals = production_literals(&path)?.literals;
        let per_literal: Vec<String> = literals
            .iter()
            .filter_map(|literal| classify_identity_link_checks_literal(literal))
            .collect();
        let excerpts = if per_literal.is_empty() {
            classify_identity_link_checks_source(&literals)
                .into_iter()
                .collect()
        } else {
            per_literal
        };
        findings.extend(excerpts.into_iter().map(|excerpt| {
            format!(
                "{}: SQL updates, deletes or truncates `identity_link_checks`, which is \
                         insert-only — only {IDENTITY_LINK_PURGE_SOURCE} may delete checks \
                         (identity_link_checks_insert_only, ADR-085 §7): {excerpt}",
                path.display()
            )
        }));
    }
    Ok(findings)
}

// -----------------------------------------------------------------------------
// Repo authority check rules (owner-only-signing, ADR-087 §5)
// -----------------------------------------------------------------------------
//
// * `repo_authority_checks_insert_only`: no production SQL anywhere updates,
//   deletes or truncates `repo_authority_checks` — an observation is recorded
//   once and "latest" is a read. Unlike `identity_link_checks` there is no
//   purge exception. Checked per literal and per file, as above.

/// The insert-only repo observation table.
const REPO_AUTHORITY_CHECKS_TABLE: &str = "repo_authority_checks";

/// Pure rule: `Some(excerpt)` iff one SQL literal names
/// `repo_authority_checks` together with an `UPDATE` (an upsert's `DO UPDATE`
/// included), `DELETE` or `TRUNCATE`.
pub fn classify_repo_authority_checks_literal(literal: &str) -> Option<String> {
    (contains_word(literal, REPO_AUTHORITY_CHECKS_TABLE) && holds_rewriting_keyword(literal))
        .then(|| excerpt_of(literal))
}

/// Pure rule over one file's production literals: `Some(excerpt)` iff some
/// literal names `repo_authority_checks` and some literal holds a rewriting
/// keyword (SQL split across literals). The excerpt is the first rewriting
/// literal.
pub fn classify_repo_authority_checks_source(literals: &[String]) -> Option<String> {
    let names_the_table = literals
        .iter()
        .any(|literal| contains_word(literal, REPO_AUTHORITY_CHECKS_TABLE));
    let rewriting = literals
        .iter()
        .find(|literal| holds_rewriting_keyword(literal));
    names_the_table
        .then_some(rewriting)
        .flatten()
        .map(|literal| excerpt_of(literal))
}

/// Effect shell for `repo_authority_checks_insert_only`: every production SQL
/// literal under `crates/*/src`, no exception.
pub fn scan_repo_authority_checks_insert_only(
    workspace_root: &Path,
) -> anyhow::Result<Vec<String>> {
    let mut findings = Vec::new();
    for path in rust_sources_under(&workspace_root.join("crates")) {
        if !path.components().any(|c| c.as_os_str() == "src") {
            continue;
        }
        let literals = production_literals(&path)?.literals;
        let per_literal: Vec<String> = literals
            .iter()
            .filter_map(|literal| classify_repo_authority_checks_literal(literal))
            .collect();
        let excerpts = if per_literal.is_empty() {
            classify_repo_authority_checks_source(&literals)
                .into_iter()
                .collect()
        } else {
            per_literal
        };
        findings.extend(excerpts.into_iter().map(|excerpt| {
            format!(
                "{}: SQL updates, deletes or truncates `repo_authority_checks`, which is \
                 insert-only (repo_authority_checks_insert_only, ADR-087 §5): {excerpt}",
                path.display()
            )
        }));
    }
    Ok(findings)
}

/// The `identity list` verb module and what it may not name.
const IDENTITY_LIST_SOURCE: &str = "crates/cli/src/verbs/identity_list.rs";
const IDENTITY_LIST_FORBIDDEN_TOKENS: &[&str] = &[
    "IdentityLinkCheckWritePort",
    "IdentityLinkCheckPurgePort",
    "record_check",
    "purge_subject",
    "identity_link_check_writes",
    "identity_link_check_purge",
    "StoragePort",
    "DuckDbStorageAdapter",
    "IdentityPort",
    "GithubPort",
    // github-proof-social-accounts: a listing shows what this reader already
    // recorded, so it reaches no public resolver either (ADR-085 §6).
    "IdentityLookupPort",
    "identity_lookup",
    "Wiring",
];

/// The `infer people` verb module and what it may not name: the check-write
/// and purge ports, their methods and their wiring slots.
const INFER_PEOPLE_SOURCE: &str = "crates/cli/src/verbs/infer_people.rs";
const INFER_PEOPLE_FORBIDDEN_TOKENS: &[&str] = &[
    "IdentityLinkCheckWritePort",
    "IdentityLinkCheckPurgePort",
    "record_check",
    "purge_subject",
    "identity_link_check_writes",
    "identity_link_check_purge",
];

/// The viewer adapter's sources, which show linked identities (slice 4,
/// C-VL-1), and what they may not name: the check-write and purge ports,
/// their methods and wiring slots, and the signing surface. Not `GithubPort`:
/// the viewer keeps it for `POST /scrape`.
const VIEWER_ADAPTER_SOURCES: &str = "crates/adapter-http-viewer/src";
const VIEWER_ADAPTER_FORBIDDEN_TOKENS: &[&str] = &[
    "IdentityLinkCheckWritePort",
    "IdentityLinkCheckPurgePort",
    "record_check",
    "purge_subject",
    "identity_link_check_writes",
    "identity_link_check_purge",
    "IdentityPort",
    "sign_and_keep",
    "publish_signed_claim",
];

/// Pure rule: every glob import (`use …::*;`, `use a::{B, *};`, a glob
/// nested in braces or spread over lines) as a `line N: …` finding, read
/// from the parsed `use` items — a glob hides which names a module holds, so
/// the forbidden-name rules could not see them. Comments are not items, so a
/// commented-out glob is no import. An unparseable source is itself a
/// finding (fail closed).
pub fn classify_glob_imports(source: &str) -> Vec<String> {
    let file = match syn::parse_file(source) {
        Ok(file) => file,
        Err(error) => {
            return vec![format!(
                "unparseable source, glob imports unchecked: {error}"
            )]
        }
    };
    let mut collector = GlobImportCollector { lines: Vec::new() };
    collector.visit_file(&file);
    let source_lines: Vec<&str> = source.lines().collect();
    collector
        .lines
        .into_iter()
        .map(|line| {
            let code = source_lines.get(line - 1).map_or("", |code| code.trim());
            format!("line {line}: glob import in `{code}`")
        })
        .collect()
}

/// `syn` visitor collecting the source line of every `*` in a `use` tree.
struct GlobImportCollector {
    lines: Vec<usize>,
}

impl<'ast> Visit<'ast> for GlobImportCollector {
    fn visit_use_glob(&mut self, glob: &'ast syn::UseGlob) {
        self.lines.push(glob.star_token.spans[0].start().line);
    }
}

/// A line's forbidden names and glob imports.
fn reader_findings(source: &str, tokens: &[&str]) -> Vec<String> {
    let mut findings = classify_forbidden_words(source, tokens);
    findings.extend(classify_glob_imports(source));
    findings
}

/// Pure rule: every non-comment line naming one of `tokens` as a whole word.
pub fn classify_forbidden_words(source: &str, tokens: &[&str]) -> Vec<String> {
    source
        .lines()
        .enumerate()
        .filter(|(_, line)| !line.trim_start().starts_with("//"))
        .flat_map(|(index, line)| {
            tokens
                .iter()
                .filter(move |token| contains_word(line, token))
                .map(move |token| format!("line {}: `{token}` in `{}`", index + 1, line.trim()))
        })
        .collect()
}

/// Effect shell for `identity_link_readers_hold_no_write_handle`.
pub fn scan_identity_link_readers_hold_no_write_handle(
    workspace_root: &Path,
) -> anyhow::Result<Vec<String>> {
    let mut findings = Vec::new();
    for (rel_path, tokens) in [
        (IDENTITY_LIST_SOURCE, IDENTITY_LIST_FORBIDDEN_TOKENS),
        (INFER_PEOPLE_SOURCE, INFER_PEOPLE_FORBIDDEN_TOKENS),
    ] {
        let path = workspace_root.join(rel_path);
        if !path.is_file() {
            continue;
        }
        let source = std::fs::read_to_string(&path)?;
        findings.extend(reader_findings(&source, tokens).into_iter().map(|finding| {
            format!(
                "{rel_path}: {finding} — a reader holds no check-write, purge, signing \
                         or GitHub handle (identity_link_readers_hold_no_write_handle, ADR-085 §7)"
            )
        }));
    }
    for path in rust_sources_under(&workspace_root.join(VIEWER_ADAPTER_SOURCES)) {
        let source = std::fs::read_to_string(&path)?;
        let rel_path = path
            .strip_prefix(workspace_root)
            .unwrap_or(&path)
            .display()
            .to_string();
        findings.extend(
            classify_forbidden_words(&source, VIEWER_ADAPTER_FORBIDDEN_TOKENS)
                .into_iter()
                .map(|finding| {
                    format!(
                        "{rel_path}: {finding} — the viewer shows linked identities holding no \
                         check-write, purge or signing handle \
                         (identity_link_readers_hold_no_write_handle, C-VL-1)"
                    )
                }),
        );
    }
    Ok(findings)
}

// -----------------------------------------------------------------------------
// Authority readers (owner-only-signing, ADR-087 §5, DESIGN capability table)
// -----------------------------------------------------------------------------
//
// * `authority_readers_hold_no_write_handle`: the reader verbs (`graph
//   query`, `search`, `identity list`, `infer people`, `candidates list`),
//   the one judge they and `authority verify` share (`reader_authority`) and
//   the viewer adapter name no repo-authority-check or identity-link-check
//   write port, wiring slot, write method or recheck handle. Only `authority
//   verify`, `identity verify` and the `--sign` import paths (`scrape github`,
//   `scrape person`) may hold them.

/// The reader verb modules and their shared judge (a module not yet written
/// is skipped).
const AUTHORITY_READER_SOURCES: &[&str] = &[
    "crates/cli/src/verbs/graph_query.rs",
    "crates/cli/src/verbs/search.rs",
    "crates/cli/src/verbs/identity_list.rs",
    "crates/cli/src/verbs/infer_people.rs",
    "crates/cli/src/verbs/candidates.rs",
    "crates/cli/src/reader_authority.rs",
];

/// What a reader may not name: the check-write ports, their wiring slots,
/// their write methods and the handles that bundle them.
const AUTHORITY_READER_FORBIDDEN_TOKENS: &[&str] = &[
    "RepoAuthorityCheckWritePort",
    "repo_authority_check_writes",
    "authority_recheck_handles",
    "IdentityLinkCheckWritePort",
    "identity_link_check_writes",
    "record_check",
    "link_recheck_handles",
    "refresh_signers_own_link",
    "recheck_and_record",
];

/// Effect shell for `authority_readers_hold_no_write_handle`.
pub fn scan_authority_readers_hold_no_write_handle(
    workspace_root: &Path,
) -> anyhow::Result<Vec<String>> {
    let verb_sources = AUTHORITY_READER_SOURCES
        .iter()
        .map(|rel_path| workspace_root.join(rel_path))
        .filter(|path| path.is_file());
    let viewer_sources = rust_sources_under(&workspace_root.join(VIEWER_ADAPTER_SOURCES));
    let mut findings = Vec::new();
    for path in verb_sources.chain(viewer_sources) {
        let source = std::fs::read_to_string(&path)?;
        let rel_path = path
            .strip_prefix(workspace_root)
            .unwrap_or(&path)
            .display()
            .to_string();
        findings.extend(
            classify_forbidden_words(&source, AUTHORITY_READER_FORBIDDEN_TOKENS)
                .into_iter()
                .map(|finding| {
                    format!(
                        "{rel_path}: {finding} — a reader holds no repo-authority or \
                         identity-link check-write handle (authority_readers_hold_no_write_handle, \
                         ADR-087 §5)"
                    )
                }),
        );
    }
    Ok(findings)
}

// -----------------------------------------------------------------------------
// Imported candidates (owner-only-signing slice 5, OOS-D12 B, C-OOS-7)
// -----------------------------------------------------------------------------
//
// * `imported_candidates_not_in_scoring_or_inference`: what imports derived is
//   a local, insert-only record that never weighs and never feeds inference.
//   (a) No production SQL outside the imported-candidate adapter and its
//   migration reads or writes `imported_candidates`; (b) no production SQL
//   anywhere updates, deletes or truncates it; (c) the scoring and inference
//   sources name none of its ports, types, wiring slots or the table; (d)
//   `candidates list` holds the read port only — no write port, store, signer
//   or GitHub.

/// The kept-candidates table.
const IMPORTED_CANDIDATES_TABLE: &str = "imported_candidates";

/// The only sources whose SQL may name the table.
const IMPORTED_CANDIDATES_HOMES: &[&str] = &[
    "crates/adapter-duckdb/src/imported_candidates.rs",
    "crates/adapter-duckdb/src/schema_v9.rs",
];

/// Words that make a literal SQL (any case).
const SQL_STATEMENT_KEYWORDS: &[&str] = &[
    "SELECT", "FROM", "JOIN", "INSERT", "INTO", "UPDATE", "DELETE", "TRUNCATE",
];

/// The scoring and inference sources (a file or a tree; missing ones skipped).
const SCORING_AND_INFERENCE_SOURCES: &[&str] = &[
    "crates/scoring/src",
    "crates/scraper-domain/src",
    "crates/cli/src/verbs/infer_people.rs",
    "crates/cli/src/verbs/graph_query.rs",
    "crates/adapter-http-viewer/src",
];

/// What scoring and inference may not name.
const IMPORTED_CANDIDATE_TOKENS: &[&str] = &[
    IMPORTED_CANDIDATES_TABLE,
    "ImportedCandidateReadPort",
    "ImportedCandidateWritePort",
    "ImportedCandidate",
    "KeptCandidate",
    "CandidateImport",
    "DuckDbImportedCandidateAdapter",
    "imported_candidate_adapter",
    "imported_candidate_writes",
];

/// The `candidates list` verb and what it may not name.
const CANDIDATES_LIST_SOURCE: &str = "crates/cli/src/verbs/candidates.rs";
const CANDIDATES_LIST_FORBIDDEN_TOKENS: &[&str] = &[
    "ImportedCandidateWritePort",
    "imported_candidate_writes",
    "record_import",
    "StoragePort",
    "DuckDbStorageAdapter",
    "IdentityPort",
    "GithubPort",
    // github-proof-social-accounts: a listing shows what this reader already
    // recorded, so it reaches no public resolver either (ADR-085 §6).
    "IdentityLookupPort",
    "identity_lookup",
    "Wiring",
];

fn holds_sql_keyword(literal: &str) -> bool {
    literal
        .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .map(str::to_ascii_uppercase)
        .any(|word| SQL_STATEMENT_KEYWORDS.contains(&word.as_str()))
}

/// Pure rule over one production SQL literal of `rel_path`: why it breaks
/// (a) or (b), if it does. A literal naming the table without SQL (a probe
/// label) is no statement.
pub fn classify_imported_candidates_literal(rel_path: &str, literal: &str) -> Option<String> {
    if !contains_word(literal, IMPORTED_CANDIDATES_TABLE) {
        return None;
    }
    if holds_rewriting_keyword(literal) {
        return Some(format!(
            "SQL updates, deletes or truncates `imported_candidates`, which is insert-only: {}",
            excerpt_of(literal)
        ));
    }
    let at_home = IMPORTED_CANDIDATES_HOMES.contains(&rel_path);
    (!at_home && holds_sql_keyword(literal)).then(|| {
        format!(
            "SQL names `imported_candidates` outside its adapter — scoring and inference never \
             read imported candidates: {}",
            excerpt_of(literal)
        )
    })
}

fn relative_display(workspace_root: &Path, path: &Path) -> String {
    path.strip_prefix(workspace_root)
        .unwrap_or(path)
        .display()
        .to_string()
}

fn sources_at(workspace_root: &Path, rel_path: &str) -> Vec<PathBuf> {
    let path = workspace_root.join(rel_path);
    if path.is_file() {
        vec![path]
    } else {
        rust_sources_under(&path)
    }
}

/// Effect shell for `imported_candidates_not_in_scoring_or_inference`.
pub fn scan_imported_candidates_not_in_scoring_or_inference(
    workspace_root: &Path,
) -> anyhow::Result<Vec<String>> {
    const RULE: &str = "imported_candidates_not_in_scoring_or_inference, C-OOS-7";
    let mut findings = Vec::new();
    for path in rust_sources_under(&workspace_root.join("crates")) {
        if !path.components().any(|c| c.as_os_str() == "src") {
            continue;
        }
        let rel_path = relative_display(workspace_root, &path);
        let literals = production_literals(&path)?.literals;
        findings.extend(
            literals
                .iter()
                .filter_map(|literal| classify_imported_candidates_literal(&rel_path, literal))
                .map(|finding| format!("{rel_path}: {finding} ({RULE})")),
        );
    }
    for path in SCORING_AND_INFERENCE_SOURCES
        .iter()
        .flat_map(|rel_path| sources_at(workspace_root, rel_path))
    {
        let rel_path = relative_display(workspace_root, &path);
        let source = std::fs::read_to_string(&path)?;
        findings.extend(
            classify_forbidden_words(&source, IMPORTED_CANDIDATE_TOKENS)
                .into_iter()
                .map(|finding| {
                    format!(
                        "{rel_path}: {finding} — scoring and inference never read imported \
                         candidates ({RULE})"
                    )
                }),
        );
    }
    let candidates_list = workspace_root.join(CANDIDATES_LIST_SOURCE);
    if candidates_list.is_file() {
        let source = std::fs::read_to_string(&candidates_list)?;
        findings.extend(
            reader_findings(&source, CANDIDATES_LIST_FORBIDDEN_TOKENS)
                .into_iter()
                .map(|finding| {
                    format!(
                        "{CANDIDATES_LIST_SOURCE}: {finding} — `candidates list` holds the read \
                         port only: no write port, store, signer or GitHub ({RULE})"
                    )
                }),
        );
    }
    Ok(findings)
}

// -----------------------------------------------------------------------------
// Scoring callers (owner-only-signing, ADR-086 §8)
// -----------------------------------------------------------------------------
//
// * `scoring_callers_use_score_attested`: the CLI and the viewer adapter weigh
//   only through `scoring::score_attested`; neither names `scoring::score`
//   (a call, a path or an import), so no reader can weigh a counter, a
//   withdrawal, a link or an unattested `github:` assertion.

/// The source trees whose scoring must go through `score_attested`.
const SCORING_CALLER_SOURCES: &[&str] = &["crates/cli/src", "crates/adapter-http-viewer/src"];

/// Pure rule: every place `source` names `scoring::score` itself — a path in
/// an expression or type, or an import — as a `line N: …` finding.
/// Comments are not code. An unparseable source is itself a finding (fail
/// closed).
pub fn classify_direct_score_uses(source: &str) -> Vec<String> {
    let file = match syn::parse_file(source) {
        Ok(file) => file,
        Err(error) => {
            return vec![format!(
                "unparseable source, scoring calls unchecked: {error}"
            )]
        }
    };
    let mut collector = DirectScoreCollector { lines: Vec::new() };
    collector.visit_file(&file);
    let source_lines: Vec<&str> = source.lines().collect();
    collector
        .lines
        .into_iter()
        .map(|line| {
            let code = source_lines.get(line - 1).map_or("", |code| code.trim());
            format!("line {line}: `scoring::score` in `{code}`")
        })
        .collect()
}

/// `syn` visitor collecting the line of every path or import naming
/// `scoring::score`.
struct DirectScoreCollector {
    lines: Vec<usize>,
}

impl<'ast> Visit<'ast> for DirectScoreCollector {
    fn visit_path(&mut self, path: &'ast syn::Path) {
        let names_score = path
            .segments
            .iter()
            .zip(path.segments.iter().skip(1))
            .find(|(first, second)| first.ident == "scoring" && second.ident == "score");
        if let Some((_, score)) = names_score {
            self.lines.push(score.ident.span().start().line);
        }
        syn::visit::visit_path(self, path);
    }

    fn visit_use_path(&mut self, use_path: &'ast syn::UsePath) {
        if use_path.ident == "scoring" {
            self.lines.extend(imported_score_lines(&use_path.tree));
        }
        syn::visit::visit_use_path(self, use_path);
    }
}

/// The lines where a `use scoring::…` tree imports `score` itself.
fn imported_score_lines(tree: &syn::UseTree) -> Vec<usize> {
    match tree {
        syn::UseTree::Name(name) if name.ident == "score" => {
            vec![name.ident.span().start().line]
        }
        syn::UseTree::Rename(rename) if rename.ident == "score" => {
            vec![rename.ident.span().start().line]
        }
        syn::UseTree::Group(group) => group.items.iter().flat_map(imported_score_lines).collect(),
        _ => Vec::new(),
    }
}

/// Effect shell for `scoring_callers_use_score_attested`.
pub fn scan_scoring_callers_use_score_attested(
    workspace_root: &Path,
) -> anyhow::Result<Vec<String>> {
    let mut findings = Vec::new();
    for path in SCORING_CALLER_SOURCES
        .iter()
        .flat_map(|rel_dir| rust_sources_under(&workspace_root.join(rel_dir)))
    {
        let source = std::fs::read_to_string(&path)?;
        let rel_path = path
            .strip_prefix(workspace_root)
            .unwrap_or(&path)
            .display()
            .to_string();
        findings.extend(
            classify_direct_score_uses(&source)
                .into_iter()
                .map(|finding| {
                    format!(
                        "{rel_path}: {finding} — readers weigh only through \
                         scoring::score_attested (scoring_callers_use_score_attested, ADR-086 §8)"
                    )
                }),
        );
    }
    Ok(findings)
}

/// The `identity verify` verb module and what it may not name: the whole
/// store, signing and publishing, the purge, and the whole wiring.
const IDENTITY_VERIFY_SOURCE: &str = "crates/cli/src/verbs/identity_verify.rs";
const IDENTITY_VERIFY_FORBIDDEN_TOKENS: &[&str] = &[
    "StoragePort",
    "IdentityPort",
    "sign_and_keep",
    "publish_signed_claim",
    "PdsPort",
    "IdentityLinkCheckPurgePort",
    "purge_subject",
    "identity_link_check_purge",
    "Wiring",
];

/// Effect shell for `identity_verify_holds_no_storage_or_signing_handle`.
pub fn scan_identity_verify_holds_no_storage_or_signing_handle(
    workspace_root: &Path,
) -> anyhow::Result<Vec<String>> {
    let path = workspace_root.join(IDENTITY_VERIFY_SOURCE);
    if !path.is_file() {
        return Ok(Vec::new());
    }
    let source = std::fs::read_to_string(&path)?;
    Ok(reader_findings(&source, IDENTITY_VERIFY_FORBIDDEN_TOKENS)
        .into_iter()
        .map(|finding| {
            format!(
                "{IDENTITY_VERIFY_SOURCE}: {finding} — `identity verify` reads lineage \
                     through LinkLineageReadPort and holds no store, signing, publish or purge \
                     handle (identity_verify_holds_no_storage_or_signing_handle, C-GDL-6)"
            )
        })
        .collect())
}

/// The review app's link preview route and what it may not name: the stored
/// GitHub verification (the port and its methods). The proof of a link is
/// the route's own fresh read, never the `github_links` row (C-GDL-10,
/// ADR-085 §2, U-26). Nor the claim-publish path (F-03, 03-05): the link
/// confirm admits its plan only through `restore_link_plan`, never
/// `restore_plan`, the queue's `owner_can_publish` gate, or the suggestion
/// state change of `mark_published` / `change_state`. The executor that
/// writes the confirmed link (`execute_link`) is held to the same rule.
const LINK_PREVIEW_ROUTE_SOURCES: &[&str] = &[
    "crates/openlore-review-app/src/routes/github_link.rs",
    "crates/openlore-review-app/src/executor.rs",
];
const LINK_PREVIEW_ROUTE_FORBIDDEN_TOKENS: &[&str] = &[
    "GithubLinkPort",
    "github_link",
    "record_verified_link",
    "mark_link_unverified",
    "restore_plan",
    "owner_can_publish",
    "mark_published",
    "change_state",
];

/// Effect shell for `link_preview_proves_from_a_fresh_read`.
pub fn scan_link_preview_proves_from_a_fresh_read(
    workspace_root: &Path,
) -> anyhow::Result<Vec<String>> {
    let mut findings = Vec::new();
    for relative in LINK_PREVIEW_ROUTE_SOURCES {
        let path = workspace_root.join(relative);
        anyhow::ensure!(
            path.is_file(),
            "{relative}: missing — link_preview_proves_from_a_fresh_read scans it; \
             a moved or renamed source must be renamed in LINK_PREVIEW_ROUTE_SOURCES too"
        );
        let source = std::fs::read_to_string(&path)?;
        findings.extend(
            reader_findings(&source, LINK_PREVIEW_ROUTE_FORBIDDEN_TOKENS)
                .into_iter()
                .map(|finding| {
                    format!(
                        "{relative}: {finding} — the link preview and confirm \
                         prove the link from their own fresh GitHub read, never read the stored \
                         verification and never take the claim-publish path \
                         (link_preview_proves_from_a_fresh_read, C-GDL-10 / U-26 / F-03)"
                    )
                }),
        );
    }
    Ok(findings)
}

// -----------------------------------------------------------------------------
// `review_accounts_write_only_in_github_route` (component-boundaries §3, I-01)
// -----------------------------------------------------------------------------

/// The accounts write port's names: the port, its one method and the app's
/// slot holding it.
const REVIEW_ACCOUNTS_WRITE_TOKENS: &[&str] =
    &["GithubAccountsWrite", "add_or_reverify", "accounts_write"];

/// The one route allowed to add accounts.
pub const REVIEW_ACCOUNTS_WRITE_ROUTE: &str = "crates/openlore-review-app/src/routes/github.rs";

/// The review app's sources: the composition root (the `App` slot and its
/// wiring) and the GitHub step's route may name the accounts write port.
const REVIEW_APP_SOURCE_DIR: &str = "crates/openlore-review-app/src";
const REVIEW_ACCOUNTS_WRITE_EXEMPT_SOURCES: &[&str] = &[
    REVIEW_ACCOUNTS_WRITE_ROUTE,
    "crates/openlore-review-app/src/http.rs",
    "crates/openlore-review-app/src/wiring.rs",
];

/// Pure rule for one review-app source at `rel_path`: outside the GitHub
/// step's route and the composition root, every non-test line naming the
/// accounts write port, its method or its slot, as findings.
pub fn classify_review_accounts_write(rel_path: &str, source: &str) -> Vec<String> {
    if REVIEW_ACCOUNTS_WRITE_EXEMPT_SOURCES.contains(&rel_path) {
        return Vec::new();
    }
    REVIEW_ACCOUNTS_WRITE_TOKENS
        .iter()
        .filter_map(|token| {
            classify_cfg_gated_token(source, token).map(|line| {
                format!(
                    "review_accounts_write_only_in_github_route: {rel_path}: `{token}` in \
                     `{line}` — only {REVIEW_ACCOUNTS_WRITE_ROUTE} adds accounts (I-01)"
                )
            })
        })
        .collect()
}

/// Effect shell for `review_accounts_write_only_in_github_route`; a route
/// that does not call the write port is reported too, so the rule cannot
/// pass vacuously.
pub fn scan_review_accounts_write_only_in_github_route(
    workspace_root: &Path,
) -> anyhow::Result<Vec<String>> {
    let mut findings = Vec::new();
    for path in rust_sources_under(&workspace_root.join(REVIEW_APP_SOURCE_DIR)) {
        let rel_path = path
            .strip_prefix(workspace_root)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        findings.extend(classify_review_accounts_write(
            &rel_path,
            &std::fs::read_to_string(&path)?,
        ));
    }
    let route = std::fs::read_to_string(workspace_root.join(REVIEW_ACCOUNTS_WRITE_ROUTE))
        .unwrap_or_default();
    if !route.contains("add_or_reverify") {
        findings.push(format!(
            "review_accounts_write_only_in_github_route: {REVIEW_ACCOUNTS_WRITE_ROUTE} does not \
             call add_or_reverify — the rule would pass vacuously"
        ));
    }
    Ok(findings)
}

/// The purge capability's names: the port, its one method and the composition
/// root's slot holding it.
const IDENTITY_LINK_PURGE_TOKENS: &[&str] = &[
    "IdentityLinkCheckPurgePort",
    "purge_subject",
    "identity_link_check_purge",
];

/// The `identity forget` verb module — the one consumer of the purge.
const IDENTITY_FORGET_SOURCE: &str = "crates/cli/src/verbs/identity_forget.rs";

/// The sources allowed to name the purge: its definition and re-export
/// (ports), its adapter (adapter-duckdb), the composition root and dispatch
/// (cli wiring/lib), and the forget verb itself.
const IDENTITY_LINK_PURGE_EXEMPT_SOURCES: &[&str] = &[
    "crates/ports/src/identity_link_check.rs",
    "crates/ports/src/lib.rs",
    IDENTITY_LINK_PURGE_SOURCE,
    "crates/cli/src/wiring.rs",
    "crates/cli/src/lib.rs",
    IDENTITY_FORGET_SOURCE,
];

/// Effect shell for `identity_link_purge_only_in_forget_verb`: outside the
/// exempt sources, no production source under `crates/*/src` names the purge
/// port, its method or its wiring slot; a tree whose forget verb does not name
/// the port is reported too, so the rule cannot pass vacuously.
pub fn scan_identity_link_purge_only_in_forget_verb(
    workspace_root: &Path,
) -> anyhow::Result<Vec<String>> {
    const RULE: &str = "identity_link_purge_only_in_forget_verb";
    let exempt: Vec<PathBuf> = IDENTITY_LINK_PURGE_EXEMPT_SOURCES
        .iter()
        .map(|rel| workspace_root.join(rel))
        .collect();
    let mut findings = Vec::new();
    for path in rust_sources_under(&workspace_root.join("crates")) {
        if exempt.contains(&path) || !path.components().any(|c| c.as_os_str() == "src") {
            continue;
        }
        findings.extend(
            classify_forbidden_words(&std::fs::read_to_string(&path)?, IDENTITY_LINK_PURGE_TOKENS)
                .into_iter()
                .map(|finding| {
                    format!(
                        "{RULE}: {}: {finding} — only {IDENTITY_FORGET_SOURCE} may hold the \
                         check purge (C-GDL-5, ADR-085 §7)",
                        path.display()
                    )
                }),
        );
    }
    let forget_source =
        std::fs::read_to_string(workspace_root.join(IDENTITY_FORGET_SOURCE)).unwrap_or_default();
    if classify_forbidden_words(&forget_source, &["IdentityLinkCheckPurgePort"]).is_empty() {
        findings.push(format!(
            "{RULE}: {IDENTITY_FORGET_SOURCE} does not hold IdentityLinkCheckPurgePort — \
             the rule would pass vacuously"
        ));
    }
    Ok(findings)
}

/// The one module allowed to name the identity-link predicate.
const IDENTITY_LINK_SOURCE: &str = "crates/claim-domain/src/identity_link.rs";

/// The identity-link predicate literal and its constant's name.
const LINK_PREDICATE_LITERAL: &str = "sameAs";
const LINK_PREDICATE_CONSTANT: &str = "LINK_PREDICATE";

/// Pure rule: does one production string literal name the link predicate?
pub fn classify_link_predicate_literal(literal: &str) -> Option<String> {
    contains_word(literal, LINK_PREDICATE_LITERAL).then(|| excerpt_of(literal))
}

/// One literal's text with each `format!` placeholder (`{}`, `{name}`,
/// `{0:?}`) replaced by the next of `fillers` (or nothing once they run
/// out); `{{` / `}}` read as braces.
fn fill_placeholders(literal: &str, fillers: &[String]) -> String {
    let mut filled = String::new();
    let mut fillers = fillers.iter();
    let mut chars = literal.chars().peekable();
    while let Some(c) = chars.next() {
        match (c, chars.peek()) {
            ('{', Some('{')) | ('}', Some('}')) => {
                filled.push(c);
                chars.next();
            }
            ('{', _) => {
                chars.by_ref().find(|&inner| inner == '}');
                filled.push_str(fillers.next().map_or("", String::as_str));
            }
            _ => filled.push(c),
        }
    }
    filled
}

/// The strings a split predicate could be assembled into: two adjacent
/// literals of the file (either order), any two literals of one macro call
/// (either order), one call's literals joined (`concat!`), and one call's
/// first literal with its placeholders filled by the rest (`format!`) —
/// placeholders removed everywhere else.
fn joined_literal_candidates(literals: &[String], macro_groups: &[Vec<String>]) -> Vec<String> {
    let bare = |literal: &String| fill_placeholders(literal, &[]);
    let pairs_of = |group: &[String]| -> Vec<String> {
        group
            .iter()
            .enumerate()
            .flat_map(|(i, first)| {
                group
                    .iter()
                    .enumerate()
                    .filter(move |(j, _)| *j != i)
                    .map(move |(_, second)| format!("{}{}", bare(first), bare(second)))
            })
            .collect()
    };
    let adjacent = literals.windows(2).flat_map(&pairs_of);
    let per_call = macro_groups.iter().flat_map(|group| {
        let joined = group.iter().map(bare).collect::<String>();
        let formatted = group
            .split_first()
            .map(|(template, args)| fill_placeholders(template, args));
        pairs_of(group)
            .into_iter()
            .chain(std::iter::once(joined))
            .chain(formatted)
    });
    adjacent.chain(per_call).collect()
}

/// Pure rule over one file's production literals: `Some(excerpt)` iff the
/// link predicate is assembled from split literals (`concat!("same",
/// "As")`, `format!("{}As", "same")`, two adjacent consts) — see
/// [`joined_literal_candidates`]. The excerpt is the assembled string.
pub fn classify_link_predicate_split(
    literals: &[String],
    macro_groups: &[Vec<String>],
) -> Option<String> {
    joined_literal_candidates(literals, macro_groups)
        .into_iter()
        .find(|joined| contains_word(joined, LINK_PREDICATE_LITERAL))
        .map(|joined| excerpt_of(&joined))
}

/// Effect shell for `identity_link_compose_only_via_proven_link`: outside
/// `claim-domain::identity_link`, no production source under `crates/*/src`
/// names the `sameAs` literal or the link-predicate constant — a link is
/// composed only through `LinkDraft` and selected only through the
/// `identity_link` predicate API (ADR-085 Enforcement, Q-RM-4).
pub fn scan_identity_link_compose_only_via_proven_link(
    workspace_root: &Path,
) -> anyhow::Result<Vec<String>> {
    let allowed = workspace_root.join(IDENTITY_LINK_SOURCE);
    let mut findings = Vec::new();
    for path in rust_sources_under(&workspace_root.join("crates")) {
        if path == allowed || !path.components().any(|c| c.as_os_str() == "src") {
            continue;
        }
        let collected = production_literals(&path)?;
        let per_literal: Vec<String> = collected
            .literals
            .iter()
            .filter_map(|literal| classify_link_predicate_literal(literal))
            .map(|excerpt| format!("the `{LINK_PREDICATE_LITERAL}` literal in \"{excerpt}\""))
            .collect();
        let literal_findings = if per_literal.is_empty() {
            classify_link_predicate_split(&collected.literals, &collected.macro_groups)
                .map(|joined| {
                    format!(
                        "the `{LINK_PREDICATE_LITERAL}` literal assembled from split literals \
                         as \"{joined}\""
                    )
                })
                .into_iter()
                .collect()
        } else {
            per_literal
        };
        let constant_findings =
            classify_forbidden_words(&std::fs::read_to_string(&path)?, &[LINK_PREDICATE_CONSTANT]);
        findings.extend(
            literal_findings
                .into_iter()
                .chain(constant_findings)
                .map(|finding| {
                    format!(
                        "{}: {finding} — only {IDENTITY_LINK_SOURCE} names the link predicate; compose through \
                         `LinkDraft` and select through `link_predicate()` \
                         (identity_link_compose_only_via_proven_link, ADR-085 Enforcement)",
                        path.display()
                    )
                }),
        );
    }
    Ok(findings)
}

// -----------------------------------------------------------------------------
// Bluesky-proof admission (github-proof-social-accounts, ADR-ADR-002)
// -----------------------------------------------------------------------------
//
// * `bluesky_proof_admission_only_in_pure_core`: the profile HOST literal
//   (`bsky.app`) and the profile PATH literal (`/profile/`) appear in exactly
//   one production source, `crates/claim-domain/src/identity_link.rs`, plus
//   test support. No adapter, route or verb parses or builds a `bsky.app`
//   profile URL: every admission rule is one pure, total function there, so a
//   look-alike host can never be admitted by a second, laxer parser.

/// The one production source allowed to name the Bluesky profile host and
/// path (the same module `IDENTITY_LINK_SOURCE` names).
const BLUESKY_ADMISSION_SOURCE: &str = IDENTITY_LINK_SOURCE;

/// Test doubles serve the real endpoints' shapes, so they name the host too.
const BLUESKY_LITERAL_ALLOWED_CRATES: &[&str] = &["crates/test-support/"];

/// Pure rule over ONE production literal: `Some(excerpt)` iff it names the
/// Bluesky profile host or the profile path. `bsky.app` counts AS the host —
/// bare or under `www.`, the two forms a profile link may carry — and not as
/// somebody else's subdomain: `cdn.bsky.app` and `public.api.bsky.app` are
/// other hosts serving another concern (the review app's CSP), and naming
/// one proves nothing about a profile.
pub fn classify_bluesky_profile_literal(literal: &str) -> Option<String> {
    let names_the_host = literal
        .match_indices("bsky.app")
        .any(|(at, _)| matches!(host_prefix_before(literal, at), "" | "www."));
    (names_the_host || literal.contains("/profile/")).then(|| excerpt_of(literal))
}

/// The labels of the hostname that end at `at`: the run of host characters
/// (letters, digits, `-`, `.`) immediately before it. Empty when the host
/// starts there (`https://bsky.app`, or the bare host).
fn host_prefix_before(literal: &str, at: usize) -> &str {
    let before = &literal[..at];
    let start = before
        .char_indices()
        .rev()
        .take_while(|(_, c)| c.is_ascii_alphanumeric() || *c == '-' || *c == '.')
        .last()
        .map_or(at, |(index, _)| index);
    &before[start..]
}

/// Effect shell for `bluesky_proof_admission_only_in_pure_core`: scans EVERY
/// production source under `crates/*/src`, so a member added later is
/// covered, and reports each violating path.
pub fn scan_bluesky_proof_admission_only_in_pure_core(
    workspace_root: &Path,
) -> anyhow::Result<Vec<String>> {
    let allowed = workspace_root.join(BLUESKY_ADMISSION_SOURCE);
    let mut findings = Vec::new();
    for path in crate_sources(workspace_root) {
        let rel_path = workspace_relative(workspace_root, &path);
        if path == allowed
            || BLUESKY_LITERAL_ALLOWED_CRATES
                .iter()
                .any(|crate_dir| rel_path.starts_with(crate_dir))
        {
            continue;
        }
        findings.extend(
            production_literals(&path)?
                .literals
                .iter()
                .filter_map(|literal| classify_bluesky_profile_literal(literal))
                .map(|excerpt| {
                    format!(
                        "{rel_path}: the Bluesky profile host or path in \"{excerpt}\" — only \
                         {BLUESKY_ADMISSION_SOURCE} admits a bsky.app profile link; build one \
                         with `bluesky_profile_url` and parse one with `bluesky_profile_ref` \
                         (bluesky_proof_admission_only_in_pure_core, ADR-ADR-002)"
                    )
                }),
        );
    }
    Ok(findings)
}

// -----------------------------------------------------------------------------
// Publish permit rules (review-app-repos-and-accounts, ADR-089 §6)
// -----------------------------------------------------------------------------
//
// * `review_publish_plan_needs_permit`: in the review app and review-domain,
//   the three publish-plan constructors take a `&SigningPermit` first and are
//   called only with a permit; `create_claim_record` is called only from the
//   executor.
// * `authority_evidence_only_from_adapters`: `RepoFacts` and
//   `GithubAccountProfile` (the evidence `may_sign` decides from) and the
//   person-tier evidence `LinkedAccountEvidence` / `LatestLinkCheck` (what
//   `may_sign_from_checks` decides from, owner-only-signing ADR-087 §1) and
//   the repo-tier observation `FoundRepo` / `RepoObservation::Found(..)`
//   (ADR-087 §4) and the decoded repo evidence `LatestRepoObservation` /
//   `RepoFinding` / `AuthorityFileSeen` / `ServedRepoObservation` (what
//   `classify` and the repo gate decide from, U-OOS-D9) are built only by the
//   GitHub and DuckDB adapters and test support (one allowlist, ADR-086).
// * `signing_permit_not_serializable`: no serde on `SigningPermit`.

/// The constructors that build a `PublishPlan`.
const PUBLISH_PLAN_CONSTRUCTORS: &[&str] = &["publish_plan", "publish_edited_plan", "restore_plan"];

/// Where `review_publish_plan_needs_permit` looks.
const PUBLISH_PLAN_SCOPES: &[&str] = &[REVIEW_APP_SOURCE_DIR, "crates/review-domain/src"];

/// The one review-app source that creates claim records.
const CLAIM_WRITE_SOURCE: &str = "crates/openlore-review-app/src/executor.rs";

/// The permit type a publish plan needs.
const SIGNING_PERMIT: &str = "SigningPermit";

/// Every identifier in a syntax node (a call argument, a parameter type).
#[derive(Default)]
struct IdentCollector {
    idents: Vec<String>,
}

impl<'ast> Visit<'ast> for IdentCollector {
    fn visit_ident(&mut self, ident: &'ast proc_macro2::Ident) {
        self.idents.push(ident.to_string());
    }
}

fn idents_of_expr(expr: &syn::Expr) -> Vec<String> {
    let mut collector = IdentCollector::default();
    collector.visit_expr(expr);
    collector.idents
}

fn idents_of_type(ty: &syn::Type) -> Vec<String> {
    let mut collector = IdentCollector::default();
    collector.visit_type(ty);
    collector.idents
}

fn last_segment(path: &syn::Path) -> Option<String> {
    path.segments
        .last()
        .map(|segment| segment.ident.to_string())
}

/// Production calls and definitions of the publish-plan constructors, and
/// `create_claim_record` calls, as findings (test-only items skipped).
#[derive(Default)]
struct PublishPlanCollector {
    findings: Vec<String>,
}

impl PublishPlanCollector {
    fn check_definition(&mut self, signature: &syn::Signature) {
        let name = signature.ident.to_string();
        if !PUBLISH_PLAN_CONSTRUCTORS.contains(&name.as_str()) {
            return;
        }
        let takes_permit = match signature.inputs.first() {
            Some(syn::FnArg::Typed(first)) => idents_of_type(&first.ty)
                .iter()
                .any(|ident| ident == SIGNING_PERMIT),
            _ => false,
        };
        if !takes_permit {
            self.findings.push(format!(
                "`fn {name}` does not take a `&{SIGNING_PERMIT}` first"
            ));
        }
    }
}

impl<'ast> Visit<'ast> for PublishPlanCollector {
    fn visit_item_mod(&mut self, item: &'ast syn::ItemMod) {
        if !is_test_only(&item.attrs) {
            syn::visit::visit_item_mod(self, item);
        }
    }

    fn visit_item_fn(&mut self, item: &'ast syn::ItemFn) {
        if !is_test_only(&item.attrs) {
            self.check_definition(&item.sig);
            syn::visit::visit_item_fn(self, item);
        }
    }

    fn visit_expr_call(&mut self, call: &'ast syn::ExprCall) {
        if let syn::Expr::Path(callee) = call.func.as_ref() {
            let name = last_segment(&callee.path).unwrap_or_default();
            if PUBLISH_PLAN_CONSTRUCTORS.contains(&name.as_str()) {
                let with_permit = call.args.first().is_some_and(|first| {
                    idents_of_expr(first)
                        .iter()
                        .any(|ident| ident.to_ascii_lowercase().contains("permit"))
                });
                if !with_permit {
                    self.findings.push(format!(
                        "`{name}` called without a `{SIGNING_PERMIT}` argument"
                    ));
                }
            }
        }
        syn::visit::visit_expr_call(self, call);
    }

    fn visit_expr_method_call(&mut self, call: &'ast syn::ExprMethodCall) {
        if call.method == "create_claim_record" {
            self.findings
                .push("`create_claim_record` called".to_string());
        }
        syn::visit::visit_expr_method_call(self, call);
    }
}

/// Pure rule for one source at `rel_path`: every production publish-plan
/// constructor defined or called without a permit, and every
/// `create_claim_record` call outside the executor, as findings.
pub fn classify_publish_plan_needs_permit(rel_path: &str, source: &str) -> Vec<String> {
    let file = match syn::parse_file(source) {
        Ok(file) => file,
        Err(error) => {
            return vec![format!(
                "review_publish_plan_needs_permit: {rel_path}: unparsable ({error})"
            )]
        }
    };
    let mut collector = PublishPlanCollector::default();
    collector.visit_file(&file);
    collector
        .findings
        .into_iter()
        .filter(|finding| {
            rel_path != CLAIM_WRITE_SOURCE || !finding.contains("create_claim_record")
        })
        .map(|finding| {
            format!(
                "review_publish_plan_needs_permit: {rel_path}: {finding} — a publish plan is \
                 built only from a permit minted by `may_sign` in the request, and only \
                 {CLAIM_WRITE_SOURCE} writes a claim (ADR-089 §3, BR-RRA-1)"
            )
        })
        .collect()
}

fn workspace_relative(workspace_root: &Path, path: &Path) -> String {
    path.strip_prefix(workspace_root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

/// Effect shell for `review_publish_plan_needs_permit`; the plan module and
/// the executor must exist, so the rule cannot pass vacuously.
pub fn scan_review_publish_plan_needs_permit(workspace_root: &Path) -> anyhow::Result<Vec<String>> {
    let mut findings = Vec::new();
    for scope in PUBLISH_PLAN_SCOPES {
        for path in rust_sources_under(&workspace_root.join(scope)) {
            findings.extend(classify_publish_plan_needs_permit(
                &workspace_relative(workspace_root, &path),
                &std::fs::read_to_string(&path)?,
            ));
        }
    }
    for required in ["crates/review-domain/src/plans.rs", CLAIM_WRITE_SOURCE] {
        if !workspace_root.join(required).is_file() {
            findings.push(format!(
                "review_publish_plan_needs_permit: {required} missing — the rule would pass vacuously"
            ));
        }
    }
    Ok(findings)
}

/// Crates allowed to build authority evidence (one allowlist with
/// owner-only-signing, ADR-086/089).
const AUTHORITY_EVIDENCE_CRATES: &[&str] = &[
    "crates/adapter-github/",
    "crates/adapter-duckdb/",
    "crates/test-support/",
];

/// The evidence types `may_sign` and `may_sign_from_checks` decide from,
/// person and repo tiers, and the repo-tier evidence the reader classifier
/// and the repo gate decide from (`LatestRepoObservation`, its
/// `RepoFinding` and `AuthorityFileSeen`, and `ServedRepoObservation`;
/// U-OOS-D9).
const AUTHORITY_EVIDENCE_TYPES: &[&str] = &[
    "RepoFacts",
    "GithubAccountProfile",
    // github-proof-social-accounts: the second source the owner tier decides
    // from is evidence too (ADR-ADR-002, the ADR-089 §6 rule extended).
    "SocialAccount",
    "LinkedAccountEvidence",
    "LatestLinkCheck",
    "FoundRepo",
    "RepoObservation",
    "LatestRepoObservation",
    "RepoFinding",
    "AuthorityFileSeen",
    "ServedRepoObservation",
];

/// The evidence a path builds: `Type` or `Type::Variant` when either names
/// an evidence type (`Variant` only when the variant itself is capitalised,
/// so an associated function is not mistaken for a variant).
fn evidence_built_by(path: &syn::Path) -> Option<String> {
    let segments: Vec<String> = path
        .segments
        .iter()
        .map(|segment| segment.ident.to_string())
        .collect();
    let is_evidence = |name: &String| AUTHORITY_EVIDENCE_TYPES.contains(&name.as_str());
    match segments.as_slice() {
        [.., last] if is_evidence(last) => Some(last.clone()),
        [.., ty, variant]
            if is_evidence(ty) && variant.starts_with(|c: char| c.is_ascii_uppercase()) =>
        {
            Some(format!("{ty}::{variant}"))
        }
        _ => None,
    }
}

#[derive(Default)]
struct EvidenceCollector {
    built: Vec<String>,
    /// Inside a pattern: a path there matches evidence, it builds none.
    in_pattern: bool,
}

impl<'ast> Visit<'ast> for EvidenceCollector {
    fn visit_item_mod(&mut self, item: &'ast syn::ItemMod) {
        if !is_test_only(&item.attrs) {
            syn::visit::visit_item_mod(self, item);
        }
    }

    fn visit_item_fn(&mut self, item: &'ast syn::ItemFn) {
        if !is_test_only(&item.attrs) {
            syn::visit::visit_item_fn(self, item);
        }
    }

    fn visit_pat(&mut self, pat: &'ast syn::Pat) {
        let outer = self.in_pattern;
        self.in_pattern = true;
        syn::visit::visit_pat(self, pat);
        self.in_pattern = outer;
    }

    fn visit_expr_struct(&mut self, built: &'ast syn::ExprStruct) {
        if let Some(name) = evidence_built_by(&built.path) {
            self.built.push(format!("`{name} {{ .. }}`"));
        }
        syn::visit::visit_expr_struct(self, built);
    }

    /// A unit variant of an evidence type (`RepoFinding::NotFound`).
    fn visit_expr_path(&mut self, path: &'ast syn::ExprPath) {
        if !self.in_pattern {
            if let Some(name) = evidence_built_by(&path.path) {
                self.built.push(format!("`{name}`"));
            }
        }
        syn::visit::visit_expr_path(self, path);
    }

    fn visit_expr_call(&mut self, call: &'ast syn::ExprCall) {
        if let syn::Expr::Path(callee) = call.func.as_ref() {
            let segments: Vec<String> = callee
                .path
                .segments
                .iter()
                .map(|segment| segment.ident.to_string())
                .collect();
            let builds = segments
                .iter()
                .rev()
                .take(2)
                .any(|segment| AUTHORITY_EVIDENCE_TYPES.contains(&segment.as_str()));
            if builds {
                self.built.push(format!("`{}(..)`", segments.join("::")));
            }
            // The callee was judged as a whole: only its arguments remain.
            for argument in &call.args {
                self.visit_expr(argument);
            }
            return;
        }
        syn::visit::visit_expr_call(self, call);
    }
}

/// Pure rule for one source at `rel_path`: outside the adapters and test
/// support, every production construction of authority evidence.
pub fn classify_authority_evidence(rel_path: &str, source: &str) -> Vec<String> {
    if AUTHORITY_EVIDENCE_CRATES
        .iter()
        .any(|allowed| rel_path.starts_with(allowed))
    {
        return Vec::new();
    }
    let Ok(file) = syn::parse_file(source) else {
        return vec![format!(
            "authority_evidence_only_from_adapters: {rel_path}: unparsable"
        )];
    };
    let mut collector = EvidenceCollector::default();
    collector.visit_file(&file);
    collector
        .built
        .into_iter()
        .map(|built| {
            format!(
                "authority_evidence_only_from_adapters: {rel_path}: builds {built} — only \
                 adapter-github, adapter-duckdb and test support build what `may_sign` decides \
                 from; a stored status is never proof (ADR-089 §6)"
            )
        })
        .collect()
}

/// Every production source under `crates/*/src` — what the source-scanning
/// rules read (public so a test can show a rule scanned something).
pub fn crate_sources(workspace_root: &Path) -> Vec<PathBuf> {
    rust_sources_under(&workspace_root.join("crates"))
        .into_iter()
        .filter(|path| path.components().any(|c| c.as_os_str() == "src"))
        .collect()
}

/// Effect shell for `authority_evidence_only_from_adapters`.
pub fn scan_authority_evidence_only_from_adapters(
    workspace_root: &Path,
) -> anyhow::Result<Vec<String>> {
    let mut findings = Vec::new();
    for path in crate_sources(workspace_root) {
        findings.extend(classify_authority_evidence(
            &workspace_relative(workspace_root, &path),
            &std::fs::read_to_string(&path)?,
        ));
    }
    Ok(findings)
}

/// The module that defines `SigningPermit`.
const SIGNING_PERMIT_SOURCE: &str = "crates/claim-domain/src/authority.rs";

fn names_serde(attrs: &[syn::Attribute]) -> bool {
    attrs.iter().any(|attr| match &attr.meta {
        syn::Meta::List(list) => {
            let tokens = list.tokens.to_string();
            tokens.contains("Serialize")
                || tokens.contains("Deserialize")
                || attr.path().is_ident("serde")
        }
        _ => false,
    })
}

#[derive(Default)]
struct PermitSerdeCollector {
    defined: bool,
    findings: Vec<String>,
}

impl<'ast> Visit<'ast> for PermitSerdeCollector {
    fn visit_item_struct(&mut self, item: &'ast syn::ItemStruct) {
        if item.ident == SIGNING_PERMIT {
            self.defined = true;
            if names_serde(&item.attrs) {
                self.findings
                    .push(format!("`{SIGNING_PERMIT}` derives serde"));
            }
        }
        syn::visit::visit_item_struct(self, item);
    }

    fn visit_item_impl(&mut self, item: &'ast syn::ItemImpl) {
        let for_permit = match item.self_ty.as_ref() {
            syn::Type::Path(ty) => last_segment(&ty.path).as_deref() == Some(SIGNING_PERMIT),
            _ => false,
        };
        let serde_trait = item
            .trait_
            .as_ref()
            .and_then(|(_, path, _)| last_segment(path))
            .is_some_and(|name| name == "Serialize" || name == "Deserialize");
        if for_permit && serde_trait {
            self.findings
                .push(format!("`{SIGNING_PERMIT}` implements serde"));
        }
        syn::visit::visit_item_impl(self, item);
    }
}

/// Pure rule for one source: serde derived or implemented on
/// `SigningPermit`, as findings; `true` when the source defines it.
pub fn classify_signing_permit_serde(rel_path: &str, source: &str) -> (bool, Vec<String>) {
    let Ok(file) = syn::parse_file(source) else {
        return (false, Vec::new());
    };
    let mut collector = PermitSerdeCollector::default();
    collector.visit_file(&file);
    let findings = collector
        .findings
        .into_iter()
        .map(|finding| {
            format!(
                "signing_permit_not_serializable: {rel_path}: {finding} — a permit is never \
                 stored or sent; only `may_sign` mints one in the request (ADR-089 §2)"
            )
        })
        .collect();
    (collector.defined, findings)
}

/// Effect shell for `signing_permit_not_serializable`; the permit must be
/// defined in its module, so the rule cannot pass vacuously.
pub fn scan_signing_permit_not_serializable(workspace_root: &Path) -> anyhow::Result<Vec<String>> {
    let mut findings = Vec::new();
    let mut defined = false;
    for path in crate_sources(workspace_root) {
        let rel_path = workspace_relative(workspace_root, &path);
        let (defines, found) =
            classify_signing_permit_serde(&rel_path, &std::fs::read_to_string(&path)?);
        defined |= defines && rel_path == SIGNING_PERMIT_SOURCE;
        findings.extend(found);
    }
    if !defined {
        findings.push(format!(
            "signing_permit_not_serializable: {SIGNING_PERMIT_SOURCE} does not define \
             `{SIGNING_PERMIT}` — the rule would pass vacuously"
        ));
    }
    Ok(findings)
}

// -----------------------------------------------------------------------------
// Sign sites (owner-only-signing step 02-05, ADR-086 §4, rulings F1/F2)
// -----------------------------------------------------------------------------
//
// * `sign_only_with_permit`: an `IdentityPort` sign is called only inside
//   `sign_permitted`, which signs a draft only under a `SigningPermit` for its
//   subject; philosophy records (not claims) are allowlisted. The crates that
//   implement the signing primitive itself are out of scope.
//   Step 02-11: the single publish path `publish_signed_claim` takes a
//   `&SigningPermit`, so every caller publishes under a permit.
//   U-OOS-D30: so does the instance push path `push_one` (`publish push`).

/// The one module whose `sign_permitted` may sign.
const SIGN_PERMITTED_SOURCE: &str = "crates/cli/src/verbs/sign_permitted.rs";

/// The gate that signs under a permit.
const SIGN_PERMITTED: &str = "sign_permitted";

/// The modules that write a signed claim off this machine, and the function
/// in each that does: it takes a `&SigningPermit` — the single PDS publish
/// path (ADR-003, owner-only-signing step 02-11) and the instance push path
/// (`publish push`, U-OOS-D30).
const PUBLISH_PATHS: &[(&str, &str)] = &[
    (
        "crates/cli/src/verbs/claim_publish.rs",
        "publish_signed_claim",
    ),
    ("crates/cli/src/verbs/publish.rs", "push_one"),
];

/// Sources that sign without a permit: philosophy records are not claims.
const SIGN_ALLOWLIST: &[&str] = &["crates/cli/src/verbs/philosophy_add.rs"];

/// Crates that implement signing itself (the primitive, the identity adapter,
/// OAuth proof keys, the identity test double), not sign sites.
const SIGN_IMPLEMENTING_CRATES: &[&str] = &[
    "crates/claim-domain/",
    "crates/adapter-atproto-did/",
    "crates/adapter-atproto-oauth/",
    "crates/test-support/",
];

/// Production sign calls (`x.sign(cid)`, `IdentityPort::sign(x, cid)`)
/// outside the gate. `gate_honoured`: the source is the gate's module, so a
/// `fn sign_permitted` there may sign.
struct SignCallCollector {
    gate_honoured: bool,
    inside_gate: bool,
    ungated_calls: Vec<String>,
}

impl SignCallCollector {
    fn record(&mut self, call: &str) {
        if !self.inside_gate {
            self.ungated_calls.push(call.to_string());
        }
    }
}

impl<'ast> Visit<'ast> for SignCallCollector {
    fn visit_item_mod(&mut self, item: &'ast syn::ItemMod) {
        if !is_test_only(&item.attrs) {
            syn::visit::visit_item_mod(self, item);
        }
    }

    fn visit_item_fn(&mut self, item: &'ast syn::ItemFn) {
        if is_test_only(&item.attrs) {
            return;
        }
        let outer = self.inside_gate;
        self.inside_gate = self.gate_honoured && item.sig.ident == SIGN_PERMITTED;
        syn::visit::visit_item_fn(self, item);
        self.inside_gate = outer;
    }

    fn visit_expr_method_call(&mut self, call: &'ast syn::ExprMethodCall) {
        if call.method == "sign" && call.args.len() == 1 {
            self.record("`.sign(..)`");
        }
        syn::visit::visit_expr_method_call(self, call);
    }

    fn visit_expr_call(&mut self, call: &'ast syn::ExprCall) {
        if let syn::Expr::Path(callee) = call.func.as_ref() {
            let segments: Vec<String> = callee
                .path
                .segments
                .iter()
                .map(|segment| segment.ident.to_string())
                .collect();
            if segments.ends_with(&["IdentityPort".to_string(), "sign".to_string()]) {
                self.record("`IdentityPort::sign(..)`");
            }
        }
        syn::visit::visit_expr_call(self, call);
    }
}

/// Pure rule for one source at `rel_path`: every production sign outside
/// `sign_permitted` in its module, as findings.
pub fn classify_sign_only_with_permit(rel_path: &str, source: &str) -> Vec<String> {
    if SIGN_ALLOWLIST.contains(&rel_path)
        || SIGN_IMPLEMENTING_CRATES
            .iter()
            .any(|allowed| rel_path.starts_with(allowed))
    {
        return Vec::new();
    }
    let Ok(file) = syn::parse_file(source) else {
        return vec![format!("sign_only_with_permit: {rel_path}: unparsable")];
    };
    let mut collector = SignCallCollector {
        gate_honoured: rel_path == SIGN_PERMITTED_SOURCE,
        inside_gate: false,
        ungated_calls: Vec::new(),
    };
    collector.visit_file(&file);
    let mut findings: Vec<String> = collector
        .ungated_calls
        .into_iter()
        .map(|call| {
            format!(
                "sign_only_with_permit: {rel_path}: {call} outside `{SIGN_PERMITTED}` — every \
                 OpenLore sign goes through `{SIGN_PERMITTED}` in {SIGN_PERMITTED_SOURCE}, \
                 under a permit minted in claim_domain::authority (ADR-086 §4)"
            )
        })
        .collect();
    for (_, publish_fn) in PUBLISH_PATHS
        .iter()
        .filter(|(source, _)| *source == rel_path)
    {
        if !publishes_only_with_a_permit(&file, publish_fn) {
            findings.push(format!(
                "sign_only_with_permit: {rel_path}: `fn {publish_fn}` missing or without a \
                 `&{SIGNING_PERMIT}` parameter — every caller publishes under a permit minted \
                 in claim_domain::authority (ADR-086 §4)"
            ));
        }
    }
    findings
}

/// The publish path `fn <publish_fn>` exists at the top level and takes a
/// `&SigningPermit`.
fn publishes_only_with_a_permit(file: &syn::File, publish_fn: &str) -> bool {
    file.items.iter().any(|item| match item {
        syn::Item::Fn(function) if function.sig.ident == publish_fn => {
            function.sig.inputs.iter().any(|input| match input {
                syn::FnArg::Typed(typed) => is_ref_to_signing_permit(&typed.ty),
                syn::FnArg::Receiver(_) => false,
            })
        }
        _ => false,
    })
}

/// `&SigningPermit` (under any path).
fn is_ref_to_signing_permit(ty: &syn::Type) -> bool {
    let syn::Type::Reference(reference) = ty else {
        return false;
    };
    let syn::Type::Path(path) = reference.elem.as_ref() else {
        return false;
    };
    path.path
        .segments
        .last()
        .is_some_and(|segment| segment.ident == SIGNING_PERMIT)
}

/// Effect shell for `sign_only_with_permit`; the gate's module must exist,
/// so the rule cannot pass vacuously.
pub fn scan_sign_only_with_permit(workspace_root: &Path) -> anyhow::Result<Vec<String>> {
    let mut findings = Vec::new();
    for path in crate_sources(workspace_root) {
        findings.extend(classify_sign_only_with_permit(
            &workspace_relative(workspace_root, &path),
            &std::fs::read_to_string(&path)?,
        ));
    }
    let publish_sources = PUBLISH_PATHS.iter().map(|(source, _)| *source);
    for required in std::iter::once(SIGN_PERMITTED_SOURCE).chain(publish_sources) {
        if !workspace_root.join(required).is_file() {
            findings.push(format!(
                "sign_only_with_permit: {required} missing — the rule would pass vacuously"
            ));
        }
    }
    Ok(findings)
}

// -----------------------------------------------------------------------------
// Review-app rules (bluesky-claim-review-app, component-boundaries §5)
// -----------------------------------------------------------------------------
//
// The hosted review app is the THIRD composition root (ADR-072). It reaches a
// user's PDS only through the OAuth client (create-only, I-BRA-8) and keeps
// private state in its own owner-scoped store (ADR-074). Rules:
//
// * `review_app_capability_boundary` (dep graph): the app links none of the
//   CLI's store/PDS/viewer/publish or the indexer's server/store/query
//   adapters; `cli` / `openlore-indexer` link neither review adapter nor the
//   app; only the app (and exempt tooling) reaches the two review adapters.
// * `review_app_holds_no_signing_identity` (source scan of the app).
// * `user_repo_write_is_create_only` (source scan of the OAuth adapter).
// * `review_store_owner_scoped_sql` (SQL literals of the review store).
// * `review_app_log_field_allowlist` (tracing events in the app + adapters).

const REVIEW_APP_ROOT: &str = "openlore-review-app";

/// The two adapters only the review app may link.
const REVIEW_APP_ADAPTERS: &[&str] = &["adapter-atproto-oauth", "adapter-review-store"];

/// The CLI / indexer capabilities the review app must never reach.
const REVIEW_APP_FORBIDDEN_DEPS: &[&str] = &[
    "adapter-duckdb",
    "adapter-atproto-pds",
    "adapter-publish-http",
    "adapter-http-viewer",
    "adapter-xrpc-query-server",
    "adapter-index-store",
    "adapter-index-query",
];

/// Pure dep-graph check for the third root. A missing crate skips its arm.
pub fn check_review_app_capability_boundary(workspace: &Workspace) -> Vec<Violation> {
    let mut violations = Vec::new();
    if workspace.members.contains(REVIEW_APP_ROOT) {
        let transitive = workspace.transitive_deps(REVIEW_APP_ROOT);
        violations.extend(
            REVIEW_APP_FORBIDDEN_DEPS
                .iter()
                .filter(|dep| transitive.contains(**dep))
                .map(|dep| Violation {
                    package: REVIEW_APP_ROOT.to_string(),
                    forbidden: (*dep).to_string(),
                    rule: "openlore-review-app MUST NOT reach the CLI's store/PDS/viewer/publish \
                           or the indexer's server/store/query adapters (ADR-072 / I-BRA-7)",
                }),
        );
    }
    for root in ["cli", INDEXER_ROOT] {
        if !workspace.members.contains(root) {
            continue;
        }
        let transitive = workspace.transitive_deps(root);
        violations.extend(
            REVIEW_APP_ADAPTERS
                .iter()
                .chain([REVIEW_APP_ROOT].iter())
                .filter(|dep| transitive.contains(**dep))
                .map(|dep| Violation {
                    package: root.to_string(),
                    forbidden: (*dep).to_string(),
                    rule: "cli / openlore-indexer MUST NOT link the review app or its OAuth / \
                           private-store adapters (ADR-072: disjoint composition roots)",
                }),
        );
    }
    for member in &workspace.members {
        let exempt = member == REVIEW_APP_ROOT
            || ADAPTER_DEPENDENT_EXEMPT_MEMBERS.contains(&member.as_str())
            || REVIEW_APP_ADAPTERS.contains(&member.as_str());
        if exempt {
            continue;
        }
        let direct = workspace.deps.get(member).cloned().unwrap_or_default();
        violations.extend(
            REVIEW_APP_ADAPTERS
                .iter()
                .filter(|dep| direct.contains(**dep))
                .map(|dep| Violation {
                    package: member.clone(),
                    forbidden: (*dep).to_string(),
                    rule: "only openlore-review-app may depend on adapter-atproto-oauth / \
                           adapter-review-store (ADR-072)",
                }),
        );
    }
    violations
}

/// Fifth composition root (`openlore-labeler`, ADR-001 / Core-3 / ADR-023).
const LABELER_ROOT: &str = "openlore-labeler";

/// Pure core for the Bluesky philosophy labeler.
const LABELER_DOMAIN: &str = "labeler-domain";

/// Capabilities `openlore-labeler` must never reach: local store, PDS write,
/// OAuth, review store, publish, viewer, indexer HTTP server, ingest, GitHub,
/// Lambda S3 adapter, or any other composition root.
const LABELER_FORBIDDEN_DEPS: &[&str] = &[
    "adapter-duckdb",
    "adapter-atproto-pds",
    "adapter-atproto-oauth",
    "adapter-review-store",
    "adapter-publish-http",
    "adapter-http-viewer",
    "adapter-xrpc-query-server",
    "adapter-atproto-ingest",
    "adapter-github",
    "adapter-s3-index-object",
    "openlore-indexer",
    "openlore-indexer-lambda",
    "openlore-review-app",
    "cli",
];

/// Pure dep-graph check for the fifth root (`openlore-labeler`) and Core-3 /
/// ADR-023 isolation from `openlore-indexer`, `openlore-indexer-lambda`,
/// `openlore-review-app`, and `cli`.
pub fn check_labeler_capability_boundary(workspace: &Workspace) -> Vec<Violation> {
    let mut violations = Vec::new();
    if workspace.members.contains(LABELER_ROOT) {
        let transitive = workspace.transitive_deps(LABELER_ROOT);
        violations.extend(
            LABELER_FORBIDDEN_DEPS
                .iter()
                .filter(|dep| transitive.contains(**dep))
                .map(|dep| Violation {
                    package: LABELER_ROOT.to_string(),
                    forbidden: (*dep).to_string(),
                    rule: "openlore-labeler MUST NOT reach write/PDS/local-store/OAuth/ingest/indexer crates (ADR-001 / Core-3)",
                }),
        );
    }
    for root in [
        COMPOSITION_ROOT,
        INDEXER_ROOT,
        INDEXER_LAMBDA_ROOT,
        REVIEW_APP_ROOT,
    ] {
        if !workspace.members.contains(root) {
            continue;
        }
        let transitive = workspace.transitive_deps(root);
        for forbidden in [LABELER_ROOT, LABELER_DOMAIN] {
            if transitive.contains(forbidden) {
                violations.push(Violation {
                    package: root.to_string(),
                    forbidden: forbidden.to_string(),
                    rule: "cli / openlore-indexer / openlore-indexer-lambda / openlore-review-app MUST NOT link openlore-labeler or labeler-domain (Core-3 / ADR-023)",
                });
            }
        }
    }
    violations
}

/// Names the review app's sources must never contain (ADR-072 / D-5): the
/// claim-signing identity port, the OS keychain, a signing key type.
const REVIEW_APP_SIGNING_TOKENS: &[&str] = &["IdentityPort", "keyring", "SigningKey"];

/// XRPC verbs the OAuth adapter must never contain (I-BRA-8): only creates.
const NON_CREATE_REPO_VERBS: &[&str] = &["deleteRecord", "putRecord", "applyWrites"];

/// Pure: every non-comment line naming one of `tokens`, as findings.
pub fn classify_forbidden_tokens(source: &str, tokens: &[&str]) -> Vec<String> {
    source
        .lines()
        .enumerate()
        .filter(|(_, line)| !line.trim_start().starts_with("//"))
        .flat_map(|(index, line)| {
            tokens
                .iter()
                .filter(move |token| line.contains(**token))
                .map(move |token| format!("line {}: `{token}` in `{}`", index + 1, line.trim()))
        })
        .collect()
}

// -----------------------------------------------------------------------------
// `indexer_origin_only_via_listing_source` (ADR-077, DD-IPF-12)
// -----------------------------------------------------------------------------

/// Tokens that would let the indexer derive a record's origin without going
/// through `appview_domain::origin_of(ListingSource)`.
const INDEXER_ORIGIN_BYPASS_TOKENS: &[&str] = &["RecordOrigin::of", "RecordOrigin::AuthorPds"];

/// The indexer sources the origin rule scans.
const INDEXER_SOURCE_DIR: &str = "crates/openlore-indexer/src";

/// Pure rule: every origin-bypass token in an item that is NOT
/// `#[cfg(...)]`-gated (test modules are exempt), as findings.
pub fn classify_indexer_origin_bypass(source: &str) -> Vec<String> {
    INDEXER_ORIGIN_BYPASS_TOKENS
        .iter()
        .filter_map(|token| {
            classify_cfg_gated_token(source, token).map(|line| format!("`{token}` in `{line}`"))
        })
        .collect()
}

/// Effect shell for `indexer_origin_only_via_listing_source`. Scanning no
/// file at all is itself a finding (the rule must never pass vacuously).
pub fn scan_indexer_origin_only_via_listing_source(
    workspace_root: &Path,
) -> anyhow::Result<Vec<String>> {
    scan_indexer_sources(
        workspace_root,
        "indexer_origin_only_via_listing_source",
        classify_indexer_origin_bypass,
        "the indexer derives origin only through appview_domain::origin_of(ListingSource) \
         (ADR-077)",
    )
}

// -----------------------------------------------------------------------------
// `indexer_guarded_clients_only` (ADR-077 §4, DD-IPF-5, R-IPF-7)
// -----------------------------------------------------------------------------

/// The unguarded HTTP-client constructors: a client built through them
/// resolves and connects without the transport policy (SSRF guard).
const INDEXER_UNGUARDED_CLIENT_TOKENS: &[&str] =
    &["AtProtoIngestAdapter::new", "IdentityLookup::new"];

/// Pure rule: every unguarded-client constructor in an item that is NOT
/// `#[cfg(...)]`-gated (test modules are exempt), as findings.
pub fn classify_indexer_unguarded_clients(source: &str) -> Vec<String> {
    INDEXER_UNGUARDED_CLIENT_TOKENS
        .iter()
        .filter_map(|token| {
            classify_cfg_gated_token(source, token).map(|line| format!("`{token}` in `{line}`"))
        })
        .collect()
}

/// Effect shell for `indexer_guarded_clients_only`, over both indexer roots.
/// Scanning no file at all is itself a finding (the rule must never pass
/// vacuously).
pub fn scan_indexer_guarded_clients_only(workspace_root: &Path) -> anyhow::Result<Vec<String>> {
    scan_sources_under(
        workspace_root,
        &[INDEXER_SOURCE_DIR, INDEXER_LAMBDA_SOURCE_DIR],
        "indexer_guarded_clients_only",
        classify_indexer_unguarded_clients,
        "the indexer wires only the ::guarded constructors (ADR-077 §4 SSRF guard)",
    )
}

/// Run one pure source rule over every indexer source, prefixing each finding
/// with the rule and file and suffixing it with `why`.
fn scan_indexer_sources(
    workspace_root: &Path,
    rule: &str,
    classify: fn(&str) -> Vec<String>,
    why: &str,
) -> anyhow::Result<Vec<String>> {
    scan_sources_under(workspace_root, &[INDEXER_SOURCE_DIR], rule, classify, why)
}

/// Run one pure source rule over every Rust source under `dirs`, prefixing each
/// finding with the rule and file and suffixing it with `why`.
fn scan_sources_under(
    workspace_root: &Path,
    dirs: &[&str],
    rule: &str,
    classify: fn(&str) -> Vec<String>,
    why: &str,
) -> anyhow::Result<Vec<String>> {
    let sources: Vec<PathBuf> = dirs
        .iter()
        .flat_map(|dir| rust_sources_under(&workspace_root.join(dir)))
        .collect();
    if sources.is_empty() {
        let dirs = dirs.join(", ");
        return Ok(vec![format!(
            "{rule}: no Rust source under {dirs} — the rule would pass vacuously"
        )]);
    }
    let mut findings = Vec::new();
    for path in sources {
        let source = std::fs::read_to_string(&path)?;
        findings.extend(
            classify(&source)
                .into_iter()
                .map(|finding| format!("{rule}: {}: {finding} — {why}", path.display())),
        );
    }
    Ok(findings)
}

// -----------------------------------------------------------------------------
// `indexer_search_handler_read_only` (ADR-082/083, B7, DD-IXD-9)
// -----------------------------------------------------------------------------

/// Names of a write or purge capability on the index or its object: none may
/// appear in the indexer's search-handler module (FR-IXD-2: no request can
/// change the index) or in a read-only Lambda mode (D-STZ-38).
const SEARCH_HANDLER_WRITE_TOKENS: &[&str] = &[
    "IndexStorePort",
    "IndexPurgePort",
    "upsert",
    "purge",
    "publish_if_match",
    "put_last_pass",
    "IndexObjectPort",
    "IndexObjectWritePort",
];

/// The one capability the search handler holds.
const SEARCH_HANDLER_READ_PORT: &str = "IndexReadPort";

/// Lambda search calls `head` and `fetch_to` only; the pass record is the
/// probe's to read (D-STZ-38).
const LAMBDA_SEARCH_PASS_RECORD_READ: &str = "get_last_pass";

/// The Lambda root's two read-only modes.
const LAMBDA_SEARCH_MODULE: &str = "crates/openlore-indexer-lambda/src/search.rs";
const LAMBDA_PROBE_MODULE: &str = "crates/openlore-indexer-lambda/src/probe.rs";

/// Pure rule over one search-handler source: every non-comment line of its
/// production part naming a write capability, plus a finding when the module
/// does not hold `IndexReadPort`.
pub fn classify_search_handler_read_only(source: &str) -> Vec<String> {
    let production = production_part(source);
    let missing_read_port = (!production.contains(SEARCH_HANDLER_READ_PORT))
        .then(|| format!("does not hold `{SEARCH_HANDLER_READ_PORT}`"));
    classify_forbidden_tokens(production, SEARCH_HANDLER_WRITE_TOKENS)
        .into_iter()
        .chain(missing_read_port)
        .collect()
}

/// One pure read-only rule over a module's source.
type ReadOnlyRule = fn(&str) -> Vec<String>;

/// Pure rule over the Lambda search module: the search-handler rule, plus no
/// read of the pass record.
pub fn classify_lambda_search_read_only(source: &str) -> Vec<String> {
    let reads_the_pass_record =
        classify_forbidden_tokens(production_part(source), &[LAMBDA_SEARCH_PASS_RECORD_READ]);
    classify_search_handler_read_only(source)
        .into_iter()
        .chain(reads_the_pass_record)
        .collect()
}

/// Pure rule over the Lambda probe module: no write capability. It holds no
/// store, so it needs no `IndexReadPort`, and it alone reads the pass record.
pub fn classify_lambda_probe_read_only(source: &str) -> Vec<String> {
    classify_forbidden_tokens(production_part(source), SEARCH_HANDLER_WRITE_TOKENS)
}

/// Effect shell for `indexer_search_handler_read_only`: every
/// `crates/openlore-indexer/src/*search*.rs`, and the Lambda search and probe
/// modules. Finding no search-handler module is itself a finding, and a missing
/// Lambda mode is an error (the rule must never pass vacuously).
pub fn scan_indexer_search_handler_read_only(workspace_root: &Path) -> anyhow::Result<Vec<String>> {
    const RULE: &str = "indexer_search_handler_read_only";
    let handlers: Vec<PathBuf> = rust_sources_under(&workspace_root.join(INDEXER_SOURCE_DIR))
        .into_iter()
        .filter(|path| {
            path.file_name()
                .is_some_and(|name| name.to_string_lossy().contains("search"))
        })
        .collect();
    if handlers.is_empty() {
        return Ok(vec![format!(
            "{RULE}: no search-handler module (*search*.rs) under {INDEXER_SOURCE_DIR} — \
             the rule would pass vacuously"
        )]);
    }
    let lambda_modes: [(PathBuf, ReadOnlyRule); 2] = [
        (
            workspace_root.join(LAMBDA_SEARCH_MODULE),
            classify_lambda_search_read_only,
        ),
        (
            workspace_root.join(LAMBDA_PROBE_MODULE),
            classify_lambda_probe_read_only,
        ),
    ];
    let self_host_handlers = handlers
        .into_iter()
        .map(|path| (path, classify_search_handler_read_only as ReadOnlyRule));
    let mut findings = Vec::new();
    for (path, classify) in self_host_handlers.chain(lambda_modes) {
        let source = std::fs::read_to_string(&path)
            .map_err(|error| anyhow::anyhow!("{RULE}: {}: {error}", path.display()))?;
        findings.extend(classify(&source).into_iter().map(|finding| {
            format!(
                "{RULE}: {}: {finding} — a read-only mode holds the read port only (B7, D-STZ-38)",
                path.display()
            )
        }));
    }
    Ok(findings)
}

// -----------------------------------------------------------------------------
// `feed_handler_read_only_and_self_attested_only` (bluesky-philosophy-feed T1)
// -----------------------------------------------------------------------------

const FEED_HANDLER_MODULE: &str = "crates/openlore-indexer/src/feed_handler.rs";

const FEED_HANDLER_FORBIDDEN_TOKENS: &[&str] = &[
    "IndexStorePort",
    "IndexPurgePort",
    "FeedPostStorePort",
    "upsert",
    "purge",
    "IdentityPort",
    "SigningKey",
    "StoragePort",
    "PdsPort",
];

const FEED_HANDLER_REQUIRED_READ_PORT: &str = "FeedIndexReadPort";
const FEED_HANDLER_REQUIRED_WITNESS: &str = "EligibleSelfClaims";

/// Pure rule over `feed_handler.rs`: must hold `FeedIndexReadPort` and
/// `EligibleSelfClaims` and name zero write, purge, or signing capabilities.
pub fn classify_feed_handler_read_only_and_self_attested_only(source: &str) -> Vec<String> {
    let production = production_part(source);
    let missing_read_port = (!production.contains(FEED_HANDLER_REQUIRED_READ_PORT))
        .then(|| format!("does not hold `{FEED_HANDLER_REQUIRED_READ_PORT}`"));
    let missing_witness = (!production.contains(FEED_HANDLER_REQUIRED_WITNESS))
        .then(|| format!("does not enforce `{FEED_HANDLER_REQUIRED_WITNESS}`"));
    classify_forbidden_tokens(production, FEED_HANDLER_FORBIDDEN_TOKENS)
        .into_iter()
        .chain(missing_read_port)
        .chain(missing_witness)
        .collect()
}

/// Effect shell for `feed_handler_read_only_and_self_attested_only` (T1).
pub fn scan_feed_handler_read_only_and_self_attested_only(
    workspace_root: &Path,
) -> anyhow::Result<Vec<String>> {
    const RULE: &str = "feed_handler_read_only_and_self_attested_only";
    let path = workspace_root.join(FEED_HANDLER_MODULE);
    let source = std::fs::read_to_string(&path).map_err(|error| {
        anyhow::anyhow!(
            "{RULE}: {}: {error} — feed_handler.rs must exist so the rule never passes vacuously",
            path.display()
        )
    })?;
    Ok(
        classify_feed_handler_read_only_and_self_attested_only(&source)
            .into_iter()
            .map(|finding| {
                format!(
                    "{RULE}: {}: {finding} — feed_handler must stay read-only and self-attested-only",
                    path.display()
                )
            })
            .collect(),
    )
}

// -----------------------------------------------------------------------------
// The signing claim of the indexer family (D-STZ-50)
// -----------------------------------------------------------------------------

/// Each indexer root and the capability rule its source scan belongs to.
const INDEXER_SIGNING_RULES: [(&str, &str); 2] = [
    (
        INDEXER_SOURCE_DIR,
        "indexer_holds_no_signing_or_local_store",
    ),
    (
        INDEXER_LAMBDA_SOURCE_DIR,
        "indexer_lambda_holds_no_signing_or_local_store",
    ),
];

/// Names that hold or reach a signing capability, wherever they stand in a path.
const INDEXER_SIGNING_NAMES: &[&str] = &[
    "IdentityPort",
    "for_did",
    "new_with_did_document",
    "ensure_keychain_key",
    "SigningKey",
    "keyring",
];

/// The pure signer: `sign` alone is an ordinary word, so its parent counts.
const PURE_SIGNER: (&str, &str) = ("claim_domain", "sign");

/// The verify-only construction each root must hold.
const VERIFY_ONLY_CONSTRUCTION: (&str, &str) = ("AtProtoDidAdapter", "resolve_only");

/// One identifier of production code and the path segment it follows, if any.
struct CodeName {
    parent: Option<String>,
    name: String,
    line: usize,
}

impl CodeName {
    fn is_child(&self, (parent, name): (&str, &str)) -> bool {
        self.name == name && self.parent.as_deref() == Some(parent)
    }
}

/// What one source says about the signing claim.
struct SigningClaimReading {
    capabilities: Vec<String>,
    holds_verify_only_construction: bool,
}

/// Does `trees` open with `#[test]` or `#[cfg(test)]`?
fn opens_with_test_gate(trees: &[proc_macro2::TokenTree]) -> bool {
    let attribute: proc_macro2::TokenStream = trees.iter().take(2).cloned().collect();
    syn::parse::Parser::parse2(syn::Attribute::parse_outer, attribute)
        .is_ok_and(|attributes| is_test_only(&attributes))
}

/// Where a gated item stops: its brace body, or a `;` or `,`. A comma can stop
/// short of the item's end, so the rest is read as code (fail closed), but a
/// gated field or match arm never hides what follows it.
fn ends_gated_item(tree: &proc_macro2::TokenTree) -> bool {
    match tree {
        proc_macro2::TokenTree::Group(group) => group.delimiter() == proc_macro2::Delimiter::Brace,
        proc_macro2::TokenTree::Punct(punct) => matches!(punct.as_char(), ';' | ','),
        proc_macro2::TokenTree::Ident(_) | proc_macro2::TokenTree::Literal(_) => false,
    }
}

/// The trees of one level without its test-gated items. Only the item a gate
/// sits on goes: code after a test module stays, and `cfg(not(test))` is code.
fn production_trees(stream: proc_macro2::TokenStream) -> Vec<proc_macro2::TokenTree> {
    let trees: Vec<proc_macro2::TokenTree> = stream.into_iter().collect();
    let mut production = Vec::new();
    let mut at = 0;
    while let Some(tree) = trees.get(at) {
        if opens_with_test_gate(&trees[at..]) {
            let rest = &trees[at..];
            at += rest
                .iter()
                .position(ends_gated_item)
                .map_or(rest.len(), |end| end + 1);
        } else {
            production.push(tree.clone());
            at += 1;
        }
    }
    production
}

/// The identifier `trees[at]` follows through a `::`, if any.
fn path_parent(trees: &[proc_macro2::TokenTree], at: usize) -> Option<String> {
    use proc_macro2::TokenTree::{Ident, Punct};
    match trees.get(at.checked_sub(3)?..at)? {
        [Ident(parent), Punct(first), Punct(second)]
            if first.as_char() == ':' && second.as_char() == ':' =>
        {
            Some(parent.to_string())
        }
        _ => None,
    }
}

/// Every identifier of `stream`'s production code, macro bodies included. The
/// lexer has already dropped comments, and a doc comment or a string is a
/// literal, so neither yields a name. The names of `use parent::{…}` inherit
/// `parent`.
fn production_names(stream: proc_macro2::TokenStream, inherited: Option<&str>) -> Vec<CodeName> {
    use proc_macro2::TokenTree;
    let trees = production_trees(stream);
    trees
        .iter()
        .enumerate()
        .flat_map(|(at, tree)| {
            let parent = path_parent(&trees, at);
            match tree {
                TokenTree::Ident(ident) => vec![CodeName {
                    parent: parent.or_else(|| inherited.map(str::to_string)),
                    name: ident.to_string(),
                    line: ident.span().start().line,
                }],
                TokenTree::Group(group) => production_names(group.stream(), parent.as_deref()),
                TokenTree::Punct(_) | TokenTree::Literal(_) => Vec::new(),
            }
        })
        .collect()
}

/// The signing capability `name` is, if any, as written in a finding.
fn signing_capability_of(name: &CodeName) -> Option<String> {
    let (parent, signer) = PURE_SIGNER;
    if name.is_child(PURE_SIGNER) {
        return Some(format!("{parent}::{signer}"));
    }
    INDEXER_SIGNING_NAMES
        .contains(&name.name.as_str())
        .then(|| name.name.clone())
}

/// Pure rule over one source. A source that does not lex holds no provable
/// site and is itself a finding (fail closed).
fn read_signing_claim(source: &str) -> SigningClaimReading {
    let names = match source.parse::<proc_macro2::TokenStream>() {
        Ok(tokens) => production_names(tokens, None),
        Err(error) => {
            return SigningClaimReading {
                capabilities: vec![format!("unparseable source, signing unchecked: {error}")],
                holds_verify_only_construction: false,
            }
        }
    };
    SigningClaimReading {
        capabilities: names
            .iter()
            .filter_map(|name| {
                signing_capability_of(name)
                    .map(|capability| format!("line {}: `{capability}`", name.line))
            })
            .collect(),
        holds_verify_only_construction: names
            .iter()
            .any(|name| name.is_child(VERIFY_ONLY_CONSTRUCTION)),
    }
}

/// One root's findings: each capability its production code names, and a
/// finding when none of its sources holds the verify-only construction, which
/// also covers a root with no source at all.
fn scan_root_holds_no_signing(
    workspace_root: &Path,
    dir: &str,
    rule: &str,
) -> anyhow::Result<Vec<String>> {
    let mut findings = Vec::new();
    let mut holds_verify_only_construction = false;
    for path in rust_sources_under(&workspace_root.join(dir)) {
        let reading = read_signing_claim(&std::fs::read_to_string(&path)?);
        let file = relative_display(workspace_root, &path);
        holds_verify_only_construction |= reading.holds_verify_only_construction;
        findings.extend(reading.capabilities.into_iter().map(|capability| {
            format!("{rule}: {file}: {capability} — the indexer family holds no signing capability (D-STZ-50)")
        }));
    }
    let (adapter, constructor) = VERIFY_ONLY_CONSTRUCTION;
    findings.extend((!holds_verify_only_construction).then(|| {
        format!(
            "{rule}: {dir}: no `{adapter}::{constructor}` site in production code — \
             the rule would pass vacuously (D-STZ-50)"
        )
    }));
    Ok(findings)
}

/// Source half of `indexer_holds_no_signing_or_local_store` and
/// `indexer_lambda_holds_no_signing_or_local_store` (D-STZ-50): the production
/// code of both roots, lib and bin, names no `IdentityPort`, `for_did`,
/// `new_with_did_document`, `ensure_keychain_key`, `claim_domain::sign`,
/// `SigningKey` or `keyring`, and each root holds a `resolve_only` site, so the
/// rule cannot pass vacuously. Names are read from tokens, so a longer name
/// holding one of these is not a finding. A test module in a file of its own
/// is read as code: that file cannot tell it is gated.
pub fn scan_indexer_family_holds_no_signing(workspace_root: &Path) -> anyhow::Result<Vec<String>> {
    let mut findings = Vec::new();
    for (dir, rule) in INDEXER_SIGNING_RULES {
        findings.extend(scan_root_holds_no_signing(workspace_root, dir, rule)?);
    }
    Ok(findings)
}

/// The module `lambda_no_publish_is_read_only` reads.
const LAMBDA_NO_PUBLISH_MODULE: &str = "crates/openlore-indexer-lambda/src/no_publish.rs";

/// The port the no-publish arm must hold.
const LAMBDA_NO_PUBLISH_READ_PORT: &str = "IndexObjectReadPort";

/// What would give the no-publish arm a path to a write.
const LAMBDA_NO_PUBLISH_WRITE_TOKENS: &[&str] = &[
    "IndexObjectWritePort",
    "publish_if_match",
    "put_last_pass",
    "PassDriven",
];

/// Pure rule over the no-publish module: every non-comment line of its production
/// part naming a write capability, plus a finding when no such line names the
/// read port.
pub fn classify_lambda_no_publish_read_only(source: &str) -> Vec<String> {
    let production = production_part(source);
    let names_the_read_port =
        !classify_forbidden_tokens(production, &[LAMBDA_NO_PUBLISH_READ_PORT]).is_empty();
    let missing_read_port =
        (!names_the_read_port).then(|| format!("does not name `{LAMBDA_NO_PUBLISH_READ_PORT}`"));
    classify_forbidden_tokens(production, LAMBDA_NO_PUBLISH_WRITE_TOKENS)
        .into_iter()
        .chain(missing_read_port)
        .collect()
}

/// `lambda_no_publish_is_read_only` (D-STZ-44): the no-publish module refuses
/// `IndexObjectWritePort`, `publish_if_match`, `put_last_pass` and `PassDriven`,
/// and must name `IndexObjectReadPort`, so it cannot pass vacuously. A missing
/// module is itself a finding.
pub fn scan_lambda_no_publish_is_read_only(workspace_root: &Path) -> anyhow::Result<Vec<String>> {
    const RULE: &str = "lambda_no_publish_is_read_only";
    let module = workspace_root.join(LAMBDA_NO_PUBLISH_MODULE);
    let source = match std::fs::read_to_string(&module) {
        Ok(source) => source,
        Err(unread) => {
            return Ok(vec![format!(
                "{RULE}: {LAMBDA_NO_PUBLISH_MODULE}: not read: {unread} — \
                 the rule would pass vacuously (D-STZ-44)"
            )])
        }
    };
    Ok(classify_lambda_no_publish_read_only(&source)
        .into_iter()
        .map(|finding| {
            format!(
                "{RULE}: {LAMBDA_NO_PUBLISH_MODULE}: {finding} — \
                 the no-publish arm holds the read port only (D-STZ-44)"
            )
        })
        .collect())
}

// -----------------------------------------------------------------------------
// `index_store_delete_only_in_purge` (ADR-082, B6, boundary rule 2)
// -----------------------------------------------------------------------------

/// The index-store sources the delete rule scans.
const INDEX_STORE_SOURCE_DIR: &str = "crates/adapter-index-store/src";

/// The two upsert child clears that stay legal outside `purge*.rs`: an upsert
/// replaces one claim's evidence and outgoing references (whitespace-normalised).
const INDEX_STORE_CHILD_CLEARS: &[&str] = &[
    "DELETE FROM indexed_claim_evidence WHERE cid = ?",
    "DELETE FROM indexed_claim_references WHERE referencing_cid = ?",
];

/// Pure rule over one SQL literal of `file_name` in `adapter-index-store`:
/// `Some(excerpt)` iff it deletes, drops or truncates outside a `purge*.rs`
/// file and is not exactly one of the upsert's child clears.
pub fn classify_index_store_delete_literal(file_name: &str, literal: &str) -> Option<String> {
    let destructive = literal
        .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .any(|word| {
            DESTRUCTIVE_SQL_KEYWORDS
                .iter()
                .any(|keyword| word.eq_ignore_ascii_case(keyword))
        });
    let normalised = literal.split_whitespace().collect::<Vec<_>>().join(" ");
    (destructive
        && !file_name.starts_with("purge")
        && !INDEX_STORE_CHILD_CLEARS.contains(&normalised.as_str()))
    .then(|| excerpt_of(literal))
}

/// `syn` visitor collecting the string literals of PRODUCTION code, including
/// those inside macro bodies (`format!("DELETE …")`), so building SQL through
/// a macro cannot hide a statement from a rule.
struct MacroAwareLiteralCollector {
    literals: Vec<String>,
}

impl<'ast> Visit<'ast> for MacroAwareLiteralCollector {
    /// Doc comments and other attributes are not code.
    fn visit_attribute(&mut self, _attr: &'ast syn::Attribute) {}

    fn visit_item_mod(&mut self, item: &'ast syn::ItemMod) {
        if !is_test_only(&item.attrs) {
            syn::visit::visit_item_mod(self, item);
        }
    }

    fn visit_item_fn(&mut self, item: &'ast syn::ItemFn) {
        if !is_test_only(&item.attrs) {
            syn::visit::visit_item_fn(self, item);
        }
    }

    fn visit_macro(&mut self, mac: &'ast syn::Macro) {
        use syn::punctuated::Punctuated;
        if let Ok(args) =
            mac.parse_body_with(Punctuated::<syn::Expr, syn::Token![,]>::parse_terminated)
        {
            args.iter().for_each(|arg| self.visit_expr(arg));
        }
    }

    fn visit_lit_str(&mut self, lit: &'ast syn::LitStr) {
        self.literals.push(lit.value());
    }
}

/// Effect shell for `index_store_delete_only_in_purge`. A tree whose purge
/// module holds no DELETE is itself a finding (never passes vacuously).
pub fn scan_index_store_delete_only_in_purge(workspace_root: &Path) -> anyhow::Result<Vec<String>> {
    const RULE: &str = "index_store_delete_only_in_purge";
    let mut findings = Vec::new();
    let mut purge_deletes = 0usize;
    for path in rust_sources_under(&workspace_root.join(INDEX_STORE_SOURCE_DIR)) {
        let source = std::fs::read_to_string(&path)?;
        let file = syn::parse_file(&source)
            .map_err(|e| anyhow::anyhow!("syn parse {}: {e}", path.display()))?;
        let mut collector = MacroAwareLiteralCollector {
            literals: Vec::new(),
        };
        collector.visit_file(&file);
        let file_name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        if file_name.starts_with("purge") {
            purge_deletes += collector
                .literals
                .iter()
                .filter(|l| l.to_ascii_uppercase().contains("DELETE"))
                .count();
        }
        findings.extend(
            collector
                .literals
                .iter()
                .filter_map(|literal| classify_index_store_delete_literal(&file_name, literal))
                .map(|excerpt| {
                    format!(
                        "{RULE}: {}: destructive SQL outside purge*.rs: {excerpt} — only the \
                         purge module may delete from the index (ADR-082)",
                        path.display()
                    )
                }),
        );
    }
    if purge_deletes == 0 {
        findings.push(format!(
            "{RULE}: no DELETE in {INDEX_STORE_SOURCE_DIR}/purge*.rs — the rule would pass vacuously"
        ));
    }
    Ok(findings)
}

// -----------------------------------------------------------------------------
// `index_purge_only_in_pass_runner` (ADR-082, B6, boundary rule 1)
// -----------------------------------------------------------------------------

/// The one module that may purge (D-STZ-42): the pass contract both the runner
/// and the Lambda root use, so the Lambda root need not depend on `pass_runner`.
const PURGE_CONTRACT_FILE: &str = "runner_contract.rs";

/// The Lambda composition root's sources: scanned too, with no contract of its
/// own (D-STZ-42).
const INDEXER_LAMBDA_SOURCE_DIR: &str = "crates/openlore-indexer-lambda/src";

/// The purge capability, its plan, the contract's private entry point, and the
/// wiring field it must never live in (review M1: naming the entry point or
/// reaching for the field outside the contract is a finding, not just naming
/// the port).
const PURGE_CAPABILITY_TOKENS: &[&str] = &[
    "IndexPurgePort",
    "purge_author",
    "plan_purge",
    "purge_unlisted_authors",
    ".index_purge",
    "index_purge:",
];

/// A composition root may NAME the port to wire it and hand it to the
/// runner, never purge, plan, call the contract's entry point, or keep the
/// handle in the wiring.
const PURGE_CALL_TOKENS: &[&str] = &[
    "purge_author",
    "plan_purge",
    "purge_unlisted_authors",
    ".index_purge",
    "index_purge:",
];

/// The contract's purge entry point must stay private to it.
const RUNNER_PURGE_EXPORT_TOKENS: &[&str] = &[
    "pub fn purge_unlisted_authors",
    "pub(crate) fn purge_unlisted_authors",
];

/// The indexer's composition-root files.
const INDEXER_COMPOSITION_ROOT: &[&str] = &["main.rs", "run.rs"];

/// The Lambda root's composition-root file.
const INDEXER_LAMBDA_COMPOSITION_ROOT: &[&str] = &["main.rs"];

/// A source's production part: what precedes its first `#[cfg(test)]`.
fn production_part(source: &str) -> &str {
    source.split("#[cfg(test)]").next().unwrap_or_default()
}

/// Pure rule over one indexer source's production part: the contract
/// ([`PURGE_CONTRACT_FILE`]) may purge but not export its entry point; the
/// composition root may name `IndexPurgePort`; no other module may name the
/// capability, the entry point or a purge field at all.
pub fn classify_index_purge_capability(file_name: &str, source: &str) -> Vec<String> {
    let tokens = if file_name == PURGE_CONTRACT_FILE {
        RUNNER_PURGE_EXPORT_TOKENS
    } else if INDEXER_COMPOSITION_ROOT.contains(&file_name) {
        PURGE_CALL_TOKENS
    } else {
        PURGE_CAPABILITY_TOKENS
    };
    classify_forbidden_tokens(production_part(source), tokens)
}

/// Pure rule over one Lambda root source: its `main.rs` may name
/// `IndexPurgePort` to wire it; no other module may name the capability.
fn classify_lambda_purge_capability(file_name: &str, source: &str) -> Vec<String> {
    let tokens = if INDEXER_LAMBDA_COMPOSITION_ROOT.contains(&file_name) {
        PURGE_CALL_TOKENS
    } else {
        PURGE_CAPABILITY_TOKENS
    };
    classify_forbidden_tokens(production_part(source), tokens)
}

/// The file name and text of each Rust source under `dir`.
fn named_sources(dir: &Path) -> anyhow::Result<Vec<(PathBuf, String, String)>> {
    rust_sources_under(dir)
        .into_iter()
        .map(|path| {
            let source = std::fs::read_to_string(&path)?;
            let file_name = path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            Ok((path, file_name, source))
        })
        .collect()
}

/// Effect shell for `index_purge_only_in_pass_runner`, over both roots. A tree
/// whose contract never purges is itself a finding (never passes vacuously).
pub fn scan_index_purge_only_in_pass_runner(workspace_root: &Path) -> anyhow::Result<Vec<String>> {
    const RULE: &str = "index_purge_only_in_pass_runner";
    let indexer = named_sources(&workspace_root.join(INDEXER_SOURCE_DIR))?;
    let lambda = named_sources(&workspace_root.join(INDEXER_LAMBDA_SOURCE_DIR))?;
    let contract_purges = indexer.iter().any(|(_, file_name, source)| {
        file_name == PURGE_CONTRACT_FILE && production_part(source).contains("purge_author")
    });
    let classified = |sources: &[(PathBuf, String, String)],
                      classify: fn(&str, &str) -> Vec<String>| {
        sources
            .iter()
            .flat_map(|(path, file_name, source)| {
                classify(file_name, source).into_iter().map(|finding| {
                    format!(
                        "{RULE}: {}: {finding} — only {PURGE_CONTRACT_FILE} may purge \
                         (ADR-082, D-STZ-42)",
                        path.display()
                    )
                })
            })
            .collect::<Vec<_>>()
    };
    let mut findings = classified(&indexer, classify_index_purge_capability);
    findings.extend(classified(&lambda, classify_lambda_purge_capability));
    if !contract_purges {
        findings.push(format!(
            "{RULE}: {PURGE_CONTRACT_FILE} under {INDEXER_SOURCE_DIR} does not call purge_author — \
             the rule would pass vacuously"
        ));
    }
    Ok(findings)
}

// -----------------------------------------------------------------------------
// `indexer_search_events_carry_no_query` (ADR-083 §3, ADR-080 §7, WD-105)
// -----------------------------------------------------------------------------

/// The event-name prefix of the indexer's search events.
const SEARCH_EVENT_PREFIX: &str = "indexer.search.";

/// The only fields a search event may carry: never the searched value, never
/// the store's error text.
const SEARCH_EVENT_FIELDS: &[&str] = &["event", "dimension", "cap"];

/// The typed reports a search event is built from — the only parameters a
/// search-event emitter may take.
const SEARCH_EVENT_REPORTS: &[&str] = &["SearchTruncated", "SearchStoreError"];

/// The only field types a search report may hold: none can carry text.
const SEARCH_REPORT_FIELD_TYPES: &[&str] = &["SearchDimension", "usize"];

/// Ways the search handler could log on its own, past the typed reports.
const SEARCH_HANDLER_LOG_TOKENS: &[&str] =
    &["println!", "print!", "emit(", "emit_", "tracing::", "log::"];

/// What one indexer source contributes to the search-event rule: its
/// findings, how many search-event emitters it holds, and which report
/// structs it defines (the shell refuses a tree where either is missing).
#[derive(Debug, Default)]
pub struct SearchEventScan {
    pub findings: Vec<String>,
    pub emitters: usize,
    pub reports: BTreeSet<String>,
}

/// The last path segment of a plain type (`ports::SearchDimension` →
/// `SearchDimension`); `None` for references, tuples and the like.
fn type_name(ty: &syn::Type) -> Option<String> {
    match ty {
        syn::Type::Path(path) => path.path.segments.last().map(|s| s.ident.to_string()),
        _ => None,
    }
}

/// The `"key": value` fields of a `json!({ ... })` object; `None` when the
/// body is not a flat object.
fn json_object_fields(mac: &syn::Macro) -> Option<Vec<(String, syn::Expr)>> {
    mac.parse_body_with(|input: syn::parse::ParseStream| {
        let content;
        syn::braced!(content in input);
        let mut fields = Vec::new();
        while !content.is_empty() {
            let key: syn::LitStr = content.parse()?;
            content.parse::<syn::Token![:]>()?;
            fields.push((key.value(), content.parse::<syn::Expr>()?));
            if !content.is_empty() {
                content.parse::<syn::Token![,]>()?;
            }
        }
        Ok(fields)
    })
    .ok()
}

/// The search event a `json!` macro builds: `Some(fields)` when its
/// `"event"` names an `indexer.search.*` event, `Some(empty)` when it
/// mentions one but is not a flat object (reported as unreadable).
fn search_event_fields(mac: &syn::Macro) -> Option<Vec<String>> {
    let is_json = mac.path.segments.last().is_some_and(|s| s.ident == "json");
    if !is_json || !mac.tokens.to_string().contains(SEARCH_EVENT_PREFIX) {
        return None;
    }
    let Some(fields) = json_object_fields(mac) else {
        return Some(Vec::new());
    };
    let names_search_event = fields.iter().any(|(key, value)| {
        key == "event"
            && matches!(value, syn::Expr::Lit(syn::ExprLit { lit: syn::Lit::Str(s), .. })
                if s.value().starts_with(SEARCH_EVENT_PREFIX))
    });
    names_search_event.then(|| fields.into_iter().map(|(key, _)| key).collect())
}

/// Collects, within one fn body, the search events it builds and every
/// field it adds by string index (`event["key"] = …`).
#[derive(Default)]
struct SearchEventCollector {
    events: Vec<Vec<String>>,
    indexed_keys: Vec<String>,
}

impl<'ast> Visit<'ast> for SearchEventCollector {
    fn visit_macro(&mut self, mac: &'ast syn::Macro) {
        if let Some(fields) = search_event_fields(mac) {
            self.events.push(fields);
        }
        use syn::punctuated::Punctuated;
        if let Ok(args) =
            mac.parse_body_with(Punctuated::<syn::Expr, syn::Token![,]>::parse_terminated)
        {
            args.iter().for_each(|arg| self.visit_expr(arg));
        }
    }

    fn visit_expr_index(&mut self, index: &'ast syn::ExprIndex) {
        if let syn::Expr::Lit(syn::ExprLit {
            lit: syn::Lit::Str(key),
            ..
        }) = index.index.as_ref()
        {
            self.indexed_keys.push(key.value());
        }
        syn::visit::visit_expr_index(self, index);
    }
}

/// Walks one file's production items for search-event emitters and report
/// structs, recording findings as it goes.
struct SearchEventRule {
    scan: SearchEventScan,
}

impl SearchEventRule {
    fn check_fn(&mut self, name: &syn::Ident, sig: &syn::Signature, body: &syn::Block) {
        let mut collector = SearchEventCollector::default();
        collector.visit_block(body);
        if collector.events.is_empty() {
            return;
        }
        self.scan.emitters += 1;
        let findings = &mut self.scan.findings;
        for fields in &collector.events {
            if fields.is_empty() {
                findings.push(format!(
                    "`{name}` builds a search event that is not a flat object"
                ));
            }
            for key in fields.iter().chain(&collector.indexed_keys) {
                if !SEARCH_EVENT_FIELDS.contains(&key.as_str()) {
                    findings.push(format!("`{name}` puts field `{key}` on a search event"));
                }
            }
        }
        for input in &sig.inputs {
            let typed = match input {
                syn::FnArg::Typed(pat) => type_name(&pat.ty),
                syn::FnArg::Receiver(_) => None,
            };
            if !typed.is_some_and(|t| SEARCH_EVENT_REPORTS.contains(&t.as_str())) {
                findings.push(format!(
                    "`{name}` builds a search event from something other than a typed report"
                ));
            }
        }
    }
}

impl<'ast> Visit<'ast> for SearchEventRule {
    fn visit_attribute(&mut self, _attr: &'ast syn::Attribute) {}

    fn visit_item_mod(&mut self, item: &'ast syn::ItemMod) {
        if !is_test_only(&item.attrs) {
            syn::visit::visit_item_mod(self, item);
        }
    }

    fn visit_item_fn(&mut self, item: &'ast syn::ItemFn) {
        if !is_test_only(&item.attrs) {
            self.check_fn(&item.sig.ident, &item.sig, &item.block);
        }
    }

    fn visit_impl_item_fn(&mut self, item: &'ast syn::ImplItemFn) {
        if !is_test_only(&item.attrs) {
            self.check_fn(&item.sig.ident, &item.sig, &item.block);
        }
    }

    fn visit_item_struct(&mut self, item: &'ast syn::ItemStruct) {
        let name = item.ident.to_string();
        if is_test_only(&item.attrs) || !SEARCH_EVENT_REPORTS.contains(&name.as_str()) {
            return;
        }
        for field in &item.fields {
            let ty = type_name(&field.ty);
            if !ty.is_some_and(|t| SEARCH_REPORT_FIELD_TYPES.contains(&t.as_str())) {
                let field_name = field
                    .ident
                    .as_ref()
                    .map(ToString::to_string)
                    .unwrap_or_default();
                self.scan.findings.push(format!(
                    "`{name}.{field_name}` can hold more than a dimension or a count"
                ));
            }
        }
        self.scan.reports.insert(name);
    }
}

/// Pure rule over one indexer source (`file_name` picks out the search
/// handler): every `indexer.search.*` event carries only
/// [`SEARCH_EVENT_FIELDS`] and is built by a fn that takes only the typed
/// reports; those reports hold no text; and the search handler does not log
/// on its own. Test code is exempt.
pub fn classify_search_event_fields(
    file_name: &str,
    source: &str,
) -> anyhow::Result<SearchEventScan> {
    let file = syn::parse_file(source).map_err(|e| anyhow::anyhow!("syn parse: {e}"))?;
    let mut rule = SearchEventRule {
        scan: SearchEventScan::default(),
    };
    rule.visit_file(&file);
    if file_name.contains("search") {
        let production = source.split("#[cfg(test)]").next().unwrap_or_default();
        rule.scan.findings.extend(
            classify_forbidden_tokens(production, SEARCH_HANDLER_LOG_TOKENS)
                .into_iter()
                .map(|finding| format!("the search handler logs on its own: {finding}")),
        );
    }
    Ok(rule.scan)
}

/// Effect shell for `indexer_search_events_carry_no_query`. A tree with no
/// search-event emitter, or missing either report struct, is itself a
/// finding (the rule must never pass vacuously).
pub fn scan_indexer_search_events_carry_no_query(
    workspace_root: &Path,
) -> anyhow::Result<Vec<String>> {
    const RULE: &str = "indexer_search_events_carry_no_query";
    let mut findings = Vec::new();
    let mut emitters = 0usize;
    let mut reports = BTreeSet::new();
    for path in rust_sources_under(&workspace_root.join(INDEXER_SOURCE_DIR)) {
        let source = std::fs::read_to_string(&path)?;
        let file_name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        let scan = classify_search_event_fields(&file_name, &source)
            .map_err(|e| anyhow::anyhow!("{}: {e}", path.display()))?;
        emitters += scan.emitters;
        reports.extend(scan.reports);
        findings.extend(scan.findings.into_iter().map(|finding| {
            format!(
                "{RULE}: {}: {finding} — a search event never carries the searched value \
                 or the store's error text (ADR-083 §3)",
                path.display()
            )
        }));
    }
    let all_reports = SEARCH_EVENT_REPORTS
        .iter()
        .all(|report| reports.contains(*report));
    if emitters == 0 || !all_reports {
        findings.push(format!(
            "{RULE}: no `{SEARCH_EVENT_PREFIX}*` emitter or report struct ({}) under \
             {INDEXER_SOURCE_DIR} — the rule would pass vacuously",
            SEARCH_EVENT_REPORTS.join(", ")
        ));
    }
    Ok(findings)
}

/// Tables keyed by `owner_did` in `review-app.duckdb` (ADR-074; v2:
/// ADR-088 §9).
const REVIEW_OWNER_TABLES: &[&str] = &[
    "accounts",
    "github_links",
    "github_accounts",
    "repo_choices",
    "imported_repos",
    "scan_run_repos",
    "suggestions",
    "scan_runs",
    "plans",
    "oauth_sessions",
    "web_sessions",
];

/// Pure SQL rule for one review-store literal in `file_name`. Owner-table
/// SQL must name `owner_did`; `kpi_counters` must never name it; `DELETE`
/// lives only in the purge / expiry / removal modules, and a removal
/// `DELETE` on `suggestions` must name `state = 'pending'` (ADR-088 §8).
pub fn classify_review_store_sql_literal(file_name: &str, literal: &str) -> Option<String> {
    let sql = literal.to_ascii_lowercase();
    let is_sql = ["select ", "insert ", "update ", "delete ", "create table"]
        .iter()
        .any(|k| sql.contains(k));
    if !is_sql {
        return None;
    }
    if sql.contains("kpi_counters") {
        return sql
            .contains("owner_did")
            .then(|| format!("kpi_counters SQL names an owner: {}", excerpt_of(literal)));
    }
    let names_owner_table = REVIEW_OWNER_TABLES.iter().any(|t| sql.contains(t));
    if names_owner_table && !sql.contains("create table") && !sql.contains("owner_did") {
        return Some(format!(
            "owner-table SQL is not scoped by owner_did: {}",
            excerpt_of(literal)
        ));
    }
    if !sql.contains("delete ") {
        return None;
    }
    let is_removal = file_name.contains("removal");
    if !(file_name.contains("purge") || file_name.contains("expiry") || is_removal) {
        return Some(format!(
            "DELETE outside the purge / expiry / removal modules: {}",
            excerpt_of(literal)
        ));
    }
    let deletes_suggestions = sql.contains("suggestions");
    (is_removal && deletes_suggestions && !sql.contains("state = 'pending'")).then(|| {
        format!(
            "a removal DELETE on suggestions does not name state = 'pending': {}",
            excerpt_of(literal)
        )
    })
}

/// Field names a tracing event in the review app must never use (DV-BRA-9).
const FORBIDDEN_LOG_FIELDS: &[&str] = &[
    "token",
    "access_token",
    "refresh_token",
    "bio",
    "subject",
    "object",
    "evidence",
    "text",
    "handle",
    "did",
    "cookie",
    "code",
    "jwk",
];

const TRACING_EVENT_MACROS: &[&str] = &[
    "info!(", "warn!(", "error!(", "debug!(", "trace!(", "event!(",
];

/// Pure: every tracing-event line that records a forbidden field name.
pub fn classify_log_fields(source: &str) -> Vec<String> {
    source
        .lines()
        .enumerate()
        .filter(|(_, line)| TRACING_EVENT_MACROS.iter().any(|m| line.contains(m)))
        .filter_map(|(index, line)| {
            FORBIDDEN_LOG_FIELDS
                .iter()
                .find(|field| {
                    [
                        format!("{field} ="),
                        format!("{field}="),
                        format!("?{field}"),
                        format!("%{field}"),
                    ]
                    .iter()
                    .any(|shape| {
                        [" ", "(", ","]
                            .iter()
                            .any(|lead| line.contains(&format!("{lead}{shape}")))
                    })
                })
                .map(|field| {
                    format!(
                        "line {}: forbidden log field `{field}` in `{}`",
                        index + 1,
                        line.trim()
                    )
                })
        })
        .collect()
}

/// Effect shell: every review-app source rule over the real tree.
pub fn scan_review_app_rules(workspace_root: &Path) -> anyhow::Result<Vec<String>> {
    let app = workspace_root.join("crates/openlore-review-app/src");
    let oauth = workspace_root.join("crates/adapter-atproto-oauth/src");
    let store = workspace_root.join("crates/adapter-review-store/src");
    let mut findings = Vec::new();
    for path in rust_sources_under(&app) {
        let source = std::fs::read_to_string(&path)?;
        findings.extend(
            classify_forbidden_tokens(&source, REVIEW_APP_SIGNING_TOKENS)
                .into_iter()
                .map(|f| {
                    format!(
                        "{}: {f} — the review app holds no signing identity \
                         (review_app_holds_no_signing_identity, ADR-072 / D-5)",
                        path.display()
                    )
                }),
        );
    }
    for path in rust_sources_under(&oauth) {
        let source = std::fs::read_to_string(&path)?;
        findings.extend(
            classify_forbidden_tokens(&source, NON_CREATE_REPO_VERBS)
                .into_iter()
                .map(|f| {
                    format!(
                        "{}: {f} — user-repo writes are create-only \
                         (user_repo_write_is_create_only, I-BRA-8)",
                        path.display()
                    )
                }),
        );
    }
    for path in rust_sources_under(&store) {
        let source = std::fs::read_to_string(&path)?;
        let file = syn::parse_file(&source)
            .map_err(|e| anyhow::anyhow!("syn parse {}: {e}", path.display()))?;
        let mut collector = StringLiteralCollector {
            literals: Vec::new(),
        };
        collector.visit_file(&file);
        let file_name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        findings.extend(
            collector
                .literals
                .iter()
                .filter_map(|literal| classify_review_store_sql_literal(&file_name, literal))
                .map(|f| {
                    format!(
                        "{}: {f} (review_store_owner_scoped_sql, I-BRA-1 / ADR-074)",
                        path.display()
                    )
                }),
        );
    }
    for path in [&app, &oauth, &store]
        .into_iter()
        .flat_map(|dir| rust_sources_under(dir))
    {
        let source = std::fs::read_to_string(&path)?;
        findings.extend(classify_log_fields(&source).into_iter().map(|f| {
            format!(
                "{}: {f} (review_app_log_field_allowlist, DV-BRA-9 / NFR-BRA-2)",
                path.display()
            )
        }));
    }
    Ok(findings)
}

/// Effect shell: composes load + dep-graph check + source-scanning rules +
/// render. Returns process exit code (0 = healthy, 1 = violations).
pub fn run() -> anyhow::Result<i32> {
    let workspace = load_workspace()?;
    let dep_violations = check_workspace(&workspace);

    let workspace_root = locate_workspace_root()?;
    let sql_findings = scan_adapter_duckdb_sql(&workspace_root)?;
    let index_store_sql_findings = scan_adapter_index_store_sql(&workspace_root)?;
    let autoconfirm_findings = scan_autoconfirm_guard(&workspace_root)?;
    let pubkey_seam_findings = scan_pubkey_seam_guard(&workspace_root)?;
    let viewer_fail_seam_findings = scan_viewer_fail_seam_guard(&workspace_root)?;
    let review_app_test_fault_findings = scan_review_app_test_fault_guard(&workspace_root)?;
    let atproto_npm_findings = scan_atproto_npm_dependencies(&workspace_root)?;
    let publish_write_findings = scan_publish_write_capability(&workspace_root)?;
    let contribution_links_findings = scan_contribution_links_append_only(&workspace_root)?;
    let adapter_github_port_findings = scan_adapter_github_port_references(&workspace_root)?;
    let review_app_findings = scan_review_app_rules(&workspace_root)?;
    let indexer_origin_findings = scan_indexer_origin_only_via_listing_source(&workspace_root)?;
    let indexer_client_findings = scan_indexer_guarded_clients_only(&workspace_root)?;
    let search_handler_findings = scan_indexer_search_handler_read_only(&workspace_root)?;
    let feed_handler_findings =
        scan_feed_handler_read_only_and_self_attested_only(&workspace_root)?;
    let indexer_signing_findings = scan_indexer_family_holds_no_signing(&workspace_root)?;
    let no_publish_findings = scan_lambda_no_publish_is_read_only(&workspace_root)?;
    let index_delete_findings = scan_index_store_delete_only_in_purge(&workspace_root)?;
    let index_purge_findings = scan_index_purge_only_in_pass_runner(&workspace_root)?;
    let search_event_findings = scan_indexer_search_events_carry_no_query(&workspace_root)?;
    let identity_link_checks_findings = scan_identity_link_checks_insert_only(&workspace_root)?;
    let repo_authority_checks_findings = scan_repo_authority_checks_insert_only(&workspace_root)?;
    let identity_link_reader_findings =
        scan_identity_link_readers_hold_no_write_handle(&workspace_root)?;
    let authority_reader_findings = scan_authority_readers_hold_no_write_handle(&workspace_root)?;
    let imported_candidate_findings =
        scan_imported_candidates_not_in_scoring_or_inference(&workspace_root)?;
    let identity_link_compose_findings =
        scan_identity_link_compose_only_via_proven_link(&workspace_root)?;
    let bluesky_admission_findings =
        scan_bluesky_proof_admission_only_in_pure_core(&workspace_root)?;
    let identity_link_purge_findings =
        scan_identity_link_purge_only_in_forget_verb(&workspace_root)?;
    let identity_verify_findings =
        scan_identity_verify_holds_no_storage_or_signing_handle(&workspace_root)?;
    let link_preview_findings = scan_link_preview_proves_from_a_fresh_read(&workspace_root)?;
    let review_accounts_write_findings =
        scan_review_accounts_write_only_in_github_route(&workspace_root)?;
    let publish_permit_findings = scan_review_publish_plan_needs_permit(&workspace_root)?;
    let authority_evidence_findings = scan_authority_evidence_only_from_adapters(&workspace_root)?;
    let signing_permit_serde_findings = scan_signing_permit_not_serializable(&workspace_root)?;
    let sign_site_findings = scan_sign_only_with_permit(&workspace_root)?;
    let scoring_caller_findings = scan_scoring_callers_use_score_attested(&workspace_root)?;
    let rust_version_findings = scan_member_rust_versions(&workspace_root)?;

    let mut rendered: Vec<String> = dep_violations.iter().map(Violation::render).collect();
    rendered.extend(sql_findings);
    rendered.extend(index_store_sql_findings);
    rendered.extend(autoconfirm_findings);
    rendered.extend(pubkey_seam_findings);
    rendered.extend(viewer_fail_seam_findings);
    rendered.extend(review_app_test_fault_findings);
    rendered.extend(atproto_npm_findings);
    rendered.extend(publish_write_findings);
    rendered.extend(contribution_links_findings);
    rendered.extend(adapter_github_port_findings);
    rendered.extend(review_app_findings);
    rendered.extend(indexer_origin_findings);
    rendered.extend(indexer_client_findings);
    rendered.extend(search_handler_findings);
    rendered.extend(feed_handler_findings);
    rendered.extend(indexer_signing_findings);
    rendered.extend(no_publish_findings);
    rendered.extend(index_delete_findings);
    rendered.extend(index_purge_findings);
    rendered.extend(search_event_findings);
    rendered.extend(identity_link_checks_findings);
    rendered.extend(repo_authority_checks_findings);
    rendered.extend(identity_link_reader_findings);
    rendered.extend(authority_reader_findings);
    rendered.extend(imported_candidate_findings);
    rendered.extend(identity_link_compose_findings);
    rendered.extend(bluesky_admission_findings);
    rendered.extend(identity_link_purge_findings);
    rendered.extend(identity_verify_findings);
    rendered.extend(link_preview_findings);
    rendered.extend(review_accounts_write_findings);
    rendered.extend(publish_permit_findings);
    rendered.extend(authority_evidence_findings);
    rendered.extend(signing_permit_serde_findings);
    rendered.extend(sign_site_findings);
    rendered.extend(scoring_caller_findings);
    rendered.extend(rust_version_findings);

    if rendered.is_empty() {
        println!(
            "check-arch: OK ({} workspace members)",
            workspace.members.len()
        );
        Ok(0)
    } else {
        eprintln!("check-arch: {} violation(s) found:", rendered.len());
        for r in &rendered {
            eprintln!("  - {r}");
        }
        Ok(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Helper: build a tiny `Workspace` from `(name, [deps])` pairs. All
    /// listed names become workspace members; the dep graph is exactly
    /// what the caller supplied.
    fn ws(rows: &[(&str, &[&str])]) -> Workspace {
        let mut members = BTreeSet::new();
        let mut deps = BTreeMap::new();
        for (name, ds) in rows {
            members.insert((*name).to_string());
            let mut set = BTreeSet::new();
            for d in *ds {
                set.insert((*d).to_string());
            }
            deps.insert((*name).to_string(), set);
        }
        Workspace { members, deps }
    }

    // --- Invariant 1+2: pure core has no I/O ---------------------------

    #[test]
    fn pure_core_with_no_io_passes() {
        let w = ws(&[
            ("claim-domain", &["serde", "thiserror"]),
            ("lexicon", &["serde", "thiserror"]),
        ]);
        assert!(check_workspace(&w).is_empty());
    }

    #[test]
    fn claim_domain_depending_on_tokio_is_violation() {
        let w = ws(&[("claim-domain", &["tokio"]), ("lexicon", &[])]);
        let v = check_workspace(&w);
        assert!(
            v.iter()
                .any(|x| x.package == "claim-domain" && x.forbidden == "tokio"),
            "expected claim-domain→tokio violation, got: {v:?}"
        );
    }

    #[test]
    fn claim_domain_transitively_depending_on_reqwest_is_violation() {
        // claim-domain -> some-helper -> reqwest
        let w = Workspace {
            members: ["claim-domain".to_string()].into_iter().collect(),
            deps: BTreeMap::from([
                (
                    "claim-domain".to_string(),
                    ["some-helper".to_string()].into_iter().collect(),
                ),
                (
                    "some-helper".to_string(),
                    ["reqwest".to_string()].into_iter().collect(),
                ),
            ]),
        };
        let v = check_workspace(&w);
        assert!(
            v.iter()
                .any(|x| x.package == "claim-domain" && x.forbidden == "reqwest"),
            "expected transitive claim-domain→reqwest violation, got: {v:?}"
        );
    }

    #[test]
    fn claim_domain_depending_on_unicode_normalization_is_allowed() {
        // WD-35: `unicode-normalization` is a PURE dep (NFC, no I/O).
        // The pure-core allowlist must permit it in claim-domain while
        // the I/O ban list stays in force for everything else.
        let w = ws(&[("claim-domain", &["serde", "unicode-normalization"])]);
        assert!(
            check_workspace(&w).is_empty(),
            "unicode-normalization must be an allowed pure-core dep (WD-35), got: {:?}",
            check_workspace(&w)
        );
    }

    #[test]
    fn scraper_domain_with_pure_yaml_dep_is_allowed() {
        // WD-65 / Q-DELIVER-1: scraper-domain is PURE; its only non-ports dep is
        // the pure `serde-saphyr` parser, which the pure-core allowlist permits.
        let w = ws(&[
            ("scraper-domain", &["ports", "serde", "serde-saphyr"]),
            ("ports", &["async-trait", "claim-domain"]),
            ("claim-domain", &["serde"]),
        ]);
        assert!(
            check_workspace(&w).is_empty(),
            "scraper-domain + serde-saphyr must be an allowed pure-core shape (WD-65), got: {:?}",
            check_workspace(&w)
        );
    }

    #[test]
    fn scraper_domain_depending_on_reqwest_is_violation() {
        // The pure-core ban list is in force for scraper-domain (I-2).
        let w = ws(&[("scraper-domain", &["reqwest"])]);
        let v = check_workspace(&w);
        assert!(
            v.iter()
                .any(|x| x.package == "scraper-domain" && x.forbidden == "reqwest"),
            "expected scraper-domain→reqwest violation, got: {v:?}"
        );
    }

    #[test]
    fn scoring_with_pure_deps_is_allowed() {
        // WD-71/WD-82/ADR-022: `scoring` is the slice-04 PURE closed-form
        // weight core. Its dep surface is `ports` + `claim-domain` + pure
        // `chrono`/`serde` — no I/O, no ML. The pure-core ban list must pass.
        let w = ws(&[
            ("scoring", &["ports", "claim-domain", "serde", "chrono"]),
            ("ports", &["async-trait", "claim-domain"]),
            ("claim-domain", &["serde"]),
        ]);
        assert!(
            check_workspace(&w).is_empty(),
            "scoring with pure deps must pass the pure-core allowlist (WD-82), got: {:?}",
            check_workspace(&w)
        );
    }

    #[test]
    fn scoring_depending_on_duckdb_is_violation() {
        // The pure-core ban list is in force for scoring (I-GRAPH-1): a
        // scoring crate reaching duckdb would mean the weight was computed in
        // the substrate, not the pure core.
        let w = ws(&[("scoring", &["duckdb"])]);
        let v = check_workspace(&w);
        assert!(
            v.iter()
                .any(|x| x.package == "scoring" && x.forbidden == "duckdb"),
            "expected scoring→duckdb violation, got: {v:?}"
        );
    }

    #[test]
    fn appview_domain_with_pure_deps_is_allowed() {
        // WD-103/WD-104/ADR-026: `appview-domain` is the slice-05 PURE
        // ingest-gate + anti-merging search core. Its dep surface is
        // `claim-domain` + pure `chrono`/`serde` — no I/O. The pure-core ban
        // list must pass (I-AV-1/I-AV-2).
        let w = ws(&[
            ("appview-domain", &["claim-domain", "serde", "chrono"]),
            ("claim-domain", &["serde"]),
        ]);
        assert!(
            check_workspace(&w).is_empty(),
            "appview-domain with pure deps must pass the pure-core allowlist (WD-103/WD-104), got: {:?}",
            check_workspace(&w)
        );
    }

    #[test]
    fn appview_domain_depending_on_duckdb_is_violation() {
        // The pure-core ban list is in force for appview-domain (I-AV-2): an
        // appview-domain crate reaching duckdb would mean the search/grouping
        // ran in the substrate, not the pure core.
        let w = ws(&[("appview-domain", &["duckdb"])]);
        let v = check_workspace(&w);
        assert!(
            v.iter()
                .any(|x| x.package == "appview-domain" && x.forbidden == "duckdb"),
            "expected appview-domain→duckdb violation, got: {v:?}"
        );
    }

    #[test]
    fn publish_domain_depending_on_reqwest_is_violation() {
        // ADR-062: the publish core is pure; the HTTP transport belongs to
        // `adapter-publish-http`, never to `publish-domain`.
        let w = ws(&[
            (
                "publish-domain",
                &["claim-domain", "lexicon", "ports", "reqwest"],
            ),
            ("claim-domain", &["serde"]),
        ]);
        let v = check_workspace(&w);
        assert!(
            v.iter()
                .any(|x| x.package == "publish-domain" && x.forbidden == "reqwest"),
            "expected publish-domain→reqwest violation, got: {v:?}"
        );
    }

    #[test]
    fn lexicon_depending_on_atrium_api_is_violation() {
        let w = ws(&[("lexicon", &["atrium-api"])]);
        let v = check_workspace(&w);
        assert!(v
            .iter()
            .any(|x| x.package == "lexicon" && x.forbidden == "atrium-api"));
    }

    // --- slice-06 viewer: pure-core arm + capability boundary ----------

    #[test]
    fn viewer_domain_with_maud_and_ports_is_allowed() {
        // ADR-029: `viewer-domain` is the slice-06 PURE read-only view-model +
        // HTML core. Its only deps are `maud` (allowlisted pure compile-time
        // template macro) + `ports`. The pure-core ban list must pass.
        let w = ws(&[
            ("viewer-domain", &["maud", "maud_macros", "ports"]),
            ("ports", &["async-trait", "claim-domain"]),
            ("claim-domain", &["serde"]),
        ]);
        assert!(
            check_workspace(&w).is_empty(),
            "viewer-domain + maud must be an allowed pure-core shape (ADR-029), got: {:?}",
            check_workspace(&w)
        );
    }

    #[test]
    fn viewer_domain_depending_on_hyper_is_violation_via_tokio() {
        // The pure-core ban list is in force for viewer-domain: a render core
        // reaching the hyper/tokio runtime would mean HTML was served from the
        // pure core, not the effect shell.
        let w = ws(&[("viewer-domain", &["tokio"])]);
        let v = check_workspace(&w);
        assert!(
            v.iter()
                .any(|x| x.package == "viewer-domain" && x.forbidden == "tokio"),
            "expected viewer-domain→tokio violation, got: {v:?}"
        );
    }

    #[test]
    fn viewer_adapter_depending_on_signing_identity_is_violation() {
        // I-VIEW-3: the viewer holds no signing key — `adapter-http-viewer` must
        // not reach the signing identity adapter.
        let w = ws(&[
            ("adapter-http-viewer", &["adapter-atproto-did"]),
            ("adapter-atproto-did", &[]),
        ]);
        let v = check_viewer_capability_boundary(&w);
        assert!(
            v.iter().any(|x| {
                x.package == "adapter-http-viewer" && x.forbidden == "adapter-atproto-did"
            }),
            "expected adapter-http-viewer→adapter-atproto-did (I-VIEW-3) violation, got: {v:?}"
        );
    }

    #[test]
    fn viewer_adapter_depending_on_pds_write_surface_is_violation() {
        // I-VIEW-3 (the pds-exclusion axis, AC #3): `adapter-atproto-pds` carries
        // the PDS-write surface (`create_record`/`put_record`). The read-only
        // viewer adapter must NOT reach it — pinning this independently of the
        // signing-identity (`adapter-atproto-did`) axis so weakening EITHER entry
        // of `VIEWER_FORBIDDEN_DEPS` is caught.
        let w = ws(&[
            ("adapter-http-viewer", &["adapter-atproto-pds"]),
            ("adapter-atproto-pds", &[]),
        ]);
        let v = check_viewer_capability_boundary(&w);
        assert!(
            v.iter().any(|x| {
                x.package == "adapter-http-viewer" && x.forbidden == "adapter-atproto-pds"
            }),
            "expected adapter-http-viewer→adapter-atproto-pds (I-VIEW-3 PDS-write) violation, got: {v:?}"
        );
    }

    #[test]
    fn viewer_adapter_transitively_reaching_signing_surface_is_violation() {
        // The viewer capability boundary is TRANSITIVE: even if the viewer adapter
        // reaches a signing/PDS surface via an intermediate crate, it still holds
        // the forbidden capability (mirrors the indexer's transitive guard).
        let w = ws(&[
            ("adapter-http-viewer", &["some-helper"]),
            ("some-helper", &["adapter-atproto-pds"]),
            ("adapter-atproto-pds", &[]),
        ]);
        let v = check_viewer_capability_boundary(&w);
        assert!(
            v.iter().any(|x| {
                x.package == "adapter-http-viewer" && x.forbidden == "adapter-atproto-pds"
            }),
            "a TRANSITIVE adapter-http-viewer→adapter-atproto-pds path MUST be a violation, got: {v:?}"
        );
    }

    #[test]
    fn only_cli_may_link_the_viewer_adapter() {
        // The viewer capability invariant: cli links it (OK); a pure core or the
        // indexer root linking it is a violation.
        let ok = ws(&[
            ("cli", &["adapter-http-viewer"]),
            ("adapter-http-viewer", &["ports", "viewer-domain"]),
            ("viewer-domain", &["maud", "ports"]),
            ("ports", &["claim-domain"]),
        ]);
        assert!(
            check_viewer_capability_boundary(&ok).is_empty(),
            "cli linking the viewer adapter must be allowed, got: {:?}",
            check_viewer_capability_boundary(&ok)
        );

        let bad = ws(&[
            ("openlore-indexer", &["adapter-http-viewer"]),
            ("adapter-http-viewer", &[]),
        ]);
        let v = check_viewer_capability_boundary(&bad);
        assert!(
            v.iter().any(|x| {
                x.package == "openlore-indexer" && x.forbidden == "adapter-http-viewer"
            }),
            "expected openlore-indexer→adapter-http-viewer (only-cli) violation, got: {v:?}"
        );
    }

    // --- slice-08 network-search: pure→pure edge + read-only IndexQueryPort -----

    #[test]
    fn viewer_domain_depending_on_appview_domain_is_an_allowed_pure_to_pure_edge() {
        // slice-08 delta (a) / ADR-037: `viewer-domain` projects the pure slice-05
        // `appview-domain` `NetworkSearchResult` into the `#search-results` fragment
        // (REUSING `compose_results`). `appview-domain` is itself a pure core
        // (claim-domain + pure chrono/serde), so the edge introduces NO banned I/O —
        // the pure-core arm must still pass for `viewer-domain`.
        let w = ws(&[
            ("viewer-domain", &["maud", "ports", "appview-domain"]),
            ("appview-domain", &["claim-domain", "serde", "chrono"]),
            ("ports", &["async-trait", "claim-domain"]),
            ("claim-domain", &["serde"]),
        ]);
        assert!(
            check_workspace(&w).is_empty(),
            "viewer-domain → appview-domain must be an allowed pure→pure edge (ADR-037), got: {:?}",
            check_workspace(&w)
        );
    }

    #[test]
    fn viewer_domain_depending_on_scoring_is_an_allowed_pure_to_pure_edge() {
        // slice-09 delta / ADR-039/040/041: `viewer-domain` projects the REUSED
        // slice-04 `scoring` core's `WeightedView` (ranked `WeightedPairing`s + their
        // per-claim `Contribution` decomposition) into the `#score-results` fragment
        // (the `/score` contributor-score view). `scoring` is itself a pure
        // closed-form weight core (ports + claim-domain + pure chrono/serde — no
        // banned I/O, WD-71/WD-82/ADR-022), so the edge introduces NO I/O — the
        // pure-core arm must still pass for `viewer-domain`. Mirrors the
        // `viewer-domain → appview-domain` pure→pure edge above.
        let w = ws(&[
            (
                "viewer-domain",
                &["maud", "ports", "appview-domain", "scoring"],
            ),
            ("scoring", &["ports", "claim-domain", "serde", "chrono"]),
            ("appview-domain", &["claim-domain", "serde", "chrono"]),
            ("ports", &["async-trait", "claim-domain"]),
            ("claim-domain", &["serde"]),
        ]);
        assert!(
            check_workspace(&w).is_empty(),
            "viewer-domain → scoring must be an allowed pure→pure edge (ADR-039/040/041), got: {:?}",
            check_workspace(&w)
        );
    }

    #[test]
    fn viewer_domain_depending_on_claim_domain_is_an_allowed_pure_to_pure_edge() {
        // slice-10 delta / ADR-042/043/044/045: `viewer-domain` REUSES `claim-domain`'s
        // display-only `confidence_bucket` (the WD-10 thresholds, one SSOT) to render
        // the per-claim confidence bucket on every graph-traversal edge. `claim-domain`
        // is the pure claim core (serde + the audited pure-core allowlist — no banned
        // I/O), so the edge introduces NO I/O — the pure-core arm must still pass for
        // `viewer-domain`. Mirrors the `viewer-domain → appview-domain` / `→ scoring`
        // pure→pure edges above.
        let w = ws(&[
            (
                "viewer-domain",
                &["maud", "ports", "appview-domain", "scoring", "claim-domain"],
            ),
            ("scoring", &["ports", "claim-domain", "serde", "chrono"]),
            ("appview-domain", &["claim-domain", "serde", "chrono"]),
            ("ports", &["async-trait", "claim-domain"]),
            ("claim-domain", &["serde"]),
        ]);
        assert!(
            check_workspace(&w).is_empty(),
            "viewer-domain → claim-domain must be an allowed pure→pure edge (ADR-045), got: {:?}",
            check_workspace(&w)
        );
    }

    #[test]
    fn viewer_adapter_may_hold_the_read_only_index_query_client() {
        // slice-08 delta (b) / I-NS-1: the viewer adapter MAY reach the read-only
        // index-query CLIENT (`adapter-index-query`) — it holds the read-only
        // `IndexQueryPort` for the `/search` route. That is NOT a capability breach
        // (the cli wires the concrete adapter and passes `Arc<dyn IndexQueryPort>`;
        // in practice the viewer adapter links only the trait via `ports`, but even
        // a direct client edge is permitted — the client is read-only, holds no
        // signing key). The pure `appview-domain` search-core edge is also allowed.
        let ok = ws(&[
            ("cli", &["adapter-http-viewer", "adapter-index-query"]),
            (
                "adapter-http-viewer",
                &["ports", "viewer-domain", "appview-domain"],
            ),
            ("adapter-index-query", &["ports", "reqwest"]),
            ("viewer-domain", &["maud", "ports", "appview-domain"]),
            ("appview-domain", &["claim-domain"]),
            ("ports", &["claim-domain"]),
        ]);
        assert!(
            check_viewer_capability_boundary(&ok).is_empty(),
            "the viewer adapter holding the read-only IndexQueryPort client must be allowed \
             (I-NS-1), got: {:?}",
            check_viewer_capability_boundary(&ok)
        );
    }

    #[test]
    fn viewer_adapter_reaching_the_indexer_server_store_or_ingest_is_a_violation() {
        // slice-08 delta (b) / I-NS-1: the viewer is a read-only query CLIENT, NEVER
        // the indexer. Reaching the indexer's HTTP SERVER / store / ingest surface is
        // a capability breach (the viewer would then host/build the index). Pin each
        // of the three indexer-side crates independently so weakening any single
        // entry of VIEWER_FORBIDDEN_DEPS is caught.
        for forbidden in [
            "adapter-xrpc-query-server",
            "adapter-index-store",
            "adapter-atproto-ingest",
        ] {
            let w = ws(&[("adapter-http-viewer", &[forbidden]), (forbidden, &[])]);
            let v = check_viewer_capability_boundary(&w);
            assert!(
                v.iter()
                    .any(|x| x.package == "adapter-http-viewer" && x.forbidden == forbidden),
                "expected adapter-http-viewer→{forbidden} (I-NS-1 indexer-server breach) \
                 violation, got: {v:?}"
            );
        }
    }

    // --- Invariant 3: ports may have async-trait, not tokio ------------

    #[test]
    fn ports_with_async_trait_only_passes() {
        let w = ws(&[
            ("ports", &["async-trait", "serde", "claim-domain"]),
            ("claim-domain", &["serde"]),
        ]);
        assert!(check_workspace(&w).is_empty());
    }

    #[test]
    fn ports_pulling_in_tokio_is_violation() {
        let w = ws(&[("ports", &["async-trait", "tokio"])]);
        let v = check_workspace(&w);
        assert!(
            v.iter()
                .any(|x| x.package == "ports" && x.forbidden == "tokio"),
            "expected ports→tokio violation, got: {v:?}"
        );
    }

    // --- Invariant 4: no adapter-* depends on another adapter-* --------

    #[test]
    fn adapter_independent_of_other_adapters_passes() {
        let w = ws(&[
            ("adapter-duckdb", &["ports"]),
            ("adapter-system-clock", &["ports"]),
        ]);
        assert!(check_workspace(&w).is_empty());
    }

    #[test]
    fn adapter_depending_on_another_adapter_is_violation() {
        let w = ws(&[
            ("adapter-duckdb", &["adapter-system-clock"]),
            ("adapter-system-clock", &[]),
        ]);
        let v = check_workspace(&w);
        assert!(
            v.iter().any(|x| {
                x.package == "adapter-duckdb" && x.forbidden == "adapter-system-clock"
            }),
            "expected adapter-duckdb→adapter-system-clock violation, got: {v:?}"
        );
    }

    // --- Invariant 5: only cli depends on adapter-* --------------------

    #[test]
    fn cli_depending_on_adapters_is_allowed() {
        let w = ws(&[
            ("cli", &["adapter-duckdb", "adapter-system-clock"]),
            ("adapter-duckdb", &[]),
            ("adapter-system-clock", &[]),
        ]);
        assert!(check_workspace(&w).is_empty());
    }

    #[test]
    fn non_cli_non_adapter_member_depending_on_adapter_is_violation() {
        // claim-domain has no I/O ban hit, but it must not touch
        // adapter-* either (invariant 5).
        let w = ws(&[
            ("claim-domain", &["adapter-duckdb"]),
            ("adapter-duckdb", &[]),
        ]);
        let v = check_workspace(&w);
        assert!(
            v.iter()
                .any(|x| { x.package == "claim-domain" && x.forbidden == "adapter-duckdb" }),
            "expected claim-domain→adapter-duckdb (invariant 5) violation, got: {v:?}"
        );
    }

    #[test]
    fn xtask_is_exempt_from_invariant_5() {
        // xtask is workspace tooling, not shipped — invariant 5 doesn't
        // apply to it. (Today it has no adapter dep, but tomorrow's
        // codegen task might.)
        let w = ws(&[("xtask", &["adapter-duckdb"]), ("adapter-duckdb", &[])]);
        let v = check_workspace(&w);
        assert!(
            !v.iter().any(|x| x.package == "xtask"),
            "xtask must be exempt from invariant 5, got: {v:?}"
        );
    }

    #[test]
    fn test_support_is_exempt_from_invariant_5() {
        // openlore-test-support implements port traits — its only
        // adapter-shaped dep is the trait crate itself.
        let w = ws(&[
            ("openlore-test-support", &["adapter-duckdb"]),
            ("adapter-duckdb", &[]),
        ]);
        let v = check_workspace(&w);
        assert!(
            !v.iter().any(|x| x.package == "openlore-test-support"),
            "openlore-test-support must be exempt from invariant 5, got: {v:?}"
        );
    }

    // --- Healthy production-like fixture -------------------------------

    #[test]
    fn healthy_workspace_mirroring_production_shape_passes() {
        // Hand-rolled minimal mirror of the real OpenLore workspace.
        // If this fails, the rules are too strict for the actual design.
        let w = ws(&[
            ("claim-domain", &["serde", "ciborium", "cid"]),
            ("lexicon", &["serde"]),
            ("ports", &["async-trait", "claim-domain", "lexicon"]),
            ("adapter-duckdb", &["ports", "claim-domain", "duckdb"]),
            (
                "adapter-atproto-pds",
                &["ports", "tokio", "reqwest", "async-trait"],
            ),
            ("adapter-atproto-did", &["ports", "claim-domain", "keyring"]),
            ("adapter-system-clock", &["ports", "chrono"]),
            (
                "cli",
                &[
                    "ports",
                    "claim-domain",
                    "lexicon",
                    "adapter-duckdb",
                    "adapter-atproto-pds",
                    "adapter-atproto-did",
                    "adapter-system-clock",
                    "tokio",
                    "clap",
                ],
            ),
            ("xtask", &["cargo_metadata", "anyhow"]),
            ("openlore-test-support", &["ports", "claim-domain", "tokio"]),
        ]);
        let v = check_workspace(&w);
        assert!(
            v.is_empty(),
            "production-like healthy workspace should have zero violations, got: {v:?}"
        );
    }

    // --- atproto/ Worker: no IPLD/CBOR/multiformats (ADR-062 §1/§2) ---------

    fn lockfile_with(packages: &[String]) -> String {
        let entries: Vec<String> = packages
            .iter()
            .map(|name| format!("\"node_modules/{name}\": {{ \"version\": \"1.0.0\" }}"))
            .collect();
        format!(
            "{{ \"name\": \"openlore-atproto\", \"lockfileVersion\": 3, \"packages\": {{ \
             \"\": {{ \"devDependencies\": {{ \"wrangler\": \"4.0.0\" }} }}, {} }} }}",
            entries.join(", ")
        )
    }

    fn safe_package_name() -> impl proptest::strategy::Strategy<Value = String> {
        proptest::string::string_regex("(@[a-z]{2,6}/)?[a-d][a-z-]{1,10}").expect("regex")
    }

    fn banned_package_name() -> impl proptest::strategy::Strategy<Value = String> {
        use proptest::prelude::*;
        prop_oneof![
            Just("multiformats".to_string()),
            "[a-z-]{1,10}".prop_map(|rest| format!("@ipld/{rest}")),
            "[a-z-]{0,6}".prop_map(|rest| format!("cbor{rest}")),
        ]
    }

    proptest::proptest! {
        /// Property: a banned codec package ANYWHERE in the Worker's
        /// dependency tree (direct, scoped, or nested `node_modules`) is
        /// reported, and ONLY the banned packages are reported.
        #[test]
        fn atproto_guard_reports_exactly_the_banned_codec_packages(
            safe in proptest::collection::vec(safe_package_name(), 0..6),
            banned in banned_package_name(),
            nested_under in proptest::option::of(safe_package_name()),
        ) {
            let banned_key = match &nested_under {
                Some(parent) => format!("{parent}/node_modules/{banned}"),
                None => banned.clone(),
            };
            let mut packages = safe.clone();
            packages.push(banned_key);
            let clean = classify_atproto_npm_manifest(&lockfile_with(&safe));
            let dirty = classify_atproto_npm_manifest(&lockfile_with(&packages));
            proptest::prop_assert_eq!(clean, Vec::<String>::new());
            proptest::prop_assert_eq!(dirty, vec![banned]);
        }
    }

    // --- publish_write_capability_isolated (ADR-062 §6, D-7) -------------

    #[test]
    fn publish_write_guard_fires_on_a_non_publish_verb_or_read_path_wiring_the_write_port() {
        let pull_wiring_writes = "use crate::wiring;\n\
             pub fn run(url: &str) {\n\
                 let instance = wiring::publish_port_for(url).unwrap();\n\
             }\n";
        let viewer_holding_writes = "struct Card { instance: Box<dyn ports::PublishPort> }\n";
        let owner_adapter =
            "let w = adapter_publish_http::HttpPublishAdapter::for_owner(url, token);\n";

        let pull = classify_publish_write_capability(
            "crates/cli/src/verbs/peer_pull.rs",
            pull_wiring_writes,
        );
        let viewer = classify_publish_write_capability(
            "crates/adapter-http-viewer/src/card.rs",
            viewer_holding_writes,
        );
        let other_verb =
            classify_publish_write_capability("crates/cli/src/verbs/search.rs", owner_adapter);

        assert_eq!(
            pull.len(),
            1,
            "peer_pull wiring the write port must be reported: {pull:?}"
        );
        assert!(
            pull[0].contains("line 3") && pull[0].contains("publish_port_for"),
            "{pull:?}"
        );
        assert_eq!(
            viewer.len(),
            1,
            "a read path holding `dyn PublishPort` must be reported: {viewer:?}"
        );
        assert_eq!(
            other_verb.len(),
            1,
            "a non-publish verb constructing the owner adapter: {other_verb:?}"
        );
    }

    #[test]
    fn peer_pull_may_reach_a_peer_instance_only_through_the_read_only_port() {
        let calls_a_write_method = "fn pull(instance: &dyn InstanceReadPort) {\n\
             instance.put_record(&cid, &bytes);\n\
             }\n";
        let commits = "instance.commit_manifest_entry(&cid, &bytes, &entry);\n";
        let constructs_adapter =
            "let instance = adapter_publish_http::HttpPublishAdapter::for_instance(url);\n";
        let read_only = "// never `put_record` / `HttpPublishAdapter` here\n\
             let instance: Box<dyn InstanceReadPort> = wiring::instance_reader_for(url);\n\
             let bytes = instance.get_record(&cid);\n";

        for (source, token) in [
            (calls_a_write_method, "put_record"),
            (commits, "commit_manifest_entry"),
            (constructs_adapter, "HttpPublishAdapter"),
        ] {
            let findings = classify_publish_write_capability(PEER_PULL_SOURCE, source);
            assert_eq!(findings.len(), 1, "{token} must be reported: {findings:?}");
            assert!(findings[0].contains(token), "{findings:?}");
        }
        assert_eq!(
            classify_publish_write_capability(PEER_PULL_SOURCE, read_only),
            Vec::<String>::new(),
            "the read-only port via wiring is the allowed peer-instance transport"
        );
        // The tighter peer-pull set applies to peer_pull.rs only (a test
        // double elsewhere may well name its own `put_record` route).
        assert_eq!(
            classify_publish_write_capability(
                "crates/test-support/src/fake_instance.rs",
                constructs_adapter
            ),
            Vec::<String>::new()
        );
    }

    #[test]
    fn publish_write_guard_is_quiet_for_the_publish_verb_comments_and_the_read_only_port() {
        let publish_verb = "let instance = wiring::publish_port_for(&url)?;\n\
             fn push_one(instance: &dyn PublishPort) {}\n";
        let read_only_elsewhere = "// the write-capable `PublishPort` is wired only by `publish`\n\
             /// never `publish_port_for` here\n\
             let instance: Box<dyn InstanceReadPort> = wiring::instance_reader_for(url);\n";

        assert_eq!(
            classify_publish_write_capability("crates/cli/src/verbs/publish.rs", publish_verb),
            Vec::<String>::new()
        );
        assert_eq!(
            classify_publish_write_capability("crates/cli/src/wiring.rs", publish_verb),
            Vec::<String>::new()
        );
        assert_eq!(
            classify_publish_write_capability("crates/ports/src/publish.rs", publish_verb),
            Vec::<String>::new()
        );
        assert_eq!(
            classify_publish_write_capability(
                "crates/cli/src/verbs/peer_pull.rs",
                read_only_elsewhere
            ),
            Vec::<String>::new()
        );
    }

    #[test]
    fn publish_write_guard_scan_reports_a_violating_tree_and_passes_the_real_tree() {
        let violating = tempfile::tempdir().expect("tempdir");
        let verbs = violating.path().join("crates/cli/src/verbs");
        std::fs::create_dir_all(&verbs).expect("mkdir");
        std::fs::write(
            verbs.join("peer_pull.rs"),
            "let w = wiring::publish_port_for(url);\n",
        )
        .expect("write");
        std::fs::write(
            verbs.join("publish.rs"),
            "let w = wiring::publish_port_for(url);\n",
        )
        .expect("write");
        let findings = scan_publish_write_capability(violating.path()).expect("scan");
        assert_eq!(
            findings.len(),
            1,
            "only peer_pull.rs is a violation: {findings:?}"
        );
        assert!(findings[0].contains("peer_pull.rs"), "{findings:?}");

        let real_root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .expect("workspace root");
        assert_eq!(
            scan_publish_write_capability(real_root).expect("scan real tree"),
            Vec::<String>::new(),
            "the real workspace keeps the write capability inside `openlore publish`"
        );
    }

    #[test]
    fn atproto_guard_passes_the_dumb_worker_manifest() {
        let package_json = r#"{
          "name": "openlore-atproto",
          "description": "opaque store; no @ipld/dag-cbor, no multiformats, no cbor",
          "devDependencies": { "typescript": "5.6.3", "wrangler": "4.0.0",
                               "@cloudflare/workers-types": "4.0.0" }
        }"#;
        assert_eq!(
            classify_atproto_npm_manifest(package_json),
            Vec::<String>::new()
        );
        let with_codec = package_json.replace("\"typescript\"", "\"@ipld/dag-cbor\"");
        assert_eq!(
            classify_atproto_npm_manifest(&with_codec),
            vec!["@ipld/dag-cbor".to_string()]
        );
    }

    // --- contribution_links_append_only (DDD-5 / DDD-16) ------------------

    fn real_workspace_root() -> &'static Path {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .expect("workspace root")
    }

    #[test]
    fn append_only_guard_fires_on_every_destructive_statement_against_the_links() {
        for synthetic in [
            "DELETE FROM contribution_links WHERE repo_key = ?",
            "drop table contribution_links",
            "TRUNCATE contribution_links",
            "UPDATE contribution_links SET first_observed_at = ?",
            "update contribution_links\n   set rank = 1",
        ] {
            assert!(
                classify_contribution_links_literal(synthetic).is_some(),
                "must fire on: {synthetic}"
            );
        }
    }

    #[test]
    fn append_only_guard_allows_the_upsert_reads_and_other_tables() {
        for allowed in [
            "INSERT INTO contribution_links (repo_key) VALUES (?) \
             ON CONFLICT (repo_key, person_key) DO UPDATE SET rank = excluded.rank",
            "SELECT rank FROM contribution_links WHERE repo_key = ?",
            "CREATE TABLE IF NOT EXISTS contribution_links (repo_key VARCHAR)",
            "DELETE FROM claims WHERE cid = ?",
            "UPDATE schema_version SET version = 5",
        ] {
            assert_eq!(
                classify_contribution_links_literal(allowed),
                None,
                "must allow: {allowed}"
            );
        }
    }

    #[test]
    fn append_only_scan_reports_production_sql_ignores_test_modules_and_passes_the_real_tree() {
        let violating = tempfile::tempdir().expect("tempdir");
        let src = violating.path().join("crates/adapter-duckdb/src");
        std::fs::create_dir_all(&src).expect("mkdir");
        std::fs::write(
            src.join("links.rs"),
            "const PRUNE: &str = \"DELETE FROM contribution_links WHERE rank > 30\";\n\
             #[cfg(test)]\n\
             mod tests {\n\
                 const RESET: &str = \"DROP TABLE contribution_links\";\n\
             }\n",
        )
        .expect("write");
        let findings = scan_contribution_links_append_only(violating.path()).expect("scan");
        assert_eq!(
            findings.len(),
            1,
            "only the production DELETE: {findings:?}"
        );
        assert!(findings[0].contains("links.rs"), "{findings:?}");

        assert_eq!(
            scan_contribution_links_append_only(real_workspace_root()).expect("scan real tree"),
            Vec::<String>::new(),
            "the real adapter only upserts contribution_links"
        );
    }

    // --- adapter_github_holds_no_storage_port (DDD-16 / I-SCR-1) ----------

    #[test]
    fn github_port_guard_fires_on_a_storage_or_identity_port_but_not_on_comments() {
        let source = "//! holds NO `StoragePort`/`IdentityPort` reference\n\
             use ports::GithubPort;\n\
             struct Leaky { links: Box<dyn ports::ContributionLinkPort> }\n\
             fn sign(id: &dyn IdentityPort) {}\n";
        let findings = classify_adapter_github_port_reference(source);
        assert_eq!(findings.len(), 2, "{findings:?}");
        assert!(
            findings[0].contains("line 3") && findings[0].contains("ContributionLinkPort"),
            "{findings:?}"
        );
        assert!(
            findings[1].contains("line 4") && findings[1].contains("IdentityPort"),
            "{findings:?}"
        );
    }

    #[test]
    fn github_port_guard_fires_on_an_identity_link_check_writer_or_purger() {
        let source = "use ports::IdentityLinkCheckReadPort;\n\
             struct Writer { checks: Box<dyn ports::IdentityLinkCheckWritePort> }\n\
             fn purge(purger: &dyn IdentityLinkCheckPurgePort) {}\n";
        let findings = classify_adapter_github_port_reference(source);
        assert_eq!(findings.len(), 2, "{findings:?}");
        assert!(
            findings[0].contains("line 2") && findings[0].contains("IdentityLinkCheckWritePort"),
            "{findings:?}"
        );
        assert!(
            findings[1].contains("line 3") && findings[1].contains("IdentityLinkCheckPurgePort"),
            "{findings:?}"
        );
    }

    #[test]
    fn github_port_scan_reports_a_violating_tree_and_passes_the_real_tree() {
        let violating = tempfile::tempdir().expect("tempdir");
        let src = violating.path().join("crates/adapter-github/src");
        std::fs::create_dir_all(&src).expect("mkdir");
        std::fs::write(
            src.join("client.rs"),
            "pub struct GithubAdapter { store: Box<dyn ports::StoragePort> }\n",
        )
        .expect("write");
        let findings = scan_adapter_github_port_references(violating.path()).expect("scan");
        assert_eq!(findings.len(), 1, "{findings:?}");
        assert!(
            findings[0].contains("client.rs") && findings[0].contains("StoragePort"),
            "{findings:?}"
        );

        assert_eq!(
            scan_adapter_github_port_references(real_workspace_root()).expect("scan real tree"),
            Vec::<String>::new(),
            "the real adapter-github names no storage / identity port"
        );
    }

    // --- identity_link_checks_insert_only (ADR-085 §7) ----------------------

    #[test]
    fn insert_only_guard_fires_on_every_rewrite_of_the_checks_and_allows_inserts_and_reads() {
        for synthetic in [
            "UPDATE identity_link_checks SET verdict = 'verified'",
            "DELETE FROM identity_link_checks WHERE subject_did = ?",
            "truncate identity_link_checks",
            "INSERT INTO identity_link_checks (subject_did) VALUES (?) \
             ON CONFLICT (subject_did) DO UPDATE SET verdict = excluded.verdict",
        ] {
            assert!(
                classify_identity_link_checks_literal(synthetic).is_some(),
                "must fire on: {synthetic}"
            );
        }
        for allowed in [
            "INSERT INTO identity_link_checks (subject_did) VALUES (?)",
            "SELECT verdict FROM identity_link_checks WHERE subject_did = ?",
            "CREATE INDEX IF NOT EXISTS idx_identity_link_checks_link ON identity_link_checks (subject_did)",
            "DELETE FROM claims WHERE cid = ?",
        ] {
            assert_eq!(
                classify_identity_link_checks_literal(allowed),
                None,
                "must allow: {allowed}"
            );
        }
    }

    #[test]
    fn insert_only_scan_reports_a_rewrite_outside_the_purge_adapter_and_passes_the_real_tree() {
        let violating = tempfile::tempdir().expect("tempdir");
        let src = violating.path().join("crates/adapter-duckdb/src");
        std::fs::create_dir_all(&src).expect("mkdir");
        let delete =
            "const FORGET: &str = \"DELETE FROM identity_link_checks WHERE subject_did = ?\";\n";
        std::fs::write(src.join("identity_link_checks.rs"), delete).expect("write");
        std::fs::write(src.join("identity_link_purge.rs"), delete).expect("write");
        std::fs::write(
            src.join("other.rs"),
            "#[cfg(test)]\nmod tests {\n    const RESET: &str = \"DELETE FROM identity_link_checks\";\n}\n",
        )
        .expect("write");
        let findings = scan_identity_link_checks_insert_only(violating.path()).expect("scan");
        assert_eq!(
            findings.len(),
            1,
            "only the non-purge production DELETE: {findings:?}"
        );
        assert!(
            findings[0].contains("identity_link_checks.rs"),
            "{findings:?}"
        );

        assert_eq!(
            scan_identity_link_checks_insert_only(real_workspace_root()).expect("scan real tree"),
            Vec::<String>::new(),
            "the real tree only inserts and reads identity_link_checks"
        );
    }

    // --- identity_link_readers_hold_no_write_handle (ADR-085 §7) ------------

    #[test]
    fn reader_scan_reports_write_purge_signing_or_github_handles_and_passes_the_real_tree() {
        let violating = tempfile::tempdir().expect("tempdir");
        let verbs = violating.path().join("crates/cli/src/verbs");
        std::fs::create_dir_all(&verbs).expect("mkdir");
        std::fs::write(
            verbs.join("identity_list.rs"),
            "// never an IdentityPort here\n\
             use ports::{IdentityLinkCheckReadPort, IdentityLinkCheckWritePort};\n\
             fn run(wiring: &crate::wiring::Wiring) {}\n\
             fn sign(id: &dyn IdentityPort, gh: &dyn GithubPort, p: &dyn IdentityLinkCheckPurgePort) {}\n",
        )
        .expect("write");
        std::fs::write(
            verbs.join("infer_people.rs"),
            "fn sign(id: &dyn IdentityPort) {}\n\
             fn note(w: &dyn IdentityLinkCheckWritePort) {}\n",
        )
        .expect("write");
        let findings =
            scan_identity_link_readers_hold_no_write_handle(violating.path()).expect("scan");
        let named = |path: &str, token: &str| {
            findings
                .iter()
                .any(|f| f.starts_with(path) && f.contains(&format!("`{token}`")))
        };
        assert_eq!(findings.len(), 6, "{findings:?}");
        for token in [
            "IdentityLinkCheckWritePort",
            "Wiring",
            "IdentityPort",
            "GithubPort",
            "IdentityLinkCheckPurgePort",
        ] {
            assert!(named(IDENTITY_LIST_SOURCE, token), "{token}: {findings:?}");
        }
        assert!(
            named(INFER_PEOPLE_SOURCE, "IdentityLinkCheckWritePort"),
            "{findings:?}"
        );
        assert!(
            !named(INFER_PEOPLE_SOURCE, "IdentityPort"),
            "--sign is exempt: {findings:?}"
        );

        assert_eq!(
            scan_identity_link_readers_hold_no_write_handle(real_workspace_root())
                .expect("scan real tree"),
            Vec::<String>::new(),
            "the real readers hold read handles only"
        );
    }

    // --- scoring_callers_use_score_attested (ADR-086 §8) --------------------

    #[test]
    fn a_reader_scoring_directly_is_reported_and_the_real_tree_passes() {
        let violating = tempfile::tempdir().expect("tempdir");
        let verbs = violating.path().join("crates/cli/src/verbs");
        std::fs::create_dir_all(&verbs).expect("mkdir");
        std::fs::write(
            verbs.join("graph_query.rs"),
            "// scoring::score(&feed, &cfg) in a comment is no call\n\
             fn weigh(feed: &[Row]) { let view = scoring::score(&feed, &cfg); }\n\
             fn fine(feed: &[Row]) { let view = scoring::score_attested(feed, |_| None, &cfg); }\n",
        )
        .expect("write");
        let viewer = violating.path().join("crates/adapter-http-viewer/src");
        std::fs::create_dir_all(&viewer).expect("mkdir");
        std::fs::write(
            viewer.join("lib.rs"),
            "use scoring::{score_attested, score as weigh};\n\
             fn page() { let f = ::scoring::score; }\n",
        )
        .expect("write");

        let findings = scan_scoring_callers_use_score_attested(violating.path()).expect("scan");
        let at = |path: &str, line: usize| {
            findings
                .iter()
                .any(|f| f.starts_with(path) && f.contains(&format!("line {line}:")))
        };
        assert_eq!(findings.len(), 3, "{findings:?}");
        assert!(at("crates/cli/src/verbs/graph_query.rs", 2), "{findings:?}");
        assert!(
            at("crates/adapter-http-viewer/src/lib.rs", 1),
            "{findings:?}"
        );
        assert!(
            at("crates/adapter-http-viewer/src/lib.rs", 2),
            "{findings:?}"
        );

        assert_eq!(
            scan_scoring_callers_use_score_attested(real_workspace_root()).expect("scan real tree"),
            Vec::<String>::new(),
            "the real readers weigh only through score_attested"
        );
    }

    // --- authority_readers_hold_no_write_handle (ADR-087 §5) ----------------

    #[test]
    fn a_reader_holding_a_check_write_handle_is_reported_and_the_real_tree_passes() {
        let violating = tempfile::tempdir().expect("tempdir");
        let verbs = violating.path().join("crates/cli/src/verbs");
        std::fs::create_dir_all(&verbs).expect("mkdir");
        std::fs::write(
            verbs.join("graph_query.rs"),
            "// a RepoAuthorityCheckWritePort in a comment is no handle\n\
             fn run(writes: &dyn RepoAuthorityCheckWritePort) {}\n\
             fn label(wiring: &Wiring) { let h = wiring.link_recheck_handles(); }\n",
        )
        .expect("write");
        std::fs::write(
            verbs.join("search.rs"),
            "fn run(wiring: &Wiring) { wiring.repo_authority_check_writes.record(&c); }\n",
        )
        .expect("write");
        std::fs::write(
            verbs.join("authority_verify.rs"),
            "fn run(writes: &dyn RepoAuthorityCheckWritePort) {}\n",
        )
        .expect("write");
        let viewer = violating.path().join("crates/adapter-http-viewer/src");
        std::fs::create_dir_all(&viewer).expect("mkdir");
        std::fs::write(
            viewer.join("labels.rs"),
            "fn label(h: AuthorityVerifyHandles) { h.authority_recheck_handles(); }\n",
        )
        .expect("write");

        let findings = scan_authority_readers_hold_no_write_handle(violating.path()).expect("scan");
        let named = |path: &str, token: &str| {
            findings
                .iter()
                .any(|f| f.starts_with(path) && f.contains(&format!("`{token}`")))
        };
        assert_eq!(findings.len(), 4, "{findings:?}");
        assert!(
            named(
                "crates/cli/src/verbs/graph_query.rs",
                "RepoAuthorityCheckWritePort"
            ),
            "{findings:?}"
        );
        assert!(
            named(
                "crates/cli/src/verbs/graph_query.rs",
                "link_recheck_handles"
            ),
            "{findings:?}"
        );
        assert!(
            named(
                "crates/cli/src/verbs/search.rs",
                "repo_authority_check_writes"
            ),
            "{findings:?}"
        );
        assert!(
            named(
                "crates/adapter-http-viewer/src/labels.rs",
                "authority_recheck_handles"
            ),
            "{findings:?}"
        );
        assert!(
            !findings.iter().any(|f| f.contains("authority_verify.rs")),
            "authority verify may hold the write handles: {findings:?}"
        );

        assert_eq!(
            scan_authority_readers_hold_no_write_handle(real_workspace_root())
                .expect("scan real tree"),
            Vec::<String>::new(),
            "the real readers hold read handles only"
        );
    }

    #[test]
    fn reader_scan_covers_the_viewer_adapter() {
        let violating = tempfile::tempdir().expect("tempdir");
        let viewer = violating
            .path()
            .join("crates/adapter-http-viewer/src/routes");
        std::fs::create_dir_all(&viewer).expect("mkdir");
        std::fs::write(
            viewer.join("links.rs"),
            "// an IdentityLinkCheckWritePort in a comment is no handle\n\
             use ports::{GithubPort, IdentityLinkCheckReadPort, IdentityLinkCheckWritePort};\n\
             fn erase(p: &dyn IdentityLinkCheckPurgePort) { p.purge_subject(\"d\"); }\n\
             fn sign(id: &dyn IdentityPort) {}\n",
        )
        .expect("write");
        let findings =
            scan_identity_link_readers_hold_no_write_handle(violating.path()).expect("scan");
        let named = |token: &str| {
            findings.iter().any(|f| {
                f.starts_with("crates/adapter-http-viewer/src/routes/links.rs")
                    && f.contains(&format!("`{token}`"))
            })
        };
        for token in [
            "IdentityLinkCheckWritePort",
            "IdentityLinkCheckPurgePort",
            "purge_subject",
            "IdentityPort",
        ] {
            assert!(named(token), "{token}: {findings:?}");
        }
        assert!(!named("GithubPort"), "/scrape keeps GitHub: {findings:?}");
        assert!(!named("IdentityLinkCheckReadPort"), "{findings:?}");
        assert_eq!(findings.len(), 4, "{findings:?}");

        assert_eq!(
            scan_identity_link_readers_hold_no_write_handle(real_workspace_root())
                .expect("scan real tree"),
            Vec::<String>::new(),
            "the real viewer holds read handles only"
        );
    }

    #[test]
    fn reader_scan_reports_method_calls_field_access_and_glob_imports() {
        let violating = tempfile::tempdir().expect("tempdir");
        let verbs = violating.path().join("crates/cli/src/verbs");
        std::fs::create_dir_all(&verbs).expect("mkdir");
        std::fs::write(
            verbs.join("identity_list.rs"),
            "use ports::*;\n\
             fn note(w: &W) { w.identity_link_check_writes.record_check(&c); }\n\
             fn erase(w: &W) { w.identity_link_check_purge.purge_subject(\"d\"); }\n\
             fn store(s: &dyn StoragePort, d: DuckDbStorageAdapter) {}\n",
        )
        .expect("write");
        std::fs::write(
            verbs.join("infer_people.rs"),
            "use crate::wiring::{*};\n\
             fn note(w: &W) { w.identity_link_check_writes.record_check(&c); }\n\
             fn erase(w: &W) { w.identity_link_check_purge.purge_subject(\"d\"); }\n\
             fn store(s: &dyn StoragePort) {}\n",
        )
        .expect("write");
        let findings =
            scan_identity_link_readers_hold_no_write_handle(violating.path()).expect("scan");
        let named = |path: &str, token: &str| {
            findings
                .iter()
                .any(|f| f.starts_with(path) && f.contains(&format!("`{token}`")))
        };
        let globbed = |path: &str| {
            findings
                .iter()
                .any(|f| f.starts_with(path) && f.contains("glob import"))
        };
        for token in [
            "record_check",
            "identity_link_check_writes",
            "purge_subject",
            "identity_link_check_purge",
            "StoragePort",
            "DuckDbStorageAdapter",
        ] {
            assert!(named(IDENTITY_LIST_SOURCE, token), "{token}: {findings:?}");
        }
        for token in [
            "record_check",
            "identity_link_check_writes",
            "purge_subject",
            "identity_link_check_purge",
        ] {
            assert!(named(INFER_PEOPLE_SOURCE, token), "{token}: {findings:?}");
        }
        assert!(
            !named(INFER_PEOPLE_SOURCE, "StoragePort"),
            "infer people reads the store by design: {findings:?}"
        );
        assert!(globbed(IDENTITY_LIST_SOURCE), "{findings:?}");
        assert!(globbed(INFER_PEOPLE_SOURCE), "{findings:?}");
        assert_eq!(findings.len(), 12, "{findings:?}");

        std::fs::write(
            verbs.join("identity_verify.rs"),
            "// use ports::*; in a comment is no import\nuse claim_domain::identity_link::*;\n",
        )
        .expect("write");
        let verify_findings =
            scan_identity_verify_holds_no_storage_or_signing_handle(violating.path())
                .expect("scan");
        assert_eq!(verify_findings.len(), 1, "{verify_findings:?}");
        assert!(verify_findings[0].contains("line 2: glob import"));
    }

    #[test]
    fn glob_imports_are_read_from_parsed_use_trees() {
        let mixed = classify_glob_imports("use ports::{GithubPort, *};\n");
        assert_eq!(mixed.len(), 1, "{mixed:?}");
        assert!(mixed[0].starts_with("line 1: glob import"), "{mixed:?}");

        let multi_line = classify_glob_imports("use ports::{\n    GithubPort,\n    *,\n};\n");
        assert_eq!(multi_line.len(), 1, "{multi_line:?}");
        assert!(
            multi_line[0].starts_with("line 3: glob import"),
            "{multi_line:?}"
        );

        let nested = classify_glob_imports("use a::{b::{c, *}};\n");
        assert_eq!(nested.len(), 1, "{nested:?}");

        assert_eq!(
            classify_glob_imports("// use ports::*;\nuse a::{b, c};\nuse d::e as f;\n"),
            Vec::<String>::new(),
            "named imports and commented-out globs are no glob import"
        );
        assert_eq!(
            classify_glob_imports("use a::{").len(),
            1,
            "an unparseable source fails closed"
        );
    }

    #[test]
    fn opaque_macro_bodies_still_yield_their_string_literals() {
        let violating = tempfile::tempdir().expect("tempdir");
        let src = violating.path().join("crates/adapter-duckdb/src");
        std::fs::create_dir_all(&src).expect("mkdir");
        std::fs::write(
            src.join("json_body.rs"),
            "fn body() -> V { json!({\"k\": \"DELETE FROM identity_link_checks\"}) }\n",
        )
        .expect("write");
        std::fs::write(
            src.join("transcriber.rs"),
            "macro_rules! wipe {\n    () => { run(r#\"TRUNCATE identity_link_checks\"#) };\n}\n\
             macro_rules! documented {\n    () => { /// DELETE FROM identity_link_checks\n fn f() {} };\n}\n",
        )
        .expect("write");
        let findings = scan_identity_link_checks_insert_only(violating.path()).expect("scan");
        assert_eq!(findings.len(), 2, "{findings:?}");
        assert!(
            findings.iter().any(|f| f.contains("json_body.rs")),
            "{findings:?}"
        );
        assert!(
            findings
                .iter()
                .any(|f| f.contains("transcriber.rs") && f.contains("TRUNCATE")),
            "{findings:?}"
        );

        let verbs = violating.path().join("crates/cli/src/verbs");
        std::fs::create_dir_all(&verbs).expect("mkdir");
        std::fs::write(
            verbs.join("json_link.rs"),
            "fn link() -> V { json!({\"predicate\": \"sameAs\"}) }\n",
        )
        .expect("write");
        std::fs::write(
            verbs.join("macro_link.rs"),
            "macro_rules! link {\n    () => { compose(\"sameAs\") };\n}\n",
        )
        .expect("write");
        let compose =
            scan_identity_link_compose_only_via_proven_link(violating.path()).expect("scan");
        assert_eq!(compose.len(), 2, "{compose:?}");
        assert!(
            compose.iter().all(|f| f.contains("`sameAs` literal in")),
            "{compose:?}"
        );
    }

    #[test]
    fn compose_only_scan_reports_the_predicate_split_across_literals() {
        let violating = tempfile::tempdir().expect("tempdir");
        let verbs = violating.path().join("crates/cli/src/verbs");
        std::fs::create_dir_all(&verbs).expect("mkdir");
        for (name, body) in [
            (
                "concat_split.rs",
                "fn p() -> &'static str { concat!(\"same\", \"As\") }\n",
            ),
            (
                "format_split.rs",
                "fn p() -> String { format!(\"{}As\", \"same\") }\n",
            ),
            (
                "format_infix.rs",
                "fn p() -> String { format!(\"sa{}As\", \"me\") }\n",
            ),
            (
                "const_split.rs",
                "const A: &str = \"same\";\nconst B: &str = \"As\";\n",
            ),
            (
                "innocent.rs",
                "fn p() -> String { format!(\"{} same {}\", \"As\", \"x\") }\n",
            ),
        ] {
            std::fs::write(verbs.join(name), body).expect("write");
        }
        let findings =
            scan_identity_link_compose_only_via_proven_link(violating.path()).expect("scan");
        for name in [
            "concat_split.rs",
            "format_split.rs",
            "format_infix.rs",
            "const_split.rs",
        ] {
            assert!(
                findings
                    .iter()
                    .any(|f| f.contains(name) && f.contains("assembled from split literals")),
                "{name}: {findings:?}"
            );
        }
        assert_eq!(findings.len(), 4, "{findings:?}");
    }

    #[test]
    fn insert_only_scan_reports_a_rewrite_split_across_literals() {
        let split = [
            "DELETE FROM ".to_string(),
            "identity_link_checks".to_string(),
        ];
        assert_eq!(classify_identity_link_checks_literal(&split[0]), None);
        assert_eq!(classify_identity_link_checks_literal(&split[1]), None);
        assert!(classify_identity_link_checks_source(&split).is_some());
        assert_eq!(
            classify_identity_link_checks_source(&[
                "SELECT verdict FROM identity_link_checks".to_string(),
                "INSERT INTO identity_link_checks VALUES (?)".to_string(),
            ]),
            None
        );

        let violating = tempfile::tempdir().expect("tempdir");
        let src = violating.path().join("crates/adapter-duckdb/src");
        std::fs::create_dir_all(&src).expect("mkdir");
        std::fs::write(
            src.join("sneaky.rs"),
            "const TABLE: &str = \"identity_link_checks\";\n\
             fn forget() -> String { format!(\"{} {TABLE} WHERE subject_did = ?\", \"DELETE FROM\") }\n",
        )
        .expect("write");
        std::fs::write(
            src.join("unrelated.rs"),
            "const PUBLISHED: &str = \"UPDATE claims SET at_uri = ? WHERE cid = ?\";\n",
        )
        .expect("write");
        let findings = scan_identity_link_checks_insert_only(violating.path()).expect("scan");
        assert_eq!(findings.len(), 1, "{findings:?}");
        assert!(findings[0].contains("sneaky.rs"), "{findings:?}");
    }

    // --- identity_verify_holds_no_storage_or_signing_handle (C-GDL-6) ------

    #[test]
    fn verify_scan_reports_store_signing_publish_purge_or_wiring_and_passes_the_real_tree() {
        let violating = tempfile::tempdir().expect("tempdir");
        let verbs = violating.path().join("crates/cli/src/verbs");
        std::fs::create_dir_all(&verbs).expect("mkdir");
        std::fs::write(
            verbs.join("identity_verify.rs"),
            "// never a StoragePort here\n\
             use ports::{GithubPort, IdentityLinkCheckWritePort, LinkLineageReadPort};\n\
             fn lineage(s: &dyn StoragePort, id: &dyn IdentityPort, pds: &dyn PdsPort) {}\n\
             fn sign(w: &crate::wiring::Wiring) { sign_and_keep(w); publish_signed_claim(w); }\n\
             fn erase(p: &dyn IdentityLinkCheckPurgePort) { p.purge_subject(\"d\"); }\n\
             fn slot(w: &W) { w.identity_link_check_purge; }\n",
        )
        .expect("write");
        let findings = scan_identity_verify_holds_no_storage_or_signing_handle(violating.path())
            .expect("scan");
        assert_eq!(
            findings.len(),
            IDENTITY_VERIFY_FORBIDDEN_TOKENS.len(),
            "{findings:?}"
        );
        for token in IDENTITY_VERIFY_FORBIDDEN_TOKENS {
            assert!(
                findings.iter().any(|f| f.contains(&format!("`{token}`"))),
                "{token}: {findings:?}"
            );
        }
        for allowed in [
            "GithubPort",
            "IdentityLinkCheckWritePort",
            "LinkLineageReadPort",
        ] {
            assert!(
                !findings.iter().any(|f| f.contains(&format!("`{allowed}`"))),
                "{allowed} is held by design: {findings:?}"
            );
        }

        assert_eq!(
            scan_identity_verify_holds_no_storage_or_signing_handle(real_workspace_root())
                .expect("scan real tree"),
            Vec::<String>::new(),
            "the real verify verb holds the narrow handles only"
        );
    }

    // --- link_preview_proves_from_a_fresh_read (C-GDL-10, U-26) -------------

    #[test]
    fn link_preview_scan_reports_the_stored_verification_and_passes_the_real_tree() {
        let violating = tempfile::tempdir().expect("tempdir");
        let routes = violating
            .path()
            .join("crates/openlore-review-app/src/routes");
        std::fs::create_dir_all(&routes).expect("mkdir");
        std::fs::write(
            routes.join("github_link.rs"),
            "// the github_link row is never the proof\n\
             use ports::{GithubPort, PublishPlanPort};\n\
             fn row(links: &dyn GithubLinkPort) { links.github_link(\"d\"); }\n\
             fn keep(app: &App) { app.links.record_verified_link(\"d\", \"l\", 1, t); }\n\
             fn lapse(app: &App) { app.links.mark_link_unverified(\"d\", \"v\"); }\n\
             use review_domain::link_plan::restore_link_plan;\n\
             fn as_claim(d: &str, s: &P) { restore_plan(d, s); }\n\
             fn gate(app: &App, d: &str, k: &K) -> bool { owner_can_publish(app, d, k) }\n\
             fn moved(app: &App, p: &P) { mark_published(app, p); }\n\
             fn state(app: &App) { app.review_write.change_state(a, b, c, d, e); }\n",
        )
        .expect("write");
        std::fs::write(
            violating
                .path()
                .join("crates/openlore-review-app/src/executor.rs"),
            "",
        )
        .expect("write");
        let findings = scan_link_preview_proves_from_a_fresh_read(violating.path()).expect("scan");
        assert_eq!(
            findings.len(),
            LINK_PREVIEW_ROUTE_FORBIDDEN_TOKENS.len(),
            "{findings:?}"
        );
        for token in LINK_PREVIEW_ROUTE_FORBIDDEN_TOKENS {
            assert!(
                findings.iter().any(|f| f.contains(&format!("`{token}`"))),
                "{token}: {findings:?}"
            );
        }
        for allowed in ["GithubPort", "PublishPlanPort", "restore_link_plan"] {
            assert!(
                !findings.iter().any(|f| f.contains(&format!("`{allowed}`"))),
                "{allowed} is held by design: {findings:?}"
            );
        }

        assert_eq!(
            scan_link_preview_proves_from_a_fresh_read(real_workspace_root())
                .expect("scan real tree"),
            Vec::<String>::new(),
            "the real link preview route proves from its own fresh read"
        );
    }

    #[test]
    fn link_preview_scan_holds_the_link_executor_to_the_same_rule() {
        let violating = tempfile::tempdir().expect("tempdir");
        let src = violating.path().join("crates/openlore-review-app/src");
        std::fs::create_dir_all(src.join("routes")).expect("mkdir");
        std::fs::write(src.join("routes/github_link.rs"), "").expect("write");
        std::fs::write(
            src.join("executor.rs"),
            "use review_domain::link_plan::LinkPlan;\n\
             async fn execute_link(app: &App, plan: &LinkPlan) {\n\
                 app.links.github_link(plan.owner_did());\n\
                 mark_published(app, plan);\n\
             }\n",
        )
        .expect("write");
        let findings = scan_link_preview_proves_from_a_fresh_read(violating.path()).expect("scan");
        assert_eq!(findings.len(), 2, "{findings:?}");
        for token in ["github_link", "mark_published"] {
            assert!(
                findings.iter().any(|f| f
                    .starts_with("crates/openlore-review-app/src/executor.rs:")
                    && f.contains(&format!("`{token}`"))),
                "{token}: {findings:?}"
            );
        }
        assert!(
            !findings.iter().any(|f| f.contains("`LinkPlan`")),
            "{findings:?}"
        );
    }

    /// N5: a scanned source that is missing is an error, never a silent pass.
    #[test]
    fn link_preview_scan_refuses_a_missing_source() {
        let workspace = tempfile::tempdir().expect("tempdir");
        let routes = workspace
            .path()
            .join("crates/openlore-review-app/src/routes");
        std::fs::create_dir_all(&routes).expect("mkdir");
        std::fs::write(routes.join("github_link.rs"), "").expect("write");

        let error = scan_link_preview_proves_from_a_fresh_read(workspace.path())
            .expect_err("a missing source is an error");

        assert!(
            error
                .to_string()
                .contains("crates/openlore-review-app/src/executor.rs: missing"),
            "{error}"
        );
    }

    // --- identity_link_purge_only_in_forget_verb (ADR-085 §7, C-GDL-5) ------

    #[test]
    fn purge_scan_reports_the_purge_outside_the_forget_verb_and_passes_the_real_tree() {
        let violating = tempfile::tempdir().expect("tempdir");
        let root = violating.path();
        let write = |rel: &str, body: &str| {
            let path = root.join(rel);
            std::fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
            std::fs::write(path, body).expect("write");
        };
        let names_the_purge = "fn forget(p: &dyn IdentityLinkCheckPurgePort, w: &Wiring) {\n    \
             p.purge_subject(\"did:plc:x\");\n    \
             w.identity_link_check_purge.as_ref();\n}\n";
        for exempt in IDENTITY_LINK_PURGE_EXEMPT_SOURCES {
            write(exempt, names_the_purge);
        }
        write("crates/cli/src/verbs/identity_verify.rs", names_the_purge);
        write(
            "crates/review-app/src/routes.rs",
            "// an IdentityLinkCheckPurgePort is never held here\n\
             fn erase(w: &Wiring) { w.identity_link_check_purge.purge_subject(\"d\"); }\n",
        );

        let findings = scan_identity_link_purge_only_in_forget_verb(root).expect("scan");
        let named = |path: &str, token: &str| {
            findings
                .iter()
                .any(|f| f.contains(path) && f.contains(&format!("`{token}`")))
        };
        assert_eq!(findings.len(), 5, "{findings:?}");
        for token in IDENTITY_LINK_PURGE_TOKENS {
            assert!(
                named("crates/cli/src/verbs/identity_verify.rs", token),
                "{token}: {findings:?}"
            );
        }
        assert!(
            named(
                "crates/review-app/src/routes.rs",
                "identity_link_check_purge"
            ),
            "{findings:?}"
        );
        assert!(
            named("crates/review-app/src/routes.rs", "purge_subject"),
            "{findings:?}"
        );

        let no_forget = tempfile::tempdir().expect("tempdir");
        std::fs::create_dir_all(no_forget.path().join("crates/cli/src/verbs")).expect("mkdir");
        let vacuous = scan_identity_link_purge_only_in_forget_verb(no_forget.path()).expect("scan");
        assert_eq!(vacuous.len(), 1, "{vacuous:?}");
        assert!(vacuous[0].contains("vacuously"), "{vacuous:?}");

        assert_eq!(
            scan_identity_link_purge_only_in_forget_verb(real_workspace_root())
                .expect("scan real tree"),
            Vec::<String>::new(),
            "only identity forget holds the purge"
        );
    }

    // --- identity_link_compose_only_via_proven_link (ADR-085 Enforcement) ---

    #[test]
    fn compose_only_scan_reports_the_predicate_outside_identity_link_and_passes_the_real_tree() {
        let violating = tempfile::tempdir().expect("tempdir");
        let domain = violating.path().join("crates/claim-domain/src");
        let verbs = violating.path().join("crates/cli/src/verbs");
        std::fs::create_dir_all(&domain).expect("mkdir");
        std::fs::create_dir_all(&verbs).expect("mkdir");
        std::fs::write(
            domain.join("identity_link.rs"),
            "const LINK_PREDICATE: &str = \"sameAs\";\n",
        )
        .expect("write");
        std::fs::write(
            verbs.join("identity_link.rs"),
            "fn compose() -> &'static str { \"sameAs\" }\n\
             fn select() -> &'static str { claim_domain::identity_link::LINK_PREDICATE }\n\
             #[cfg(test)]\nmod tests {\n    const FIXTURE: &str = \"sameAs\";\n}\n",
        )
        .expect("write");
        std::fs::write(
            verbs.join("claim_add.rs"),
            "fn predicate() -> &'static str { \"adheres_to\" }\n",
        )
        .expect("write");
        let findings =
            scan_identity_link_compose_only_via_proven_link(violating.path()).expect("scan");
        assert_eq!(findings.len(), 2, "{findings:?}");
        assert!(
            findings
                .iter()
                .all(|f| f.contains("crates/cli/src/verbs/identity_link.rs")),
            "{findings:?}"
        );
        assert!(
            findings.iter().any(|f| f.contains("`sameAs` literal")),
            "{findings:?}"
        );
        assert!(
            findings.iter().any(|f| f.contains("`LINK_PREDICATE`")),
            "{findings:?}"
        );

        assert_eq!(
            scan_identity_link_compose_only_via_proven_link(real_workspace_root())
                .expect("scan real tree"),
            Vec::<String>::new(),
            "only claim-domain::identity_link names the link predicate"
        );
    }
}

#[cfg(test)]
mod review_app_rule_tests {
    //! Synthetic-violation tests: each review-app rule fires on a hand-built
    //! violation and stays silent on the compliant shape.
    use super::*;

    fn ws(rows: &[(&str, &[&str])]) -> Workspace {
        Workspace {
            members: rows.iter().map(|(n, _)| (*n).to_string()).collect(),
            deps: rows
                .iter()
                .map(|(n, ds)| {
                    (
                        (*n).to_string(),
                        ds.iter().map(|d| (*d).to_string()).collect(),
                    )
                })
                .collect(),
        }
    }

    fn compliant() -> Vec<(&'static str, &'static [&'static str])> {
        vec![
            (
                "openlore-review-app",
                &[
                    "review-domain",
                    "adapter-atproto-oauth",
                    "adapter-review-store",
                ],
            ),
            ("review-domain", &["maud"]),
            ("adapter-atproto-oauth", &["ports"]),
            ("adapter-review-store", &["ports"]),
            ("cli", &["adapter-duckdb"]),
            ("openlore-indexer", &["adapter-index-store"]),
        ]
    }

    #[test]
    fn the_compliant_three_root_shape_passes_every_dep_rule() {
        assert_eq!(check_workspace(&ws(&compliant())), Vec::new());
    }

    /// `indexer_lambda_holds_no_signing_or_local_store`, graph half (XS-5's
    /// forbidden set): a transitive edge is enough.
    #[test]
    fn the_lambda_root_reaching_a_cli_capability_is_a_violation() {
        for forbidden in INDEXER_FORBIDDEN_DEPS {
            let v = check_indexer_capability_boundary(&ws(&[
                (INDEXER_LAMBDA_ROOT, &["shared"]),
                ("shared", std::slice::from_ref(forbidden)),
            ]));
            assert!(
                v.iter()
                    .any(|x| x.package == INDEXER_LAMBDA_ROOT && x.forbidden == *forbidden),
                "{forbidden}: {v:?}"
            );
        }
    }

    /// `aws_sdk_only_in_lambda_edge`: a transitive edge is enough, from any
    /// member, and the rule is part of `check_workspace`.
    #[test]
    fn a_member_outside_the_lambda_edge_reaching_aws_or_lambda_is_a_violation() {
        let sdk_crates = [
            "aws-config",
            "aws-sdk-s3",
            "lambda_runtime",
            "lambda-extension",
        ];
        for member in ["cli", "openlore-indexer", "ports"] {
            for sdk in sdk_crates {
                let v = check_workspace(&ws(&[
                    (member, &["shared"]),
                    ("shared", std::slice::from_ref(&sdk)),
                ]));
                assert!(
                    v.iter().any(|x| x.package == member
                        && x.forbidden == sdk
                        && x.rule.starts_with("aws_sdk_only_in_lambda_edge")),
                    "{member} {sdk}: {v:?}"
                );
            }
        }
    }

    #[test]
    fn the_lambda_root_and_its_adapter_may_reach_aws_and_lambda() {
        let edge = ws(&[
            (
                INDEXER_LAMBDA_ROOT,
                &[INDEXER_LAMBDA_ADAPTER, "lambda_runtime"],
            ),
            (INDEXER_LAMBDA_ADAPTER, &["aws-config"]),
        ]);
        assert_eq!(check_aws_sdk_only_in_lambda_edge(&edge), Vec::new());
    }

    /// The I-3 second axis: a transitive edge is enough, and the rule is part of
    /// `check_workspace`.
    #[test]
    fn the_cli_reaching_the_lambda_root_or_its_adapter_is_a_violation() {
        for forbidden in [INDEXER_LAMBDA_ROOT, INDEXER_LAMBDA_ADAPTER] {
            let v = check_workspace(&ws(&[
                (COMPOSITION_ROOT, &["shared"]),
                ("shared", std::slice::from_ref(&forbidden)),
            ]));
            assert!(
                v.iter()
                    .any(|x| x.package == COMPOSITION_ROOT && x.forbidden == forbidden),
                "{forbidden}: {v:?}"
            );
        }
    }

    #[test]
    fn the_review_app_reaching_a_cli_capability_is_a_violation() {
        for forbidden in REVIEW_APP_FORBIDDEN_DEPS {
            let mut rows = compliant();
            let leaked: &'static [&'static str] = Box::leak(Box::new([*forbidden]));
            rows[0] = ("openlore-review-app", leaked);
            let v = check_review_app_capability_boundary(&ws(&rows));
            assert!(
                v.iter()
                    .any(|x| x.package == "openlore-review-app" && x.forbidden == *forbidden),
                "{forbidden}: {v:?}"
            );
        }
    }

    #[test]
    fn cli_or_indexer_linking_a_review_adapter_is_a_violation() {
        for root in ["cli", "openlore-indexer"] {
            for guarded in [
                "adapter-atproto-oauth",
                "adapter-review-store",
                "openlore-review-app",
            ] {
                let mut rows = compliant();
                let leaked: &'static [&'static str] = Box::leak(Box::new([guarded]));
                rows.retain(|(n, _)| *n != root);
                rows.push((root, leaked));
                let v = check_review_app_capability_boundary(&ws(&rows));
                assert!(
                    v.iter()
                        .any(|x| x.package == root && x.forbidden == guarded),
                    "{root} -> {guarded}: {v:?}"
                );
            }
        }
    }

    #[test]
    fn another_crate_depending_on_a_review_adapter_is_a_violation() {
        let mut rows = compliant();
        rows.push(("viewer-domain", &["adapter-review-store"]));
        let v = check_review_app_capability_boundary(&ws(&rows));
        assert!(v
            .iter()
            .any(|x| x.package == "viewer-domain" && x.forbidden == "adapter-review-store"));
    }

    #[test]
    fn review_domain_reaching_io_is_a_violation() {
        let mut rows = compliant();
        rows[1] = ("review-domain", &["tokio"]);
        let v = check_workspace(&ws(&rows));
        assert!(v
            .iter()
            .any(|x| x.package == "review-domain" && x.forbidden == "tokio"));
    }

    #[test]
    fn the_review_app_is_a_composition_root() {
        assert!(COMPOSITION_ROOTS.contains(&"openlore-review-app"));
        let mut rows = compliant();
        rows.push(("adapter-github", &[]));
        rows[0].1 = &["adapter-github", "adapter-review-store"];
        assert!(check_only_cli_depends_on_adapters(&ws(&rows)).is_empty());
    }

    #[test]
    fn a_signing_identity_in_the_app_is_a_finding() {
        for token in REVIEW_APP_SIGNING_TOKENS {
            let source =
                format!("use ports::Other;\nlet k = {token}::new();\n// {token} in a comment\n");
            let findings = classify_forbidden_tokens(&source, REVIEW_APP_SIGNING_TOKENS);
            assert_eq!(findings.len(), 1, "{token}: {findings:?}");
        }
        assert!(classify_forbidden_tokens(
            "let key = ClientKey::generate();",
            REVIEW_APP_SIGNING_TOKENS
        )
        .is_empty());
    }

    #[test]
    fn a_non_create_repo_verb_in_the_oauth_adapter_is_a_finding() {
        for verb in NON_CREATE_REPO_VERBS {
            let source = format!("let nsid = \"com.atproto.repo.{verb}\";\n");
            assert_eq!(
                classify_forbidden_tokens(&source, NON_CREATE_REPO_VERBS).len(),
                1
            );
        }
        assert!(classify_forbidden_tokens(
            "let nsid = \"com.atproto.repo.createRecord\";",
            NON_CREATE_REPO_VERBS
        )
        .is_empty());
    }

    #[test]
    fn owner_table_sql_without_owner_scope_is_a_finding() {
        for table in REVIEW_OWNER_TABLES {
            let unscoped = format!("SELECT * FROM {table} WHERE id = ?");
            let scoped = format!("SELECT * FROM {table} WHERE owner_did = ?");
            let ddl = format!("CREATE TABLE IF NOT EXISTS {table} (x INT)");
            assert!(
                classify_review_store_sql_literal("lib.rs", &unscoped).is_some(),
                "{table}"
            );
            assert!(
                classify_review_store_sql_literal("lib.rs", &scoped).is_none(),
                "{table}"
            );
            assert!(
                classify_review_store_sql_literal("schema.rs", &ddl).is_none(),
                "{table}"
            );
        }
    }

    #[test]
    fn kpi_counters_naming_an_owner_is_a_finding() {
        let owned = "CREATE TABLE kpi_counters (day DATE, owner_did VARCHAR)";
        let anonymous = "INSERT INTO kpi_counters (day, event, count) VALUES (?, ?, 1)";
        assert!(classify_review_store_sql_literal("schema.rs", owned).is_some());
        assert!(classify_review_store_sql_literal("kpi.rs", anonymous).is_none());
    }

    #[test]
    fn delete_outside_purge_or_expiry_is_a_finding() {
        let delete = "DELETE FROM plans WHERE owner_did = ?";
        assert!(classify_review_store_sql_literal("lib.rs", delete).is_some());
        assert!(classify_review_store_sql_literal("purge.rs", delete).is_none());
        assert!(classify_review_store_sql_literal("expiry.rs", delete).is_none());
        assert!(classify_review_store_sql_literal("removal.rs", delete).is_none());
    }

    #[test]
    fn a_removal_delete_of_suggestions_must_name_pending() {
        let pending_only =
            "DELETE FROM suggestions WHERE owner_did = ? AND state = 'pending' AND source_account_id = ?";
        let every_state = "DELETE FROM suggestions WHERE owner_did = ? AND source_account_id = ?";
        assert!(classify_review_store_sql_literal("removal.rs", pending_only).is_none());
        assert!(classify_review_store_sql_literal("removal.rs", every_state).is_some());
        assert!(classify_review_store_sql_literal("purge.rs", every_state).is_none());
    }

    #[test]
    fn a_forbidden_log_field_is_a_finding() {
        for field in FORBIDDEN_LOG_FIELDS {
            for shape in [
                format!("tracing::info!({field} = 1, \"x\");"),
                format!("warn!(probe = 1, ?{field}, \"x\");"),
                format!("error!(%{field}, \"x\");"),
            ] {
                assert_eq!(classify_log_fields(&shape).len(), 1, "{shape}");
            }
        }
        assert!(classify_log_fields("info!(probe = \"github\", \"app.ready\");").is_empty());
        assert!(classify_log_fields("let token = 1;").is_empty());
    }
}

#[cfg(test)]
mod indexer_origin_rule_tests {
    use super::*;

    // --- indexer_origin_only_via_listing_source (ADR-077) ------------------

    #[test]
    fn an_ungated_origin_bypass_in_the_indexer_is_a_violation() {
        let source = "fn gate() {\n    let o = RecordOrigin::of(a, b);\n}\n\
                      fn trust() -> RecordOrigin {\n    RecordOrigin::AuthorPds\n}\n";
        assert_eq!(classify_indexer_origin_bypass(source).len(), 2);
    }

    #[test]
    fn origin_bypass_tokens_in_tests_and_comments_are_allowed() {
        let source = "// RecordOrigin::of in a comment\nfn gate() {\n    origin_of(s, f)\n}\n\
                      #[cfg(test)]\nmod tests {\n    fn m() {\n        RecordOrigin::of(a, b);\n    }\n}\n";
        assert!(classify_indexer_origin_bypass(source).is_empty());
    }

    #[test]
    fn the_real_indexer_derives_origin_only_through_the_listing_source() {
        let root = locate_workspace_root().expect("workspace root");
        let findings = scan_indexer_origin_only_via_listing_source(&root).expect("scan");
        assert!(findings.is_empty(), "{findings:?}");
    }

    #[test]
    fn the_indexer_origin_rule_refuses_to_pass_on_an_empty_tree() {
        let empty = std::env::temp_dir().join("openlore-xtask-no-indexer-sources");
        let findings = scan_indexer_origin_only_via_listing_source(&empty).expect("scan");
        assert_eq!(findings.len(), 1, "{findings:?}");
    }

    // --- indexer_guarded_clients_only (ADR-077 §4) ---------------------------
    // bypass: closed-world token rule; one planted and one exempt source pin it.

    #[test]
    fn an_ungated_unguarded_client_in_the_indexer_is_a_violation() {
        let source = "fn wire() {\n    let a = AtProtoIngestAdapter::new(base);\n    \
                      let l = IdentityLookup::new(plc, plc);\n}\n";
        assert_eq!(classify_indexer_unguarded_clients(source).len(), 2);
    }

    #[test]
    fn guarded_constructors_and_test_only_unguarded_clients_are_allowed() {
        let source = "// AtProtoIngestAdapter::new in a comment\nfn wire() {\n    \
                      AtProtoIngestAdapter::guarded(base, policy)\n}\n\
                      #[cfg(test)]\nmod tests {\n    fn m() {\n        IdentityLookup::new(a, b);\n    }\n}\n";
        assert!(classify_indexer_unguarded_clients(source).is_empty());
    }

    #[test]
    fn the_real_indexer_wires_only_guarded_clients() {
        let root = locate_workspace_root().expect("workspace root");
        let findings = scan_indexer_guarded_clients_only(&root).expect("scan");
        assert!(findings.is_empty(), "{findings:?}");
    }

    /// A synthetic violation in the Lambda root reaches the shell's findings.
    #[test]
    fn an_unguarded_client_in_the_lambda_root_is_a_violation() {
        let tree = tempfile::tempdir().expect("temp dir");
        let dir = tree.path().join(INDEXER_LAMBDA_SOURCE_DIR);
        std::fs::create_dir_all(&dir).expect("source dir");
        std::fs::write(
            dir.join("pass.rs"),
            "fn wire() {\n    let l = IdentityLookup::new(plc, plc);\n}\n",
        )
        .expect("planted source");
        let findings = scan_indexer_guarded_clients_only(tree.path()).expect("scan");
        assert_eq!(findings.len(), 1, "{findings:?}");
    }

    #[test]
    fn the_guarded_clients_rule_refuses_to_pass_on_an_empty_tree() {
        let empty = std::env::temp_dir().join("openlore-xtask-no-indexer-sources");
        let findings = scan_indexer_guarded_clients_only(&empty).expect("scan");
        assert_eq!(findings.len(), 1, "{findings:?}");
    }
}

#[cfg(test)]
mod search_handler_read_only_tests {
    //! `indexer_search_handler_read_only` (B7). State-delta over the declared
    //! universe {each write-capability token} x {planted line position}: planting
    //! one token on a code line adds exactly one finding; a comment line or the
    //! test module adds none.

    use super::*;
    use proptest::prelude::*;

    const CLEAN: &str = "use ports::IndexReadPort;\n\
                         fn handle(reads: &dyn IndexReadPort) {\n    let _ = reads;\n}\n";

    fn plant(line: &str, at: usize) -> String {
        let mut lines: Vec<&str> = CLEAN.lines().collect();
        lines.insert(at.min(lines.len()), line);
        lines.join("\n")
    }

    proptest! {
        #[test]
        fn a_planted_write_token_on_a_code_line_is_exactly_one_finding(
            token in proptest::sample::select(SEARCH_HANDLER_WRITE_TOKENS),
            at in 0..5usize,
        ) {
            let before = classify_search_handler_read_only(CLEAN);
            let after = classify_search_handler_read_only(&plant(&format!("    let w = {token};"), at));
            prop_assert!(before.is_empty(), "{:?}", before);
            prop_assert_eq!(after.len(), 1, "{:?}", after);
            prop_assert!(after[0].contains(token));
        }

        #[test]
        fn a_write_token_in_a_comment_or_the_test_module_is_no_finding(
            token in proptest::sample::select(SEARCH_HANDLER_WRITE_TOKENS),
            at in 0..5usize,
        ) {
            let commented = plant(&format!("    // {token}"), at);
            let test_only = format!("{CLEAN}#[cfg(test)]\nmod tests {{ fn t() {{ {token}; }} }}\n");
            prop_assert!(classify_search_handler_read_only(&commented).is_empty());
            prop_assert!(classify_search_handler_read_only(&test_only).is_empty());
        }
    }

    // bypass: single example — the read-port requirement is one boolean fact.
    #[test]
    fn a_search_handler_without_the_read_port_is_a_finding() {
        let findings = classify_search_handler_read_only("fn handle() {}\n");
        assert_eq!(findings.len(), 1, "{findings:?}");
    }

    // bypass: single example — integration over the REAL tree (wiring, not an invariant).
    #[test]
    fn the_real_search_handler_is_read_only() {
        let root = locate_workspace_root().expect("workspace root");
        let findings = scan_indexer_search_handler_read_only(&root).expect("scan");
        assert!(findings.is_empty(), "{findings:?}");
    }

    // bypass: single example — the non-vacuity guard on an empty tree.
    #[test]
    fn the_read_only_rule_refuses_to_pass_without_a_search_handler() {
        let empty = std::env::temp_dir().join("openlore-xtask-no-search-handler");
        let findings = scan_indexer_search_handler_read_only(&empty).expect("scan");
        assert_eq!(findings.len(), 1, "{findings:?}");
    }

    // --- The signing claim of the indexer family (D-STZ-50) ---
    // bypass: closed-world fixtures — each row is one way a mention can look
    // like code, or code can look like a mention, beyond XS-10's planted tokens.

    const VERIFY_ONLY_SITE: &str = "fn wire() { let _ = AtProtoDidAdapter::resolve_only(); }\n";

    #[test]
    fn prose_and_test_code_are_not_a_signing_capability() {
        let not_code = [
            "fn a() {} // keyring\n",
            "/* uses SigningKey\n and IdentityPort */\n",
            "/// Never `for_did`.\nfn a() {}\n",
            "fn a() { let _ = \"keyring\"; }\n",
            "#[test]\nfn a() { let _ = SigningKey; }\n",
            "#[cfg(test)]\nuse x::SigningKey;\n",
            "#[cfg(test)]\nfn a() { let _ = SigningKey; }\n",
            "fn records_for_did() {}\n",
            "fn sign() {}\n",
            "fn a(claim_domain: &sign) {}\n",
            "fn a() { match x { claim_domain => sign }; }\n",
        ];
        for source in not_code {
            let reading = read_signing_claim(source);
            assert_eq!(reading.capabilities, Vec::<String>::new(), "{source}");
        }
    }

    #[test]
    fn a_test_gate_hides_only_the_item_it_sits_on() {
        let code = [
            "use claim_domain::{verify, sign};\n",
            "use claim_domain::{a::{b}, sign};\n",
            "#[cfg(test)]\nmod t {}\nuse x::SigningKey;\n",
            "#[cfg(test)]\nuse x::y;\nuse x::SigningKey;\n",
            "#[cfg(not(test))]\nuse x::SigningKey;\n",
            "struct S { #[cfg(test)] a: u8, b: SigningKey }\n",
            "fn a() { let _ = vec![SigningKey]; }\n",
            "mod inner { fn a(key: SigningKey) {} }\n",
        ];
        for source in code {
            let reading = read_signing_claim(source);
            assert_eq!(reading.capabilities.len(), 1, "{source}");
        }
    }

    #[test]
    fn a_finding_names_the_line_of_the_capability() {
        let reading = read_signing_claim("\n\nuse x::keyring;\n");
        assert_eq!(reading.capabilities, ["line 3: `keyring`"]);
    }

    #[test]
    fn only_a_production_construction_is_a_verify_only_site() {
        let no_site = [
            "// AtProtoDidAdapter::resolve_only()\n",
            "/// AtProtoDidAdapter::resolve_only()\nfn a() {}\n",
            "fn a() { let _ = \"AtProtoDidAdapter::resolve_only\"; }\n",
            "#[cfg(test)]\nmod t { fn a() { AtProtoDidAdapter::resolve_only(); } }\n",
            "fn resolve_only() {}\n",
            "fn a() { Other::resolve_only(); }\n",
        ];
        for source in no_site {
            let reading = read_signing_claim(source);
            assert!(!reading.holds_verify_only_construction, "{source}");
        }
        assert!(read_signing_claim(VERIFY_ONLY_SITE).holds_verify_only_construction);
    }

    #[test]
    fn a_source_that_does_not_lex_is_a_finding_and_proves_no_site() {
        let reading = read_signing_claim("fn a( {\n");
        assert_eq!(reading.capabilities.len(), 1);
        assert!(!reading.holds_verify_only_construction);
    }

    // bypass: one fixed source; a port only a comment names is not held.
    #[test]
    fn a_no_publish_module_that_only_mentions_the_read_port_is_refused() {
        let findings =
            classify_lambda_no_publish_read_only("// IndexObjectReadPort\nfn run() {}\n");
        assert_eq!(
            findings,
            vec!["does not name `IndexObjectReadPort`".to_string()]
        );
    }

    // bypass: single example — a second site keeps the root's verify-only claim.
    #[test]
    fn a_root_may_hold_more_than_one_verify_only_site() {
        let tree = tempfile::tempdir().expect("a tree");
        for (dir, _) in INDEXER_SIGNING_RULES {
            let dir = tree.path().join(dir);
            std::fs::create_dir_all(&dir).expect("dirs");
            std::fs::write(dir.join("first.rs"), VERIFY_ONLY_SITE).expect("a file");
            std::fs::write(dir.join("second.rs"), VERIFY_ONLY_SITE).expect("a file");
        }
        let findings = scan_indexer_family_holds_no_signing(tree.path()).expect("scan");
        assert_eq!(findings, Vec::<String>::new());
    }

    // bypass: single example — the non-vacuity guard on a tree with neither root.
    #[test]
    fn the_signing_scan_reports_each_root_with_no_source() {
        let tree = tempfile::tempdir().expect("a tree");
        let findings = scan_indexer_family_holds_no_signing(tree.path()).expect("scan");
        assert_eq!(findings.len(), 2, "{findings:?}");
        for (dir, rule) in INDEXER_SIGNING_RULES {
            let named = |finding: &&String| finding.contains(dir) && finding.starts_with(rule);
            assert_eq!(findings.iter().filter(named).count(), 1, "{findings:?}");
        }
    }

    // --- index_store_delete_only_in_purge / index_purge_only_in_pass_runner (ADR-082) ---
    // bypass: closed-world fixtures — each rule is a finite table of file kinds
    // (purge / other, runner / composition root / other) × statement kinds.

    #[test]
    fn index_store_destructive_sql_is_legal_only_in_purge_files_or_as_an_upsert_child_clear() {
        let table: [(&str, &str, bool); 7] = [
            (
                "lib.rs",
                "DELETE FROM indexed_claims WHERE author_did = ?",
                true,
            ),
            ("lib.rs", "drop table indexed_claims", true),
            ("schema.rs", "TRUNCATE indexed_claim_evidence", true),
            (
                "lib.rs",
                "DELETE FROM indexed_claim_evidence\n   WHERE cid = ?",
                false,
            ),
            (
                "lib.rs",
                "DELETE FROM indexed_claim_references WHERE referencing_cid = ?",
                false,
            ),
            (
                "purge.rs",
                "DELETE FROM indexed_claims WHERE author_did = $1",
                false,
            ),
            ("lib.rs", "SELECT deleted_at FROM indexed_claims", false),
        ];
        for (file, literal, violation) in table {
            assert_eq!(
                classify_index_store_delete_literal(file, literal).is_some(),
                violation,
                "{file}: {literal}"
            );
        }
    }

    #[test]
    fn a_delete_built_by_a_macro_is_still_seen() {
        let file = syn::parse_file(
            "fn f(c: &C) { c.execute(&format!(\"DELETE FROM indexed_claims WHERE {X}\"), []); }\n\
             /// DELETE in a doc comment is not code\nfn g() {}\n\
             #[cfg(test)] mod tests { fn t() { let _ = \"DROP TABLE x\"; } }",
        )
        .expect("parse");
        let mut collector = MacroAwareLiteralCollector {
            literals: Vec::new(),
        };
        collector.visit_file(&file);
        assert_eq!(
            collector.literals,
            vec!["DELETE FROM indexed_claims WHERE {X}".to_string()]
        );
    }

    #[test]
    fn only_the_pass_runner_may_purge_and_the_composition_root_may_only_wire_the_port() {
        let wires = "let purge: Arc<dyn IndexPurgePort> = store;\n";
        let purges = "purge.purge_author(&did.0);\n";
        let plans = "let plan = plan_purge(&listed, authors);\n";
        let in_tests =
            "#[cfg(test)]\nmod tests { fn t(p: &dyn IndexPurgePort) { p.purge_author(\"x\"); } }\n";
        for source in [wires, purges, plans] {
            assert!(classify_index_purge_capability("runner_contract.rs", source).is_empty());
        }
        assert!(classify_index_purge_capability("run.rs", wires).is_empty());
        assert_eq!(classify_index_purge_capability("run.rs", purges).len(), 1);
        assert_eq!(classify_index_purge_capability("main.rs", plans).len(), 1);
        for name in ["control.rs", "health.rs", "search_handler.rs"] {
            assert_eq!(
                classify_index_purge_capability(name, wires).len(),
                1,
                "{name}"
            );
            assert_eq!(
                classify_index_purge_capability(name, purges).len(),
                1,
                "{name}"
            );
            assert!(
                classify_index_purge_capability(name, in_tests).is_empty(),
                "{name}"
            );
        }
    }

    /// Review M1: the rule proves more than the port's absence — the runner's
    /// entry point and a purge handle kept in the wiring are findings outside
    /// the runner, and the runner may not export its entry point.
    #[test]
    fn the_purge_entry_point_and_handle_are_findings_outside_the_runner() {
        let table: [(&str, &str, usize); 9] = [
            (
                "ingest_pass.rs",
                "match purge_unlisted_authors(purge.as_ref(), repo_dids) {\n",
                1,
            ),
            (
                "ingest_pass.rs",
                "let Some(purge) = &wiring.index_purge else {\n",
                1,
            ),
            (
                "ingest_pass.rs",
                "match purge.purge_unlisted(repo_dids) {\n",
                0,
            ),
            (
                "run.rs",
                "    pub index_purge: Option<SharedIndexPurge>,\n",
                1,
            ),
            (
                "run.rs",
                "use crate::runner_contract::purge_unlisted_authors;\n",
                1,
            ),
            ("run.rs", "check_probe(\"index_purge\", purge.probe())\n", 0),
            (
                "runner_contract.rs",
                "pub fn purge_unlisted_authors(p: &P) {}\n",
                1,
            ),
            (
                "runner_contract.rs",
                "fn purge_unlisted_authors(p: &P) {}\n",
                0,
            ),
            ("runner_contract.rs", "purge.purge_author(&did.0);\n", 0),
        ];
        for (file, source, findings) in table {
            assert_eq!(
                classify_index_purge_capability(file, source).len(),
                findings,
                "{file}: {source}"
            );
        }
    }

    #[test]
    fn the_purge_rules_pass_on_the_real_tree_and_refuse_a_vacuous_one() {
        let root = locate_workspace_root().expect("workspace root");
        assert_eq!(
            scan_index_store_delete_only_in_purge(&root).expect("scan"),
            Vec::<String>::new()
        );
        assert_eq!(
            scan_index_purge_only_in_pass_runner(&root).expect("scan"),
            Vec::<String>::new()
        );
        let empty = std::env::temp_dir().join("openlore-xtask-no-index-sources");
        assert_eq!(
            scan_index_store_delete_only_in_purge(&empty)
                .expect("scan")
                .len(),
            1
        );
        assert_eq!(
            scan_index_purge_only_in_pass_runner(&empty)
                .expect("scan")
                .len(),
            1
        );
    }

    /// D-STZ-42: the purge moved out of the runner, so only the contract module
    /// may purge, in the indexer alone; the Lambda root's `main.rs` may wire the
    /// port and nothing else there may name it. Scanned on a planted tree, so a
    /// violation really reaches the shell's findings.
    #[test]
    fn a_purge_outside_the_runner_contract_is_refused_on_either_root() {
        const PURGES: &str = "fn go(p: &P) { p.purge_author(\"did\"); }\n";
        const WIRES: &str = "let purge: Arc<dyn IndexPurgePort> = store;\n";
        const INDEXER: &str = "crates/openlore-indexer/src";
        const LAMBDA: &str = "crates/openlore-indexer-lambda/src";
        let scan = |planted: &[(&str, &str, &str)]| {
            let tree = tempfile::tempdir().expect("temp dir");
            for (dir, file, source) in planted {
                let dir = tree.path().join(dir);
                std::fs::create_dir_all(&dir).expect("source dir");
                std::fs::write(dir.join(file), source).expect("planted source");
            }
            scan_index_purge_only_in_pass_runner(tree.path()).expect("scan")
        };
        let contract = (INDEXER, "runner_contract.rs", PURGES);

        assert_eq!(scan(&[contract]), Vec::<String>::new());
        let table: [((&str, &str, &str), usize); 8] = [
            ((INDEXER, "pass_runner.rs", PURGES), 1),
            ((INDEXER, "ingest_pass.rs", PURGES), 1),
            ((LAMBDA, "pass.rs", PURGES), 1),
            ((LAMBDA, "pass.rs", WIRES), 1),
            ((LAMBDA, "main.rs", WIRES), 0),
            ((LAMBDA, "main.rs", PURGES), 1),
            ((LAMBDA, "run.rs", WIRES), 1),
            ((LAMBDA, "runner_contract.rs", PURGES), 1),
        ];
        for (planted, findings) in table {
            let found = scan(&[contract, planted]);
            assert_eq!(found.len(), findings, "{planted:?}: {found:?}");
        }

        for tree in [
            vec![(INDEXER, "pass_runner.rs", PURGES)],
            vec![(LAMBDA, "runner_contract.rs", PURGES)],
            vec![(
                INDEXER,
                "runner_contract.rs",
                "#[cfg(test)]\nmod tests { fn t(p: &P) { p.purge_author(\"x\"); } }\n",
            )],
        ] {
            assert!(
                scan(&tree)
                    .iter()
                    .any(|finding| finding.contains("pass vacuously")),
                "{tree:?}"
            );
        }
    }

    // --- `indexer_search_events_carry_no_query` -------------------------

    /// The two real report structs and emitters, as the rule must accept them.
    const SAFE_SEARCH_EVENTS: &str = r#"
        pub struct SearchTruncated { pub dimension: SearchDimension, pub cap: usize }
        pub struct SearchStoreError { pub dimension: SearchDimension }
        fn emit_search_truncated(cut: SearchTruncated) {
            emit(serde_json::json!({
                "event": "indexer.search.truncated",
                "dimension": dimension_token(cut.dimension),
                "cap": cut.cap,
            }));
        }
        fn emit_search_store_error(failed: SearchStoreError) {
            emit(json!({ "event": "indexer.search.store_error", "dimension": dimension_token(failed.dimension) }));
        }
        fn other(cfg: &IndexerConfig) { emit(json!({ "event": "indexer.config.loaded", "plc_endpoint": cfg.plc })); }
    "#;

    #[test]
    fn search_events_built_from_the_typed_reports_pass() {
        let scan = classify_search_event_fields("run.rs", SAFE_SEARCH_EVENTS).expect("parse");
        assert_eq!(scan.findings, Vec::<String>::new());
        assert_eq!(scan.emitters, 2);
        assert_eq!(
            scan.reports,
            BTreeSet::from([
                "SearchStoreError".to_string(),
                "SearchTruncated".to_string()
            ])
        );
    }

    #[test]
    fn a_search_event_that_could_carry_the_query_is_a_finding() {
        // (source, findings): each planted leak names one way the searched
        // value or the store's error text could reach a log line.
        let table: &[(&str, usize)] = &[
            // an extra field on a search event
            (
                r#"fn e(cut: SearchTruncated) { emit(json!({ "event": "indexer.search.truncated", "cap": cut.cap, "value": v })); }"#,
                1,
            ),
            // an emitter fed the raw request instead of a typed report
            (
                r#"fn e(request: &SearchQueryRequest) { emit(json!({ "event": "indexer.search.truncated", "dimension": request.value })); }"#,
                1,
            ),
            // a field added after the event is built
            (
                r#"fn e(cut: SearchTruncated) { let mut ev = json!({ "event": "indexer.search.truncated" }); ev["query"] = q.into(); emit(ev); }"#,
                1,
            ),
            // a report struct that can hold text
            ("pub struct SearchStoreError { pub dimension: SearchDimension, pub detail: String }", 1),
            ("pub struct SearchTruncated { pub dimension: SearchDimension, pub value: &'static str }", 1),
            // a leaky emitter as a method, or inside a nested module
            (
                r#"impl L { fn e(&self) { emit(json!({ "event": "indexer.search.truncated" })); } }"#,
                1,
            ),
            (
                r#"mod inner { fn e(r: Req) { emit(json!({ "event": "indexer.search.truncated" })); } }"#,
                1,
            ),
            // not search events: the prefix only in another field, or outside `json!`
            (
                r#"fn e(r: Req) { emit(json!({ "event": "indexer.config.loaded", "note": "indexer.search.x" })); }"#,
                0,
            ),
            (r#"fn e(r: Req) { let s = format!("indexer.search.x {}", r.value); }"#, 0),
            // test-only methods are exempt
            (
                r#"impl L { #[test] fn e(&self) { emit(json!({ "event": "indexer.search.x", "value": v })); } }"#,
                0,
            ),
        ];
        for (source, findings) in table {
            let scan = classify_search_event_fields("run.rs", source).expect("parse");
            assert_eq!(
                scan.findings.len(),
                *findings,
                "{source}: {:?}",
                scan.findings
            );
        }
    }

    #[test]
    fn the_search_handler_never_logs_on_its_own() {
        let leak = "fn handle(request: SearchQueryRequest) { println!(\"{}\", request.value); }";
        assert_eq!(
            classify_search_event_fields("search_handler.rs", leak)
                .expect("parse")
                .findings
                .len(),
            1
        );
        // Another module may print; test code in the handler may too.
        assert!(classify_search_event_fields("run.rs", leak)
            .expect("parse")
            .findings
            .is_empty());
        let test_only = "#[cfg(test)] mod tests { fn t() { println!(\"x\"); } }";
        assert!(classify_search_event_fields("search_handler.rs", test_only)
            .expect("parse")
            .findings
            .is_empty());
    }

    #[test]
    fn search_events_in_test_code_are_not_scanned() {
        let source = r#"#[cfg(test)] mod tests { fn e(r: Req) { emit(json!({ "event": "indexer.search.x", "value": r.value })); } }"#;
        let scan = classify_search_event_fields("run.rs", source).expect("parse");
        assert!(scan.findings.is_empty());
        assert_eq!(scan.emitters, 0);
    }

    #[test]
    fn the_search_event_rule_passes_on_the_real_tree_and_refuses_a_vacuous_one() {
        let root = locate_workspace_root().expect("workspace root");
        assert_eq!(
            scan_indexer_search_events_carry_no_query(&root).expect("scan"),
            Vec::<String>::new()
        );
        // An emitter without its report structs is still vacuous.
        let partial = tempfile::tempdir().expect("tempdir");
        let src = partial.path().join(INDEXER_SOURCE_DIR);
        std::fs::create_dir_all(&src).expect("mkdir");
        std::fs::write(
            src.join("run.rs"),
            r#"fn e(cut: SearchTruncated) { emit(json!({ "event": "indexer.search.truncated" })); }"#,
        )
        .expect("write");
        assert_eq!(
            scan_indexer_search_events_carry_no_query(partial.path())
                .expect("scan")
                .len(),
            1
        );
        let empty = std::env::temp_dir().join("openlore-xtask-no-indexer-sources");
        assert_eq!(
            scan_indexer_search_events_carry_no_query(&empty)
                .expect("scan")
                .len(),
            1
        );
    }

    #[test]
    fn the_accounts_write_port_is_named_only_by_the_github_route_and_the_root() {
        let holder = "fn add(app: &App) { app.accounts_write.add_or_reverify(o, l, 1, 3, t); }\n";
        let held_by_scan =
            classify_review_accounts_write("crates/openlore-review-app/src/scan.rs", holder);
        assert_eq!(held_by_scan.len(), 2, "{held_by_scan:?}");
        assert!(held_by_scan
            .iter()
            .all(|f| f.contains("review_accounts_write_only_in_github_route")));
        let port = "use ports::GithubAccountsWrite;\n";
        assert_eq!(
            classify_review_accounts_write("crates/openlore-review-app/src/routes/repos.rs", port)
                .len(),
            1
        );
        for exempt in REVIEW_ACCOUNTS_WRITE_EXEMPT_SOURCES {
            assert!(classify_review_accounts_write(exempt, holder).is_empty());
        }
        let test_only = "#[cfg(test)]\nmod tests {\n    fn seed(s: &S) { s.add_or_reverify(o, l, 1, 3, t); }\n}\n";
        assert!(classify_review_accounts_write(
            "crates/openlore-review-app/src/routes/review.rs",
            test_only
        )
        .is_empty());
    }
}
