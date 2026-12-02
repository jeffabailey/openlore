//! review-app-repos-and-accounts — crafter-owned regression checks from the
//! adversarial review (F1-F3): publishing is gated by the permit alone
//! (ADR-089 §2), never by a stored verified flag, and a refused confirm
//! keeps its preview.
//!
//! Driving port: the REAL `openlore-review-app` over HTTP, the same fakes as
//! `review_app_repos_and_accounts_several.rs`.

#[path = "support/review_app/mod.rs"]
mod review_app;

use review_app::repos_and_accounts::repos::*;
use review_app::repos_and_accounts::*;
use review_app::*;

const BOTH: [Account; 2] = [Account::Priyaraman, Account::PriyaTidal];
const PUBLISH: &str = "Publish to my repo";

/// F2: the first listed account stored unverified does not stop a repo of
/// the second listed account from publishing while that account's bio,
/// read at confirm, holds the DID.
#[test]
fn a_second_accounts_repo_publishes_though_the_first_account_is_stored_unverified() {
    let world = rra_world();
    let mut browser = given_accounts_verified(&world, &BOTH);
    given_saved_choice(&mut browser, Account::PriyaTidal, &[INGEST_BENCH]);
    given_scanned(&world, &mut browser);
    when_previews_approval(&mut browser, INGEST_BENCH.embodies(Philosophy::TestDriven));
    let preview = publish_form(&browser);
    removes_did_from_account_bio(&world, Account::Priyaraman);
    when_scans(&world, &mut browser);
    assert_eq!(
        account_list(&mut browser),
        vec![
            ("priyaraman".to_string(), false),
            ("priya-tidal".to_string(), true)
        ],
        "precondition: the first account is stored unverified"
    );

    browser.submit(&preview, Some(PUBLISH));

    assert_eq!(
        claim_subjects(&world, Persona::Priya),
        [INGEST_BENCH.subject()],
        "{}",
        browser.page.text()
    );
}

/// F3 + F1: a confirm refused because the bio lost the DID keeps the
/// preview; once the DID is back, confirming the same preview publishes,
/// and the account the fresh read proved is verified again.
#[test]
fn a_refused_confirm_keeps_the_preview_and_a_later_confirm_publishes_and_reverifies() {
    let world = rra_world();
    let mut browser = given_accounts_verified(&world, &BOTH);
    given_saved_choice(&mut browser, Account::PriyaTidal, &[INGEST_BENCH]);
    given_scanned(&world, &mut browser);
    when_previews_approval(&mut browser, INGEST_BENCH.embodies(Philosophy::TestDriven));
    let preview = publish_form(&browser);
    removes_did_from_account_bio(&world, Account::PriyaTidal);
    when_confirms_publish(&mut browser);
    assert!(world.atproto.write_attempts().is_empty(), "nothing written");
    puts_did_in_account_bio(&world, Account::PriyaTidal);

    browser.submit(&preview, Some(PUBLISH));

    assert_eq!(
        claim_subjects(&world, Persona::Priya),
        [INGEST_BENCH.subject()],
        "{}",
        browser.page.text()
    );
    assert_eq!(
        account_list(&mut browser),
        vec![
            ("priyaraman".to_string(), true),
            ("priya-tidal".to_string(), true)
        ],
        "the fresh read at confirm verified priya-tidal again"
    );
}

/// The "Publish to my repo" form of the preview on the page.
fn publish_form(browser: &Browser) -> html::Form {
    browser
        .forms()
        .into_iter()
        .find(|form| {
            form.buttons
                .iter()
                .any(|(label, _, _)| html::label_matches(label, PUBLISH))
        })
        .expect("the preview offers Publish to my repo")
}

