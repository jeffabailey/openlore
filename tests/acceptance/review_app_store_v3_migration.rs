//! Her work outlives the build that saved it: everything a person has in the
//! review app is still hers after the app that reads her file next is not the
//! app that wrote it, and the session she already holds can still write to her
//! own repo.
//!
//! Three readings are observed here: the app she is using stops and starts again
//! on her file, so the session she already holds and everything she had are
//! still there; and a second app that never wrote the file opens a copy of it
//! and finds the same rows. Both readers are the build at this commit, so a
//! loss that only a later upgrade step could cause is NOT observed here and is
//! recorded as untested, with the frozen file from an older build as the party
//! that is still missing.
//!
//! Everything is read through the app's own pages and her own PDS; nothing
//! here opens the store file.

#[path = "support/review_app/mod.rs"]
mod review_app;

use std::path::{Path, PathBuf};

use openlore_test_support::{FakeAtprotoNetwork, FakeGithubAccounts};
use review_app::repos_and_accounts::repos::*;
use review_app::repos_and_accounts::*;
use review_app::*;

/// What she has, in her own words, read back through her pages.
#[derive(Debug, PartialEq, Eq)]
struct WhatSheHas {
    accounts: Vec<(String, bool)>,
    chosen_repos: Vec<String>,
    repos_she_does_not_own: Vec<String>,
    pending: Vec<String>,
    published: Vec<String>,
}

fn what_she_has(world: &ReviewWorld, browser: &mut Browser) -> WhatSheHas {
    let accounts = account_list(browser);
    let chosen_page = when_opens_choose_repos(browser).clone();
    let chosen_repos = ticked_repos(&chosen_page, Account::Priyaraman);
    let repos_she_does_not_own = imported_list(browser);
    let pending = pending_on_queue(browser);
    let published = claim_subjects(world, Persona::Priya);
    WhatSheHas {
        accounts,
        chosen_repos,
        repos_she_does_not_own,
        pending,
        published,
    }
}

/// ```gherkin
/// Scenario: Everything she has survives the app that reads her file next
///   Given Priya has a verified GitHub account, a saved choice of repos, a repo she does not own,
///         a finished scan with pending suggestions and one published claim
///   When the app that wrote her file stops and the file is opened again
///   Then her accounts, her choice, her imports, her pending suggestions and her published claim
///        are exactly what they were
///   And the session she already held still publishes to her own repo
/// ```
#[test]
fn everything_she_has_survives_the_app_that_reads_her_file_next() {
    let world = rra_world();
    let mut browser = given_owner_verified(&world, Account::Priyaraman);
    given_saved_choice(&mut browser, Account::Priyaraman, &PRIYA_CHOICE_OF_TWO);
    given_imported(&mut browser, RIPGREP);
    given_scanned(&world, &mut browser);
    given_published_one(&world, &mut browser, priya::TIDEPOOL_DEPENDENCY_PINNING);
    let before = what_she_has(&world, &mut browser);
    let session_before = browser.app_cookies();

    let world = world.restart_app();

    let after = what_she_has(&world, &mut browser);
    assert_eq!(
        after, before,
        "WHAT: what she has is not what she had.\n\
         WHY: a file she filled with one build is read whole by the build that \
         opens it next; nothing of hers may be lost or changed on the way.\n\
         HOW: carry every account, choice, imported repo, suggestion and \
         published claim across the upgrade."
    );
    assert_eq!(
        browser.app_cookies(),
        session_before,
        "WHAT: she is holding a different session than before.\n\
         WHY: this scenario is about the session she already held.\n\
         HOW: do not sign her in again here."
    );
    assert!(
        has_session(&mut browser),
        "WHAT: she is asked to sign in again after the upgrade.\n\
         WHY: a session she already had stays hers.\n\
         HOW: carry her sessions across the upgrade.\n--- page ---\n{}",
        browser.page.text()
    );

    given_published_one(&world, &mut browser, priya::TIDEPOOL_TEST_DRIVEN);

    assert!(
        claim_subjects(&world, Persona::Priya).len() >= 2,
        "WHAT: the session she already held wrote nothing to her repo.\n\
         WHY: a session she opened with her ATProto account may publish, and \
         reopening her file does not take that away.\n\
         HOW: keep what each existing session is allowed to do."
    );

    // A reader that never wrote the file: another app opens a copy of it.
    let carried = what_she_has(&world, &mut browser);
    let ReviewWorld {
        github,
        atproto,
        app,
    } = world;
    let left_behind = app.stop_keeping_state();
    let reopened = ReviewWorld {
        app: ReviewApp::start_on_store(
            settings_for(&github, &atproto),
            &left_behind.path().join("data"),
        ),
        github,
        atproto,
    };
    let mut elsewhere = given_signed_in(&reopened, Persona::Priya);

    assert_eq!(
        what_she_has(&reopened, &mut elsewhere),
        carried,
        "WHAT: an app that opens her file without having written it does not \
         find what she has.\n\
         WHY: her file outlives the app that wrote it; whoever reads it next \
         reads all of it.\n\
         HOW: read every account, choice, imported repo, suggestion and \
         published claim out of the file as it stands."
    );
}

