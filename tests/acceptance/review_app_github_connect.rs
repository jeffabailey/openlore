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
        scan, "completed",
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
        preview.contains(&record.value["subject"].as_str().unwrap_or_default().to_string()),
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
/// Scenario: The same return from GitHub cannot be used a second time
///   Given she connected github.com/priyaraman at GitHub
///   When the same return link from GitHub is opened again in her browser
///   Then the account is listed once and nothing is connected a second time
/// ```
#[test]
fn the_same_return_from_github_cannot_be_used_a_second_time() {
    let world = given_github_can_be_connected(Persona::Priya);
    let mut browser = given_github_account_connected(&world, Persona::Priya);
    let login = Persona::Priya.github_login();
    let before = standing_of_account(browser.open("/github"), login);
    let links = return_links(&world.github_sign_in);
    let used_once = links
        .last()
        .cloned()
        .expect("GitHub handed her browser a return link");

    browser.open(&used_once);

    then_who_she_is_was_read_once(&world);
    let after = standing_of_account(browser.open("/github"), login);
    assert_eq!(
        after, before,
        "WHAT: what the page says about github.com/{login} changed when the \
         spent return was opened again.\n\
         WHY: a second return changes nothing at all.\n\
         HOW: refuse a spent return before it records anything."
    );
    assert_eq!(
        accounts_listed_for(&browser.page, login),
        1,
        "WHAT: github.com/{login} is listed {} times.\n\
         WHY: replaying a return must add no second account.\n\
         HOW: refuse a spent return before it records anything.\n--- page ---\n{}",
        accounts_listed_for(&browser.page, login),
        browser.page.text()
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
