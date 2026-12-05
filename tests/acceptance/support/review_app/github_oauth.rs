//! Connecting a GitHub account through GitHub itself: the step vocabulary for
//! the scenarios in which a person proves a GitHub account is hers by signing
//! in to GitHub, instead of by putting her DID in a profile.
//!
//! It extends the shared vocabulary of [`super::world`] (Pillar 2: a `given_*`
//! here reuses the `given_* + when_*` before it) and drives nothing but the
//! app's HTTP driving port and GitHub's own two surfaces:
//!
//! * the GitHub API ([`openlore_test_support::FakeGithubAccounts`], the
//!   profiles and repos the app reads), and
//! * GitHub's sign-in side ([`FakeGithubOauth`], the screen the person
//!   approves and the one exchange behind it).
//!
//! No step reads the app's own store, and none asserts on a GitHub token
//! value: a token is observed only by what it is used for.

use openlore_test_support::fake_github::{
    ConsentPrompt, FakeGithubOauth, GithubIdentity, OauthRequest,
};

use super::app::{
    AppSettings, GITHUB_OAUTH_BASE_VAR, GITHUB_OAUTH_CLIENT_ID, GITHUB_OAUTH_CLIENT_ID_VAR,
    GITHUB_OAUTH_CLIENT_SECRET,
};
use super::browser::{Browser, Page};
use super::domain::Persona;
use super::html;
use super::repos_and_accounts::Account;
use super::world::{
    given_signed_in, removes_bluesky_link_from_social_accounts, removes_did_from_bio,
    when_verifies_github, ReviewWorld,
};

/// The action the GitHub page offers to prove an account through GitHub.
pub const CONNECT_GITHUB: &str = "Connect GitHub";

/// What the person presses on GitHub's own screen to say yes.
pub const AUTHORIZE_AT_GITHUB: &str = "Authorize OpenLore";

/// What she presses there to say no.
pub const CANCEL_AT_GITHUB: &str = "Cancel";

/// The world of these scenarios: the hermetic review app, the GitHub API it
/// reads, and GitHub's sign-in side with one person signed in to it.
pub struct GithubSignInWorld {
    pub app: ReviewWorld,
    pub github_sign_in: FakeGithubOauth,
}

/// The GitHub account each persona is signed in to GitHub as (the same
/// account number the GitHub API serves for that login).
pub fn github_account_of(persona: Persona) -> GithubIdentity {
    let account = match persona {
        Persona::Priya => Account::Priyaraman,
        Persona::Dmitri => Account::Dvolkov,
        Persona::Aisha => Account::Aishab,
        Persona::Sam => Account::Samortega,
    };
    GithubIdentity::new(account.login(), account.id())
}

/// GIVEN the app can send a person to GitHub to prove an account, and
/// `persona` is the person signed in at GitHub.
pub fn given_github_can_be_connected(persona: Persona) -> GithubSignInWorld {
    given_github_can_be_connected_as(github_account_of(persona))
}

/// GIVEN the same, with `identity` signed in at GitHub (another account than
/// the one signing in to the app, for the scenarios about that).
pub fn given_github_can_be_connected_as(identity: GithubIdentity) -> GithubSignInWorld {
    let github_sign_in = FakeGithubOauth::signed_in_as(identity)
        .knowing_the_app(GITHUB_OAUTH_CLIENT_ID, GITHUB_OAUTH_CLIENT_SECRET);
    let base = github_sign_in.base_url().to_string();
    let app = ReviewWorld::with_settings(|settings: &mut AppSettings| {
        settings
            .extra_env
            .push((GITHUB_OAUTH_BASE_VAR.to_string(), base));
        settings.extra_env.push((
            GITHUB_OAUTH_CLIENT_ID_VAR.to_string(),
            GITHUB_OAUTH_CLIENT_ID.to_string(),
        ));
    });
    // GitHub's API answers "who holds this token?" for exactly the tokens
    // GitHub's sign-in side minted, as the two real hosts do.
    app.github
        .accepts_user_tokens_from(&github_sign_in.minted_user_tokens());
    GithubSignInWorld {
        app,
        github_sign_in,
    }
}

