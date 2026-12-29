//! public-repo-page, slice R1: executable oracle (ADR-014).
//!
//! Driving port: the REAL `openlore-review-app` over HTTP, `GET
//! /repo/{owner}/{name}`, opened by a signed-out, JS-less browser.
//! Driven-external double: `FakeGithubAccounts`.
//!
//! Not tested here, and who owns it:
//! - the 15-minute cache lifetime, the 256-repo cap and the allowance's
//!   rolling hour: property tests on the pure decisions (crafter, ADR-014 §6);
//!   a restarted app has an empty cache, so the clock seam cannot reach them;
//! - the 15 s limit on each scan step and `HEAD` requests: the crafter's tests
//!   of the handler with a stub `GithubPort`, and of `page_route`;
//! - people and published claims (R2), links to the page (R3).

#[path = "support/review_app/mod.rs"]
mod review_app;

use openlore_test_support::{GithubRepo, RepoDisplay};
use review_app::*;

/// The page's own words (ADR-014 D6, D7).
const INFERRED_HEADING: &str = "Inferred from public signals";
const NOBODY_CLAIMED: &str = "Nobody has claimed these";
const NONE_INFERRED: &str = "No philosophies inferred from public signals";
const SCAN_UNAVAILABLE: &str = "Scan unavailable right now";
const REPO_NOT_FOUND: &str = "Repo not found";
const BUSY: &str = "Busy, try again later";
const GITHUB_SILENT: &str = "GitHub is not answering right now";

/// ADR-014 D5: public scans admitted in one hour, app-wide.
const PUBLIC_REPO_SCANS_PER_HOUR: usize = 100;

const TIDEPOOL: &str = "/repo/priyaraman/tidepool";
const FERRITE: &str = "/repo/dvolkov/ferrite";

fn tidepool() -> GithubRepo {
    GithubRepo::owned("tidepool")
        .language("Rust")
        .stars(120)
        .with_cargo_lock()
}

fn given_tidepool_details(world: &ReviewWorld, details: RepoDisplay) {
    world
        .github
        .put_repo("priyaraman", tidepool().details(details));
}

fn when_opens(world: &ReviewWorld, path: &str) -> Page {
    let mut reader = world.browser();
    let page = reader.open(path).clone();
    show("the public repo page", &page);
    page
}

/// The one section labelled `label` (ADR-014 D9).
fn section<'p>(page: &'p Page, label: &str) -> &'p str {
    let sections: Vec<&str> = html::elements(&page.html, "section")
        .into_iter()
        .filter(|s| {
            let open = &s[..s.find('>').map_or(0, |end| end + 1)];
            html::attr(open, "aria-label").as_deref() == Some(label)
        })
        .collect();
    assert_eq!(
        sections.len(),
        1,
        "the page must hold exactly one section labelled {label:?}:\n{}",
        page.text()
    );
    sections[0]
}

/// The section that holds the inferences.
fn inferred_section(page: &Page) -> &str {
    section(page, INFERRED_HEADING)
}

/// How often GitHub was asked about a repo. The app's own daily token check
/// is not counted, so it cannot disturb a scenario.
fn repo_reads(world: &ReviewWorld) -> usize {
    world
        .github
        .request_paths()
        .iter()
        .filter(|path| path.starts_with("/repos/"))
        .count()
}

fn then_served(page: &Page, status: u16, phrase: &str) {
    assert_eq!(page.status, status, "{}:\n{}", page.url, page.text());
    assert!(
        page.shows(phrase),
        "{} must show {phrase:?}:\n{}",
        page.url,
        page.text()
    );
}

