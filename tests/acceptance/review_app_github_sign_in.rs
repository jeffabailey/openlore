//! Signing in to the review app with a GitHub account — and what such a
//! session may and may not do with the repo that is hers at her ATProto
//! provider.
//!
//! Driving port: the REAL `openlore-review-app` over HTTP, driven by a
//! JS-less browser. Driven-external doubles: the ATProto network (her own
//! repo and its authorization server), the GitHub API (her profile and repos)
//! and GitHub's own sign-in side (the screen she approves). Nothing internal
//! is faked and no scenario reads the app's store.
//!
//! What stays unobserved here: whether the session she held before she signed
//! in with her ATProto account can still be presented by another browser (a
//! scenario can see that her own browser carries a different session
//! afterwards, not that the old one was taken away — no public surface hands
//! one browser another browser's session), and the wording of the ATProto
//! sign-in the app asks her for (what a scenario reads back is that the page
//! offers her that sign-in).

#[path = "support/review_app/mod.rs"]
mod review_app;

use review_app::repos_and_accounts::{
    account_list, repos, ticked_repos, when_opens_choose_repos, when_saves_choice, Account,
};
use review_app::*;

/// ```gherkin
/// Scenario: Signing in with GitHub opens the account she proved it for
///   Given Priya proved github.com/priyaraman at GitHub while signed in with her ATProto account
///   And her queue holds the suggestions of her finished scan
///   When she comes back in a fresh browser, presses Sign in with GitHub and approves at GitHub
///   Then she is signed in as her own ATProto handle, with the same suggestions waiting for her
///   And her GitHub accounts are exactly the ones she had: the sign-in added none
/// ```
#[test]
fn signing_in_with_github_opens_the_account_she_proved_it_for() {
    let world = given_github_can_be_connected(Persona::Priya);
    let mut hers = given_github_account_connected_with_a_full_queue(&world, Persona::Priya);
    let waiting_for_her = pending_on_queue(&mut hers);
    let her_accounts = account_list(&mut hers);
    when_signs_out(&mut hers);

    let mut fresh = world.app.browser();
    when_asks_to_sign_in_with_github(&mut fresh);
    when_approves_at_github(&mut fresh);

    then_sees_signed_in_as(&fresh.page, Persona::Priya);
    let found = pending_on_queue(&mut fresh);
    assert_eq!(
        found, waiting_for_her,
        "WHAT: signing in with GitHub showed {found:?}, not the {waiting_for_her:?} \
         she left waiting.\n\
         WHY: the GitHub account is proof of who she is; it opens the account \
         she already had, not a new or empty one.\n\
         HOW: open the account of the one person that GitHub account was proved \
         for."
    );
    let accounts_now = account_list(&mut fresh);
    assert_eq!(
        accounts_now, her_accounts,
        "WHAT: her GitHub accounts are {accounts_now:?}, not the {her_accounts:?} \
         she had.\n\
         WHY: pressing Sign in with GitHub signs her in; it is not a second way \
         to add or re-prove an account.\n\
         HOW: open a session on a sign-in return and record no account from it."
    );
}

/// ```gherkin
/// Scenario: A GitHub account nobody has connected opens no account, however often he tries
///   Given Priya proved github.com/priyaraman and her queue holds her suggestions
///   And Sam is the person signed in at GitHub now, with an account no one has connected
///   When Sam presses Sign in with GitHub and approves at GitHub, and then does it again
///   Then both times the page he comes back to tells him that no account here is
///        connected to that GitHub account, he is signed in to nothing, and he is
///        asked for an ATProto handle instead
///   And everything of Priya's is exactly as it was, both times
/// ```
#[test]
fn a_github_account_nobody_has_connected_opens_no_account() {
    let world = given_github_can_be_connected(Persona::Priya);
    let mut hers = given_github_account_connected_with_a_full_queue(&world, Persona::Priya);
    let her_accounts = account_list(&mut hers);
    let waiting_for_her = pending_on_queue(&mut hers);
    now_at_github_instead(&world, Persona::Sam);

    let mut his = world.app.browser();
    when_asks_to_sign_in_with_github(&mut his);
    when_approves_at_github(&mut his);
    then_told_that_github_account_opens_nothing("Sam's browser, first attempt", &his.page);
    then_signed_in_to_nothing("Sam's browser, first attempt", &mut his);
    then_nothing_of_hers_changed(&mut hers, &her_accounts, &waiting_for_her);

    when_asks_to_sign_in_with_github(&mut his);
    when_approves_at_github(&mut his);

    then_told_that_github_account_opens_nothing("Sam's browser, second attempt", &his.page);
    then_signed_in_to_nothing("Sam's browser, second attempt", &mut his);
    then_nothing_of_hers_changed(&mut hers, &her_accounts, &waiting_for_her);
}

