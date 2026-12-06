//! Proving a GitHub account by signing in to GitHub, instead of by editing a
//! profile — and publishing from that account's repo with nothing in the
//! profile that names a DID.
//!
//! Driving port: the REAL `openlore-review-app` over HTTP, driven by a
//! JS-less browser. Driven-external doubles: the ATProto network (her PDS and
//! its authorization server), the GitHub API (her profile and repos) and
//! GitHub's own sign-in side (the screen she approves). Nothing internal is
//! faked and no scenario reads the app's store.
//!
//! What stays unobserved here: the wording of the real github.com approval
//! screen (the screen belongs to GitHub; what a scenario reads back is the
//! access the app asked for), and whether a GitHub token is kept anywhere in
//! the app (an absence inside the app; what a scenario can see is that no
//! later request acts on her GitHub account).

#[path = "support/review_app/mod.rs"]
mod review_app;

use review_app::*;

/// ```gherkin
/// Scenario: Saying yes at GitHub makes the account hers, with no profile edit
///   Given Priya is signed in with her ATProto account
///   And nothing in her GitHub profile names her DID: no bio line, no Bluesky link
///   When she asks the app to connect github.com/priyaraman and approves at GitHub
///   Then GitHub asked her only to let OpenLore read who she is
///   And her GitHub page lists github.com/priyaraman as hers, asking her for no bio edit
/// ```
#[test]
fn saying_yes_at_github_makes_the_account_hers_with_no_profile_edit() {
    let world = given_github_can_be_connected(Persona::Priya);
    let mut browser = given_signed_in_with_nothing_in_her_github_profile(&world, Persona::Priya);

    when_asks_to_connect_github(&mut browser);
    then_github_asks_only_who_she_is(&world.github_sign_in, &browser.page);
    when_approves_at_github(&mut browser);

    then_the_account_is_hers_with_nothing_left_to_prove(&browser.page, Persona::Priya);
    then_one_exchange_read_who_she_is_once(&world, Persona::Priya);
}

/// ```gherkin
/// Scenario: She publishes a claim about that repo with her bio still empty
///   Given she connected github.com/priyaraman at GitHub and her bio names no DID
///   And her queue holds the suggestion "priyaraman/tidepool embodies dependency-pinning"
///   When she approves it and confirms "Publish to my repo"
///   Then the claim is in her own repo, at the address and under the CID the preview showed
///   And her queue moves on, with nothing acting on her GitHub account again
/// ```
#[test]
fn she_publishes_a_claim_about_that_repo_with_her_bio_still_empty() {
    let world = given_github_can_be_connected(Persona::Priya);
    let mut browser = given_github_account_connected(&world, Persona::Priya);
    let scan = when_scan_finishes(&mut browser);
    assert_eq!(
        scan,
        "completed",
        "WHAT: the scan ended as {scan:?}.\n\
         WHY: the account she proved at GitHub is hers, so her repos are read.\n\
         HOW: count a GitHub connection as proof wherever the bio counted.\n\
         --- queue ---\n{}",
        browser.page.text()
    );
    let before_publishing = github_moment(&world);

    let preview = when_previews_approval(&mut browser, priya::TIDEPOOL_DEPENDENCY_PINNING).text();
    let confirmation = when_confirms_publish(&mut browser).text();

    let record = then_pds_holds_self_attested_claim(
        &world.app,
        Persona::Priya,
        &priya::TIDEPOOL_DEPENDENCY_PINNING.subject(),
        Philosophy::DependencyPinning,
        DEFAULT_CONFIDENCE.basis_points,
    );
    assert!(
        preview.contains(
            &record.value["subject"]
                .as_str()
                .unwrap_or_default()
                .to_string()
        ),
        "WHAT: the preview did not name the subject that was written.\n\
         WHY: she publishes what she was shown.\n\
         HOW: write the previewed record.\n--- preview ---\n{preview}"
    );
    assert!(
        confirmation.contains(&record.uri()) && confirmation.contains(&record.rkey),
        "WHAT: the confirmation named neither the record's address nor its CID.\n\
         WHY: she must be able to find and read back what she published.\n\
         HOW: name the address and the CID of the written record.\n\
         --- confirmation ---\n{confirmation}"
    );
    assert!(
        !pending_on_queue(&mut browser).contains(&priya::TIDEPOOL_DEPENDENCY_PINNING.phrase()),
        "WHAT: the published suggestion is still pending.\n\
         WHY: a published suggestion leaves the queue.\n\
         HOW: move it on once the record is written.\n--- queue ---\n{}",
        browser.page.text()
    );
    then_nothing_acted_on_her_github_account_since(&world, before_publishing);
}