/// Where both of GitHub's surfaces stand at one moment of a scenario, so a
/// later step can read what happened after it.
#[derive(Debug, Clone, Copy)]
pub struct GithubMoment {
    sign_in: u64,
    api: u64,
}

/// This moment, at GitHub.
pub fn github_moment(world: &GithubSignInWorld) -> GithubMoment {
    GithubMoment {
        sign_in: world.github_sign_in.mark(),
        api: world.app.github.mark(),
    }
}

/// GIVEN `persona` is signed in with her ATProto account and nothing in her
/// GitHub profile says the account is hers: no DID in the bio, no Bluesky
/// link among its social accounts.
pub fn given_signed_in_with_nothing_in_her_github_profile(
    world: &GithubSignInWorld,
    persona: Persona,
) -> Browser {
    removes_did_from_bio(&world.app, persona);
    removes_bluesky_link_from_social_accounts(&world.app, persona);
    given_signed_in(&world.app, persona)
}

/// WHEN she asks the app to connect her GitHub account and lands on GitHub's
/// own screen.
pub fn when_asks_to_connect_github(browser: &mut Browser) -> &Page {
    browser.open("/github");
    browser.press(CONNECT_GITHUB)
}

/// WHEN she approves the authorization on GitHub's screen and comes back.
pub fn when_approves_at_github(browser: &mut Browser) -> &Page {
    browser.press(AUTHORIZE_AT_GITHUB)
}

/// The approval GitHub's screen offers, kept so it can be used again.
pub fn the_approval_on(screen: &Page) -> super::html::Form {
    html::forms(&screen.html)
        .into_iter()
        .find(|form| {
            form.buttons
                .iter()
                .any(|(label, _, _)| html::label_matches(label, AUTHORIZE_AT_GITHUB))
        })
        .unwrap_or_else(|| {
            panic!(
                "WHAT: GitHub's screen offers nothing to approve.\n\
                 WHY: she decides at GitHub.\n\
                 HOW: send her to GitHub's authorize screen.\n\
                 --- screen {} ---\n{}",
                screen.url,
                screen.text()
            )
        })
}

/// WHEN the same authorization is approved a second time at GitHub, so GitHub
/// hands out a fresh return that GitHub itself would still honour.
pub fn when_approves_again_at_github<'b>(browser: &'b mut Browser, screen: &Page) -> &'b Page {
    let approval = the_approval_on(screen);
    browser.submit(&approval, Some(AUTHORIZE_AT_GITHUB))
}

/// WHEN she declines on GitHub's screen and comes back.
pub fn when_cancels_at_github(browser: &mut Browser) -> &Page {
    browser.press(CANCEL_AT_GITHUB)
}

/// GIVEN her GitHub account is connected: she asked, GitHub asked her to
/// approve, and she approved (this scenario's `given` is the previous one's
/// `given + when`).
pub fn given_github_account_connected(world: &GithubSignInWorld, persona: Persona) -> Browser {
    let mut browser = given_signed_in_with_nothing_in_her_github_profile(world, persona);
    when_asks_to_connect_github(&mut browser);
    then_github_asks_only_who_she_is(&world.github_sign_in, &browser.page);
    when_approves_at_github(&mut browser);
    then_the_account_is_hers_with_nothing_left_to_prove(&browser.page, persona);
    browser
}

// =============================================================================
// What she sees
// =============================================================================

/// What the GitHub page says about one account, in her own words: the item
/// that names it, with everything the page asks of her for it.
pub fn standing_of_account(page: &Page, login: &str) -> String {
    let name = format!("github.com/{login}");
    html::elements(&page.html, "li")
        .into_iter()
        .map(html::visible_text)
        .find(|text| text.contains(&name))
        .unwrap_or_else(|| {
            panic!(
                "WHAT: the GitHub page lists nothing for {name}.\n\
                 WHY: a connected account must appear in her accounts, or she \
                 cannot tell that the connection worked.\n\
                 HOW: list every account of this owner with its standing.\n\
                 --- page {} ({}) ---\n{}",
                page.url,
                page.status,
                page.text()
            )
        })
}

