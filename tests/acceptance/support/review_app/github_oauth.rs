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
use openlore_test_support::{GithubAccount, GithubRepo};

use super::app::{
    AppSettings, GITHUB_OAUTH_BASE_VAR, GITHUB_OAUTH_CLIENT_ID, GITHUB_OAUTH_CLIENT_ID_VAR,
    GITHUB_OAUTH_CLIENT_SECRET,
};
use super::browser::{Browser, Page};
use super::domain::Persona;
use super::domain::Suggestion;
use super::html;
use super::identity_link::links_in_pds;
use super::repos_and_accounts::Account;
use super::world::{
    claims_in_pds, csrf_token, given_signed_in, has_session, posts_in_pds,
    removes_bluesky_link_from_social_accounts, removes_did_from_bio, then_sees_signed_in_as,
    when_confirms_publish, when_opens_retract_preview, when_opens_share_preview,
    when_previews_approval, when_scan_finishes, when_signs_out, when_verifies_github, ReviewWorld,
};
use review_domain::signin::SignInFailure;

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
pub fn standing_of_account(whose: &str, page: &Page, login: &str) -> String {
    super::world::show(&format!("the GitHub page {whose}"), page);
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
    let standing = standing_of_account("she is reading", page, login).to_lowercase();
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

// =============================================================================
// Signing in to the app with GitHub, and what such a session may not do
// =============================================================================

/// What the sign-in page offers beside the handle field.
pub const SIGN_IN_WITH_GITHUB: &str = "Sign in with GitHub";

/// The field the app asks an ATProto handle in; a page that carries it is a
/// page offering her an ATProto sign-in.
pub const ATPROTO_HANDLE_FIELD: &str = "handle";

/// GIVEN somebody else is at GitHub now: `persona` signed out there and
/// another person signed in.
pub fn now_at_github_instead(world: &GithubSignInWorld, persona: Persona) {
    world
        .github_sign_in
        .now_signed_in_as(github_account_of(persona));
}

/// WHEN a signed-out browser asks to sign in with GitHub and lands on
/// GitHub's own screen.
pub fn when_asks_to_sign_in_with_github(browser: &mut Browser) -> &Page {
    browser.open("/");
    browser.press(SIGN_IN_WITH_GITHUB)
}

/// GIVEN her GitHub account is connected and her queue holds the suggestions
/// of a finished scan (this scenario's `given` is the connect scenario's
/// `given + when`).
pub fn given_github_account_connected_with_a_full_queue(
    world: &GithubSignInWorld,
    persona: Persona,
) -> Browser {
    let mut browser = given_github_account_connected(world, persona);
    let scan = when_scan_finishes(&mut browser);
    assert_eq!(
        scan,
        "completed",
        "WHAT: the scan ended as {scan:?}.\n\
         WHY: these scenarios need the queue she already had before she signs \
         in with GitHub.\n\
         HOW: let a connected account's repos be scanned.\n--- queue ---\n{}",
        browser.page.text()
    );
    browser
}

/// GIVEN she published one claim while signed in with her ATProto account,
/// and then signed out.
pub fn given_she_published_one_claim_and_signed_out(
    world: &GithubSignInWorld,
    persona: Persona,
    claim: Suggestion,
) {
    let mut browser = given_github_account_connected_with_a_full_queue(world, persona);
    when_previews_approval(&mut browser, claim);
    when_confirms_publish(&mut browser);
    assert!(
        browser.page.shows("at://"),
        "WHAT: publishing {} named no record address.\n\
         WHY: these scenarios need a claim of hers already in her repo.\n\
         HOW: write the previewed record.\n--- page ---\n{}",
        claim.phrase(),
        browser.page.text()
    );
    when_signs_out(&mut browser);
}

/// GIVEN she is signed in to the app with her GitHub account (the sign-in
/// scenario's `given + when`).
pub fn given_signed_in_with_github(world: &GithubSignInWorld, persona: Persona) -> Browser {
    let mut browser = world.app.browser();
    when_asks_to_sign_in_with_github(&mut browser);
    when_approves_at_github(&mut browser);
    then_sees_signed_in_as(&browser.page, persona);
    browser
}

/// THEN the app asked her to sign in with her ATProto account before it would
/// do what she asked: the page she got offers her that sign-in.
pub fn then_asked_to_sign_in_with_atproto_first(tried: &str, page: &Page) {
    let offers_an_atproto_sign_in = html::forms(&page.html).iter().any(|form| {
        form.fields
            .iter()
            .any(|(name, _)| name == ATPROTO_HANDLE_FIELD)
    });
    assert!(
        offers_an_atproto_sign_in,
        "WHAT: she asked to {tried} in a session she opened with GitHub, and \
         the page she got back offers her no way to sign in with her ATProto \
         account.\n\
         WHY: a session opened with GitHub may not write to her repo or change \
         who she is; for those the app asks her to sign in with ATProto first, \
         instead of refusing her with nowhere to go.\n\
         HOW: answer such a request with the ATProto sign-in she needs.\n\
         --- page {} ({}) ---\n{}",
        page.url,
        page.status,
        page.text()
    );
}

/// THEN the page GitHub's return answers tells him why the sign-in did not
/// work: it carries the app's own message for a GitHub account no account
/// here is connected to, marked as a message he is meant to read. The words
/// are production's, looked up by the case, so this holds whatever they say.
/// It reads the page the approval lands him on — the app answers the return
/// itself — and makes no new request, because a refusal is spent once he
/// moves on.
pub fn then_told_that_github_account_opens_nothing(whose: &str, page: &Page) {
    super::world::show(&format!("{whose}: the page GitHub's return answers"), page);
    let for_an_account_nobody_connected =
        review_domain::views::sign_in_failure_message(SignInFailure::GithubNotConnected);
    assert!(
        page.shows(for_an_account_nobody_connected)
            && super::world::shows_a_refusal(page)
            && page.status >= 400,
        "WHAT: the page he is given back from GitHub says nothing about it, or \
         it says it while answering as though the sign-in had worked: it \
         carries neither the app's own message for a GitHub account nobody \
         here has connected, nor any message marked as one he is meant to \
         read, nor the answer of a request that was refused.\n\
         WHY: he proved a GitHub account and was given nothing; without being \
         told that no account here is connected to it, he cannot tell a \
         refusal from a page that lost his sign-in, and does not know that \
         signing in with his ATProto handle and connecting the account is \
         what he must do.\n\
         HOW: answer that return with that message beside the handle \
         field.\n\
         --- expected ---\n{for_an_account_nobody_connected}\n\
         --- page {} ({}) ---\n{}",
        page.url,
        page.status,
        page.text()
    );
}

/// THEN this browser holds no session and is asked for an ATProto handle.
pub fn then_signed_in_to_nothing(whose: &str, browser: &mut Browser) {
    let page = browser.open("/").clone();
    super::world::show(
        &format!("{whose}: the page a refused sign-in leaves on"),
        &page,
    );
    then_asked_to_sign_in_with_atproto_first("sign in with that GitHub account", &page);
    assert!(
        !has_session(browser),
        "WHAT: this browser holds a live session.\n\
         WHY: a GitHub account no DID has connected opens no account at all.\n\
         HOW: open no session for an account that is linked to no DID.\n\
         --- page ---\n{}",
        browser.page.text()
    );
    assert!(
        browser.app_cookies().is_empty(),
        "WHAT: the app left cookies in this browser: {:?}.\n\
         WHY: a refused sign-in leaves nothing behind.\n\
         HOW: set no cookie when the sign-in is refused.",
        browser.app_cookies()
    );
}

/// Everything in her own ATProto repo, by address: the claims she published,
/// what the app posted for her and the identity links.
pub fn records_in_her_repo(world: &GithubSignInWorld, persona: Persona) -> Vec<String> {
    let mut all: Vec<String> = claims_in_pds(&world.app, persona)
        .into_iter()
        .chain(posts_in_pds(&world.app, persona))
        .chain(links_in_pds(&world.app, persona))
        .map(|record| record.uri())
        .collect();
    all.sort();
    all
}

/// Everything in her own ATProto repo, address and content: the claims she
/// published (identity links among them) and what the app posted for her.
/// Read from her own repo at the ATProto double, outside the app, so a
/// scenario can tell "nothing was written" from "the app says nothing was
/// written".
pub fn everything_in_her_repo(
    world: &GithubSignInWorld,
    persona: Persona,
) -> Vec<(String, serde_json::Value)> {
    let mut all: Vec<(String, serde_json::Value)> = claims_in_pds(&world.app, persona)
        .into_iter()
        .chain(posts_in_pds(&world.app, persona))
        .map(|record| (record.uri(), record.value))
        .collect();
    all.sort_by(|left, right| left.0.cmp(&right.0));
    all
}

/// Show what her own repo holds at a moment a scenario judges, beside the
/// pages, so a reader of an EXAMINE run sees the records themselves and not
/// only what the app says about them (`--nocapture`).
pub fn show_her_repo(moment: &str, records: &[(String, serde_json::Value)]) {
    println!(
        "==== {moment}: {} record(s) in her own repo ====",
        records.len()
    );
    for (address, value) in records {
        println!("{address}\n{value}");
    }
    if records.is_empty() {
        println!("(nothing)");
    }
    println!("==== end of {moment} ====");
}

/// WHEN she turns down the ATProto sign-in she was asked for and goes back to
/// her queue: she takes the way back that page gives her, which is the way
/// out of a step-up for anyone who does not want to sign in again.
pub fn when_cancels_the_sign_in_she_was_asked_for(browser: &mut Browser) -> Page {
    let way_back = html::links(&browser.page.html)
        .into_iter()
        .map(|(_, href)| href)
        .find(|href| href == "/review");
    let way_back = way_back.unwrap_or_else(|| {
        panic!(
            "WHAT: the page that asks her to sign in with her ATProto account \
             offers her no way back to her queue.\n\
             WHY: she must be able to decide not to sign in again; a step-up \
             with no way out is a dead end, and nothing she had must be lost \
             by leaving it.\n\
             HOW: offer her queue from that page.\n\
             --- page {} ({}) ---\n{}",
            browser.page.url,
            browser.page.status,
            browser.page.text()
        )
    });
    browser.open(&way_back).clone()
}

/// THEN she did it with her GitHub session alone: the app acted instead of
/// asking her for her ATProto account, and answered her as it answers a
/// request it carried out.
pub fn then_she_did_it_with_github_alone(what: &str, page: &Page) {
    super::world::show(&format!("her GitHub browser: {what}"), page);
    assert!(
        page.status < 400 && !super::world::offers_atproto_sign_in(page),
        "WHAT: {what} in a session she opened with GitHub was answered {}, \
         with the ATProto sign-in instead of the thing she asked for.\n\
         WHY: reading, scanning, reviewing, declining, editing and choosing \
         repos write nothing of hers; GitHub alone is enough for them, and \
         being asked to sign in again for one of them would cost her the work \
         she is doing.\n\
         HOW: carry it out for a session opened with GitHub.\n\
         --- page {} ---\n{}",
        page.status,
        page.url,
        page.text()
    );
}

/// One of the things a session opened with GitHub may not do: each writes to
/// her own repo or changes who the app knows her to be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OnlyWithAtproto {
    PublishAClaim,
    RetractAClaim,
    ShareWhatShePublished,
    PublishTheLinkBetweenHerAccounts,
    AddAGithubAccountByItsProfile,
    AddAGithubAccountAtGithub,
    RemoveAGithubAccount,
    ForgetHerAltogether,
}