/// ```gherkin
/// Scenario: A session she opened with GitHub writes nothing to her own repo
///   Given Priya published one claim with her ATProto account and signed out
///   And she is signed in again with GitHub
///   When she tries, one after another, everything only an ATProto session may do
///   Then each time the app asks her to sign in with her ATProto account first
///   And her own repo holds exactly the records it held, her GitHub accounts are
///       unchanged, and her queue is unchanged
/// ```
#[test]
fn a_session_she_opened_with_github_writes_nothing_to_her_own_repo() {
    let world = given_github_can_be_connected(Persona::Priya);
    given_she_published_one_claim_and_signed_out(
        &world,
        Persona::Priya,
        priya::TIDEPOOL_DEPENDENCY_PINNING,
    );
    let mut browser = given_signed_in_with_github(&world, Persona::Priya);
    let in_her_repo = records_in_her_repo(&world, Persona::Priya);
    let her_accounts = account_list(&mut browser);
    let waiting_for_her = pending_on_queue(&mut browser);

    let attempts = when_tries_everything_only_an_atproto_session_may_do(
        &mut browser,
        Persona::Priya,
        priya::TIDEPOOL_MEMORY_SAFETY,
        priya::TIDEPOOL_DEPENDENCY_PINNING,
    );

    then_each_was_asked_for_atproto_sign_in_first(&attempts);
    let repo_now = records_in_her_repo(&world, Persona::Priya);
    assert_eq!(
        repo_now, in_her_repo,
        "WHAT: her own repo now holds {repo_now:?}, not the {in_her_repo:?} it \
         held.\n\
         WHY: whoever holds her GitHub account cannot write anything public in \
         her name; her repo is permanent.\n\
         HOW: write nothing to her repo before she signs in with ATProto."
    );
    let accounts_now = account_list(&mut browser);
    assert_eq!(
        accounts_now, her_accounts,
        "WHAT: her GitHub accounts are {accounts_now:?}, not the {her_accounts:?} \
         she had.\n\
         WHY: a session opened with GitHub cannot change who the app knows her \
         to be.\n\
         HOW: ask for the ATProto sign-in before any of those changes."
    );
    let queue_now = pending_on_queue(&mut browser);
    assert_eq!(
        queue_now, waiting_for_her,
        "WHAT: her queue holds {queue_now:?}, not the {waiting_for_her:?} it \
         held.\n\
         WHY: being asked to sign in with ATProto costs her nothing; what she \
         was working on is still there, and she is still signed in.\n\
         HOW: ask for the sign-in and leave everything else alone."
    );
}

/// ```gherkin
/// Scenario: She signs in with ATProto and the claim she wanted is published
///   Given Priya is signed in with GitHub and her queue holds her suggestions
///   And she asked to publish one and was asked for her ATProto account first
///   When she signs in with that account and publishes it
///   Then the claim is in her own repo
///   And her browser carries a different session than the one she signed in with at GitHub
/// ```
#[test]
fn she_signs_in_with_atproto_and_the_claim_she_wanted_is_published() {
    let world = given_github_can_be_connected(Persona::Priya);
    let mut hers = given_github_account_connected_with_a_full_queue(&world, Persona::Priya);
    when_signs_out(&mut hers);
    let mut browser = given_signed_in_with_github(&world, Persona::Priya);
    let session_from_github = browser.app_cookies();
    when_previews_approval(&mut browser, priya::TIDEPOOL_DEPENDENCY_PINNING);
    when_confirms_publish(&mut browser);
    then_asked_to_sign_in_with_atproto_first(
        "publish a claim about her repo",
        &browser.page.clone(),
    );

    when_signs_in(&mut browser, Persona::Priya);

    let session_now = browser.app_cookies();
    assert_ne!(
        session_now, session_from_github,
        "WHAT: her browser carries the same session it carried before she \
         signed in with her ATProto account.\n\
         WHY: signing in with ATProto gives her a new session; the one she got \
         at GitHub never becomes allowed to write to her repo.\n\
         HOW: start a fresh session when she signs in, instead of giving the \
         one she has more rights."
    );
    when_previews_approval(&mut browser, priya::TIDEPOOL_DEPENDENCY_PINNING);
    let confirmation = when_confirms_publish(&mut browser).text();
    let record = then_pds_holds_self_attested_claim(
        &world.app,
        Persona::Priya,
        &priya::TIDEPOOL_DEPENDENCY_PINNING.subject(),
        Philosophy::DependencyPinning,
        DEFAULT_CONFIDENCE.basis_points,
    );
    assert!(
        confirmation.contains(&record.uri()),
        "WHAT: publishing after she signed in named no record address.\n\
         WHY: the step she was asked to take must let her finish what she \
         started.\n\
         HOW: name the address of the record that was written.\n\
         --- confirmation ---\n{confirmation}"
    );
}