/// THEN GitHub asked her to approve nothing beyond who she is: its screen
/// names her GitHub account and the identity-only access the app asked for,
/// and names no access to her code.
pub fn then_github_asks_only_who_she_is(github_sign_in: &FakeGithubOauth, page: &Page) {
    let prompts = github_sign_in.consent_prompts();
    let prompt: &ConsentPrompt = prompts.last().unwrap_or_else(|| {
        panic!(
            "WHAT: GitHub was never asked to authorize anything.\n\
             WHY: the connection is proof only if GitHub itself asked her.\n\
             HOW: send her to GitHub's authorize screen when she connects.\n\
             --- page {} ({}) ---\n{}",
            page.url,
            page.status,
            page.text()
        )
    });
    assert!(
        prompt.asks_for_identity_only(),
        "WHAT: the authorization asked for {:?}.\n\
         WHY: the permission is identity only; nothing about her code may be \
         asked for.\n\
         HOW: ask GitHub for an identity-only authorization.",
        prompt.scope
    );
    let screen = page.text().to_lowercase();
    assert!(
        page.offers(AUTHORIZE_AT_GITHUB),
        "WHAT: she is not on a screen she can approve.\n\
         WHY: she decides at GitHub, not in the app.\n\
         HOW: send her browser to GitHub's authorize screen.\n\
         --- page {} ({}) ---\n{}",
        page.url,
        page.status,
        page.text()
    );
    for forbidden in ["private code", "repositories", "write access"] {
        assert!(
            !screen.contains(forbidden),
            "WHAT: the screen she approves mentions {forbidden:?}.\n\
             WHY: she is asked for her identity only.\n\
             HOW: ask for no repository or write access.\n\
             --- screen ---\n{}",
            page.text()
        );
    }
    assert!(
        screen.contains("public profile"),
        "WHAT: the screen does not say it asks for her public profile.\n\
         WHY: she must be able to see what she is approving.\n\
         HOW: ask GitHub for the identity-only access.\n\
         --- screen ---\n{}",
        page.text()
    );
}

/// THEN her GitHub account stands as hers with nothing left for her to do:
/// the page names it, says it is hers, and asks her for no bio edit and no
/// profile link.
pub fn then_the_account_is_hers_with_nothing_left_to_prove(page: &Page, persona: Persona) {
    let login = persona.github_login();
    let standing = standing_of_account(page, login).to_lowercase();
    assert!(
        ["verified", "proven", "connected"]
            .iter()
            .any(|word| standing.contains(word)),
        "WHAT: the page does not say github.com/{login} is hers; it says {standing:?}.\n\
         WHY: after approving at GitHub she must see that the account is hers.\n\
         HOW: show the account as proven by its GitHub connection.\n\
         --- page ---\n{}",
        page.text()
    );
    for asked_of_her in ["bio", "social accounts", "verify again"] {
        assert!(
            !standing.contains(asked_of_her),
            "WHAT: github.com/{login} still asks her about {asked_of_her:?}: {standing:?}.\n\
             WHY: proving the account through GitHub replaces the profile edit; \
             she must not be told to make one.\n\
             HOW: show a connected account as proven and ask nothing of her.\n\
             --- page ---\n{}",
            page.text()
        );
    }
}

/// THEN her GitHub account is not hers as far as the app is concerned: either
/// it is not listed at all, or its standing still asks her to prove it.
pub fn then_the_account_is_not_hers(page: &Page, persona: Persona) {
    then_the_login_is_not_hers(page, persona.github_login())
}

/// GIVEN another GitHub account of hers, listed because its bio names her DID.
pub fn given_another_account_of_hers_proven_by_its_bio(
    world: &GithubSignInWorld,
    browser: &mut Browser,
    persona: Persona,
    login: &str,
) {
    world
        .app
        .github
        .set_bio(login, Some(&format!("Work account. {}", persona.did())));
    when_verifies_github(browser, login);
    assert!(
        browser.page.shows("Verified:"),
        "WHAT: github.com/{login} was not accepted as hers from its bio.\n\
         WHY: this scenario needs a second account of hers that the bio proved.\n\
         HOW: accept a bio that names the signed-in DID.\n--- page ---\n{}",
        browser.page.text()
    );
}