impl OnlyWithAtproto {
    /// All of them, as the product names them.
    pub const ALL: [OnlyWithAtproto; 8] = [
        OnlyWithAtproto::PublishAClaim,
        OnlyWithAtproto::RetractAClaim,
        OnlyWithAtproto::ShareWhatShePublished,
        OnlyWithAtproto::PublishTheLinkBetweenHerAccounts,
        OnlyWithAtproto::AddAGithubAccountByItsProfile,
        OnlyWithAtproto::AddAGithubAccountAtGithub,
        OnlyWithAtproto::RemoveAGithubAccount,
        OnlyWithAtproto::ForgetHerAltogether,
    ];

    /// What she is trying to do, in her own words.
    pub fn in_her_words(self) -> &'static str {
        match self {
            OnlyWithAtproto::PublishAClaim => "publish a claim about her repo",
            OnlyWithAtproto::RetractAClaim => "retract a claim she published",
            OnlyWithAtproto::ShareWhatShePublished => "post what she published to Bluesky",
            OnlyWithAtproto::PublishTheLinkBetweenHerAccounts => {
                "publish the link between her accounts"
            }
            OnlyWithAtproto::AddAGithubAccountByItsProfile => {
                "add a GitHub account by what its profile says"
            }
            OnlyWithAtproto::AddAGithubAccountAtGithub => "add a GitHub account at GitHub",
            OnlyWithAtproto::RemoveAGithubAccount => "remove one of her GitHub accounts",
            OnlyWithAtproto::ForgetHerAltogether => "have the app forget her altogether",
        }
    }
}

