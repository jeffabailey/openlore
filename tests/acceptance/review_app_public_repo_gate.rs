//! public-repo-gate, slice P1: executable oracle (ADR-016 D1 to D3, I-PUB-1).
//!
//! Driving port: the REAL `openlore-review-app` over HTTP, opened by a
//! signed-out, JS-less browser. Driven-external doubles: `FakeGithubAccounts`
//! (which now answers the gate's one GraphQL question) and `FakeIndex`.
//!
//! The law under test: **no page shows the name of a GitHub repo unless
//! GitHub said, at most 5 minutes before, that the repo is public.** So every
//! scenario here looks for the private name in the WHOLE response — the body,
//! the title, the social preview tags, every header and every cookie — not
//! only in the visible text.
//!
//! Not tested here, and who owns it:
//! - the 5-minute memory and the 5,000-name ceiling: property tests on the
//!   pure decision and the gate's own unit tests (a restarted app has an
//!   empty memory, so the clock seam cannot reach them);
//! - which GraphQL bodies count as public: `adapter-github::client`'s own
//!   tests over every field shape.

#[path = "support/review_app/mod.rs"]
mod review_app;

use openlore_test_support::{GithubRepo, RepoDisplay};
use review_app::claim_index::{FakeIndex, IndexedRow};
use review_app::*;

/// The repo nobody outside its owner may learn the name of.
const SECRET: &str = "moonlight-telemetry";
const SECRET_SUBJECT: &str = "github:priyaraman/moonlight-telemetry";
/// A repo of the same owner that GitHub serves as public.
const PUBLIC_SUBJECT: &str = "github:priyaraman/tidepool";

/// ADR-016 D3: what `/search` says instead of the rows it left out.
const HIDDEN_NOTICE: &str =
    "Some results are hidden because their repos are not public or could not be checked";

/// GIVEN the claim index holds `rows`, and the app is wired to it.
fn given_the_index_holds(rows: Vec<IndexedRow>) -> (ReviewWorld, FakeIndex) {
    let index = FakeIndex::start(rows);
    let url = index.url.clone();
    let world = ReviewWorld::with_settings(|settings| {
        settings
            .extra_env
            .push(("OPENLORE_INDEXER_URL".to_string(), url));
    });
    (world, index)
}

/// GIVEN Dmitri published that `subject` embodies memory safety.
fn claim_about(subject: &str, cid: &str) -> IndexedRow {
    IndexedRow::by(Persona::Dmitri, cid, subject, "memory-safety")
}

/// GIVEN GitHub serves `priyaraman/{SECRET}` the way `details` says, and
/// `priyaraman/tidepool` as a plain public repo.
fn given_github_serves_the_secret(world: &ReviewWorld, details: RepoDisplay) {
    world
        .github
        .put_repo("priyaraman", GithubRepo::owned(SECRET).details(details));
    world
        .github
        .put_repo("priyaraman", GithubRepo::owned("tidepool"));
}

/// THEN the private name is nowhere in the response: not in the body, the
/// title or the preview tags, not in a header, not in a cookie.
fn then_the_name_is_nowhere(page: &Page) {
    then_no_name_of(page, SECRET);
}

/// THEN `name` is nowhere in the WHOLE response.
fn then_no_name_of(page: &Page, name: &str) {
    let name = name.to_ascii_lowercase();
    assert!(
        !page.html.to_ascii_lowercase().contains(&name),
        "the body must not carry {name:?}:\n{}",
        page.html
    );
    for (header, value) in &page.headers {
        assert!(
            !value.to_ascii_lowercase().contains(&name),
            "header {header} must not carry {name:?}: {value}"
        );
    }
    for cookie in &page.set_cookies {
        assert!(
            !cookie.to_ascii_lowercase().contains(&name),
            "a cookie must not carry {name:?}: {cookie}"
        );
    }
}

/// WHEN someone searches the subject dimension for `subject`.
fn when_searches(world: &ReviewWorld, subject: &str) -> Page {
    let mut browser = world.browser();
    browser
        .open(&format!("/search?subject={}", encoded(subject)))
        .clone()
}

fn encoded(value: &str) -> String {
    value
        .chars()
        .map(|c| match c {
            ':' => "%3A".to_string(),
            '/' => "%2F".to_string(),
            other => other.to_string(),
        })
        .collect()
}

