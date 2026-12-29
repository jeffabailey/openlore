//! public-repo-page, slices R1 to R3: executable oracle (ADR-014).
//!
//! Driving port: the REAL `openlore-review-app` over HTTP, `GET
//! /repo/{owner}/{name}`, opened by a signed-out, JS-less browser.
//! Driven-external doubles: `FakeGithubAccounts`, and [`FakeIndex`], a claim
//! index speaking `org.openlore.appview.searchClaims` over HTTP.
//!
//! Not tested here, and who owns it:
//! - the 15-minute cache lifetime, the 256-repo cap and the allowance's
//!   rolling hour: property tests on the pure decisions (crafter, ADR-014 §6);
//!   a restarted app has an empty cache, so the clock seam cannot reach them;
//! - the 15 s limit on each scan step and `HEAD` requests: the crafter's tests
//!   of the handler with a stub `GithubPort`, and of `page_route`;
//! - an index that never answers: the crafter's test of the handler with a stub
//!   `IndexQueryPort` (the 15 s limit).

#[path = "support/review_app/mod.rs"]
mod review_app;

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use openlore_test_support::{ContributorList, ContributorRow, GithubRepo, RepoDisplay};
use review_app::*;

/// The page's own words (ADR-014 D6, D7).
const INFERRED_HEADING: &str = "Inferred from public signals";
const NOBODY_CLAIMED: &str = "Nobody has claimed these";
const NONE_INFERRED: &str = "No philosophies inferred from public signals";
const SCAN_UNAVAILABLE: &str = "Scan unavailable right now";
const REPO_NOT_FOUND: &str = "Repo not found";
const BUSY: &str = "Busy, try again later";
const GITHUB_SILENT: &str = "GitHub is not answering right now";
const PEOPLE: &str = "People";
const CLAIMS: &str = "Published claims";
const CLAIMS_UNAVAILABLE: &str = "Published claims are unavailable right now";
const NO_CLAIMS: &str = "No published claims about this repo";
const CONTRIBUTORS_UNAVAILABLE: &str = "Contributors are unavailable right now";
const CONTRIBUTORS_NOT_LISTED: &str = "GitHub does not list contributors for this repo";
const NO_CONTRIBUTORS: &str = "No contributors to show";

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

// -----------------------------------------------------------------------------
// R2: people and published claims
// -----------------------------------------------------------------------------

/// One published claim as the index serves it.
#[derive(Clone)]
struct IndexedRow(serde_json::Value);

impl IndexedRow {
    fn by(author: Persona, cid: &str, subject: &str, philosophy: &str) -> Self {
        Self(serde_json::json!({
            "author_did": author.did(),
            "cid": cid,
            "subject": subject,
            "predicate": "embodiesPhilosophy",
            "object": format!("org.openlore.philosophy.{philosophy}"),
            "confidence": 0.85,
            "composed_at": "2026-10-04T15:02:11Z",
            "verified_against": author.did(),
            "evidence": ["https://github.com/priyaraman/tidepool"],
            "references": [],
            "provenance": "self-attested"
        }))
    }

    /// Signed with the author's OpenLore key: the index then names the author
    /// by a DID URL, `{did}#org.openlore.application`.
    fn app_signed(mut self) -> Self {
        let author = format!(
            "{}#org.openlore.application",
            self.0["author_did"].as_str().expect("an author")
        );
        self.0["author_did"] = author.clone().into();
        self.0["verified_against"] = author.into();
        self.0["provenance"] = "app-signed".into();
        self
    }

    fn predicate(mut self, predicate: &str) -> Self {
        self.0["predicate"] = predicate.into();
        self
    }

    fn confidence(mut self, confidence: f64) -> Self {
        self.0["confidence"] = confidence.into();
        self
    }

    /// This claim names another: `counters` or `retracts`.
    fn that(mut self, ref_type: &str, cid: &str) -> Self {
        self.0["references"] = serde_json::json!([{"ref_type": ref_type, "cid": cid}]);
        self
    }
}

