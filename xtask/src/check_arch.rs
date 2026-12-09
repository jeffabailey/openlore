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
//!
//! Module index — one file per invariant, under `check_arch/`:
//!
//! - `crate_dependency_invariants`: invariants 1-5: pure cores hold no I/O, `ports` holds only `async-trait`, no adapter-to-adapter edge, only a composition root links `adapter-*`
//! - `indexer_capability_boundary`: the indexer roots hold no signing or local store, and the roots wire disjoint adapter sets (I-AV-5, I-3)
//! - `aws_sdk_only_in_lambda_edge`: `aws-*` and `lambda_*` stay at the Lambda edge (D-STZ-3)
//! - `rust_version_at_the_aws_edge`: only the AWS edge declares rust-version 1.94.1 (D-STZ-35)
//! - `viewer_capability_boundary`: the viewer adapter holds no signing or PDS surface and only `cli` links it (I-VIEW-3)
//! - `review_app_capability_boundary`: the review app is a composition root with an adapter set disjoint from the others
//! - `labeler_capability_boundary`: the labeler root stays read-only and its signing key is isolated
//! - `anti_merging_cross_store_sql`: a `claims` plus `peer_claims` literal projects `author_did` (WD-30)
//! - `anti_merging_index_store_sql`: the index-store extension: an `indexed_claims` aggregate projects `author_did`
//! - `autoconfirm_release_guard`: `OPENLORE_TEST_AUTOCONFIRM` never compiles into a release build (D-D20)
//! - `pubkey_seam_release_guard`: `OPENLORE_PEER_PUBKEY_HEX_` never compiles into a release build (I-AV-6)
//! - `viewer_fail_seam_release_guard`: the viewer active-set-read fault seam never compiles into a release build
//! - `review_app_test_fault_guard`: `REVIEW_APP_TEST_FAULT` never compiles into a release build (DWD-RRA-16)
//! - `atproto_npm_holds_no_canonicalizer`: the Worker npm tree names no `@ipld/*` / `multiformats` / `cbor*` package
//! - `publish_write_capability_isolated`: only the `publish` verb reaches the write-capable `PublishPort`; `peer pull` reads through `instance_reader_for`
//! - `contribution_links_append_only`: no production SQL rewrites `contribution_links` outside the snapshot upsert
//! - `adapter_github_holds_no_storage_port`: `adapter-github` names no storage / identity / publish port
//! - `identity_link_checks_insert_only`: `identity_link_checks` is insert-only outside the purge adapter
//! - `repo_authority_checks_insert_only`: `repo_authority_checks` is insert-only
//! - `identity_link_readers_hold_no_write_handle`: the identity-link readers hold no write / purge / signing / GitHub handle
//! - `authority_readers_hold_no_write_handle`: the authority readers hold no check-write handle
//! - `imported_candidates_not_in_scoring_or_inference`: `imported_candidates` never reaches scoring or inference
//! - `scoring_callers_use_score_attested`: a reader scores only through the attested score
//! - `identity_verify_holds_no_storage_or_signing_handle`: `identity verify` holds no store / signing / publish / purge handle
//! - `link_preview_proves_from_a_fresh_read`: the link preview proves from a fresh read, never a stored verification
//! - `review_accounts_write_only_in_github_route`: only the GitHub route writes review accounts
//! - `identity_link_purge_only_in_forget_verb`: only `identity forget` purges an identity link
//! - `identity_link_compose_only_via_proven_link`: the `sameAs` predicate is composed only in the pure core
//! - `bluesky_proof_admission_only_in_pure_core`: a Bluesky profile proof is admitted only in the pure core
//! - `review_publish_plan_needs_permit`: a publish plan is constructed only with a `SigningPermit`
//! - `authority_evidence_only_from_adapters`: authority evidence is built only by an adapter
//! - `signing_permit_not_serializable`: a `SigningPermit` is never serializable
//! - `sign_only_with_permit`: a sign site names a permit (ADR-086 §4, rulings F1/F2)
//! - `review_app_source_rules`: the review app's source rules: owner-scoped SQL, no signing identity, no forbidden log field
//! - `indexer_origin_only_via_listing_source`: a record origin comes from the listing source (ADR-077)
//! - `indexer_guarded_clients_only`: the indexer roots wire guarded clients only (DD-IPF-5)
//! - `indexer_search_handler_read_only`: the search handlers only read the index (B7)
//! - `feed_handler_read_only_and_self_attested_only`: the feed handler reads only, over self-attested claims
//! - `indexer_family_holds_no_signing`: each indexer root source names no signing capability (D-STZ-50)
//! - `lambda_no_publish_is_read_only`: the no-publish arm names the read port only (D-STZ-44)
//! - `index_store_delete_only_in_purge`: destructive index-store SQL lives in a purge file (ADR-082 B6)
//! - `index_purge_only_in_pass_runner`: only the pass runner purges the index (ADR-082 B6)
//! - `indexer_search_events_carry_no_query`: a search event carries no query text (ADR-083 §3)
//! - `test_support` / `root_shape_test_support`: fixtures shared by the
//!   rule modules' unit tests.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::{Path, PathBuf};
use syn::visit::Visit;