/// What she tried and what the app answered (nothing, when the app offered
/// her no way to try at all).
pub struct Attempt {
    pub tried: OnlyWithAtproto,
    pub answer: Option<Page>,
}

/// Press `label` if the page offers it.
fn press_if_offered(browser: &mut Browser, label: &str) -> Option<Page> {
    browser.try_press(label).ok().cloned()
}

/// WHEN she tries, one after another, everything only an ATProto session may
/// do, going as far as the app lets her each time.
pub fn when_tries_everything_only_an_atproto_session_may_do(
    browser: &mut Browser,
    persona: Persona,
    pending: Suggestion,
    published: Suggestion,
) -> Vec<Attempt> {
    OnlyWithAtproto::ALL
        .iter()
        .map(|&tried| Attempt {
            tried,
            answer: match tried {
                OnlyWithAtproto::PublishAClaim => {
                    when_previews_approval(browser, pending);
                    press_if_offered(browser, "Publish to my repo")
                }
                OnlyWithAtproto::RetractAClaim => {
                    when_opens_retract_preview(browser, persona, published);
                    press_if_offered(browser, "Confirm retraction")
                }
                OnlyWithAtproto::ShareWhatShePublished => {
                    when_opens_share_preview(browser, persona);
                    press_if_offered(browser, "Post to Bluesky")
                }
                OnlyWithAtproto::PublishTheLinkBetweenHerAccounts => {
                    browser.open("/github");
                    let csrf = csrf_token(browser);
                    Some(
                        browser
                            .post(
                                "/github/link",
                                &[("csrf", &csrf), ("github_login", persona.github_login())],
                            )
                            .clone(),
                    )
                }
                OnlyWithAtproto::AddAGithubAccountByItsProfile => {
                    browser.open("/github");
                    browser.fill("github_login", persona.github_login());
                    press_if_offered(browser, "Verify")
                }
                OnlyWithAtproto::AddAGithubAccountAtGithub => {
                    browser.open("/github");
                    press_if_offered(browser, CONNECT_GITHUB)
                }
                OnlyWithAtproto::RemoveAGithubAccount => {
                    browser.open("/github");
                    press_if_offered(browser, "Remove")
                }
                OnlyWithAtproto::ForgetHerAltogether => {
                    browser.open("/settings");
                    press_if_offered(browser, "Disconnect and forget me")
                }
            },
        })
        .collect()
}

