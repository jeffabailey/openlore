//! github-proof-social-accounts (ADR-ADR-002) — the CI-checkable structural
//! half of the two-source proof, asserted against the REAL workspace:
//!
//! * T1 `bluesky_proof_admission_only_in_pure_core` — every Bluesky-proof
//!   admission rule lives in the pure core: the `bsky.app` host literal and
//!   the `/profile/` path literal appear in exactly one production source,
//!   `crates/claim-domain/src/identity_link.rs`, plus test support. No
//!   adapter, route or verb parses or builds a profile URL, so a look-alike
//!   host can never be admitted by a second, laxer parser (C3).
//! * T2 the offline readers hold no new capability — `identity list` names
//!   no `IdentityLookupPort` and no `GithubPort`, and the indexer reaches
//!   neither `GithubPort` nor any proof rule, directly or transitively
//!   (ADR-085 §6, the capability boundary of ADR-023).
//!
//! The rules themselves are pure functions in `xtask::check_arch`, unit
//! tested there against fixtures; this file drives them over the real tree
//! and shows, with a planted violation, that each one can fail.

use std::path::{Path, PathBuf};

use xtask::check_arch::{
    classify_bluesky_profile_literal, crate_sources, load_workspace,
    scan_bluesky_proof_admission_only_in_pure_core,
    scan_identity_link_readers_hold_no_write_handle,
};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("workspace root")
        .to_path_buf()
}

/// The one production source that may name the profile host and path.
const ADMISSION_SOURCE: &str = "crates/claim-domain/src/identity_link.rs";

/// The `identity list` reader module.
const IDENTITY_LIST_SOURCE: &str = "crates/cli/src/verbs/identity_list.rs";

// -----------------------------------------------------------------------------
// T1 — the admission rules live in the pure core
// -----------------------------------------------------------------------------

#[test]
fn t1_the_bluesky_profile_host_and_path_are_named_only_in_the_pure_core() {
    let findings =
        scan_bluesky_proof_admission_only_in_pure_core(&root()).expect("scan the workspace");

    assert!(
        findings.is_empty(),
        "no adapter, route or verb may name the Bluesky profile host or path: {findings:#?}"
    );
}

/// The rule scans every production source under `crates/*/src`, so a member
/// added later is covered — and it really read the pure core's own file,
/// which does name the host (otherwise the rule would be vacuous).
#[test]
fn t1_the_rule_scans_every_production_source_including_the_one_it_allows() {
    let sources = crate_sources(&root());

    assert!(
        sources.len() > 50,
        "the rule scans the whole workspace, saw {} sources",
        sources.len()
    );
    assert!(
        sources.contains(&root().join(ADMISSION_SOURCE)),
        "the allowed source is itself in the scanned set"
    );
    let admission = std::fs::read_to_string(root().join(ADMISSION_SOURCE)).expect("the pure core");
    assert!(
        admission.contains("bsky.app") && admission.contains("/profile/"),
        "the pure core is where the host and path literals live"
    );
}

/// The planted violation: each shape a laxer parser would take — the host in
/// a string, the path in a string, a host-and-path URL — is a finding, while
/// the review app's `cdn.bsky.app` / `public.api.bsky.app` CSP hosts are
/// another host serving another concern and are NOT.
#[test]
fn t1_the_rule_flags_a_profile_literal_and_spares_another_bsky_host() {
    for violation in [
        "bsky.app",
        "https://bsky.app/profile/",
        "/profile/",
        "www.bsky.app",
        "https://bsky.app.evil.example/profile/jeff.example.com",
    ] {
        assert!(
            classify_bluesky_profile_literal(violation).is_some(),
            "{violation:?} names the profile host or path"
        );
    }
    for allowed in [
        "default-src 'self'; connect-src 'self' https://public.api.bsky.app;",
        "img-src 'self' https://cdn.bsky.app;",
        "https://bsky.social",
        "https://plc.directory",
        "/users/{login}/social_accounts",
    ] {
        assert!(
            classify_bluesky_profile_literal(allowed).is_none(),
            "{allowed:?} is another host or another endpoint, not a profile link"
        );
    }
}

// -----------------------------------------------------------------------------
// T2 — the offline readers hold no new capability
// -----------------------------------------------------------------------------

#[test]
fn t2_the_identity_list_reader_names_no_resolver_and_no_github_handle() {
    let findings =
        scan_identity_link_readers_hold_no_write_handle(&root()).expect("scan the readers");

    assert!(
        findings.is_empty(),
        "a reader shows what this reader already recorded: {findings:#?}"
    );
    let reader = std::fs::read_to_string(root().join(IDENTITY_LIST_SOURCE)).expect("identity list");
    for forbidden in [
        "IdentityLookupPort",
        "identity_lookup",
        "GithubPort",
        "record_check",
    ] {
        assert!(
            !reader.contains(forbidden),
            "`identity list` must not name {forbidden}: it asks nobody anything"
        );
    }
}

/// The rule is not vacuous: a reader module that names the resolver is a
/// finding. The planted violation is a copy of the real reader with one line
/// added, scanned in a temporary tree of the same shape.
#[test]
fn t2_the_readers_rule_flags_a_reader_that_names_the_resolver() {
    let planted = tempfile::tempdir().expect("a temporary tree");
    let reader_dir = planted.path().join("crates/cli/src/verbs");
    std::fs::create_dir_all(&reader_dir).expect("the reader's directory");
    let real = std::fs::read_to_string(root().join(IDENTITY_LIST_SOURCE)).expect("identity list");
    std::fs::write(
        reader_dir.join("identity_list.rs"),
        format!("{real}\nfn asks(_lookup: &dyn IdentityLookupPort) {{}}\n"),
    )
    .expect("the planted reader");

    let findings =
        scan_identity_link_readers_hold_no_write_handle(planted.path()).expect("scan the plant");

    assert!(
        findings
            .iter()
            .any(|finding| finding.contains("IdentityLookupPort")),
        "a reader naming the resolver is a finding: {findings:#?}"
    );
}

/// The indexer is signing- and proof-incapable by construction: it reaches
/// neither `GithubPort` (it links no GitHub adapter) nor the proof rules,
/// directly or transitively. The CLI and the review app, which do check
/// proofs, reach both — otherwise this assertion would pass vacuously.
#[test]
fn t2_the_indexer_reaches_no_github_port_and_no_proof_rule() {
    let ws = load_workspace().expect("cargo metadata");
    for member in ["openlore-indexer", "openlore-indexer-lambda", "cli"] {
        assert!(
            ws.members.contains(member),
            "{member} is a workspace member"
        );
    }
    for indexer in ["openlore-indexer", "openlore-indexer-lambda"] {
        let reachable = ws.transitive_deps(indexer);
        assert!(
            !reachable.contains("adapter-github"),
            "{indexer} must reach no GitHub adapter, reaches: {reachable:#?}"
        );
        assert!(
            !reachable.contains("review-domain"),
            "{indexer} must reach no ownership-proof crate, reaches: {reachable:#?}"
        );
    }
    let cli = ws.transitive_deps("cli");
    assert!(
        cli.contains("adapter-github") && cli.contains("adapter-atproto-did"),
        "the CLI does check proofs — it reaches GitHub and the atproto \
         resolver — so the indexer assertions above are not vacuous: {cli:#?}"
    );
}
