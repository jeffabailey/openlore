//! Shared acceptance-test support.
//!
//! Step 05-01: TestEnv + run_openlore + WS-1's universe-bound
//! assertion helpers are now implemented. Other helpers (compose-preview,
//! signature-verification, graph-query parsers) remain as `todo!()`
//! scaffolds for subsequent phase-05 steps.
//!
//! Functional-paradigm note (ADR-007): helpers are free functions over
//! immutable values; no test-class hierarchy. Setup returns a `TestEnv`
//! VALUE; assertions are stand-alone functions; doubles are imported
//! from the shared `openlore-test-support` crate. Composition, not
//! inheritance.

// Intentional test-support patterns: fixtures are re-exported for SIBLING
// acceptance files (unused HERE), trait-impl params are intentionally unused,
// some match arms are per-slice `todo!()` scaffolds, and a few test helpers
// take wide argument lists. Scoped to this test-support module only.
#![allow(
    unused_imports,
    unused_variables,
    unreachable_patterns,
    clippy::too_many_arguments
)]
//!
//! ## Subprocess seam (DD-2 + DD-5)
//!
//! WS scenarios spawn the real `openlore` binary via
//! `assert_cmd::Command::cargo_bin("openlore")`. The binary respects
//! three env-var seams for test isolation:
//!
//! - `OPENLORE_HOME` — tempdir root; XDG paths resolve under here.
//! - `OPENLORE_DID` — slice-01 stub for did:plc resolution (real PLC
//!   lookup is slice-03).
//! - `OPENLORE_KEY_SEED_HEX` — Ed25519 seed; matches FakeIdentity::jeff
//!   when set to 64 zeros so signatures cross-verify against the
//!   in-process pure-core verify.

#![allow(dead_code)]

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

// DD-FED-10: the universe-bound state-delta assertion module (DD-3
// bootstrap, `tests/common/state_delta.rs`). Pulled in via the documented
// `#[path]` seam (see `tests/common/mod.rs` §Usage) so the PS-6 hard-purge
// scenario can assert the FULL observable purge universe in one call rather
// than a scatter of single-slot asserts.
#[path = "../../common/state_delta.rs"]
pub mod state_delta;

// contributor-philosophy-inference (DISTILL 2026-09-27): the person-inference
// step vocabulary shared by contributor_links / infer_people / infer_people_sign
// / infer_people_evidence_grows / scrape_person.
pub mod people;

// github-did-identity-link (DISTILL 2026-10-14): the identity-link step
// vocabulary shared by identity_link / identity_link_readers /
// review_app_identity_link_readers.
pub mod identity_links;

// github-did-identity-link slice 4 (DISTILL 2026-10-19): the viewer's
// linked-identity region vocabulary shared by viewer_linked_identity /
// viewer_linked_identity_invariants.
pub mod viewer_identities;

// owner-only-signing (DISTILL 2026-10-20): the subject-authority step
// vocabulary shared by owner_only_signing / owner_only_signing_repos /
// owner_only_signing_readers.
pub mod authority;

use openlore_test_support::fake_pds::FakePdsHttpHandle;
use openlore_test_support::{FakeIdentity as SharedFakeIdentity, FakePds as SharedFakePds};
use ports::IdentityPort;
use tempfile::TempDir;

// Slice-03 (step 01-05): the peer-PDS double + canonical peer fixtures are
// re-exported flat so the `peer_*`, `counter_claim`, and `federated_query`
// acceptance files can name them via `use support::*` (matching how the
// slice-01 fixtures already surface). The `FakePeerPds` HTTP runtime is
// wrapped below in [`PeerPds`] so it owns its own tokio runtime the same
// way [`FakePds`] does.
pub use openlore_test_support::fake_peer_pds::{
    FakePeerPds as SharedFakePeerPds, FakePeerPdsHttpHandle, FakePeerRecord, ADVERSARIAL_RKEY,
    PEER_CLAIM_COLLECTION,
};
pub use openlore_test_support::{
    fixture_adversarial_peer_cid_mismatch, fixture_adversarial_peer_cross_attribution,
    fixture_adversarial_peer_self_attribution, fixture_adversarial_peer_tampered_signature,
    fixture_other_developer_three_claims,
};

// Slice-05 (step 03-01): the ingest fixtures + the fixture keypair the AV-1
// walking-skeleton scenario seeds are re-exported flat so the `indexer_ingest`
// acceptance file can name them via `use support::*` (matching how the slice-01
// /03 fixtures already surface).
pub use openlore_test_support::{
    corpus_deno_dependency_pinning_two_authors, corpus_priya_eight_claims_six_subjects,
    fixture_ingest_adversarial_set_plus_one_valid, fixture_ingest_valid_signed, FixtureKeypair,
    Posture, RawRecordSpec, PRIYA_DID, SVEN_DID,
};

// =============================================================================
// Fixture areas — one file each. `pub use` keeps every caller path
// `support::<item>` working unchanged.
// =============================================================================

// TestEnv (sealed temp HOME), the FakePds / FakeIdentity in-process doubles.
mod env;
pub use env::*;

// Builders for the canonical unsigned-claim fixtures and their reference shapes.
mod fixtures;
pub use fixtures::*;

// CliOutcome plus the `run_openlore*` subprocess helpers and binary resolution.
mod subprocess;
pub use subprocess::*;

// Universe-bound observable assertion helpers over CLI output and the store.
mod assertions;
pub use assertions::*;