// One module per invariant; the shared types, helpers and the `check-arch`
// shell stay here. Every path a caller used before (`check_arch::NAME`) is
// re-exported below, so the split is invisible outside this module.
mod adapter_github_holds_no_storage_port;
mod anti_merging_cross_store_sql;
mod anti_merging_index_store_sql;
mod atproto_npm_holds_no_canonicalizer;
mod authority_evidence_only_from_adapters;
mod authority_readers_hold_no_write_handle;
mod autoconfirm_release_guard;
mod aws_sdk_only_in_lambda_edge;
mod bluesky_proof_admission_only_in_pure_core;
mod contribution_links_append_only;
mod crate_dependency_invariants;
mod every_page_route_declares_its_authority;
mod feed_handler_read_only_and_self_attested_only;
mod identity_link_checks_insert_only;
mod identity_link_compose_only_via_proven_link;
mod identity_link_purge_only_in_forget_verb;
mod identity_link_readers_hold_no_write_handle;
mod identity_verify_holds_no_storage_or_signing_handle;
mod imported_candidates_not_in_scoring_or_inference;
mod index_purge_only_in_pass_runner;
mod index_store_delete_only_in_purge;
mod indexer_capability_boundary;
mod indexer_family_holds_no_signing;
mod indexer_guarded_clients_only;
mod indexer_origin_only_via_listing_source;
mod indexer_search_events_carry_no_query;
mod indexer_search_handler_read_only;
mod labeler_capability_boundary;
mod lambda_no_publish_is_read_only;
mod link_preview_proves_from_a_fresh_read;
mod pds_write_needs_write_witness;
mod pubkey_seam_release_guard;
mod publish_write_capability_isolated;
mod repo_authority_checks_insert_only;
mod review_accounts_write_only_in_github_route;
mod review_app_capability_boundary;
mod review_app_source_rules;
mod review_app_test_fault_guard;
mod review_publish_plan_needs_permit;
mod rust_version_at_the_aws_edge;
mod scoring_callers_use_score_attested;
mod sign_only_with_permit;
mod signing_permit_not_serializable;
mod viewer_capability_boundary;
mod viewer_fail_seam_release_guard;