/// THEN every one of them was answered by the ATProto sign-in she needs
/// first, and none of them happened.
pub fn then_each_was_asked_for_atproto_sign_in_first(attempts: &[Attempt]) {
    assert_eq!(
        attempts.len(),
        OnlyWithAtproto::ALL.len(),
        "WHAT: {} of the {} things only an ATProto session may do were tried.\n\
         WHY: every one of them must be observed, or a session opened with \
         GitHub keeps one of them.\n\
         HOW: try each of them.",
        attempts.len(),
        OnlyWithAtproto::ALL.len()
    );
    for attempt in attempts {
        let tried = attempt.tried.in_her_words();
        if let Some(answer) = attempt.answer.as_ref() {
            super::world::show(
                &format!("her GitHub browser: the page she is given when she tries to {tried}"),
                answer,
            );
        }
        let page = attempt.answer.as_ref().unwrap_or_else(|| {
            panic!(
                "WHAT: the app offered her no way to {tried} at all.\n\
                 WHY: the app asks a session opened with GitHub to sign in with \
                 ATProto first; it does not take the action away from the person \
                 whose account it is.\n\
                 HOW: offer the action and ask for the ATProto sign-in when she \
                 takes it."
            )
        });
        then_asked_to_sign_in_with_atproto_first(tried, page);
    }
}