/// ```gherkin
/// Scenario: A signed-out visitor reads what a repo is
///   Given GitHub describes priyaraman/tidepool with a website, topics and a license
///   When a signed-out visitor opens /repo/priyaraman/tidepool
///   Then the page shows those details and links to the repo and its website
/// ```
#[test]
fn a_signed_out_visitor_sees_what_github_says_the_repo_is() {
    let world = ReviewWorld::new();
    let avatar = "https://avatars.githubusercontent.com/u/4210001";
    world
        .github
        .set_profile_details("priyaraman", None, None, None, None, Some(avatar));
    given_tidepool_details(
        &world,
        RepoDisplay {
            description: Some("Tide models <b>for</b> everyone".to_string()),
            homepage: Some("https://tidepool.example/docs".to_string()),
            topics: vec!["oceanography".to_string(), "simulation".to_string()],
            license: Some("MIT".to_string()),
            forks: 17,
            private: false,
        },
    );

    let page = when_opens(&world, TIDEPOOL);

    then_served(&page, 200, "priyaraman/tidepool");
    let details = html::visible_text(section(&page, "Repository details"));
    for detail in [
        "Tide models <b>for</b> everyone",
        "oceanography",
        "simulation",
        "MIT",
        "Rust",
        "120 stars",
        "17 forks",
        "2026-09-01",
    ] {
        assert!(details.contains(detail), "missing {detail:?}:\n{details}");
    }
    assert!(
        !details.contains("T00:00:00Z"),
        "the last push must read as a date:\n{details}"
    );
    let hrefs: Vec<String> = html::links(&page.html).into_iter().map(|l| l.1).collect();
    for wanted in [
        "https://tidepool.example/docs",
        "https://github.com/priyaraman/tidepool",
    ] {
        assert!(
            hrefs.iter().any(|h| h.trim_end_matches('/') == wanted),
            "no link to {wanted}: {hrefs:?}"
        );
    }
    assert!(
        html::opening_tags(&page.html, "img")
            .iter()
            .any(|(_, tag)| html::attr(tag, "src").as_deref() == Some(avatar)),
        "the owner's avatar must show"
    );
}

/// ```gherkin
/// Scenario: A website that is not a web address is not linked
///   Given tidepool's website field holds a javascript: address
///   When a visitor opens its page
///   Then the page shows the repo and nowhere carries that address
/// ```
#[test]
fn a_website_that_is_not_http_is_never_rendered() {
    let world = ReviewWorld::new();
    given_tidepool_details(
        &world,
        RepoDisplay {
            homepage: Some("javascript:alert(1)".to_string()),
            ..RepoDisplay::default()
        },
    );

    let page = when_opens(&world, TIDEPOOL);

    then_served(&page, 200, "priyaraman/tidepool");
    assert!(
        !page.html.contains("javascript:"),
        "an unsafe website address was rendered"
    );
}

/// ```gherkin
/// Scenario: A license GitHub cannot identify is not shown as one
///   Given GitHub reports tidepool's license as NOASSERTION
///   When a visitor opens its page
///   Then the page shows the repo and not that word
/// ```
#[test]
fn an_unidentified_license_is_not_shown() {
    let world = ReviewWorld::new();
    given_tidepool_details(
        &world,
        RepoDisplay {
            license: Some("NOASSERTION".to_string()),
            ..RepoDisplay::default()
        },
    );

    let page = when_opens(&world, TIDEPOOL);

    then_served(&page, 200, "priyaraman/tidepool");
    assert!(!page.shows("NOASSERTION"), "{}", page.text());
}

/// ```gherkin
/// Scenario: Inferences name their evidence and nobody as their author
///   Given priyaraman/tidepool commits a Cargo.lock
///   When a visitor opens its page
///   Then dependency-pinning is inferred, with a link to the Cargo.lock
///   And the section says nobody claimed it and shows no confidence number
/// ```
#[test]
fn inferred_philosophies_show_their_evidence_and_claim_no_author() {
    let world = ReviewWorld::new();

    let page = when_opens(&world, TIDEPOOL);

    assert_eq!(page.status, 200, "{}", page.text());
    let section = inferred_section(&page);
    let text = html::visible_text(section);
    for phrase in [NOBODY_CLAIMED, "dependency-pinning", "memory-safety"] {
        assert!(text.contains(phrase), "missing {phrase:?}:\n{text}");
    }
    assert!(
        html::links(section).iter().any(|(_, href)| href
            .starts_with("https://github.com/priyaraman/tidepool/")
            && href.ends_with("/Cargo.lock")),
        "dependency-pinning must link its evidence:\n{section}"
    );
    let lower = text.to_lowercase();
    for forbidden in ["0.25", "confidence", "did:", "self-attested"] {
        assert!(
            !lower.contains(forbidden),
            "an inference must not look like a claim ({forbidden:?}):\n{text}"
        );
    }
}