/// ```gherkin
/// Scenario: A second return for the same approval connects nothing more
///   Given she connected github.com/priyaraman at GitHub
///   When she approves that same authorization again at GitHub, which hands out a fresh return,
///        and comes back with it
///   Then who she is was read only once, the account is listed once, and what her GitHub page
///        says about it is exactly what it said before
/// ```
#[test]
fn a_second_return_for_the_same_approval_connects_nothing_more() {
    let world = given_github_can_be_connected(Persona::Priya);
    let mut browser = given_signed_in_with_nothing_in_her_github_profile(&world, Persona::Priya);
    when_asks_to_connect_github(&mut browser);
    let screen = browser.page.clone();
    when_approves_at_github(&mut browser);
    then_the_account_is_hers_with_nothing_left_to_prove(&browser.page, Persona::Priya);
    let login = Persona::Priya.github_login();
    let before = standing_of_account(
        "in her own browser, after her connect",
        browser.open("/github"),
        login,
    );

    when_approves_again_at_github(&mut browser, &screen);

    then_who_she_is_was_read_once(&world);
    let after = standing_of_account(
        "in her own browser, after she approved again",
        browser.open("/github"),
        login,
    );
    assert_eq!(
        after, before,
        "WHAT: what the page says about github.com/{login} changed on a second \
         return for the same approval.\n\
         WHY: one approval connects the account once and nothing after it \
         changes anything.\n\
         HOW: honour a GitHub authorization once and refuse it afterwards."
    );
    assert_eq!(
        accounts_listed_for(&browser.page, login),
        1,
        "WHAT: github.com/{login} is listed {} times.\n\
         WHY: a second return must add no second account.\n\
         HOW: refuse a spent authorization before it records anything.\n\
         --- page ---\n{}",
        accounts_listed_for(&browser.page, login),
        browser.page.text()
    );
}

/// ```gherkin
/// Scenario: A return from GitHub in a browser that never asked proves nothing
///   Given Priya is signed in and has asked the app to connect github.com/priyaraman
///   When that authorization is approved from a browser that never asked for it
///   Then the account is not hers, in that browser or in hers
/// ```
#[test]
fn a_return_from_github_in_a_browser_that_never_asked_proves_nothing() {
    let world = given_github_can_be_connected(Persona::Priya);
    let mut hers = given_signed_in_with_nothing_in_her_github_profile(&world, Persona::Priya);
    when_asks_to_connect_github(&mut hers);
    let screen = hers.page.clone();
    let approval = html::forms(&screen.html)
        .into_iter()
        .find(|form| {
            form.buttons
                .iter()
                .any(|(label, _, _)| html::label_matches(label, AUTHORIZE_AT_GITHUB))
        })
        .expect("GitHub's screen offers an approval");
    let mut stranger = world.app.browser();

    stranger.submit(&approval, Some(AUTHORIZE_AT_GITHUB));

    then_the_account_is_not_hers(&stranger.page, Persona::Priya);
    then_the_account_is_not_hers(hers.open("/github"), Persona::Priya);
}

/// ```gherkin
/// Scenario: Saying no at GitHub connects nothing
///   Given Priya is signed in and has asked the app to connect github.com/priyaraman
///   When she cancels on GitHub's screen
///   Then the account is not hers and her GitHub page still asks her to prove it
/// ```
#[test]
fn saying_no_at_github_connects_nothing() {
    let world = given_github_can_be_connected(Persona::Priya);
    let mut browser = given_signed_in_with_nothing_in_her_github_profile(&world, Persona::Priya);
    when_asks_to_connect_github(&mut browser);

    when_cancels_at_github(&mut browser);

    then_the_account_is_not_hers(&browser.page, Persona::Priya);
    then_the_account_is_not_hers(browser.open("/github"), Persona::Priya);
    then_the_app_never_learned_who_she_is(&world);
}