/// THEN nothing of the person whose account is already in the app changed:
/// her GitHub accounts and her queue are the ones she had.
pub fn then_nothing_of_hers_changed(
    hers: &mut Browser,
    her_accounts: &[(String, bool)],
    waiting_for_her: &[String],
) {
    let accounts_now = super::repos_and_accounts::account_list(hers);
    assert_eq!(
        accounts_now, her_accounts,
        "WHAT: her GitHub accounts are {accounts_now:?}, not the {her_accounts:?} \
         she had.\n\
         WHY: a sign-in the app refuses changes nothing about anybody, however \
         often it is tried.\n\
         HOW: refuse the return before anything is written."
    );
    let hers_now = super::world::pending_on_queue(hers);
    assert_eq!(
        hers_now, waiting_for_her,
        "WHAT: her queue holds {hers_now:?}, not the {waiting_for_her:?} she \
         had.\n\
         WHY: a refused sign-in leaves every other person's work untouched.\n\
         HOW: refuse the return before anything is written."
    );
}

// =============================================================================
// Taking a GitHub account's access away
// =============================================================================

/// The two browsers she is signed in to the app in: one she opened with her
/// GitHub account, one with her ATProto account.
pub struct HerTwoBrowsers {
    pub with_github: Browser,
    pub with_atproto: Browser,
}

/// GIVEN she is signed in with her GitHub account in one browser and with her
/// ATProto account in another, with the suggestions of a finished scan
/// waiting for her (the sign-in scenario's `given + when`, twice over).
pub fn given_signed_in_both_ways(world: &GithubSignInWorld, persona: Persona) -> HerTwoBrowsers {
    let with_atproto = given_github_account_connected_with_a_full_queue(world, persona);
    let with_github = given_signed_in_with_github(world, persona);
    HerTwoBrowsers {
        with_github,
        with_atproto,
    }
}

/// The repos of her work account these scenarios let the app scan.
const HER_WORK_REPOS: [super::repos_and_accounts::Repo; 2] = [
    super::repos_and_accounts::repos::INGEST_BENCH,
    super::repos_and_accounts::repos::TIDAL_SDK,
];

/// GIVEN her other GitHub account — her work account — is hers too and its
/// repos have been scanned, so her queue holds work from two accounts, not
/// one. What her work account put on the queue is returned, so a scenario
/// that takes the first account away can read that this is what is left.
pub fn given_her_work_account_is_scanned_too(
    world: &GithubSignInWorld,
    browser: &mut Browser,
) -> Vec<String> {
    use super::repos_and_accounts::{
        given_saved_choice, puts_did_in_account_bio, then_sees_account_verified, when_adds_account,
    };
    // At GitHub she also holds a work account, with work of its own on it.
    world.app.github.register(
        GithubAccount::new(Account::PriyaTidal.login(), Account::PriyaTidal.id())
            .repo(
                GithubRepo::owned(HER_WORK_REPOS[0].name)
                    .stars(30)
                    .with_ci_and_tests(),
            )
            .repo(
                GithubRepo::owned(HER_WORK_REPOS[1].name)
                    .stars(25)
                    .with_docs(),
            ),
    );
    puts_did_in_account_bio(&world.app, Account::PriyaTidal);
    when_adds_account(browser, Account::PriyaTidal);
    then_sees_account_verified(&browser.page, Account::PriyaTidal, Persona::Priya);
    given_saved_choice(browser, Account::PriyaTidal, &HER_WORK_REPOS);
    let scan = when_scan_finishes(browser);
    assert_eq!(
        scan,
        "completed",
        "WHAT: the scan of her work account ended as {scan:?}.\n\
         WHY: these scenarios need work waiting from an account she is not \
         about to remove, or nothing shows that her other work stays.\n\
         HOW: let a second connected account's repos be scanned.\n\
         --- queue ---\n{}",
        browser.page.text()
    );
    let from_her_work_account = work_account_suggestions(browser);
    let everything = sorted(super::world::pending_on_queue(browser));
    assert!(
        !from_her_work_account.is_empty() && from_her_work_account != everything,
        "WHAT: her queue holds {everything:?}, of which {from_her_work_account:?} \
         came from her work account.\n\
         WHY: the scenario needs suggestions from both accounts: from the one \
         she removes, so the removal has something to take away, and from the \
         one she keeps, so what stays can be read.\n\
         HOW: let both accounts' repos be scanned before the removal."
    );
    from_her_work_account
}