/// `tests/fixtures/review-app-store-v2/` — her file as the build before the
/// upgrade left it, with the row set it was built from (see its README).
fn file_from_the_build_before_the_upgrade() -> PathBuf {
    let relative =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/review-app-store-v2");
    relative.canonicalize().unwrap_or(relative)
}

/// One list of the row set that file was built from.
fn row_set(name: &str) -> Vec<String> {
    let path = file_from_the_build_before_the_upgrade().join(name);
    std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(str::to_string)
        .collect()
}

/// The accounts that file was built from, with their standing.
fn accounts_it_was_built_from() -> Vec<(String, bool)> {
    row_set("accounts.txt")
        .into_iter()
        .map(|line| {
            let (login, standing) = line.split_once(" verified=").unwrap_or_else(|| {
                panic!("an account line reads `<login> verified=<yes/no>`: {line}")
            });
            (login.to_string(), standing.trim() == "true")
        })
        .collect()
}

/// GIVEN her file as the build before the upgrade left it, opened by this
/// build on a copy, so the kept file stays as it is.
fn world_on_the_file_from_before() -> ReviewWorld {
    let github = FakeGithubAccounts::start(rra_github_fixtures());
    let atproto = FakeAtprotoNetwork::start(bluesky_accounts());
    let app = ReviewApp::start_on_store(
        settings_for(&github, &atproto),
        &file_from_the_build_before_the_upgrade().join("store"),
    );
    ReviewWorld {
        github,
        atproto,
        app,
    }
}

/// ```gherkin
/// Scenario: Her file from the build before the upgrade is read whole
///   Given the file the app left her when it was the build before the upgrade,
///         holding her account, her choice of repos, a repo she does not own,
///         her pending suggestions and her published claim
///   When this build opens that file
///   Then she signs in and finds her account, her choice, the repo she does not own and
///        her pending suggestions exactly as the row set the file was built from records them,
///        with the claim she had published counted as published and no longer pending
/// ```
#[test]
fn her_file_from_the_build_before_the_upgrade_is_read_whole() {
    let world = world_on_the_file_from_before();
    let mut browser = given_signed_in(&world, Persona::Priya);

    let found = what_she_has(&world, &mut browser);

    for (what, read_back, built_from) in [
        (
            "the repos she chose",
            found.chosen_repos.clone(),
            row_set("chosen-repos.txt"),
        ),
        (
            "the repos she does not own",
            found.repos_she_does_not_own.clone(),
            row_set("imported-repos.txt"),
        ),
        (
            "her pending suggestions",
            found.pending.clone(),
            row_set("pending.txt"),
        ),
    ] {
        assert_eq!(
            read_back, built_from,
            "WHAT: {what} came back as {read_back:?}, not as {built_from:?}.\n\
             WHY: the file she filled with the build before the upgrade is read \
             whole by the build after it; nothing of hers is lost on the way.\n\
             HOW: carry every row of the older file across the upgrade."
        );
    }
    // The claims she published live in her own repo, not in this file; what
    // the file carries is that her queue has them off its pending list and
    // counted as published.
    let published_then = row_set("published.txt").len();
    let queue = browser.open("/review").text();
    assert!(
        queue.contains(&format!("{published_then} published")),
        "WHAT: her queue does not say that {published_then} of her suggestions \
         were published; it says {queue:?}.\n\
         WHY: what she had already published stays published across the \
         upgrade, and is not offered to her again.\n\
         HOW: carry each suggestion's standing across the upgrade."
    );
    assert_eq!(
        found.accounts,
        accounts_it_was_built_from(),
        "WHAT: her GitHub accounts came back as {:?}, not as {:?}.\n\
         WHY: an account she had proved before the upgrade is still proved \
         after it, and still hers.\n\
         HOW: carry the accounts and their standing across the upgrade.",
        found.accounts,
        accounts_it_was_built_from()
    );
}
