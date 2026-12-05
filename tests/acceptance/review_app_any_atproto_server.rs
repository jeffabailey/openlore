//! Signing in with a handle that another ATProto server answers for — not
//! Bluesky's.
//!
//! Driving port: the REAL `openlore-review-app` over HTTP, driven by a
//! JS-less browser. Driven-external doubles: the ATProto network (the
//! directory that answers for handles, and one server per provider) and the
//! GitHub API. Nothing internal is faked and no scenario reads the app's
//! store.
//!
//! What stays unobserved here: every word the sign-in page and its refusals
//! say. No test of this feature pins user-facing wording, so whether the page
//! asks for a handle on any server, offers another provider as its example,
//! and names no provider as required is read by review and by source-blind
//! EXAMINE instead.

#[path = "support/review_app/mod.rs"]
mod review_app;

use openlore_test_support::{BlueskyAccount, FakeAtprotoNetwork, FakeGithubAccounts};
use review_app::*;

/// A person whose handle is answered for by a second ATProto provider, with
/// his account on that provider's own server.
const HIS_HANDLE: &str = "rudy.blacksky.app";
const HIS_DID: &str = "did:plc:r4dy5blacksky2x7q6w3e5r2";
const HIS_SERVER: &str = "blacksky-app";

/// GIVEN the world holds two ATProto providers: Bluesky, with Priya's
/// account, and a second one, with his.
fn given_two_atproto_providers() -> ReviewWorld {
    let github = FakeGithubAccounts::start(github_fixtures());
    let atproto = FakeAtprotoNetwork::start(vec![
        BlueskyAccount::new(
            Persona::Priya.handle(),
            Persona::Priya.did(),
            Persona::Priya.pds_host(),
        ),
        BlueskyAccount::new(HIS_HANDLE, HIS_DID, HIS_SERVER),
    ]);
    let app = ReviewApp::start(settings_for(&github, &atproto));
    ReviewWorld {
        github,
        atproto,
        app,
    }
}

/// ```gherkin
/// Scenario: A handle another ATProto server answers for signs in to his own account
///   Given his handle is answered for by a second ATProto provider, and Bluesky is down
///   When he opens the first page and signs in with his handle
///   Then he is signed in as himself and his own review queue opens
///   And his account was opened on his own provider's server, with nothing on the way
///       needing Bluesky at all
/// ```
#[test]
fn a_handle_another_atproto_server_answers_for_signs_in_to_his_own_account() {
    let world = given_two_atproto_providers();
    world.atproto.set_host_reachable(PdsHost::BSKY, false);
    let mut his = world.browser();

    when_signs_in_with_handle(&mut his, HIS_HANDLE);
    show("the page his sign-in lands him on", &his.page);

    let signed_in_as_him = format!("Signed in as @{HIS_HANDLE}");
    assert!(
        his.page.shows(&signed_in_as_him),
        "WHAT: after signing in with {HIS_HANDLE} the page does not say \
         {signed_in_as_him:?}.\n\
         WHY: a handle any ATProto server answers for signs in to that \
         person's own account; a person is not shut out for being somewhere \
         other than Bluesky.\n\
         HOW: sign in whoever the directory answers for, wherever their \
         account is.\n--- page {} ({}) ---\n{}",
        his.page.url,
        his.page.status,
        his.page.text()
    );
    assert!(
        has_session(&mut his),
        "WHAT: his review queue does not open for him.\n\
         WHY: signing in means he can use the app, not only that a page \
         greeted him.\n\
         HOW: open his account's queue for the session he was given.\n\
         --- page ---\n{}",
        his.page.text()
    );
    let his_server = world.atproto.requests_to(HIS_SERVER);
    assert!(
        !his_server.is_empty(),
        "WHAT: his own provider's server was never asked anything, of the \
         requests the network saw: {:?}.\n\
         WHY: his account lives on his provider's server, so that is the \
         server his sign-in has to go to.\n\
         HOW: ask the server his own directory entry names.",
        world.atproto.requests()
    );
    let bluesky = world.atproto.requests_to(PdsHost::BSKY);
    assert!(
        bluesky.is_empty(),
        "WHAT: {} request(s) went to Bluesky on his way in: {bluesky:?}.\n\
         WHY: his sign-in must not depend on Bluesky at all; here Bluesky is \
         down, and a sign-in that needed it would be a sign-in only Bluesky's \
         own users could finish.\n\
         HOW: take the server from his own directory entry and ask no other.",
        bluesky.len()
    );
}