/// ```gherkin
/// Scenario: Connecting one account does not prove another account of hers
///   Given Priya connected github.com/priyaraman at GitHub
///   And her work account github.com/dvolkov, once proven by its bio, is named by nothing in its profile
///   When she publishes a suggestion about a repo of that work account
///   Then the publish is refused, naming that account, and her repo holds no such record
/// ```
#[test]
fn connecting_one_account_does_not_prove_another_account_of_hers() {
    let world = given_github_can_be_connected(Persona::Priya);
    let other = Persona::Dmitri.github_login();
    let mut browser = given_signed_in_with_nothing_in_her_github_profile(&world, Persona::Priya);
    given_another_account_of_hers_proven_by_its_bio(&world, &mut browser, Persona::Priya, other);
    let scan = when_scan_finishes(&mut browser);
    assert_eq!(
        scan,
        "completed",
        "the scan of both her accounts must finish:\n{}",
        browser.page.text()
    );
    when_that_profile_stops_naming_her(&world, other);
    when_asks_to_connect_github(&mut browser);
    when_approves_at_github(&mut browser);
    let claims_before = claims_in_pds(&world.app, Persona::Priya).len();

    when_previews_approval(&mut browser, dmitri::FERRITE_DEPENDENCY_PINNING);
    let refusal = browser.page.text();
    let refusal = if browser.page.offers("Publish to my repo") {
        when_confirms_publish(&mut browser).text()
    } else {
        refusal
    };

    assert_eq!(
        claims_in_pds(&world.app, Persona::Priya).len(),
        claims_before,
        "WHAT: a claim about {other}'s repo reached her own repo.\n\
         WHY: the account she connected at GitHub is the only one that \
         connection proves; this repo belongs to an account nothing proves.\n\
         HOW: read the proof of the account that owns the repo in this request."
    );
    assert!(
        refusal.contains(other),
        "WHAT: she is not told which account is no longer proven.\n\
         WHY: she can only fix what she is told about.\n\
         HOW: name that account and what is missing for it.\n\
         --- page ---\n{refusal}"
    );
}

/// ```gherkin
/// Scenario: Another person cannot take over an account already proven
///   Given Priya connected github.com/priyaraman at GitHub
///   When Aisha, signed in with her own account, connects at GitHub while GitHub knows her as priyaraman
///   Then the account is not hers, and Priya's page says about it exactly what it said before
/// ```
#[test]
fn another_person_cannot_take_over_an_account_already_proven() {
    let world = given_github_can_be_connected(Persona::Priya);
    let login = Persona::Priya.github_login();
    let mut priya = given_github_account_connected(&world, Persona::Priya);
    let hers_before = standing_of_account(
        "in PRIYA's own browser, before Aisha tries",
        priya.open("/github"),
        login,
    );
    let mut aisha = given_signed_in(&world.app, Persona::Aisha);

    when_asks_to_connect_github(&mut aisha);
    when_approves_at_github(&mut aisha);

    then_the_login_is_not_hers(&aisha.page, login);
    show(
        "in AISHA's own browser, where she came back to",
        &aisha.page,
    );
    let aishas_github = aisha.open("/github").clone();
    show("in AISHA's own browser, her GitHub page", &aishas_github);
    then_the_login_is_not_hers(&aishas_github, login);
    assert_eq!(
        standing_of_account(
            "in PRIYA's own browser, after Aisha tried",
            priya.open("/github"),
            login
        ),
        hers_before,
        "WHAT: what Priya's page says about github.com/{login} changed when \
         somebody else approved at GitHub as that account.\n\
         WHY: an account one person has proven stays hers alone.\n\
         HOW: refuse a connection of an account another account holds, and \
         change nothing of that other person's."
    );
}

/// How many of the listed accounts name `login`.
fn accounts_listed_for(page: &Page, login: &str) -> usize {
    let name = format!("github.com/{login}");
    html::elements(&page.html, "li")
        .into_iter()
        .map(html::visible_text)
        .filter(|text| text.contains(&name))
        .count()
}