/// ```gherkin
/// Scenario: A session she opened with GitHub still runs her review queue
///   Given Priya proved github.com/priyaraman at GitHub and her queue holds her suggestions
///   And she is signed in again with GitHub
///   When she turns down one suggestion, opens another to edit it, saves which repos to scan,
///        and scans again
///   Then the suggestion she turned down is gone, the one she edited is hers to publish,
///        her saved choice is the two repos she picked, and the scan finishes
/// ```
#[test]
fn a_session_she_opened_with_github_still_runs_her_review_queue() {
    let world = given_github_can_be_connected(Persona::Priya);
    let mut hers = given_github_account_connected_with_a_full_queue(&world, Persona::Priya);
    let waiting_for_her = pending_on_queue(&mut hers);
    when_signs_out(&mut hers);
    let mut browser = given_signed_in_with_github(&world, Persona::Priya);

    let on_her_queue = pending_on_queue(&mut browser);
    assert_eq!(
        on_her_queue, waiting_for_her,
        "WHAT: she sees {on_her_queue:?}, not the {waiting_for_her:?} waiting \
         for her.\n\
         WHY: signing in with GitHub is enough to read and review her own \
         queue.\n\
         HOW: let a session opened with GitHub see her queue."
    );
    when_declines(&mut browser, priya::QUILL_DOCS_DOCUMENTATION_FIRST);
    show(
        "her GitHub browser: the page after she turned a suggestion down",
        &browser.page,
    );
    let after_declining = pending_on_queue(&mut browser);
    assert!(
        !after_declining.contains(&priya::QUILL_DOCS_DOCUMENTATION_FIRST.phrase()),
        "WHAT: the suggestion she turned down is still waiting: {after_declining:?}.\n\
         WHY: turning a suggestion down is hers to do with GitHub alone; \
         nothing of hers is published by it.\n\
         HOW: let a session opened with GitHub decline a suggestion."
    );
    show(
        "her GitHub browser: her queue as a GitHub session reads it",
        &browser.page,
    );
    let preview = when_edits_and_previews(
        &mut browser,
        priya::TIDEPOOL_MEMORY_SAFETY,
        None,
        Some("0.70"),
    )
    .text();
    assert!(
        preview.contains(&priya::TIDEPOOL_MEMORY_SAFETY.subject()),
        "WHAT: editing a suggestion did not show her the claim it would \
         become.\n\
         WHY: editing and previewing costs her repo nothing, so GitHub alone is \
         enough for it.\n\
         HOW: let a session opened with GitHub edit and preview.\n\
         --- preview ---\n{preview}"
    );
    when_saves_choice(
        &mut browser,
        Account::Priyaraman,
        &repos::PRIYA_CHOICE_OF_TWO,
    );
    let chosen = ticked_repos(when_opens_choose_repos(&mut browser), Account::Priyaraman);
    let wanted: Vec<String> = repos::PRIYA_CHOICE_OF_TWO
        .iter()
        .map(|repo| repo.full())
        .collect();
    assert_eq!(
        chosen, wanted,
        "WHAT: her saved choice is {chosen:?}, not the {wanted:?} she picked.\n\
         WHY: choosing which repos to scan changes nothing public, so GitHub \
         alone is enough for it.\n\
         HOW: let a session opened with GitHub save her choice."
    );
    let scan = when_scan_finishes(&mut browser);
    assert_eq!(
        scan,
        "completed",
        "WHAT: the scan she started ended as {scan:?}.\n\
         WHY: scanning her own repos reads GitHub and writes nothing of hers, \
         so GitHub alone is enough for it.\n\
         HOW: let a session opened with GitHub scan.\n--- queue ---\n{}",
        browser.page.text()
    );
}
