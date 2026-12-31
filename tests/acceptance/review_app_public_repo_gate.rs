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

/// ```gherkin
/// Scenario: The search box does not repeat a hidden name when search is down
///   Given the claim index does not answer, or none is configured
///   When someone searches a repo GitHub calls private
///   Then the page says search is unavailable and names the repo nowhere
///   But a public repo stays in the box, so the search can be tried again
/// ```
#[test]
fn a_search_that_cannot_run_names_no_hidden_repo() {
    let (index_down, index) = given_the_index_holds(Vec::new());
    index.go_down();
    for world in [index_down, ReviewWorld::new()] {
        given_github_serves_the_secret(&world, privately());

        let page = when_searches(&world, SECRET_SUBJECT);
        assert_eq!(page.status, 503, "{}", page.text());
        then_the_name_is_nowhere(&page);

        let page = when_searches(&world, PUBLIC_SUBJECT);
        assert_eq!(page.status, 503, "{}", page.text());
        assert!(page.html.contains(PUBLIC_SUBJECT), "{}", page.html);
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
    given_priya_published_about_both_keys(world, details);
}

/// The same, giving back the record key of the secret claim and of the
/// public one — what a counter, a retract or a share link carries.
fn given_priya_published_about_both_keys(
    world: &ReviewWorld,
    details: RepoDisplay,
) -> (String, String) {
    given_github_serves_the_secret(world, details);
    let mut keys = [
        Suggestion::new("priyaraman", SECRET, Philosophy::MemorySafety),
        Suggestion::new("priyaraman", "tidepool", Philosophy::DependencyPinning),
    ]
    .into_iter()
    .map(|suggestion| {
        let value = self_attested_claim_value(Persona::Priya.did(), suggestion, 8_000, &[]);
        seed_claim_record(&world.atproto, Persona::Priya.did(), value, None)
    });
    let secret = keys.next().expect("the secret claim");
    let public = keys.next().expect("the public claim");
    (secret, public)
}

/// GIVEN GitHub serves the secret repo as private, and nothing else.
fn privately() -> RepoDisplay {
    RepoDisplay {
        private: true,
        ..RepoDisplay::default()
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
    // As if the visit's own answer were already 5 minutes old: a held card
    // lives for 15, so the gate must ask again (ADR-016 D1).
    let world = ReviewWorld::with_settings(|settings| {
        settings.extra_env.push((
            "REVIEW_APP_TEST_FAULT".to_string(),
            "gate_holds_nothing".to_string(),
        ));
    });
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

// =============================================================================
// Counter, retract and share (ADR-016 D3, I-PUB-1)
// =============================================================================

/// ```gherkin
/// Scenario: Countering a claim about a hidden repo, at every step
///   Given Priya published a claim about a private repo and one about a
///     public one
///   When Dmitri, signed in, opens the counter form and posts a preview
///     for the private one
///   Then both answers are "not found" and name the repo nowhere
///   And nothing was written to his PDS
///   But the counter form for her public claim still opens
/// ```
#[test]
fn countering_a_claim_about_a_hidden_repo_is_not_found_at_every_step() {
    let world = ReviewWorld::new();
    let (secret, public) = given_priya_published_about_both_keys(&world, privately());

    let mut dmitri = given_signed_in(&world, Persona::Dmitri);
    let csrf = csrf_token(&dmitri);
    let author = Persona::Priya.did().to_string();
    let form = dmitri
        .open(&format!("/counter?target={secret}&author={author}"))
        .clone();

    assert_eq!(form.status, 404, "{}", form.text());
    then_the_name_is_nowhere(&form);

    let preview = dmitri
        .post(
            "/counter/preview",
            &[
                ("csrf", &csrf),
                ("target", &secret),
                ("author", &author),
                ("reason", "The repo does not do that"),
            ],
        )
        .clone();

    assert_eq!(preview.status, 404, "{}", preview.text());
    then_the_name_is_nowhere(&preview);
    assert!(
        claims_in_pds(&world, Persona::Dmitri).is_empty(),
        "no counter-claim may be written for a repo nobody may name"
    );

    // The gate hides, it does not break countering: her public claim opens.
    let allowed = dmitri
        .open(&format!("/counter?target={public}&author={author}"))
        .clone();
    assert_eq!(allowed.status, 200, "{}", allowed.text());
    assert!(
        allowed.shows("priyaraman/tidepool"),
        "a claim about a public repo still counters:\n{}",
        allowed.text()
    );
}

/// ```gherkin
/// Scenario: A counter-claim's reason names a private repo
///   Given Priya published a claim about a public repo
///   When Dmitri writes a reason that links to a private one
///   Then he is told to take the repo out, on a page that does not name it
///   And nothing was written to his PDS
///   But a reason that links to a public repo is previewed
/// ```
#[test]
fn a_counter_reason_that_names_a_hidden_repo_is_refused() {
    let world = ReviewWorld::new();
    let (_secret, public) = given_priya_published_about_both_keys(&world, privately());
    let mut dmitri = given_signed_in(&world, Persona::Dmitri);
    let csrf = csrf_token(&dmitri);
    let author = Persona::Priya.did().to_string();
    let mut previews = |reason: &str| {
        dmitri
            .post(
                "/counter/preview",
                &[
                    ("csrf", &csrf),
                    ("target", &public),
                    ("author", &author),
                    ("reason", reason),
                ],
            )
            .clone()
    };

    let link = SECRET_SUBJECT.replace("github:", "https://github.com/");
    let refused = previews(&format!("The unsafe block is at {link}"));
    assert_eq!(refused.status, 422, "{}", refused.text());
    then_the_name_is_nowhere(&refused);
    assert!(
        refused.shows("Take the repo out of your reason"),
        "{}",
        refused.text()
    );

    let allowed = previews("See https://github.com/priyaraman/tidepool\nIt has no tests");
    assert_eq!(allowed.status, 200, "{}", allowed.text());
    assert!(claims_in_pds(&world, Persona::Dmitri).is_empty());
}

/// ```gherkin
/// Scenario: The author retracts a claim about a repo nobody may name
///   Given Priya published a claim about a repo GitHub calls private
///   When Priya, signed in, opens the retract preview for it and confirms
///   Then both pages name the repo nowhere
///   And the retraction is in her PDS
/// ```
#[test]
fn the_author_retracts_a_claim_about_a_hidden_repo_on_a_nameless_page() {
    let world = ReviewWorld::new();
    let (secret, _public) = given_priya_published_about_both_keys(&world, privately());

    let mut priya = given_signed_in(&world, Persona::Priya);
    let preview = priya.open(&format!("/retract?claim={secret}")).clone();

    assert_eq!(preview.status, 200, "{}", preview.text());
    then_the_name_is_nowhere(&preview);
    assert!(
        preview.shows(UNNAMED_REPO_CLAIM),
        "the page must say which kind of claim this is:\n{}",
        preview.text()
    );

    let before = claims_in_pds(&world, Persona::Priya).len();
    let done = priya.press("Confirm retraction").clone();

    assert_eq!(done.status, 200, "{}", done.text());
    then_the_name_is_nowhere(&done);
    assert_eq!(
        claims_in_pds(&world, Persona::Priya).len(),
        before + 1,
        "she can still take the claim back:\n{}",
        done.text()
    );
}

/// ```gherkin
/// Scenario: A share draft leaves out a claim about a hidden repo
///   Given Priya verified her GitHub account
///   And she published a claim about a private repo and one about a
///     public one
///   When she opens Share on Bluesky…
///   Then the draft quotes her public claim and not the hidden one
///   And the draft, the "not counted" list and every header name the
///     private repo nowhere
/// ```
#[test]
fn a_share_draft_leaves_out_a_claim_about_a_hidden_repo() {
    let world = ReviewWorld::new();
    let mut priya = given_github_verified(&world, Persona::Priya);
    given_priya_published_about_both_keys(&world, privately());

    let page = priya.open("/share").clone();

    assert_eq!(page.status, 200, "{}", page.text());
    then_the_name_is_nowhere(&page);
    assert!(
        page.text().contains("dependency-pinning"),
        "the public claim is still hers to share:\n{}",
        page.text()
    );
    assert!(
        !page.text().contains("memory-safety"),
        "the claim about the private repo must not be quoted:\n{}",
        page.text()
    );
}

/// ```gherkin
/// Scenario: A post naming a repo GitHub does not call public is refused
///   Given Priya verified her GitHub account and published about tidepool
///   When she opens Share on Bluesky…, puts the address of a repo GitHub
///     calls private in the text, and presses Post to Bluesky
///   Then nothing is posted and the answer names the repo nowhere
/// ```
///
/// ADR-016 D3: the text comes back from her own textarea after the
/// preview, so the repo may have turned private in between. The gate
/// answers again before anything reaches a PDS.
#[test]
fn a_post_naming_a_repo_that_is_not_public_is_not_posted() {
    let world = ReviewWorld::new();
    let mut priya = given_github_verified(&world, Persona::Priya);
    given_priya_published_about_both_keys(&world, privately());

    priya.open("/share");
    priya.fill(
        "text",
        &format!("Look at https://github.com/priyaraman/{SECRET} too."),
    );
    let page = priya.press("Post to Bluesky").clone();

    assert_eq!(page.status, 422, "{}", page.text());
    then_the_name_is_nowhere(&page);
    assert!(
        posts_in_pds(&world, Persona::Priya).is_empty(),
        "nothing may be posted:\n{}",
        page.text()
    );
}

// =============================================================================
// The owner's own queue (ADR-016 D3: the gate applies to her too)
// =============================================================================

/// ADR-016 D3: what the queue says instead of the rows it left out.
const QUEUE_HIDDEN_NOTICE: &str =
    "Some suggestions are hidden because their repos are not public or could not be checked";

/// ```gherkin
/// Scenario: The owner's own queue leaves out what she may not be shown
///   Given Priya's scan found suggestions about tidepool and quill-docs
///   And GitHub then calls tidepool private
///   When Priya opens her review queue
///   Then quill-docs still shows, tidepool is named nowhere, and the page
///     says some suggestions are hidden
///   And approving tidepool's suggestion is refused, naming nothing, with
///     nothing written to her PDS
/// ```
#[test]
fn the_queue_leaves_out_a_suggestion_about_a_repo_that_is_not_public() {
    // The gate asks GitHub on every read, so the repo turning private
    // between the scan and the queue is seen at once (ADR-016 D1).
    let world = ReviewWorld::with_settings(|settings| {
        settings.extra_env.push((
            "REVIEW_APP_TEST_FAULT".to_string(),
            "gate_holds_nothing".to_string(),
        ));
    });
    let mut priya = given_pending_suggestions(&world, Persona::Priya);
    world.github.put_repo(
        "priyaraman",
        GithubRepo::owned("tidepool").details(privately()),
    );

    let page = priya.open("/review").clone();

    assert_eq!(page.status, 200, "{}", page.text());
    then_no_name_of(&page, "priyaraman/tidepool");
    assert!(
        page.shows("quill-docs"),
        "her public repos still show:\n{}",
        page.text()
    );
    assert!(
        page.shows(QUEUE_HIDDEN_NOTICE),
        "the page must say some suggestions are hidden:\n{}",
        page.text()
    );

    let csrf = csrf_token(&priya);
    let refused = priya
        .post(
            "/review/approve",
            &[
                ("csrf", &csrf),
                ("subject", "github:priyaraman/tidepool"),
                ("predicate", "embodiesPhilosophy"),
                ("object", "org.openlore.philosophy.memory-safety"),
            ],
        )
        .clone();

    assert_eq!(refused.status, 404, "{}", refused.text());
    then_no_name_of(&refused, "priyaraman/tidepool");
    assert!(
        claims_in_pds(&world, Persona::Priya).is_empty(),
        "nothing may be published about a repo nobody may name"
    );
}

// =============================================================================
// Authoring a claim by hand (ADR-016 D3: the gate answers before anything is
// written, and before any text comes back to the form)
// =============================================================================

/// ADR-016 D3: what the compose form says instead of the text it refuses.
const COMPOSE_HIDDEN_NOTICE: &str = "That repo is not public, or we could not check it.";

/// GIVEN Priya is signed in and her GitHub bio names her DID, so she may
/// sign for her own repos.
fn given_priya_may_sign_for_her_repos(world: &ReviewWorld) -> Browser {
    puts_did_in_bio(world, Persona::Priya);
    given_github_verified(world, Persona::Priya)
}

/// WHEN she composes a claim and presses Preview claim.
fn when_previews_a_claim(browser: &mut Browser, subject: &str, evidence: &str) -> Page {
    browser.open("/claims/new");
    browser
        .fill("subject", subject)
        .fill("object", "org.openlore.philosophy.memory-safety")
        .fill("confidence", "0.75")
        .fill("evidence", evidence)
        .press("Preview claim")
        .clone()
}

/// ```gherkin
/// Scenario: A claim by hand about a repo that is not public is refused
///   Given GitHub serves the repo as private
///   When Priya, signed in, previews a claim about it
///   Then the form comes back naming it nowhere, and nothing is published
///   And the same holds when only an evidence link names it
///   But a claim about her public repo still previews
/// ```
#[test]
fn a_manual_claim_about_a_hidden_repo_is_refused_before_any_write() {
    let world = ReviewWorld::new();
    given_github_serves_the_secret(&world, privately());
    let mut priya = given_priya_may_sign_for_her_repos(&world);

    let by_subject = when_previews_a_claim(&mut priya, SECRET_SUBJECT, "");

    assert_eq!(by_subject.status, 422, "{}", by_subject.text());
    then_the_name_is_nowhere(&by_subject);
    assert!(
        by_subject.shows(COMPOSE_HIDDEN_NOTICE),
        "the form must say why, without a name:\n{}",
        by_subject.text()
    );

    let by_evidence = when_previews_a_claim(
        &mut priya,
        PUBLIC_SUBJECT,
        &format!("https://github.com/priyaraman/{SECRET}"),
    );

    assert_eq!(by_evidence.status, 422, "{}", by_evidence.text());
    then_the_name_is_nowhere(&by_evidence);
    assert!(
        claims_in_pds(&world, Persona::Priya).is_empty(),
        "nothing may be published about a repo nobody may name"
    );

    // The gate hides, it does not break authoring: her public repo previews.
    let allowed = when_previews_a_claim(&mut priya, PUBLIC_SUBJECT, "");
    assert_eq!(allowed.status, 200, "{}", allowed.text());
    assert!(
        allowed.offers("Publish claim"),
        "a claim about a public repo still previews:\n{}",
        allowed.text()
    );
}

/// ```gherkin
/// Scenario: The repo turns private between preview and publish
///   Given Priya previewed a claim about her public repo
///   And GitHub then calls that repo private
///   When she presses Publish claim
///   Then nothing is written to her PDS and the page names the repo nowhere
/// ```
#[test]
fn a_manual_claim_is_not_published_once_the_repo_is_no_longer_public() {
    let world = ReviewWorld::with_settings(|settings| {
        settings.extra_env.push((
            "REVIEW_APP_TEST_FAULT".to_string(),
            "gate_holds_nothing".to_string(),
        ));
    });
    let mut priya = given_priya_may_sign_for_her_repos(&world);
    let preview = when_previews_a_claim(&mut priya, PUBLIC_SUBJECT, "");
    assert!(
        preview.offers("Publish claim"),
        "the preview must open first:\n{}",
        preview.text()
    );

    world.github.put_repo(
        "priyaraman",
        GithubRepo::owned("tidepool").details(privately()),
    );
    let page = priya.press("Publish claim").clone();

    assert_eq!(page.status, 404, "{}", page.text());
    then_no_name_of(&page, "priyaraman/tidepool");
    assert!(
        claims_in_pds(&world, Persona::Priya).is_empty(),
        "nothing may be published about a repo nobody may name:\n{}",
        page.text()
    );
}

// =============================================================================
// Choose repos and imports (ADR-016 D3: the gate applies to the owner too)
// =============================================================================

use review_app::repos_and_accounts::repos::{CARGO, KELP, QUILL_DOCS, STREAMLINE, TIDEPOOL};
use review_app::repos_and_accounts::{
    given_imported, imported_list, listed_repos, rra_world_with_settings, when_imports,
    when_opens_choose_repos, when_saves_choice, when_submits_choice_on_open_page, Account,
    SCAN_REPO_CAP,
};

/// The world of the repos-and-accounts feature, with the gate holding
/// nothing: a repo that turns private is seen on the next read.
fn given_a_world_whose_gate_holds_nothing() -> ReviewWorld {
    rra_world_with_settings(|settings| {
        settings.extra_env.push((
            "REVIEW_APP_TEST_FAULT".to_string(),
            "gate_holds_nothing".to_string(),
        ));
    })
}

/// "N of 10 repos chosen." — the total the choose page prints. It counts
/// what her next scan reads, hidden repos included: a count is not a name.
fn chosen_total(browser: &mut Browser) -> String {
    let text = when_opens_choose_repos(browser).text();
    let marker = format!(" of {SCAN_REPO_CAP} repos chosen");
    let at = text
        .find(&marker)
        .unwrap_or_else(|| panic!("no total line on the choose page:\n{text}"));
    text[..at]
        .split_whitespace()
        .last()
        .unwrap_or_default()
        .to_string()
}

/// ```gherkin
/// Scenario: Choose repos leaves out a repo that is not public
///   Given Priya chose tidepool and quill-docs and added rust-lang/cargo
///   And GitHub then calls tidepool, kelp and rust-lang/cargo private
///   When she opens Choose repos
///   Then only her public repos are named, and the import she may not be
///     shown is a nameless row she can still remove
///   And saving her choice keeps her tick on the hidden repo, and ticks
///     no hidden repo she had not ticked
///   And removing the nameless import names it nowhere and deletes it
/// ```
#[test]
fn choose_repos_hides_what_is_not_public_and_keeps_its_saved_choice() {
    let world = given_a_world_whose_gate_holds_nothing();
    let mut priya = given_github_verified(&world, Persona::Priya);
    given_imported(&mut priya, CARGO);
    when_saves_choice(&mut priya, Account::Priyaraman, &[TIDEPOOL, QUILL_DOCS]);
    assert_eq!(chosen_total(&mut priya), "3", "two repos and one import");

    world
        .github
        .make_private_in_graphql("priyaraman", "tidepool");
    world.github.make_private_in_graphql("priyaraman", "kelp");
    world.github.make_private_in_graphql("rust-lang", "cargo");

    let page = when_opens_choose_repos(&mut priya).clone();

    assert_eq!(page.status, 200, "{}", page.text());
    then_no_name_of(&page, &TIDEPOOL.full());
    then_no_name_of(&page, &KELP.full());
    then_no_name_of(&page, &CARGO.full());
    assert!(
        listed_repos(&page, Account::Priyaraman).contains(&QUILL_DOCS.full()),
        "her public repos still list:\n{}",
        page.text()
    );
    assert!(
        page.offers("Remove"),
        "the import she may not be shown is still hers to remove:\n{}",
        page.text()
    );

    when_submits_choice_on_open_page(&mut priya, Account::Priyaraman, &[QUILL_DOCS]);

    assert_eq!(
        chosen_total(&mut priya),
        "3",
        "her tick on the hidden repo is kept, and the hidden repo she had \
         not ticked is not ticked"
    );

    let remove = priya
        .forms()
        .into_iter()
        .find(|form| {
            form.buttons.iter().any(|(label, _, _)| label == "Remove")
                && form.action.contains("imports/remove")
        })
        .expect("a Remove form for the nameless import");
    let confirm = priya.submit(&remove, Some("Remove")).clone();
    then_no_name_of(&confirm, &CARGO.full());
    let removed = priya.press("Remove").clone();

    then_no_name_of(&removed, &CARGO.full());
    assert!(
        !imported_list(&mut priya).contains(&CARGO.full()),
        "the import is gone"
    );
}

/// ```gherkin
/// Scenario: Adding a repo the gate does not call public is refused
///   Given GitHub does not call tidal-labs/streamline public
///   When Priya adds it
///   Then nothing is listed and the page says it could not be found
/// ```
#[test]
fn adding_a_repo_the_gate_does_not_confirm_is_refused() {
    let world = given_a_world_whose_gate_holds_nothing();
    let mut priya = given_github_verified(&world, Persona::Priya);
    world
        .github
        .make_private_in_graphql("tidal-labs", "streamline");

    let page = when_imports(&mut priya, &STREAMLINE.full()).clone();

    assert_eq!(page.status, 422, "{}", page.text());
    assert!(
        !imported_list(&mut priya).contains(&STREAMLINE.full()),
        "nothing may be added for a repo the gate does not confirm:\n{}",
        page.text()
    );
}