/// ```gherkin
/// Scenario: A claim about a repo GitHub does not serve is left out
///   Given Dmitri published a claim about a repo GitHub answers nothing for
///   When anyone searches for that repo
///   Then the page names it nowhere and says some results are hidden
/// ```
#[test]
fn a_claim_about_a_repo_github_does_not_serve_is_left_out() {
    let (world, _index) = given_the_index_holds(vec![claim_about(
        SECRET_SUBJECT,
        "bafyreidmitriclaimaboutthesecretrepo000000000000000001",
    )]);
    // GitHub knows no such repo: a missing repo and a private one look the
    // same from a public token (ADR-016 D1).

    let page = when_searches(&world, SECRET_SUBJECT);

    assert_eq!(page.status, 200, "{}", page.text());
    then_the_name_is_nowhere(&page);
    assert!(
        page.shows(HIDDEN_NOTICE),
        "the page must say results are hidden:\n{}",
        page.text()
    );
}

/// ```gherkin
/// Scenario: A claim about a private repo is left out
///   Given GitHub serves the repo as private to the app's own token
///   When anyone searches for it
///   Then the page names it nowhere
/// ```
#[test]
fn a_claim_about_a_private_repo_is_left_out() {
    let (world, _index) = given_the_index_holds(vec![claim_about(
        SECRET_SUBJECT,
        "bafyreidmitriclaimaboutthesecretrepo000000000000000002",
    )]);
    given_github_serves_the_secret(
        &world,
        RepoDisplay {
            private: true,
            ..RepoDisplay::default()
        },
    );

    let page = when_searches(&world, SECRET_SUBJECT);

    then_the_name_is_nowhere(&page);
    assert!(page.shows(HIDDEN_NOTICE), "{}", page.text());
}

/// ```gherkin
/// Scenario: A repo GitHub calls INTERNAL is not public
///   Given GitHub answers visibility INTERNAL and isPrivate false
///   When anyone searches for it
///   Then the page names it nowhere
/// ```
#[test]
fn a_repo_github_calls_internal_is_not_public() {
    let (world, _index) = given_the_index_holds(vec![claim_about(
        SECRET_SUBJECT,
        "bafyreidmitriclaimaboutthesecretrepo000000000000000003",
    )]);
    given_github_serves_the_secret(&world, RepoDisplay::default());
    world
        .github
        .set_graphql_visibility("priyaraman", SECRET, "INTERNAL");

    let page = when_searches(&world, SECRET_SUBJECT);

    then_the_name_is_nowhere(&page);
}

/// ```gherkin
/// Scenario: An answer without the fields is not an answer
///   Given GitHub answers for the repo without visibility or isPrivate
///   When anyone searches for it
///   Then the page names it nowhere
/// ```
#[test]
fn an_answer_without_the_fields_never_counts_as_public() {
    let (world, _index) = given_the_index_holds(vec![claim_about(
        SECRET_SUBJECT,
        "bafyreidmitriclaimaboutthesecretrepo000000000000000004",
    )]);
    given_github_serves_the_secret(&world, RepoDisplay::default());
    world
        .github
        .omit_graphql_visibility_fields("priyaraman", SECRET);

    let page = when_searches(&world, SECRET_SUBJECT);

    then_the_name_is_nowhere(&page);
}

/// ```gherkin
/// Scenario: GitHub is down, so no repo name shows
///   Given claims about a public repo and about a private one
///   And GitHub answers nothing
///   When anyone searches for either
///   Then neither name shows and the page says results are hidden
/// ```
#[test]
fn nothing_shows_while_github_does_not_answer() {
    let (world, _index) = given_the_index_holds(vec![
        claim_about(
            PUBLIC_SUBJECT,
            "bafyreidmitriclaimabouttidepool00000000000000000005",
        ),
        claim_about(
            SECRET_SUBJECT,
            "bafyreidmitriclaimaboutthesecretrepo000000000000000005",
        ),
    ]);
    given_github_serves_the_secret(&world, RepoDisplay::default());
    world
        .github
        .set_graphql_trouble(Some(openlore_test_support::GraphqlTrouble::Unavailable));

    let page = when_searches(&world, PUBLIC_SUBJECT);

    then_the_name_is_nowhere(&page);
    assert!(
        !page.html.contains("tidepool"),
        "no repo name may show while GitHub is silent:\n{}",
        page.html
    );
    assert!(page.shows(HIDDEN_NOTICE), "{}", page.text());
}

