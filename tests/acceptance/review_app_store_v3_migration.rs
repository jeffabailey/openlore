//! Her work outlives the build that saved it: everything a person has in the
//! review app is still hers after the app that reads her file next is not the
//! app that wrote it, and the session she already holds can still write to her
//! own repo.
//!
//! Two readings are observed here: the app she is using stops and starts again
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