/// What her work account's repos put on her queue, in one order.
pub fn work_account_suggestions(browser: &mut Browser) -> Vec<String> {
    sorted(
        HER_WORK_REPOS
            .iter()
            .flat_map(|repo| super::repos_and_accounts::phrases_about(browser, *repo))
            .collect(),
    )
}

/// The same phrases in one order, so two readings of a queue compare.
pub fn sorted(mut phrases: Vec<String>) -> Vec<String> {
    phrases.sort();
    phrases.dedup();
    phrases
}

/// WHEN she asks the app to forget her account and confirms.
pub fn when_forgets_her_account(browser: &mut Browser) -> &Page {
    super::world::when_opens_forget_me(browser);
    browser.press("Yes, forget me")
}

/// GIVEN she took that GitHub account's access away: she removed it from her
/// accounts while signed in with her ATProto account.
pub fn given_she_removed_that_github_account(
    world: &GithubSignInWorld,
    persona: Persona,
) -> HerTwoBrowsers {
    let mut both = given_signed_in_both_ways(world, persona);
    super::repos_and_accounts::when_removes_account(&mut both.with_atproto, account_of(persona));
    both
}

/// GIVEN she asked the app to forget her account altogether.
pub fn given_she_asked_the_app_to_forget_her(
    world: &GithubSignInWorld,
    persona: Persona,
) -> HerTwoBrowsers {
    let mut both = given_signed_in_both_ways(world, persona);
    when_forgets_her_account(&mut both.with_atproto);
    both
}

/// GIVEN she left for GitHub to connect an account and, while she was at
/// GitHub's screen, she asked the app in another browser to forget her
/// account; the browser waiting at GitHub is returned.
pub fn given_she_was_forgotten_while_she_was_at_github(
    world: &GithubSignInWorld,
    persona: Persona,
) -> Browser {
    let mut both = given_signed_in_both_ways(world, persona);
    when_asks_to_connect_github(&mut both.with_atproto);
    let mut elsewhere = given_signed_in(&world.app, persona);
    when_forgets_her_account(&mut elsewhere);
    both.with_atproto
}

/// Which listed account is this person's.
pub fn account_of(persona: Persona) -> Account {
    match persona {
        Persona::Priya => Account::Priyaraman,
        Persona::Dmitri => Account::Dvolkov,
        Persona::Aisha => Account::Aishab,
        Persona::Sam => Account::Samortega,
    }
}

/// THEN the session this browser holds opens nothing any more: it is asked to
/// sign in again, with her ATProto account.
pub fn then_her_browser_opens_nothing(which: &str, browser: &mut Browser) {
    super::world::show(&format!("{which}: the page it holds now"), &browser.page);
    assert!(
        !has_session(browser),
        "WHAT: this browser still opens her account.\n\
         WHY: taking that GitHub account's access away ends the sessions it \
         opened, at once and not in thirty days.\n\
         HOW: end those sessions with the account.\n--- page ---\n{}",
        browser.page.text()
    );
    let page = browser.open("/").clone();
    super::world::show(&format!("{which}: what it opens now"), &page);
    then_asked_to_sign_in_with_atproto_first("open her queue again", &page);
}

/// THEN the app holds nothing of hers: signing in again gives her an empty
/// queue and no GitHub account.
pub fn then_the_app_holds_nothing_of_hers(world: &GithubSignInWorld, persona: Persona) {
    let mut again = given_signed_in(&world.app, persona);
    let queue = super::world::pending_on_queue(&mut again);
    assert!(
        queue.is_empty(),
        "WHAT: her queue still holds {queue:?}.\n\
         WHY: after she asks to be forgotten the app keeps nothing of hers.\n\
         HOW: leave no row of hers behind."
    );
    let accounts = super::repos_and_accounts::account_list(&mut again);
    assert!(
        accounts.is_empty(),
        "WHAT: her GitHub accounts are still listed: {accounts:?}.\n\
         WHY: after she asks to be forgotten the app keeps no account of hers, \
         and nothing she left in flight may bring one back.\n\
         HOW: leave no row of hers behind, in flight or recorded."
    );
}