/// ```gherkin
/// Scenario: A repo with no matching signal
///   Given priyaraman/estuary has no signal the scanner knows
///   When a visitor opens its page
///   Then the page says no philosophy was inferred
/// ```
#[test]
fn a_repo_without_signals_says_none_were_inferred() {
    let world = ReviewWorld::new();

    let page = when_opens(&world, "/repo/priyaraman/estuary");

    then_served(&page, 200, NONE_INFERRED);
    assert!(!page.shows(SCAN_UNAVAILABLE), "{}", page.text());
}

/// ```gherkin
/// Scenario: A private suggestion never reaches the public page
///   Given Priya's private queue suggests tidepool embodies dependency-pinning
///   And she declined semantic-versioning for it
///   And tidepool no longer shows a public signal for either
///   When a visitor opens tidepool's page
///   Then neither shows, though her queue still holds dependency-pinning
/// ```
#[test]
fn a_private_suggestion_without_a_public_signal_never_shows() {
    let world = ReviewWorld::new();
    let mut priya = given_pending_suggestions(&world, Persona::Priya);
    when_declines(&mut priya, priya::TIDEPOOL_SEMANTIC_VERSIONING);
    world.github.put_repo(
        "priyaraman",
        GithubRepo::owned("tidepool").language("Rust").stars(120),
    );

    let page = when_opens(&world, TIDEPOOL);

    assert_eq!(page.status, 200, "{}", page.text());
    assert!(inferred_section(&page).contains("memory-safety"));
    for private in ["dependency-pinning", "semantic-versioning"] {
        assert!(
            !page.shows(private),
            "the private suggestion {private} leaked onto the public page:\n{}",
            page.text()
        );
    }
    let queue = pending_on_queue(&mut priya);
    assert!(
        queue.contains(&priya::TIDEPOOL_DEPENDENCY_PINNING.phrase()),
        "the scenario needs the suggestion still private in her queue: {queue:?}"
    );
}

/// ```gherkin
/// Scenario: A repo GitHub does not serve
///   When a visitor opens the page of a repo that does not exist
///   Then the answer is 404 "Repo not found"
///   And the answer is not remembered: the next visit asks GitHub again
/// ```
#[test]
fn a_missing_repo_is_not_found() {
    let world = ReviewWorld::new();

    let page = when_opens(&world, "/repo/priyaraman/no-such-repo");

    then_served(&page, 404, REPO_NOT_FOUND);
    let asked = repo_reads(&world);
    let again = when_opens(&world, "/repo/priyaraman/no-such-repo");
    then_served(&again, 404, REPO_NOT_FOUND);
    assert!(
        repo_reads(&world) > asked,
        "\"not found\" must not be cached"
    );
}

/// ```gherkin
/// Scenario: A private repo the server's own token can read
///   Given GitHub serves tidepool to the server's token as a private repo
///   When a visitor opens its page
///   Then the answer is the same 404 as for a missing repo, and tells nothing
/// ```
#[test]
fn a_private_repo_is_not_found_even_when_the_server_can_read_it() {
    let world = ReviewWorld::new();
    given_tidepool_details(
        &world,
        RepoDisplay {
            description: Some("Unannounced product".to_string()),
            private: true,
            ..RepoDisplay::default()
        },
    );

    let page = when_opens(&world, TIDEPOOL);

    then_served(&page, 404, REPO_NOT_FOUND);
    for secret in ["Unannounced product", "dependency-pinning"] {
        assert!(!page.html.contains(secret), "{secret:?} was published");
    }
}

/// ```gherkin
/// Scenario Outline: An address that names no repo asks GitHub nothing
///   When a visitor opens <address>
///   Then the answer is 404 "Repo not found" and GitHub was not asked
/// ```
#[test]
fn an_address_that_names_no_repo_is_not_found_without_asking_github() {
    let world = ReviewWorld::new();
    for address in [
        "/repo/priyaraman",
        "/repo/priyaraman/",
        "/repo/-priyaraman/tidepool",
        "/repo/priyaraman/tide%20pool",
        "/repo/priyaraman/tidepool/issues",
    ] {
        let before = repo_reads(&world);
        let page = when_opens(&world, address);
        then_served(&page, 404, REPO_NOT_FOUND);
        assert_eq!(
            repo_reads(&world),
            before,
            "{address} must not reach GitHub"
        );
    }
}