/// ```gherkin
/// Scenario: A claim about a public repo still shows
///   Given GitHub serves the repo as public
///   When anyone searches for it
///   Then the claim shows, with no "results are hidden" notice
/// ```
#[test]
fn a_claim_about_a_public_repo_still_shows() {
    let (world, _index) = given_the_index_holds(vec![claim_about(
        PUBLIC_SUBJECT,
        "bafyreidmitriclaimabouttidepool00000000000000000006",
    )]);
    given_github_serves_the_secret(&world, RepoDisplay::default());

    let page = when_searches(&world, PUBLIC_SUBJECT);

    assert_eq!(page.status, 200, "{}", page.text());
    assert!(
        page.shows("priyaraman/tidepool"),
        "a public repo's claim must still show:\n{}",
        page.text()
    );
    assert!(
        !page.shows(HIDDEN_NOTICE),
        "nothing was hidden, so the page must not say so:\n{}",
        page.text()
    );
}

/// ```gherkin
/// Scenario Outline: A github: subject that names nothing never shows
///   Given the index holds a claim about <subject>
///   When anyone searches for it
///   Then no row shows and the page says some results are hidden
/// ```
#[test]
fn a_github_subject_that_names_nothing_never_shows() {
    for subject in [
        "github:priyaraman/tidepool/issues",
        "github:-priyaraman/tidepool",
        "github:",
    ] {
        let (world, _index) = given_the_index_holds(vec![IndexedRow::by(
            Persona::Dmitri,
            "bafyreinorepo",
            subject,
            "reproducible-builds",
        )]);
        given_github_serves_the_secret(&world, RepoDisplay::default());

        let page = when_searches(&world, subject);

        assert!(
            !page.shows("reproducible-builds"),
            "{subject} names no readable repo, so nothing may show:\n{}",
            page.text()
        );
        assert!(page.shows(HIDDEN_NOTICE), "{subject}: {}", page.text());
    }
}

/// ADR-016 D3: what `/@{handle}` says instead of the claims it left out.
const PROFILE_HIDDEN_NOTICE: &str =
    "Some claims are hidden because their repos are not public or could not be checked";
/// ADR-016 D3: how such a claim reads to its own author.
const UNNAMED_REPO_CLAIM: &str = "A repo that is not public";

/// GIVEN Priya published one claim about the secret repo and one about
/// tidepool, and GitHub serves the secret repo as `details` says.
fn given_priya_published_about_both(world: &ReviewWorld, details: RepoDisplay) {
    given_github_serves_the_secret(world, details);
    for suggestion in [
        Suggestion::new("priyaraman", SECRET, Philosophy::MemorySafety),
        Suggestion::new("priyaraman", "tidepool", Philosophy::DependencyPinning),
    ] {
        let value = self_attested_claim_value(Persona::Priya.did(), suggestion, 8_000, &[]);
        seed_claim_record(&world.atproto, Persona::Priya.did(), value, None);
    }
}

/// ```gherkin
/// Scenario: A profile hides a claim about a repo that is not public
///   Given Priya published a claim about a private repo and one about
///     a public one
///   When anybody else opens her profile
///   Then her public claim shows, the private name is nowhere, and the
///     page says some claims are hidden, with no name and no count
/// ```
#[test]
fn a_profile_hides_a_claim_about_a_repo_that_is_not_public() {
    let world = ReviewWorld::new();
    given_priya_published_about_both(
        &world,
        RepoDisplay {
            private: true,
            ..RepoDisplay::default()
        },
    );

    let mut reader = world.browser();
    when_opens_profile(&mut reader, Persona::Priya);
    let page = reader.page.clone();

    assert_eq!(page.status, 200, "{}", page.text());
    then_the_name_is_nowhere(&page);
    assert!(
        page.shows("priyaraman/tidepool"),
        "the public claim must still show:\n{}",
        page.text()
    );
    assert!(
        page.shows(PROFILE_HIDDEN_NOTICE),
        "the page must say some claims are hidden:\n{}",
        page.text()
    );
    assert!(
        !page.shows(UNNAMED_REPO_CLAIM),
        "only the author sees a row for it:\n{}",
        page.text()
    );
}

/// ```gherkin
/// Scenario: GitHub answers nothing, so the profile names no repo
///   Given Priya published claims about two repos
///   And GitHub answers nothing
///   When anybody else opens her profile
///   Then neither name shows and the page says some claims are hidden
/// ```
#[test]
fn a_profile_names_no_repo_while_github_answers_nothing() {
    let world = ReviewWorld::new();
    given_priya_published_about_both(&world, RepoDisplay::default());
    world
        .github
        .set_graphql_trouble(Some(openlore_test_support::GraphqlTrouble::Unavailable));

    let mut reader = world.browser();
    when_opens_profile(&mut reader, Persona::Priya);
    let page = reader.page.clone();

    then_the_name_is_nowhere(&page);
    then_no_name_of(&page, "tidepool");
    assert!(page.shows(PROFILE_HIDDEN_NOTICE), "{}", page.text());
}

