//! Taking a GitHub account's access to the review app away — by removing the
//! account from her accounts, or by asking the app to forget her altogether.
//!
//! Driving port: the REAL `openlore-review-app` over HTTP, driven by a
//! JS-less browser. Driven-external doubles: the ATProto network (her own
//! repo and its authorization server), the GitHub API (her profile and repos)
//! and GitHub's own sign-in side (the screen she approves). Nothing internal
//! is faked and no scenario reads the app's store.
//!
//! What stays unobserved here: the words of the confirmation she reads before
//! she removes the account (no scenario of this feature pins user-facing
//! wording; what a scenario reads back is what the removal does), and whether
//! any row at all is left in the app's own file (a scenario sees what a person
//! signing in again can find).

#[path = "support/review_app/mod.rs"]
mod review_app;

use review_app::repos_and_accounts::{account_list, when_removes_account};
use review_app::*;

/// ```gherkin
/// Scenario: Removing her GitHub account ends every session it opened
///   Given Priya is signed in with that GitHub account in two browsers and with her
///         ATProto account in a third, with work waiting on her queue from that
///         account and from her work account
///   When she removes that GitHub account from her accounts and confirms
///   Then both browsers she opened with that GitHub account open nothing and ask her
///        to sign in
///   And the browser she opened with her ATProto account is still hers, with the
///       work her other account found still waiting for her
/// ```
#[test]
fn removing_her_github_account_ends_the_sessions_it_opened() {
    let world = given_github_can_be_connected(Persona::Priya);
    let mut both = given_signed_in_both_ways(&world, Persona::Priya);
    let mut also_with_github = given_signed_in_with_github(&world, Persona::Priya);
    let from_her_work_account =
        given_her_work_account_is_scanned_too(&world, &mut both.with_atproto);

    when_removes_account(&mut both.with_atproto, account_of(Persona::Priya));

    then_her_browser_opens_nothing(
        "her first GitHub browser, after she removed the account",
        &mut both.with_github,
    );
    then_her_browser_opens_nothing(
        "her second GitHub browser, after she removed the account",
        &mut also_with_github,
    );
    assert!(
        has_session(&mut both.with_atproto),
        "WHAT: the browser she is signed in with her ATProto account in was \
         signed out too.\n\
         WHY: she took one GitHub account's access away, not her own.\n\
         HOW: end only the sessions that GitHub account opened.\n\
         --- page ---\n{}",
        both.with_atproto.page.text()
    );
    let hers_now = sorted(pending_on_queue(&mut both.with_atproto));
    assert_eq!(
        hers_now, from_her_work_account,
        "WHAT: her queue holds {hers_now:?}, not the {from_her_work_account:?} \
         her work account found for her.\n\
         WHY: removing one account she proved takes away that account's \
         access and the suggestions it found, and nothing else of hers: the \
         work waiting from the account she keeps is still hers to review.\n\
         HOW: with the account, delete only the suggestions it found."
    );
}

/// ```gherkin
/// Scenario: After she removes it, that GitHub account opens nothing
///   Given she removed that GitHub account from her accounts
///   When somebody at GitHub as that same account presses Sign in with GitHub and approves
///   Then the page they come back to tells them that no account here is connected to
///        that GitHub account, they are signed in to nothing, and they are asked for
///        an ATProto handle instead
///   And no account of hers came back
/// ```
#[test]
fn after_she_removes_it_that_github_account_opens_nothing() {
    let world = given_github_can_be_connected(Persona::Priya);
    let mut both = given_she_removed_that_github_account(&world, Persona::Priya);

    let mut whoever = world.app.browser();
    when_asks_to_sign_in_with_github(&mut whoever);
    when_approves_at_github(&mut whoever);

    then_told_that_github_account_opens_nothing(
        "whoever holds that GitHub account now, after she removed it",
        &whoever.page,
    );
    then_signed_in_to_nothing("whoever holds that GitHub account now", &mut whoever);
    let listed = account_list(&mut both.with_atproto);
    assert!(
        listed.is_empty(),
        "WHAT: her accounts list {listed:?} again.\n\
         WHY: a sign-in with an account she removed brings nothing back.\n\
         HOW: refuse the return and record nothing from it."
    );
}

/// ```gherkin
/// Scenario: Being forgotten ends every session and leaves nothing of hers
///   Given Priya is signed in with her GitHub account in one browser and with her
///         ATProto account in another, with her suggestions waiting for her
///   When she asks the app to forget her account and confirms
///   Then both browsers open nothing and ask her to sign in
///   And signing in again gives her an empty queue and no GitHub account
/// ```
#[test]
fn being_forgotten_ends_every_session_and_leaves_nothing_of_hers() {
    let world = given_github_can_be_connected(Persona::Priya);
    let mut both = given_signed_in_both_ways(&world, Persona::Priya);

    when_forgets_her_account(&mut both.with_atproto);

    then_her_browser_opens_nothing(
        "her GitHub browser, after she was forgotten",
        &mut both.with_github,
    );
    then_her_browser_opens_nothing(
        "her ATProto browser, after she was forgotten",
        &mut both.with_atproto,
    );
    then_the_app_holds_nothing_of_hers(&world, Persona::Priya);
}

/// ```gherkin
/// Scenario: After she is forgotten, her GitHub account opens nothing
///   Given she asked the app to forget her account
///   When somebody at GitHub as her GitHub account presses Sign in with GitHub and approves
///   Then the page they come back to tells them that no account here is connected to
///        that GitHub account, they are signed in to nothing, and they are asked for
///        an ATProto handle instead
/// ```
#[test]
fn after_she_is_forgotten_her_github_account_opens_nothing() {
    let world = given_github_can_be_connected(Persona::Priya);
    let _both = given_she_asked_the_app_to_forget_her(&world, Persona::Priya);

    let mut whoever = world.app.browser();
    when_asks_to_sign_in_with_github(&mut whoever);
    when_approves_at_github(&mut whoever);

    then_told_that_github_account_opens_nothing(
        "whoever holds that GitHub account now, after she was forgotten",
        &whoever.page,
    );
    then_signed_in_to_nothing("whoever holds that GitHub account now", &mut whoever);
}

/// ```gherkin
/// Scenario: A return from GitHub brings nothing back after she is forgotten
///   Given she went to GitHub to connect an account and, while she was there, she asked
///         the app in another browser to forget her account
///   When she approves at GitHub and comes back
///   Then the browser she came back in opens nothing
///   And signing in again gives her an empty queue and no GitHub account
/// ```
#[test]
fn a_return_from_github_brings_nothing_back_after_she_is_forgotten() {
    let world = given_github_can_be_connected(Persona::Priya);
    let mut at_github = given_she_was_forgotten_while_she_was_at_github(&world, Persona::Priya);

    when_approves_at_github(&mut at_github);

    then_her_browser_opens_nothing(
        "the browser that was still at GitHub when she was forgotten",
        &mut at_github,
    );
    then_the_app_holds_nothing_of_hers(&world, Persona::Priya);
}