/// ```gherkin
/// Scenario: A renamed repo shows under its current name
///   Given priyaraman/tidepool was renamed to priyaraman/tidewater
///   When a visitor opens /repo/priyaraman/tidepool
///   Then the page shows priyaraman/tidewater and its inferences
/// ```
#[test]
fn a_renamed_repo_shows_under_its_current_name() {
    let world = ReviewWorld::new();
    world
        .github
        .rename_repo("priyaraman", "tidepool", "tidewater");

    let page = when_opens(&world, TIDEPOOL);

    then_served(&page, 200, "priyaraman/tidewater");
    assert!(inferred_section(&page).contains("dependency-pinning"));
}

/// ```gherkin
/// Scenario: The scan fails after the details were read
///   Given GitHub serves tidepool's details but not its files
///   When a visitor opens its page
///   Then the details show and the inferences are unavailable, not "none"
///   And once GitHub serves the files again, the next visit shows them
/// ```
#[test]
fn a_failed_scan_is_named_and_is_not_remembered() {
    let world = ReviewWorld::new();
    world
        .github
        .set_harvest_unreachable("priyaraman/tidepool", true);

    let failed = when_opens(&world, TIDEPOOL);

    then_served(&failed, 200, SCAN_UNAVAILABLE);
    assert!(failed.shows("priyaraman/tidepool"), "{}", failed.text());
    assert!(!failed.shows(NONE_INFERRED), "{}", failed.text());

    world
        .github
        .set_harvest_unreachable("priyaraman/tidepool", false);
    let recovered = when_opens(&world, TIDEPOOL);
    assert!(!recovered.shows(SCAN_UNAVAILABLE), "{}", recovered.text());
    assert!(inferred_section(&recovered).contains("dependency-pinning"));
}

/// ```gherkin
/// Scenario Outline: GitHub does not answer
///   Given GitHub is <trouble>
///   When a visitor opens tidepool's page
///   Then the answer is 503 with a notice that never says "not found" or "none"
///   And the next visitor reads the same, never that OpenLore is busy
/// ```
#[test]
fn a_github_outage_is_never_shown_as_not_found() {
    type Trouble = fn(&ReviewWorld);
    let troubles: [(&str, Trouble); 2] = [
        ("unreachable", |w| w.github.set_offline(true)),
        ("rate limited", |w| w.github.rate_limit_for(3_600)),
    ];
    for (trouble, begin) in troubles {
        let world = ReviewWorld::new();
        begin(&world);

        for visit in ["first", "second"] {
            let page = when_opens(&world, TIDEPOOL);
            let seen = format!("GitHub {trouble}, {visit} visit:\n{}", page.text());

            assert_eq!(page.status, 503, "{seen}");
            assert!(shows_a_refusal(&page), "the page must say so: {seen}");
            assert!(page.shows(GITHUB_SILENT), "{seen}");
            for wrong in [REPO_NOT_FOUND, NONE_INFERRED, BUSY] {
                assert!(!page.shows(wrong), "{seen}");
            }
        }
    }
}

/// ```gherkin
/// Scenario: A second visit within minutes asks GitHub nothing
///   Given a visitor opened tidepool's page
///   When another visitor opens it, in any letter case
///   Then they see the same inferences and GitHub was not asked again
/// ```
#[test]
fn a_second_visit_is_served_without_asking_github_again() {
    let world = ReviewWorld::new();
    let first = when_opens(&world, TIDEPOOL);
    assert_eq!(first.status, 200, "{}", first.text());
    let asked = repo_reads(&world);

    for path in [TIDEPOOL, "/repo/PriyaRaman/TidePool"] {
        let again = when_opens(&world, path);
        assert_eq!(again.status, 200, "{}", again.text());
        assert!(inferred_section(&again).contains("dependency-pinning"));
    }

    assert_eq!(
        repo_reads(&world),
        asked,
        "a cached page must not ask GitHub"
    );
}