// Slice-03: the peer-PDS double, peer fixtures and peer-claim assertions.
mod peer_pds;
pub use peer_pds::*;

// Slice-03 PS-6: hard-purge preconditions and the DD-FED-10 state-delta universe.
mod purge;
pub use purge::*;

// Slice-02: the FakeGithub double, scrape seeds and scrape assertions.
mod github_scraper;
pub use github_scraper::*;

// Slice-04: graph seeding plus scoring / traversal assertions.
mod graph_scoring;
pub use graph_scoring::*;

// Slice-05: appview-search corpora, the indexer harness and search assertions.
mod appview_search;
pub use appview_search::*;

// Slice-05 AV-1: the walking-skeleton ingest harness (fake network source).
mod indexer_ingest;
pub use indexer_ingest::*;

// Slice-05 AV-4: the real `z6Mk` PLC DID-document resolver fixture.
mod plc_did_document;
pub use plc_did_document::*;

// Slice-05 AV-5: the ADR-023 capability-boundary harness.
mod capability_boundary;
pub use capability_boundary::*;

// Slice-05 AV-13: the `local_first_preserved` release-gate harness.
mod local_first;
pub use local_first::*;

// AV-19: the discovery -> federation funnel harness.
mod discovery_funnel;
pub use discovery_funnel::*;

// Slice-06: the `openlore ui` ViewerServer spawn + HTTP helpers.
mod viewer_harness;
pub use viewer_harness::*;

// Repo-authority seeds, own/peer claim seeds via the real CLI, store row-count universe.
mod claim_seeds;
pub use claim_seeds::*;

// Slice-08: `/search` render assertions (HTML counterparts of the stdout ones).
mod viewer_search_render;
pub use viewer_search_render::*;

// Slice-09: local contributor-score seeding and `/score` render assertions.
mod viewer_score;
pub use viewer_score::*;

// Slice-10: the `/project` + `/philosophy` traversal harness.
mod viewer_graph;
pub use viewer_graph::*;

// Slice-11: the counter-thread on `GET /claims/{cid}`.
mod viewer_counter_threads;
pub use viewer_counter_threads::*;

// Slice-12: the `/claims` list counter-presence flag seeds and asserts.
mod viewer_counter_flags_list;
pub use viewer_counter_flags_list::*;

// Slice-13: the same flag on `/peer-claims` and the graph edge surveys.
mod viewer_counter_flags_graph;
pub use viewer_counter_flags_graph::*;

// Slice-14: the same flag on the `/score` breakdown rows.
mod viewer_counter_flags_score;
pub use viewer_counter_flags_score::*;

// Slice-15: the read-only `GET /peers` subscription view.
mod viewer_peers;
pub use viewer_peers::*;

// Slice-16: `/search` follow-state (binary) seeds and asserts.
mod viewer_search_follow_state;
pub use viewer_search_follow_state::*;

// Slice-20: the full four-arm `/search` follow-state seeds and asserts.
mod viewer_search_follow_state_full;
pub use viewer_search_follow_state_full::*;

// Slice-17: the `GET /` landing-dashboard seeds and asserts.
mod viewer_landing;
pub use viewer_landing::*;

// Slice-18: the countered-own-claims count on the `/claims` header.
mod viewer_countered_own_counts;
pub use viewer_countered_own_counts::*;

// Slice-19: the countered-peer-claims count on the `/peer-claims` header.
mod viewer_countered_peer_counts;
pub use viewer_countered_peer_counts::*;

// Serverless philosophy federation (ADR-062): the FakeInstance publish harness.
mod publish;
pub use publish::*;

// -----------------------------------------------------------------------------
// The public-repo gate every test index gets (ADR-016 D9)
// -----------------------------------------------------------------------------

/// The two settled settings a pass reads for its public-repo gate.
pub mod indexer_gate_var {
    /// Where the index asks whether a repo is public.
    pub const API_BASE: &str = "OPENLORE_INDEXER_GITHUB_API_BASE";
    /// The token it asks with.
    pub const TOKEN: &str = "OPENLORE_INDEXER_GITHUB_TOKEN";
}

/// The token the shared harness asks with. Any non-empty value does: the
/// fake accepts whatever it is sent and never serves anonymously.
pub const HARNESS_GATE_TOKEN: &str = "harness-gate-token";

/// A local GitHub that answers PUBLIC for every repo a scenario mentions,
/// started once per test process and kept alive for it.
///
/// Since ADR-016 D9 a pass indexes NO claim about a repo GitHub has not
/// called public, so a scenario about anything else — a search, a counter, a
/// purge — needs a GitHub that answers. Every such scenario gets this one by
/// default; the gate's own suites set the two variables themselves, with
/// their own fixtures, and this default then stands aside.
pub fn harness_public_github() -> &'static openlore_test_support::FakeGithubAccounts {
    static GITHUB: std::sync::OnceLock<openlore_test_support::FakeGithubAccounts> =
        std::sync::OnceLock::new();
    GITHUB.get_or_init(|| {
        openlore_test_support::FakeGithubAccounts::start(Vec::new()).answering_every_repo_public()
    })
}

/// Give `command` the harness gate, unless the scenario set it already.
pub fn with_harness_gate(command: &mut std::process::Command, already_set: bool) {
    if already_set {
        return;
    }
    command.env(
        indexer_gate_var::API_BASE,
        harness_public_github().base_url(),
    );
    command.env(indexer_gate_var::TOKEN, HARNESS_GATE_TOKEN);
}