pub use adapter_github_holds_no_storage_port::{
    classify_adapter_github_port_reference, scan_adapter_github_port_references,
};
pub(crate) use anti_merging_cross_store_sql::scan_adapter_duckdb_sql;
pub use anti_merging_cross_store_sql::{classify_sql_literal, SqlAntiMergingViolation};
pub(crate) use anti_merging_index_store_sql::scan_adapter_index_store_sql;
pub use anti_merging_index_store_sql::{
    classify_index_store_sql_literal, IndexStoreAntiMergingViolation,
};
pub use atproto_npm_holds_no_canonicalizer::{
    classify_atproto_npm_manifest, scan_atproto_npm_dependencies,
};
pub use authority_evidence_only_from_adapters::{
    classify_authority_evidence, scan_authority_evidence_only_from_adapters,
};
pub use authority_readers_hold_no_write_handle::scan_authority_readers_hold_no_write_handle;
pub(crate) use autoconfirm_release_guard::scan_autoconfirm_guard;
pub use autoconfirm_release_guard::{classify_autoconfirm_guard, AutoconfirmGuardViolation};
pub use aws_sdk_only_in_lambda_edge::check_aws_sdk_only_in_lambda_edge;
pub use bluesky_proof_admission_only_in_pure_core::{
    classify_bluesky_profile_literal, scan_bluesky_proof_admission_only_in_pure_core,
};
pub use contribution_links_append_only::{
    classify_contribution_links_literal, scan_contribution_links_append_only,
};
pub(crate) use crate_dependency_invariants::{
    check_no_adapter_depends_on_adapter, check_only_cli_depends_on_adapters,
    check_ports_async_trait_only, check_pure_core_no_io,
};
pub use every_page_route_declares_its_authority::{
    classify_page_route_authority, scan_every_page_route_declares_its_authority,
};
pub use feed_handler_read_only_and_self_attested_only::{
    classify_feed_handler_read_only_and_self_attested_only,
    scan_feed_handler_read_only_and_self_attested_only,
};
pub use identity_link_checks_insert_only::{
    classify_identity_link_checks_literal, classify_identity_link_checks_source,
    scan_identity_link_checks_insert_only,
};
pub use identity_link_compose_only_via_proven_link::{
    classify_link_predicate_literal, classify_link_predicate_split,
    scan_identity_link_compose_only_via_proven_link,
};
pub use identity_link_purge_only_in_forget_verb::scan_identity_link_purge_only_in_forget_verb;
pub use identity_link_readers_hold_no_write_handle::scan_identity_link_readers_hold_no_write_handle;
pub use identity_verify_holds_no_storage_or_signing_handle::scan_identity_verify_holds_no_storage_or_signing_handle;
pub use imported_candidates_not_in_scoring_or_inference::{
    classify_imported_candidates_literal, scan_imported_candidates_not_in_scoring_or_inference,
};
pub use index_purge_only_in_pass_runner::{
    classify_index_purge_capability, scan_index_purge_only_in_pass_runner,
};
pub use index_store_delete_only_in_purge::{
    classify_index_store_delete_literal, scan_index_store_delete_only_in_purge,
};
pub use indexer_capability_boundary::check_indexer_capability_boundary;
pub use indexer_family_holds_no_signing::scan_indexer_family_holds_no_signing;
pub use indexer_guarded_clients_only::{
    classify_indexer_unguarded_clients, scan_indexer_guarded_clients_only,
};
pub use indexer_origin_only_via_listing_source::{
    classify_indexer_origin_bypass, scan_indexer_origin_only_via_listing_source,
};
pub use indexer_search_events_carry_no_query::{
    classify_search_event_fields, scan_indexer_search_events_carry_no_query, SearchEventScan,
};
pub use indexer_search_handler_read_only::{
    classify_lambda_probe_read_only, classify_lambda_search_read_only,
    classify_search_handler_read_only, scan_indexer_search_handler_read_only,
};
pub use labeler_capability_boundary::check_labeler_capability_boundary;
pub use lambda_no_publish_is_read_only::{
    classify_lambda_no_publish_read_only, scan_lambda_no_publish_is_read_only,
};
pub use link_preview_proves_from_a_fresh_read::scan_link_preview_proves_from_a_fresh_read;
pub use pds_write_needs_write_witness::{
    classify_pds_write_witness, scan_pds_write_needs_write_witness,
};
pub use pubkey_seam_release_guard::{
    classify_pubkey_seam_guard, scan_pubkey_seam_guard, PubkeySeamViolation,
};
pub use publish_write_capability_isolated::{
    classify_publish_write_capability, scan_publish_write_capability,
};
pub use repo_authority_checks_insert_only::{
    classify_repo_authority_checks_literal, classify_repo_authority_checks_source,
    scan_repo_authority_checks_insert_only,
};
pub use review_accounts_write_only_in_github_route::{
    classify_review_accounts_write, scan_review_accounts_write_only_in_github_route,
    REVIEW_ACCOUNTS_WRITE_ROUTE,
};
pub use review_app_capability_boundary::check_review_app_capability_boundary;
pub use review_app_source_rules::{
    classify_log_fields, classify_review_store_sql_literal, scan_review_app_rules,
};
pub use review_app_test_fault_guard::scan_review_app_test_fault_guard;
pub use review_publish_plan_needs_permit::{
    classify_publish_plan_needs_permit, scan_review_publish_plan_needs_permit,
};
pub use rust_version_at_the_aws_edge::scan_member_rust_versions;
pub use scoring_callers_use_score_attested::{
    classify_direct_score_uses, scan_scoring_callers_use_score_attested,
};
pub use sign_only_with_permit::{classify_sign_only_with_permit, scan_sign_only_with_permit};
pub use signing_permit_not_serializable::{
    classify_signing_permit_serde, scan_signing_permit_not_serializable,
};
pub use viewer_capability_boundary::check_viewer_capability_boundary;
pub use viewer_fail_seam_release_guard::scan_viewer_fail_seam_guard;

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
    "openlore-mcp",
];

/// The user's CLI composition root, per ADR-009. Named separately because the
/// indexer capability-boundary rule keys on it specifically (the `cli`-side I-3
/// axis: the CLI links the index-query CLIENT, never the indexer's server).
const COMPOSITION_ROOT: &str = "cli";

