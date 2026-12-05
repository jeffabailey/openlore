//! github-and-atproto-sign-in S1 — the frozen **v2** store regenerator (the
//! producer side of contract test T7). NOT a scenario and NOT part of any
//! scenario run: it lives in its own test target so a scenario run never
//! reaches it.
//!
//! It writes `tests/fixtures/review-app-store-v2/` from the CURRENT app
//! binary: the store file as the app left it, plus the row set, in her own
//! words, that the file was built from. The file is the party the migration
//! contract needs and that no run of today's build can stand in for: a store
//! written by the build BEFORE the v3 migration step, opened by the build
//! after it.
//!
//! It refuses unless the build it runs on writes schema v2
//! (`adapter_review_store::schema::SCHEMA_VERSION`), so it cannot be used to
//! re-freeze the fixture once v3 has landed — the fixture would then be
//! written by the very build it is meant to outlive.
//!
//! `OPENLORE_REGEN_REVIEW_STORE_V2=1 cargo test -p openlore-review-app --test review_app_store_v2_fixture -- --ignored`

#[path = "support/review_app/mod.rs"]
mod review_app;

use std::path::{Path, PathBuf};

use review_app::repos_and_accounts::repos::*;
use review_app::repos_and_accounts::*;
use review_app::*;

/// The schema version a fixture of this name must be written at.
const FROZEN_AT: i64 = 2;

/// Where the frozen v2 file and its row set live, beside the v1 one.
fn v2_store_fixture_dir() -> PathBuf {
    let relative =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/review-app-store-v2");
    relative.canonicalize().unwrap_or(relative)
}

#[test]
#[ignore = "fixture regenerator, not a scenario: OPENLORE_REGEN_REVIEW_STORE_V2=1 on a build whose store is v2"]
fn freeze_the_store_as_the_build_before_v3_leaves_it() {
    if std::env::var("OPENLORE_REGEN_REVIEW_STORE_V2").is_err() {
        eprintln!("skipped: set OPENLORE_REGEN_REVIEW_STORE_V2=1 on a build whose store is v2");
        return;
    }
    assert_eq!(
        adapter_review_store::schema::SCHEMA_VERSION,
        FROZEN_AT,
        "WHAT: this build writes schema version {}, not v{FROZEN_AT}.\n\
         WHY: the frozen file must come from the build BEFORE the v3 step, or \
         it proves nothing about reading an older file.\n\
         HOW: freeze it on the commit before the v3 migration lands.",
        adapter_review_store::schema::SCHEMA_VERSION
    );

    // The same things she has as the migration contract reads back: an
    // account she proved, a saved choice of repos, a repo she does not own, a
    // finished scan with pending suggestions, one published claim — and the
    // session she is holding while the file is frozen.
    let world = rra_world();
    let mut browser = given_owner_verified(&world, Account::Priyaraman);
    given_saved_choice(&mut browser, Account::Priyaraman, &PRIYA_CHOICE_OF_TWO);
    given_imported(&mut browser, RIPGREP);
    given_scanned(&world, &mut browser);
    given_published_one(&world, &mut browser, priya::TIDEPOOL_DEPENDENCY_PINNING);

    let accounts = account_list(&mut browser);
    let chosen = ticked_repos(when_opens_choose_repos(&mut browser), Account::Priyaraman);
    let imports = imported_list(&mut browser);
    let pending = pending_on_queue(&mut browser);
    let published = claim_subjects(&world, Persona::Priya);
    assert!(
        !accounts.is_empty() && !chosen.is_empty() && !imports.is_empty(),
        "the fixture must hold an account, a choice and an import: \
         {accounts:?} {chosen:?} {imports:?}"
    );
    assert!(
        !pending.is_empty() && !published.is_empty(),
        "the fixture must hold pending suggestions and a published claim: \
         {pending:?} {published:?}"
    );

    let ReviewWorld { app, .. } = world;
    let state = app.stop_keeping_state();
    let target = v2_store_fixture_dir();
    let store_out = target.join("store");
    std::fs::create_dir_all(&store_out).expect("store dir");
    for entry in std::fs::read_dir(state.path().join("data"))
        .expect("data dir")
        .flatten()
    {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with("review-app.duckdb") {
            std::fs::copy(entry.path(), store_out.join(&name)).expect("copy store file");
        }
    }
    for (name, lines) in [
        (
            "accounts.txt",
            accounts
                .iter()
                .map(|(login, verified)| format!("{login} verified={verified}"))
                .collect::<Vec<_>>(),
        ),
        ("chosen-repos.txt", chosen),
        ("imported-repos.txt", imports),
        ("pending.txt", pending),
        ("published.txt", published),
    ] {
        std::fs::write(target.join(name), lines.join("\n") + "\n")
            .unwrap_or_else(|e| panic!("write {name}: {e}"));
    }
    eprintln!(
        "wrote {} — the v2 store and the row set it was built from",
        target.display()
    );
}