/// ```gherkin
/// Scenario: One view asks GitHub at most 14 times
///   When a visitor opens the page of a renamed repo without a git tree
///   Then GitHub received at least one and at most 14 requests
/// ```
///
/// The costliest view: the fake serves no `/git/trees`, so every scan takes
/// the five file probes, and the rename adds the redirect (ADR-014 D4).
#[test]
fn one_view_asks_github_at_most_fourteen_times() {
    let world = ReviewWorld::new();
    world
        .github
        .rename_repo("priyaraman", "tidepool", "tidewater");
    let before = repo_reads(&world);

    let page = when_opens(&world, TIDEPOOL);

    assert_eq!(page.status, 200, "{}", page.text());
    let asked = repo_reads(&world) - before;
    assert!((1..=14).contains(&asked), "one view asked {asked} times");
}

/// ```gherkin
/// Scenario: Public visits stop at the hourly allowance
///   Given tidepool's page was opened, then 99 other repos were looked up
///   When a visitor opens a repo nobody opened this hour
///   Then the answer is 503 "Busy" and GitHub was not asked
///   And tidepool's page still shows
/// ```
#[test]
fn the_hourly_allowance_stops_new_scans_but_not_cached_pages() {
    let world = ReviewWorld::new();
    let first = when_opens(&world, TIDEPOOL);
    assert_eq!(first.status, 200, "{}", first.text());
    for n in 1..PUBLIC_REPO_SCANS_PER_HOUR {
        let (status, _, _) = world.app.get(&format!("/repo/priyaraman/missing-{n}"));
        assert_eq!(status, 404, "lookup {n} is within the allowance");
    }
    let asked = repo_reads(&world);

    let refused = when_opens(&world, FERRITE);
    let cached = when_opens(&world, TIDEPOOL);

    then_served(&refused, 503, BUSY);
    assert!(!refused.shows(GITHUB_SILENT), "{}", refused.text());
    assert_eq!(cached.status, 200, "{}", cached.text());
    assert!(inferred_section(&cached).contains("dependency-pinning"));
    assert_eq!(
        repo_reads(&world),
        asked,
        "a refused or cached page must not ask GitHub"
    );
}

/// ```gherkin
/// Scenario: Public visits leave the last of GitHub's budget to scans
///   Given GitHub reported 299 requests left, one under the floor, resetting in an hour
///   When a visitor opens a repo not opened before
///   Then the answer is 503 "Busy" and GitHub was not asked
/// ```
#[test]
fn a_low_github_budget_holds_public_scans_back() {
    let world = ReviewWorld::new();
    world.github.set_remaining(299);
    let first = when_opens(&world, TIDEPOOL);
    assert_eq!(first.status, 200, "{}", first.text());
    let asked = repo_reads(&world);

    let refused = when_opens(&world, FERRITE);

    then_served(&refused, 503, BUSY);
    assert_eq!(repo_reads(&world), asked);
}

/// ```gherkin
/// Scenario: A low reading stops counting once GitHub's budget has reset
///   Given GitHub reported 299 requests left, and that budget has since reset
///   When a visitor opens a repo not opened before
///   Then its page shows
/// ```
#[test]
fn a_low_reading_from_before_the_reset_blocks_nobody() {
    let world = ReviewWorld::new();
    world.github.set_remaining(299);
    world.github.set_reset_in(0);
    let first = when_opens(&world, TIDEPOOL);
    assert_eq!(first.status, 200, "{}", first.text());

    let next = when_opens(&world, FERRITE);

    then_served(&next, 200, "dvolkov/ferrite");
    assert!(inferred_section(&next).contains("dependency-pinning"));
}

/// ```gherkin
/// Scenario: A signed-in reader keeps her own menu, and nobody else gets it
///   Given Priya is signed in
///   When she and then a signed-out visitor open tidepool's page
///   Then she is offered "Sign out" and the visitor "Sign in"
/// ```
#[test]
fn a_signed_in_reader_keeps_her_own_menu() {
    let world = ReviewWorld::new();
    let mut priya = given_pending_suggestions(&world, Persona::Priya);

    let hers = priya.open(TIDEPOOL).clone();
    let visitors = when_opens(&world, TIDEPOOL);

    then_served(&hers, 200, INFERRED_HEADING);
    then_served(&visitors, 200, INFERRED_HEADING);
    assert!(hers.shows("Sign out"), "{}", hers.text());
    assert!(!hers.shows("Sign in"), "{}", hers.text());
    assert!(visitors.shows("Sign in"), "{}", visitors.text());
    assert!(!visitors.shows("Sign out"), "{}", visitors.text());
}