/// Workspace member crates that are first-party tooling, not shipped
/// product. They're allowed to depend on adapter-* crates because they
/// don't compose runtime behavior.
const ADAPTER_DEPENDENT_EXEMPT_MEMBERS: &[&str] = &["xtask", "openlore-test-support"];

/// The indexer composition-root crate name.
const INDEXER_ROOT: &str = "openlore-indexer";

/// The Lambda composition-root crate name (ADR-090, D-STZ-1).
const INDEXER_LAMBDA_ROOT: &str = "openlore-indexer-lambda";

/// The one adapter that links the AWS SDK (ADR-090, D-STZ-3).
const INDEXER_LAMBDA_ADAPTER: &str = "adapter-s3-index-object";

/// The members allowed to reach `aws-*` and `lambda_*`.
const AWS_EDGE_MEMBERS: &[&str] = &[INDEXER_LAMBDA_ROOT, INDEXER_LAMBDA_ADAPTER];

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

/// The indexer sources the origin rule scans.
const INDEXER_SOURCE_DIR: &str = "crates/openlore-indexer/src";

/// The Lambda composition root's sources: scanned too, with no contract of its
/// own (D-STZ-42).
const INDEXER_LAMBDA_SOURCE_DIR: &str = "crates/openlore-indexer-lambda/src";

/// Statements that remove link rows or the table itself.
const DESTRUCTIVE_SQL_KEYWORDS: &[&str] = &["DELETE", "DROP", "TRUNCATE"];

/// Statements that rewrite or remove check rows.
const CHECK_REWRITING_SQL_KEYWORDS: &[&str] = &["UPDATE", "DELETE", "TRUNCATE"];

/// The one source allowed to delete checks (`identity forget`'s purge).
const IDENTITY_LINK_PURGE_SOURCE: &str = "crates/adapter-duckdb/src/identity_link_purge.rs";

/// The viewer adapter's sources, which show linked identities (slice 4,
/// C-VL-1), and what they may not name: the check-write and purge ports,
/// their methods and wiring slots, and the signing surface. Not `GithubPort`:
/// the viewer keeps it for `POST /scrape`.
const VIEWER_ADAPTER_SOURCES: &str = "crates/adapter-http-viewer/src";

/// The review app's sources: the composition root (the `App` slot and its
/// wiring) and the GitHub step's route may name the accounts write port.
const REVIEW_APP_SOURCE_DIR: &str = "crates/openlore-review-app/src";

/// The one module allowed to name the identity-link predicate.
const IDENTITY_LINK_SOURCE: &str = "crates/claim-domain/src/identity_link.rs";

/// The permit type a publish plan needs.
const SIGNING_PERMIT: &str = "SigningPermit";

const REVIEW_APP_ROOT: &str = "openlore-review-app";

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

/// Does `literal` hold an `UPDATE` (an upsert's `DO UPDATE` included),
/// `DELETE` or `TRUNCATE` keyword (any case)?
fn holds_rewriting_keyword(literal: &str) -> bool {
    literal
        .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .map(str::to_ascii_uppercase)
        .any(|word| CHECK_REWRITING_SQL_KEYWORDS.contains(&word.as_str()))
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

fn relative_display(workspace_root: &Path, path: &Path) -> String {
    path.strip_prefix(workspace_root)
        .unwrap_or(path)
        .display()
        .to_string()
}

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

fn workspace_relative(workspace_root: &Path, path: &Path) -> String {
    path.strip_prefix(workspace_root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

/// Every production source under `crates/*/src` — what the source-scanning
/// rules read (public so a test can show a rule scanned something).
pub fn crate_sources(workspace_root: &Path) -> Vec<PathBuf> {
    rust_sources_under(&workspace_root.join("crates"))
        .into_iter()
        .filter(|path| path.components().any(|c| c.as_os_str() == "src"))
        .collect()
}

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

/// A source's production part: what precedes its first `#[cfg(test)]`.
fn production_part(source: &str) -> &str {
    source.split("#[cfg(test)]").next().unwrap_or_default()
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
    let write_witness_findings = scan_pds_write_needs_write_witness(&workspace_root)?;
    let route_authority_findings = scan_every_page_route_declares_its_authority(&workspace_root)?;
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
    rendered.extend(write_witness_findings);
    rendered.extend(route_authority_findings);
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

// Fixtures the rule modules' unit tests share. Declared here, at the end of
// the file, so the production code above is one uninterrupted run.
#[cfg(test)]
mod root_shape_test_support;
#[cfg(test)]
mod test_support;

#[cfg(test)]
mod tests {
    use super::*;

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
}