/// WHEN that account's GitHub profile stops naming her at all.
pub fn when_that_profile_stops_naming_her(world: &GithubSignInWorld, login: &str) {
    world.app.github.set_bio(login, Some("Work account."));
    world.app.github.set_social_accounts(login, Vec::new());
}

/// THEN `login` is not hers as far as the app is concerned.
pub fn then_the_login_is_not_hers(page: &Page, login: &str) {
    let name = format!("github.com/{login}");
    let listed_as_hers = html::elements(&page.html, "li")
        .into_iter()
        .map(html::visible_text)
        .filter(|text| text.contains(&name))
        .any(|text| {
            let lower = text.to_lowercase();
            ["verified", "proven", "connected"]
                .iter()
                .any(|word| lower.contains(word))
        });
    assert!(
        !listed_as_hers,
        "WHAT: {name} stands as hers.\n\
         WHY: nothing she did proved it — a return GitHub never sent her \
         browser proves nothing.\n\
         HOW: record a GitHub connection only for the browser that started it, \
         once.\n\
         --- page {} ({}) ---\n{}",
        page.url,
        page.status,
        page.text()
    );
}

// =============================================================================
// What the app asked GitHub for
// =============================================================================

/// The return links GitHub handed her browser after an approval.
pub fn return_links(github_sign_in: &FakeGithubOauth) -> Vec<String> {
    github_sign_in.return_links()
}

/// THEN the app bought exactly one GitHub token and spent it on exactly one
/// reading of who she is.
pub fn then_one_exchange_read_who_she_is_once(world: &GithubSignInWorld, persona: Persona) {
    let sign_in = &world.github_sign_in;
    assert_eq!(
        sign_in.token_exchanges(),
        1,
        "WHAT: the connect made {} exchanges with GitHub.\n\
         WHY: one approval buys one token, once.\n\
         HOW: exchange the code once.",
        sign_in.token_exchanges()
    );
    assert_eq!(
        world.app.github.identity_reads(),
        vec![persona.github_login().to_string()],
        "WHAT: who she is was read {:?} at GitHub.\n\
         WHY: the authorization is spent on one reading of who she is, at \
         GitHub's own API, and then dropped.\n\
         HOW: read the identity once with that token and keep no token.\n\
         Reads that went to the sign-in side instead: {}. Reads GitHub \
         refused: {}.",
        world.app.github.identity_reads(),
        sign_in.identity_reads_sent_here(),
        world.app.github.refused_identity_reads(),
    );
}

/// THEN who she is at GitHub was read exactly once in the whole scenario.
pub fn then_who_she_is_was_read_once(world: &GithubSignInWorld) {
    assert_eq!(
        world.app.github.identity_reads().len(),
        1,
        "WHAT: who she is was read {:?} at GitHub.\n\
         WHY: one approval is spent once; nothing may read her identity again \
         on a return that is already spent.\n\
         HOW: refuse a spent return before it buys anything.",
        world.app.github.identity_reads()
    );
}

/// THEN the app never learned who she is at GitHub.
pub fn then_the_app_never_learned_who_she_is(world: &GithubSignInWorld) {
    assert!(
        world.app.github.identity_reads().is_empty(),
        "WHAT: the app read who she is at GitHub: {:?}.\n\
         WHY: without an approval of hers the app is given nothing.\n\
         HOW: act only on an approved return.",
        world.app.github.identity_reads()
    );
}

/// THEN nothing the app did after `mark` acted on her GitHub account on her
/// behalf: no request since then carried the token she approved.
pub fn then_nothing_acted_on_her_github_account_since(
    world: &GithubSignInWorld,
    moment: GithubMoment,
) {
    let mut used: Vec<String> = world
        .github_sign_in
        .requests_since(moment.sign_in)
        .into_iter()
        .filter(|request: &OauthRequest| request.carried_user_token)
        .map(|request| request.path)
        .collect();
    used.extend(
        world
            .app
            .github
            .requests_carrying_a_user_token_since(moment.api),
    );
    assert!(
        used.is_empty(),
        "WHAT: the app used her GitHub authorization again: {used:?}.\n\
         WHY: the authorization is spent on one identity read; afterwards the \
         app holds no token it could be asked to use.\n\
         HOW: drop the token after that one read."
    );
}