/// A claim index over HTTP. It answers a subject search with the rows whose
/// subject matches exactly, letter case included, as the real index does.
struct FakeIndex {
    url: String,
    /// `None` = the index answers `503`.
    rows: Arc<Mutex<Option<Vec<IndexedRow>>>>,
}

impl FakeIndex {
    fn start(rows: Vec<IndexedRow>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind the fake index");
        let url = format!("http://{}", listener.local_addr().expect("its address"));
        let rows = Arc::new(Mutex::new(Some(rows)));
        let served = Arc::clone(&rows);
        std::thread::spawn(move || {
            for mut stream in listener.incoming().flatten() {
                let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                let asked = read_json_body(&mut stream);
                let (status, body) = match &*served.lock().unwrap() {
                    None => ("503 Service Unavailable", serde_json::json!({})),
                    Some(rows) => ("200 OK", search_answer(rows, &asked)),
                };
                let body = body.to_string();
                let _ = write!(
                    stream,
                    "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
            }
        });
        Self { url, rows }
    }

    fn publish(&self, row: IndexedRow) {
        self.rows
            .lock()
            .unwrap()
            .get_or_insert_with(Vec::new)
            .push(row);
    }

    fn go_down(&self) {
        *self.rows.lock().unwrap() = None;
    }
}

fn search_answer(rows: &[IndexedRow], asked: &serde_json::Value) -> serde_json::Value {
    let results: Vec<&serde_json::Value> = rows
        .iter()
        .map(|row| &row.0)
        .filter(|row| asked["dimension"] == "subject" && row["subject"] == asked["value"])
        .collect();
    let authors: std::collections::BTreeSet<&str> = results
        .iter()
        .filter_map(|row| row["author_did"].as_str())
        .collect();
    serde_json::json!({
        "results": results,
        "distinct_author_count": authors.len(),
        "total_claims": results.len(),
    })
}

/// The JSON body of one HTTP request, or `null` when it carries none.
fn read_json_body(stream: &mut std::net::TcpStream) -> serde_json::Value {
    let mut raw = Vec::new();
    let mut chunk = [0u8; 4096];
    loop {
        let text = String::from_utf8_lossy(&raw).to_string();
        if let Some((head, body)) = text.split_once("\r\n\r\n") {
            let length = head
                .lines()
                .filter_map(|line| line.split_once(':'))
                .find(|(name, _)| name.eq_ignore_ascii_case("content-length"))
                .and_then(|(_, value)| value.trim().parse::<usize>().ok())
                .unwrap_or(0);
            if body.len() >= length {
                return serde_json::from_str(body).unwrap_or(serde_json::Value::Null);
            }
        }
        match stream.read(&mut chunk) {
            Ok(0) | Err(_) => return serde_json::Value::Null,
            Ok(n) => raw.extend_from_slice(&chunk[..n]),
        }
    }
}

const TIDEPOOL_SUBJECT: &str = "github:priyaraman/tidepool";

/// Dmitri's claim that tidepool embodies reproducible-builds.
fn dmitris_claim() -> IndexedRow {
    IndexedRow::by(
        Persona::Dmitri,
        "bafyreidmitriclaim",
        TIDEPOOL_SUBJECT,
        "reproducible-builds",
    )
}

fn given_published(rows: Vec<IndexedRow>) -> (ReviewWorld, FakeIndex) {
    let index = FakeIndex::start(rows);
    let url = index.url.clone();
    let world = ReviewWorld::with_settings(|settings| {
        settings
            .extra_env
            .push(("OPENLORE_INDEXER_URL".to_string(), url));
    });
    (world, index)
}

fn given_contributors(world: &ReviewWorld, list: ContributorList) {
    world
        .github
        .put_repo("priyaraman", tidepool().contributors(list));
}

fn text_of(page: &Page, label: &str) -> String {
    html::visible_text(section(page, label))
}

fn hrefs_in(page: &Page, label: &str) -> Vec<String> {
    html::links(section(page, label))
        .into_iter()
        .map(|(_, href)| href)
        .collect()
}

/// ```gherkin
/// Scenario: The people who write the code, without the bots
///   Given GitHub lists 12 people and two bots who contributed to tidepool
///   When a visitor opens its page
///   Then the 10 people with the most commits show, most first
///   And each links to that person on GitHub, and no bot shows
/// ```
#[test]
fn the_top_ten_human_contributors_show_most_commits_first() {
    let world = ReviewWorld::new();
    let mut rows: Vec<ContributorRow> = (1..=12)
        .map(|n| ContributorRow::user(&format!("coder-{n:02}"), n, n * 10))
        .collect();
    rows.push(ContributorRow::bot("release-helper", 90, 900));
    rows.push(ContributorRow::user("dependabot[bot]", 91, 800));
    given_contributors(&world, ContributorList::Rows(rows));

    let page = when_opens(&world, TIDEPOOL);

    assert_eq!(page.status, 200, "{}", page.text());
    let shown: Vec<String> = hrefs_in(&page, PEOPLE)
        .into_iter()
        .filter(|href| href.starts_with("https://github.com/"))
        .collect();
    let wanted: Vec<String> = (3..=12)
        .rev()
        .map(|n| format!("https://github.com/coder-{n:02}"))
        .collect();
    assert_eq!(shown, wanted);
    let people = text_of(&page, PEOPLE);
    for commits in ["120 commits", "30 commits"] {
        assert!(people.contains(commits), "missing {commits:?}:\n{people}");
    }
    for bot in ["release-helper", "dependabot"] {
        assert!(!people.contains(bot), "{bot} is no person:\n{people}");
    }
}

/// ```gherkin
/// Scenario: A repo only bots have committed to
///   When a visitor opens its page
///   Then the page says there is no contributor to show, not that reading failed
/// ```
#[test]
fn a_repo_with_no_human_contributor_says_so() {
    let world = ReviewWorld::new();
    given_contributors(
        &world,
        ContributorList::Rows(vec![ContributorRow::bot("release-helper", 90, 900)]),
    );

    let page = when_opens(&world, TIDEPOOL);

    assert_eq!(page.status, 200, "{}", page.text());
    let people = text_of(&page, PEOPLE);
    assert!(people.contains(NO_CONTRIBUTORS), "{people}");
    assert!(!people.contains(CONTRIBUTORS_UNAVAILABLE), "{people}");
}

/// ```gherkin
/// Scenario Outline: GitHub will not list who contributes
///   Given GitHub answers that tidepool <has too long a list | is empty>
///   When a visitor opens its page, and another visitor follows
///   Then both read that GitHub does not list them, beside the inferences
///   And the second visit asks GitHub nothing: this answer is remembered
/// ```
#[test]
fn a_contributor_list_github_will_not_serve_is_named_and_remembered() {
    for refusal in [ContributorList::TooLarge, ContributorList::EmptyRepo] {
        let world = ReviewWorld::new();
        given_contributors(&world, refusal.clone());

        let first = when_opens(&world, TIDEPOOL);
        let asked = repo_reads(&world);
        let second = when_opens(&world, TIDEPOOL);

        for page in [&first, &second] {
            assert_eq!(page.status, 200, "{refusal:?}: {}", page.text());
            let people = text_of(page, PEOPLE);
            assert!(
                people.contains(CONTRIBUTORS_NOT_LISTED),
                "{refusal:?}: {people}"
            );
            assert!(inferred_section(page).contains("dependency-pinning"));
        }
        assert_eq!(repo_reads(&world), asked, "{refusal:?} must be cached");
    }
}

/// ```gherkin
/// Scenario: Contributors and claim authors show together, and are not matched
///   Given Dmitri contributed one commit to tidepool on GitHub as dvolkov
///   And he published a claim about it under his DID
///   When a visitor opens its page
///   Then the people include dvolkov and, separately, Dmitri's DID
/// ```
#[test]
fn a_contributor_who_is_also_a_claim_author_shows_as_both() {
    let (world, _index) = given_published(vec![dmitris_claim()]);
    given_contributors(
        &world,
        ContributorList::Rows(vec![ContributorRow::user("dvolkov", 5_310_002, 1)]),
    );

    let page = when_opens(&world, TIDEPOOL);

    assert_eq!(page.status, 200, "{}", page.text());
    let people = hrefs_in(&page, PEOPLE);
    for person in [
        "https://github.com/dvolkov".to_string(),
        format!("/@{}", Persona::Dmitri.did()),
    ] {
        assert!(people.contains(&person), "no {person}: {people:?}");
    }
    let text = text_of(&page, PEOPLE);
    assert!(text.contains("1 commit"), "{text}");
    assert!(!text.contains("1 commits"), "{text}");
}

/// ```gherkin
/// Scenario: Reading the contributors fails for now
///   Given GitHub fails only when asked who contributes to tidepool
///   When a visitor opens its page
///   Then the inferences show and the contributors are unavailable, not "none"
///   And once GitHub answers, the next visit lists them
/// ```
#[test]
fn a_failed_contributor_read_is_named_and_is_not_remembered() {
    let world = ReviewWorld::new();
    given_contributors(&world, ContributorList::ServerError);

    let failed = when_opens(&world, TIDEPOOL);

    assert_eq!(failed.status, 200, "{}", failed.text());
    let people = text_of(&failed, PEOPLE);
    assert!(people.contains(CONTRIBUTORS_UNAVAILABLE), "{people}");
    for wrong in [NO_CONTRIBUTORS, CONTRIBUTORS_NOT_LISTED] {
        assert!(!people.contains(wrong), "{people}");
    }
    assert!(inferred_section(&failed).contains("dependency-pinning"));

    given_contributors(
        &world,
        ContributorList::Rows(vec![ContributorRow::user("coder-01", 1, 10)]),
    );
    let recovered = when_opens(&world, TIDEPOOL);
    let people = text_of(&recovered, PEOPLE);
    assert!(people.contains("coder-01"), "{people}");
}

/// ```gherkin
/// Scenario: Published claims name who made them
///   Given Dmitri claims tidepool embodies reproducible-builds and memory-safety
///   And Aisha counters the first with a claim of her own
///   When a visitor opens tidepool's page
///   Then every claim shows its author, confidence and whether it is a counter
///   And Aisha and Dmitri are each named once among the people, sorted by DID
///   And nothing of it shows as an inference
/// ```
#[test]
fn published_claims_name_their_authors_and_stay_apart_from_inferences() {
    let (world, _index) = given_published(vec![
        dmitris_claim(),
        IndexedRow::by(
            Persona::Dmitri,
            "bafyreidmitrisecond",
            TIDEPOOL_SUBJECT,
            "memory-safety",
        )
        .confidence(0.6),
        IndexedRow::by(
            Persona::Aisha,
            "bafyreiaishacounter",
            TIDEPOOL_SUBJECT,
            "reproducible-builds",
        )
        .confidence(0.3)
        .that("counters", "bafyreidmitriclaim"),
    ]);

    let page = when_opens(&world, TIDEPOOL);

    assert_eq!(page.status, 200, "{}", page.text());
    let claims = section(&page, CLAIMS);
    let cards = html::elements(claims, "article");
    assert_eq!(cards.len(), 3, "one card for each claim:\n{claims}");
    for (author, philosophy, confidence, counters) in [
        (Persona::Dmitri, "reproducible-builds", "0.85", false),
        (Persona::Dmitri, "memory-safety", "0.6", false),
        (Persona::Aisha, "reproducible-builds", "0.3", true),
    ] {
        let author_page = format!("/@{}", author.did());
        assert!(
            cards.iter().any(|card| {
                let text = html::visible_text(card);
                text.contains(philosophy)
                    && text.contains(confidence)
                    && text.contains("counter-claim") == counters
                    && html::links(card)
                        .iter()
                        .any(|(label, href)| *href == author_page && label.contains(author.did()))
            }),
            "no card for {author:?}'s {philosophy} claim:\n{claims}"
        );
    }
    let authors: Vec<String> = hrefs_in(&page, PEOPLE)
        .into_iter()
        .filter(|href| href.starts_with("/@did:"))
        .collect();
    let mut wanted = [Persona::Dmitri, Persona::Aisha].map(|p| format!("/@{}", p.did()));
    wanted.sort();
    assert_eq!(authors, wanted);
    let people = text_of(&page, PEOPLE);
    for philosophy in ["dependency-pinning", "memory-safety", "reproducible-builds"] {
        assert!(!people.contains(philosophy), "{philosophy:?}:\n{people}");
    }
    let inferred = text_of(&page, INFERRED_HEADING);
    for claimed in ["did:", "reproducible-builds", "counter-claim"] {
        assert!(!inferred.contains(claimed), "{claimed:?}:\n{inferred}");
    }
}

/// ```gherkin
/// Scenario: Only the author can withdraw a claim
///   Given Dmitri published two claims about tidepool and withdrew the first
///   And Aisha published a record that says it withdraws his second
///   When a visitor opens tidepool's page
///   Then only his second claim shows, and he is the only claim author
/// ```
#[test]
fn a_claim_its_author_withdrew_does_not_show_and_nobody_else_can_hide_one() {
    let second = "bafyreidmitrisecond";
    let (world, _index) = given_published(vec![
        dmitris_claim(),
        IndexedRow::by(
            Persona::Dmitri,
            "bafyreidmitriwithdraws",
            TIDEPOOL_SUBJECT,
            "reproducible-builds",
        )
        .that("retracts", "bafyreidmitriclaim"),
        IndexedRow::by(Persona::Dmitri, second, TIDEPOOL_SUBJECT, "memory-safety"),
        IndexedRow::by(
            Persona::Aisha,
            "bafyreiaishawithdraws",
            TIDEPOOL_SUBJECT,
            "memory-safety",
        )
        .that("retracts", second),
    ]);

    let page = when_opens(&world, TIDEPOOL);

    assert_eq!(page.status, 200, "{}", page.text());
    let cards = html::elements(section(&page, CLAIMS), "article");
    assert_eq!(cards.len(), 1, "{}", text_of(&page, CLAIMS));
    assert!(cards[0].contains("memory-safety"), "{}", cards[0]);
    assert!(cards[0].contains(Persona::Dmitri.did()), "{}", cards[0]);
    assert!(
        !page.html.contains(Persona::Aisha.did()),
        "a withdrawal record is not a claim:\n{}",
        page.text()
    );
}

/// ```gherkin
/// Scenario: One author is one person, however they signed
///   Given Dmitri published three claims about tidepool, two signed by the app
///   And he withdrew an app-signed one with a record his own repo attests
///   When a visitor opens tidepool's page
///   Then the withdrawn claim does not show
///   And he is named once among the people, by his plain DID
/// ```
#[test]
fn an_author_who_signed_in_two_ways_is_one_person() {
    let (world, _index) = given_published(vec![
        dmitris_claim().app_signed(),
        IndexedRow::by(
            Persona::Dmitri,
            "bafyreidmitriwithdraws",
            TIDEPOOL_SUBJECT,
            "reproducible-builds",
        )
        .that("retracts", "bafyreidmitriclaim"),
        IndexedRow::by(
            Persona::Dmitri,
            "bafyreidmitrisecond",
            TIDEPOOL_SUBJECT,
            "memory-safety",
        )
        .app_signed(),
        IndexedRow::by(
            Persona::Dmitri,
            "bafyreidmitrithird",
            TIDEPOOL_SUBJECT,
            "semantic-versioning",
        ),
    ]);

    let page = when_opens(&world, TIDEPOOL);

    assert_eq!(page.status, 200, "{}", page.text());
    let claims = text_of(&page, CLAIMS);
    assert!(!claims.contains("reproducible-builds"), "{claims}");
    let cards = html::elements(section(&page, CLAIMS), "article");
    assert_eq!(cards.len(), 2, "{claims}");
    let plain = format!("/@{}", Persona::Dmitri.did());
    let authors: Vec<String> = hrefs_in(&page, PEOPLE)
        .into_iter()
        .filter(|href| href.starts_with("/@did:"))
        .collect();
    assert_eq!(authors, [plain]);
    assert!(!page.html.contains("#org.openlore.application"));
}

/// ```gherkin
/// Scenario: An identity link is not a claim about the repo
///   Given the index holds a sameAs record on tidepool by Dmitri
///   When a visitor opens tidepool's page
///   Then the page says nobody published a claim about it
/// ```
#[test]
fn an_identity_link_does_not_show_as_a_claim() {
    let (world, _index) = given_published(vec![dmitris_claim().predicate("sameAs")]);

    let page = when_opens(&world, TIDEPOOL);

    assert_eq!(page.status, 200, "{}", page.text());
    assert!(text_of(&page, CLAIMS).contains(NO_CLAIMS));
    assert!(!page.html.contains(Persona::Dmitri.did()));
}

/// ```gherkin
/// Scenario Outline: The claim index is <trouble>
///   When a visitor opens tidepool's page
///   Then the answer is 200, the claims are unavailable, not "none"
///   And the inferences still show
/// ```
#[test]
fn a_missing_claim_index_costs_the_page_only_its_claims() {
    let (unreachable, index) = given_published(vec![dmitris_claim()]);
    index.go_down();
    let unset = ReviewWorld::new();

    for (trouble, world) in [("unreachable", &unreachable), ("not configured", &unset)] {
        let page = when_opens(world, TIDEPOOL);

        assert_eq!(page.status, 200, "{trouble}: {}", page.text());
        let claims = text_of(&page, CLAIMS);
        assert!(claims.contains(CLAIMS_UNAVAILABLE), "{trouble}: {claims}");
        assert!(!claims.contains(NO_CLAIMS), "{trouble}: {claims}");
        assert!(inferred_section(&page).contains("dependency-pinning"));
    }
}

/// ```gherkin
/// Scenario: A claim the app cannot vouch for is not "no claims"
///   Given the index holds one claim about tidepool, attested in a way the app
///     does not know, so it is withheld
///   When a visitor opens tidepool's page
///   Then the claims are unavailable, not "none"
/// ```
#[test]
fn a_withheld_claim_is_never_shown_as_no_claims() {
    let mut withheld = dmitris_claim();
    withheld.0["provenance"] = "org-signed".into();
    let (world, _index) = given_published(vec![withheld]);

    let page = when_opens(&world, TIDEPOOL);

    assert_eq!(page.status, 200, "{}", page.text());
    let claims = text_of(&page, CLAIMS);
    assert!(claims.contains(CLAIMS_UNAVAILABLE), "{claims}");
    assert!(!claims.contains(NO_CLAIMS), "{claims}");
}

/// ```gherkin
/// Scenario: Without GitHub, nobody knows how the repo's name is written
///   Given Dmitri published a claim about priyaraman/tidepool
///   And GitHub is unreachable
///   When a visitor opens /repo/PriyaRaman/TidePool
///   Then the claims are unavailable, not "none": the index matches exactly
/// ```
#[test]
fn an_unconfirmed_name_without_claims_is_never_shown_as_no_claims() {
    let (world, _index) = given_published(vec![dmitris_claim()]);
    world.github.set_offline(true);

    let page = when_opens(&world, "/repo/PriyaRaman/TidePool");

    then_served(&page, 503, GITHUB_SILENT);
    let claims = text_of(&page, CLAIMS);
    assert!(claims.contains(CLAIMS_UNAVAILABLE), "{claims}");
    assert!(!claims.contains(NO_CLAIMS), "{claims}");
}

/// ```gherkin
/// Scenario: A new claim shows at once on a page GitHub was already asked for
///   Given a visitor opened tidepool's page
///   When Dmitri publishes a claim about it and another visitor opens the page
///   Then his claim shows and GitHub was not asked again
/// ```
#[test]
fn a_new_claim_shows_on_a_cached_page() {
    let (world, index) = given_published(Vec::new());
    let first = when_opens(&world, TIDEPOOL);
    assert!(text_of(&first, CLAIMS).contains(NO_CLAIMS));
    let asked = repo_reads(&world);

    index.publish(dmitris_claim());
    let second = when_opens(&world, TIDEPOOL);

    assert!(text_of(&second, CLAIMS).contains("reproducible-builds"));
    assert_eq!(repo_reads(&world), asked);
}

/// ```gherkin
/// Scenario: A renamed repo shows the claims made under its current name
///   Given priyaraman/tidepool was renamed to priyaraman/tidewater
///   And Dmitri published a claim about priyaraman/tidewater
///   When two visitors in turn open /repo/priyaraman/tidepool
///   Then both read his claim
/// ```
#[test]
fn a_renamed_repo_shows_claims_about_its_current_name() {
    let (world, _index) = given_published(vec![IndexedRow::by(
        Persona::Dmitri,
        "bafyreitidewater",
        "github:priyaraman/tidewater",
        "reproducible-builds",
    )]);
    world
        .github
        .rename_repo("priyaraman", "tidepool", "tidewater");

    for visit in ["first", "cached"] {
        let page = when_opens(&world, TIDEPOOL);
        let claims = text_of(&page, CLAIMS);
        assert!(claims.contains("reproducible-builds"), "{visit}: {claims}");
    }
}

/// ```gherkin
/// Scenario Outline: The claims do not depend on GitHub
///   Given Dmitri published a claim about tidepool
///   And GitHub is <trouble>
///   When a visitor opens tidepool's page
///   Then the answer is 503 with <notice>, and his claim still shows
///   And no part that needs GitHub shows
/// ```
#[test]
fn published_claims_show_while_github_cannot_be_asked() {
    type Trouble = fn(&ReviewWorld);
    let troubles: [(&str, &str, Trouble); 2] = [
        ("unreachable", GITHUB_SILENT, |w| w.github.set_offline(true)),
        ("held back by the floor", BUSY, |w| {
            w.github.set_remaining(299);
            let other = when_opens(w, FERRITE);
            assert_eq!(other.status, 200, "{}", other.text());
        }),
    ];
    for (trouble, notice, begin) in troubles {
        let (world, _index) = given_published(vec![dmitris_claim()]);
        begin(&world);

        let page = when_opens(&world, TIDEPOOL);

        then_served(&page, 503, notice);
        let claims = text_of(&page, CLAIMS);
        assert!(
            claims.contains("reproducible-builds"),
            "{trouble}: {claims}"
        );
        assert!(
            claims.contains(Persona::Dmitri.did()),
            "{trouble}: {claims}"
        );
        for absent in ["Repository details", INFERRED_HEADING, PEOPLE] {
            assert!(
                !page.html.contains(&format!("aria-label=\"{absent}\"")),
                "{trouble}: {absent:?} needs GitHub"
            );
        }
    }
}

/// ```gherkin
/// Scenario: A repo GitHub does not serve shows no claims
///   Given Dmitri published a claim about a repo that is now private
///   When a visitor opens its page
///   Then the answer is 404 and his claim does not show
/// ```
#[test]
fn a_repo_that_is_not_found_shows_no_claims() {
    let (world, _index) = given_published(vec![dmitris_claim()]);
    given_tidepool_details(
        &world,
        RepoDisplay {
            private: true,
            ..RepoDisplay::default()
        },
    );

    let page = when_opens(&world, TIDEPOOL);

    then_served(&page, 404, REPO_NOT_FOUND);
    for told in ["reproducible-builds", Persona::Dmitri.did()] {
        assert!(!page.html.contains(told), "{told:?} was shown");
    }
}

// -----------------------------------------------------------------------------
// R3: ways in
// -----------------------------------------------------------------------------

/// Where the page's one link labelled `label` leads.
fn link_target(page: &Page, label: &str) -> String {
    let targets: Vec<String> = html::links(&page.html)
        .into_iter()
        .filter(|(text, _)| text == label)
        .map(|(_, href)| href)
        .collect();
    assert_eq!(targets.len(), 1, "links labelled {label:?}: {targets:?}");
    targets[0].clone()
}

/// Follow the link labelled with the repo's name; it opens that repo's page,
/// and that page leads on to GitHub.
fn then_the_link_opens_the_repo_page(world: &ReviewWorld, from: &Page, repo: &str) {
    let target = link_target(from, repo);
    assert_eq!(target, format!("/repo/{repo}"));
    let opened = when_opens(world, &target);
    then_served(&opened, 200, repo);
    let on = link_target(&opened, "View on GitHub");
    assert_eq!(on, format!("https://github.com/{repo}"));
}

/// ```gherkin
/// Scenario: From a person's profile to their repo
///   Given Priya published a claim about priyaraman/tidepool, which she owns
///   When a signed-out visitor follows tidepool under "Repos owned"
///   Then tidepool's page opens, and links on to GitHub
/// ```
#[test]
fn an_owned_repo_on_a_profile_opens_its_page() {
    let world = ReviewWorld::new();
    review_app::given_published(
        &world,
        Persona::Priya,
        &[priya::TIDEPOOL_DEPENDENCY_PINNING],
    );
    let profile = when_opens(&world, &format!("/@{}", Persona::Priya.handle()));

    let owned = html::elements(section(&profile, "Profile summary"), "div")
        .into_iter()
        .find(|card| card.contains("Repos owned") && !card.contains("Philosophies surfaced"))
        .expect("the \"Repos owned\" card");
    let hrefs: Vec<String> = html::links(owned).into_iter().map(|l| l.1).collect();

    assert_eq!(hrefs, [TIDEPOOL]);
    let opened = when_opens(&world, &hrefs[0]);
    then_served(&opened, 200, "priyaraman/tidepool");
    assert_eq!(
        link_target(&opened, "View on GitHub"),
        "https://github.com/priyaraman/tidepool"
    );
}

/// ```gherkin
/// Scenario: From a search result to the repo it is about
///   Given Dmitri published a claim about priyaraman/tidepool
///   When a signed-out visitor searches for the repo
///   Then the result's repo opens tidepool's page, which links on to GitHub
/// ```
#[test]
fn a_repo_in_a_search_result_opens_its_page() {
    let (world, _index) = given_published(vec![dmitris_claim()]);

    let results = when_opens(&world, &format!("/search?subject={TIDEPOOL_SUBJECT}"));

    then_served(&results, 200, "priyaraman/tidepool");
    then_the_link_opens_the_repo_page(&world, &results, "priyaraman/tidepool");
}

/// ```gherkin
/// Scenario Outline: A result that is about no repo leads to no repo page
///   Given the index holds a claim about <subject>
///   When a visitor searches for it
///   Then the result shows and nothing links to a repo page
/// ```
#[test]
fn a_search_result_about_no_repo_links_to_no_repo_page() {
    for subject in [
        "github:priyaraman",
        "github:priyaraman/tidepool/issues",
        "github:-priyaraman/tidepool",
        "npm:priyaraman/tidepool",
    ] {
        let (world, _index) = given_published(vec![IndexedRow::by(
            Persona::Dmitri,
            "bafyreinorepo",
            subject,
            "reproducible-builds",
        )]);

        let results = when_opens(&world, &format!("/search?subject={subject}"));

        then_served(&results, 200, "reproducible-builds");
        assert!(
            !html::links(&results.html)
                .iter()
                .any(|(_, href)| href.starts_with("/repo/")),
            "{subject}: {:?}",
            html::links(&results.html)
        );
    }
}