/// L13 (ADR-ADR-002): the publish gate runs the SAME proof decision as the
/// command line, so the Bluesky link in the owner's social accounts publishes
/// exactly as a DID in the bio does — and an answer the public resolver could
/// not give is an outage, not a refusal.
///
/// These three say what the EXECUTOR did, which the pure decision cannot see:
/// whether a claim record was written, and whether the account was marked
/// unverified.
///
/// The owner's own Bluesky profile link, with no DID left in the bio:
/// publishes, and the account stays verified.
#[test]
fn a_repo_publishes_from_the_owners_bluesky_link_alone_with_no_did_in_the_bio() {
    let world = rra_world();
    let mut browser = given_accounts_verified(&world, &BOTH);
    given_saved_choice(&mut browser, Account::PriyaTidal, &[INGEST_BENCH]);
    given_scanned(&world, &mut browser);
    when_previews_approval(&mut browser, INGEST_BENCH.embodies(Philosophy::TestDriven));
    let preview = publish_form(&browser);
    owners_social_accounts_hold_a_bluesky_link(
        &world,
        Account::PriyaTidal,
        Persona::Priya.handle(),
    );
    removes_did_from_account_bio(&world, Account::PriyaTidal);

    browser.submit(&preview, Some(PUBLISH));

    assert_eq!(
        claim_subjects(&world, Persona::Priya),
        [INGEST_BENCH.subject()],
        "the Bluesky link in the social accounts publishes exactly as the bio did;\n{}",
        browser.page.text()
    );
    assert!(
        account_list(&mut browser).contains(&("priya-tidal".to_string(), true)),
        "the account the fresh two-source read proved stays verified"
    );
}

/// A handle that had to be resolved and nothing answered for: nothing is
/// written AND the account is never marked unverified — the card is left
/// exactly as it was, because no proof was disproved.
#[test]
fn a_bluesky_resolution_that_could_not_be_reached_writes_nothing_and_unverifies_nobody() {
    let world = rra_world();
    let mut browser = given_accounts_verified(&world, &BOTH);
    given_saved_choice(&mut browser, Account::PriyaTidal, &[INGEST_BENCH]);
    given_scanned(&world, &mut browser);
    when_previews_approval(&mut browser, INGEST_BENCH.embodies(Philosophy::TestDriven));
    let preview = publish_form(&browser);
    owners_social_accounts_hold_a_bluesky_link(
        &world,
        Account::PriyaTidal,
        Persona::Priya.handle(),
    );
    removes_did_from_account_bio(&world, Account::PriyaTidal);
    world.atproto.set_directory_reachable(false);

    browser.submit(&preview, Some(PUBLISH));

    assert!(
        world.atproto.write_attempts().is_empty(),
        "nothing is written while the resolution could not be reached;\n{}",
        browser.page.text()
    );
    world.atproto.set_directory_reachable(true);
    assert!(
        account_list(&mut browser).contains(&("priya-tidal".to_string(), true)),
        "an outage never marks the account unverified"
    );
}

/// Neither source names the DID any more: nothing is written AND the account
/// is marked unverified, which is the decided refusal the proof-failed count
/// follows.
#[test]
fn a_proof_that_no_longer_holds_writes_nothing_and_marks_the_account_unverified() {
    let world = rra_world();
    let mut browser = given_accounts_verified(&world, &BOTH);
    given_saved_choice(&mut browser, Account::PriyaTidal, &[INGEST_BENCH]);
    given_scanned(&world, &mut browser);
    when_previews_approval(&mut browser, INGEST_BENCH.embodies(Philosophy::TestDriven));
    let preview = publish_form(&browser);
    owners_social_accounts_hold_a_bluesky_link(
        &world,
        Account::PriyaTidal,
        "someone-else.bsky.social",
    );
    removes_did_from_account_bio(&world, Account::PriyaTidal);

    browser.submit(&preview, Some(PUBLISH));

    assert!(
        world.atproto.write_attempts().is_empty(),
        "nothing is written once no source names the DID;\n{}",
        browser.page.text()
    );
    assert!(
        account_list(&mut browser).contains(&("priya-tidal".to_string(), false)),
        "a decided refusal marks the account unverified"
    );
}

/// GIVEN (outside the app): the account's owner lists one Bluesky profile
/// link for `handle` in the social accounts of their GitHub profile.
fn owners_social_accounts_hold_a_bluesky_link(world: &ReviewWorld, account: Account, handle: &str) {
    world.github.set_social_accounts(
        account.login(),
        vec![
            openlore_test_support::fake_github_accounts::SocialAccountEntry::bluesky(&format!(
                "https://bsky.app/profile/{handle}"
            )),
        ],
    );
}