/// ```gherkin
/// Scenario: The author can still retract a claim nobody may name
///   Given Priya published a claim about a repo that is not public
///   When Priya opens her own profile, signed in
///   Then she sees "A repo that is not public" with the retract link
///   And the repo is named nowhere in the answer, links included
/// ```
#[test]
fn the_author_sees_a_nameless_row_she_can_still_retract() {
    let world = ReviewWorld::new();
    given_priya_published_about_both(
        &world,
        RepoDisplay {
            private: true,
            ..RepoDisplay::default()
        },
    );

    let mut priya = given_signed_in(&world, Persona::Priya);
    when_opens_profile(&mut priya, Persona::Priya);
    let page = priya.page.clone();

    assert_eq!(page.status, 200, "{}", page.text());
    then_the_name_is_nowhere(&page);
    assert!(
        page.shows(UNNAMED_REPO_CLAIM),
        "the author must see the row:\n{}",
        page.text()
    );
    assert!(
        page.html.contains("/retract?claim="),
        "she must still be able to take the claim back:\n{}",
        page.html
    );
    assert!(
        !page.shows(PROFILE_HIDDEN_NOTICE),
        "she sees the row itself, so no notice is needed:\n{}",
        page.text()
    );
}

/// ```gherkin
/// Scenario: An outage hides a held card, and does not drop it
///   Given a visitor opened tidepool's page, so its scan is held
///   And GitHub then answers nothing at all
///   When a visitor opens the page again
///   Then the answer is 503 "GitHub is not answering", naming no repo
///   And the card is still held: once GitHub answers again the page shows
///       it without asking GitHub for a new scan
/// ```
///
/// ADR-016 D8: silence is not evidence. "GitHub says the repo is not
/// public" may drop the card; "GitHub did not answer" may only hide it.
#[test]
fn an_outage_hides_a_held_card_without_dropping_it() {
    let (world, _index) = given_the_index_holds(Vec::new());
    given_github_serves_the_secret(&world, RepoDisplay::default());
    let held = when_opens(&world, "/repo/priyaraman/tidepool");
    assert_eq!(held.status, 200, "{}", held.text());
    let reads_while_held = repo_reads(&world);

    world
        .github
        .set_graphql_trouble(Some(openlore_test_support::GraphqlTrouble::Unavailable));
    let during = when_opens(&world, "/repo/priyaraman/tidepool");

    assert_eq!(during.status, 503, "{}", during.text());
    assert!(
        during.shows(GITHUB_SILENT),
        "the page must say GitHub is not answering:\n{}",
        during.text()
    );
    then_no_name_of(&during, "tidepool");

    // GitHub answers again. No new scan may have run for the details to
    // show, so the card the outage left alone is the only source.
    world.github.set_graphql_trouble(None);
    let after = when_opens(&world, "/repo/priyaraman/tidepool");

    assert_eq!(after.status, 200, "{}", after.text());
    assert!(
        after.shows("priyaraman/tidepool"),
        "the held card must show again:\n{}",
        after.text()
    );
    assert_eq!(
        repo_reads(&world),
        reads_while_held,
        "a held card the outage kept asks GitHub for no new scan"
    );
}

/// ```gherkin
/// Scenario: Countering another person's claim about a private repo
///   Given Dmitri published a claim about a repo GitHub does not serve
///   When anyone opens the counter page for it
///   Then the page is "not found" and names the repo nowhere
/// ```
#[test]
fn a_counter_page_for_a_claim_about_a_hidden_repo_is_not_found() {
    let cid = "bafyreidmitriclaimaboutthesecretrepo000000000000000007";
    let (world, _index) = given_the_index_holds(vec![claim_about(SECRET_SUBJECT, cid)]);
    given_github_serves_the_secret(
        &world,
        RepoDisplay {
            private: true,
            ..RepoDisplay::default()
        },
    );

    let mut browser = world.browser();
    let page = browser
        .open(&format!(
            "/counter?target={cid}&author={}",
            Persona::Dmitri.did()
        ))
        .clone();

    then_the_name_is_nowhere(&page);
}
