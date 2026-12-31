//! ui-cli-parity-and-mcp — Slice P3: UI network search (`GET /search`, ADR-009).
//!
//! Driving port: the REAL `openlore-review-app` over HTTP, driven by a JS-less
//! browser. Verifies:
//! 1. Soft degradation when `OPENLORE_INDEXER_URL` is unset or unreachable.
//! 2. Per-author attributed results rendered from a real HTTP XRPC endpoint
//!    (`org.openlore.appview.searchClaims`) with "Counter this claim" links.

#[path = "support/review_app/mod.rs"]
mod review_app;

use std::io::{Read, Write};
use std::net::TcpListener;
use std::thread;

use review_app::claim_index::{FakeIndex, IndexedRow};
use review_app::*;

/// Minimal hermetic HTTP XRPC server answering `org.openlore.appview.searchClaims`.
fn start_xrpc_search_stub(response_json: String) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind stub indexer");
    let addr = listener.local_addr().expect("stub local_addr");
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut stream = stream;
            let mut buf = [0u8; 4096];
            let _ = stream.read(&mut buf);
            let body = response_json.as_bytes();
            let header = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = stream.write_all(header.as_bytes());
            let _ = stream.write_all(body);
        }
    });
    format!("http://{addr}")
}

#[test]
fn search_degrades_softly_when_indexer_is_not_configured() {
    let world = ReviewWorld::new();
    let mut browser = world.browser();

    // Idle form loads HTTP 200.
    browser.open("/search");
    assert_eq!(browser.page.status, 200);
    assert!(browser.page.shows("Search network claims"));

    // Querying without OPENLORE_INDEXER_URL degrades softly (503 + notice).
    browser.open("/search?object=org.openlore.philosophy.test-driven");
    assert_eq!(browser.page.status, 503);
    assert!(
        browser
            .page
            .shows("Network search is temporarily unavailable; live /@handle profiles still work."),
        "WHAT: /search did not show the degraded notice.\nPage:\n{}",
        browser.page.text()
    );
}

#[test]
fn search_renders_attributed_results_from_xrpc_indexer_with_counter_links() {
    let payload = serde_json::json!({
        "results": [
            {
                "author_did": Persona::Priya.did(),
                "cid": "bafyreitestsearchclaim000000000000000000000000000000000001",
                "subject": "github:priyaraman/tidepool",
                "predicate": "embodiesPhilosophy",
                "object": "org.openlore.philosophy.test-driven",
                "confidence": 0.85,
                "composed_at": "2026-10-04T15:02:11Z",
                "verified_against": "did:key:z6Mktest",
                "evidence": ["https://github.com/priyaraman/tidepool"],
                "references": [],
                "provenance": "self-attested"
            }
        ],
        "distinct_author_count": 1,
        "total_claims": 1
    })
    .to_string();
    let indexer_url = start_xrpc_search_stub(payload);

    let world = ReviewWorld::with_settings(|s| {
        s.extra_env
            .push(("OPENLORE_INDEXER_URL".to_string(), indexer_url));
    });
    let mut browser = world.browser();
    browser.open("/search?object=org.openlore.philosophy.test-driven");

    assert_eq!(
        browser.page.status,
        200,
        "WHAT: /search failed against live XRPC stub.\nPage:\n{}",
        browser.page.text()
    );
    assert!(
        browser.page.shows(Persona::Priya.did()),
        "WHAT: /search dropped author DID attribution (I-AV-2).\nPage:\n{}",
        browser.page.text()
    );
    assert!(
        browser.page.shows("tidepool"),
        "WHAT: /search did not show matching repo subject.\nPage:\n{}",
        browser.page.text()
    );
    assert!(
        browser.page.offers("Counter this claim"),
        "WHAT: /search did not offer \"Counter this claim\" on matching claim.\nPage:\n{}",
        browser.page.text()
    );
}

#[test]
fn ui_documents_mcp_usage_on_public_guide_and_signed_in_settings() {
    let world = ReviewWorld::new();

    // Public visitor can discover and read /mcp from landing.
    let mut visitor = world.browser();
    visitor.open("/");
    assert!(visitor.page.offers("Use with MCP"));
    visitor.press("Use with MCP");
    assert_eq!(visitor.page.status, 200);
    assert!(visitor.page.shows("openlore-mcp"));
    assert!(visitor.page.shows("get_profile"));
    assert!(visitor.page.shows("search_claims"));
    assert!(visitor.page.shows("verify_authority"));
    assert!(visitor.page.shows("preview_claim"));
    assert!(visitor.page.shows("preview_counter_claim"));
    assert!(visitor.page.shows("preview_retract_claim"));
    assert!(visitor.page.shows("confirm_plan"));

    // Signed-in user sees their own DID pre-filled in /settings MCP config.
    let mut priya = given_signed_in(&world, Persona::Priya);
    priya.open("/settings");
    assert_eq!(priya.page.status, 200);
    assert!(priya.page.shows(Persona::Priya.did()));
    assert!(priya.page.shows("openlore-mcp"));
    assert!(priya.page.shows("confirm_plan"));
}

#[test]
fn philosophies_page_is_public_and_linked_from_signed_in_left_nav() {
    let world = ReviewWorld::new();

    // Anonymous visitor can browse /philosophies without workspace-nav.
    let mut visitor = world.browser();
    visitor.open("/philosophies");
    assert_eq!(visitor.page.status, 200);
    assert!(visitor.page.shows("Philosophies"));
    assert!(visitor.page.shows("memory-safety"));
    assert!(visitor.page.shows("dependency-pinning"));
    assert!(visitor.page.shows("org.openlore.philosophy.memory-safety"));
    assert!(
        !visitor.page.html.contains(r#"class="workspace-nav""#),
        "anonymous /philosophies should not render signed-in workspace-nav"
    );

    // Signed-in user can reach /philosophies directly from the left nav.
    let mut priya = given_signed_in(&world, Persona::Priya);
    priya.open("/review");
    assert!(priya.page.html.contains(r#"href="/philosophies""#));
    priya.open("/philosophies");
    assert_eq!(priya.page.status, 200);
    assert!(priya.page.html.contains(r#"class="workspace-nav""#));
    assert!(priya
        .page
        .html
        .contains(r#"href="/philosophies" aria-current="page""#));
}

#[test]
fn about_page_is_public_and_linked_from_top_nav() {
    let world = ReviewWorld::new();

    let mut visitor = world.browser();
    visitor.open("/");
    assert!(visitor.page.html.contains(r#"href="/about""#));
    visitor.open("/about");
    assert_eq!(visitor.page.status, 200);
    assert!(visitor.page.shows("About OpenLore"));
    assert!(visitor.page.shows("What OpenLore is"));
    assert!(visitor.page.shows("What it does"));
    assert!(visitor.page.shows("Why it's useful"));
    assert!(!visitor.page.html.contains(r#"class="workspace-nav""#));

    let mut priya = given_signed_in(&world, Persona::Priya);
    priya.open("/review");
    assert!(priya.page.html.contains(r#"href="/about""#));
    priya.open("/about");
    assert_eq!(priya.page.status, 200);
    assert!(priya.page.html.contains(r#"class="workspace-nav""#));
    assert!(priya
        .page
        .html
        .contains(r#"href="/about" aria-current="page""#));
}

// -----------------------------------------------------------------------------
// S0: a person may search a philosophy by its short name (ADR-015 D6, section 6)
// -----------------------------------------------------------------------------

/// The claim every S0 scenario looks for, and the repo it is about.
const TIDEPOOL: &str = "github:priyaraman/tidepool";
const MEMORY_SAFETY: &str = "org.openlore.philosophy.memory-safety";
/// `mem-safety` is a seeded alias of `memory-safety`.
const MEMORY_SAFETY_ALIAS_ID: &str = "org.openlore.philosophy.mem-safety";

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

/// GIVEN Dmitri published that tidepool embodies `philosophy`.
fn claim_that_tidepool_embodies(philosophy: &str) -> IndexedRow {
    IndexedRow(serde_json::json!({
        "author_did": Persona::Dmitri.did(),
        "cid": "bafyreidmitriclaimaboutmemorysafety0000000000000000001",
        "subject": TIDEPOOL,
        "predicate": "embodiesPhilosophy",
        "object": philosophy,
        "confidence": 0.85,
        "composed_at": "2026-10-04T15:02:11Z",
        "verified_against": Persona::Dmitri.did(),
        "evidence": ["https://github.com/priyaraman/tidepool"],
        "references": [],
        "provenance": "self-attested"
    }))
}

/// WHEN someone searches the philosophy dimension for `typed`.
fn when_searches_a_philosophy(world: &ReviewWorld, typed: &str) -> Page {
    let mut reader = world.browser();
    let page = reader.open(&format!("/search?object={typed}")).clone();
    show(&format!("the results for {typed:?}"), &page);
    page
}

/// THEN the page shows Dmitri's claim about tidepool.
fn then_the_claim_shows(page: &Page, typed: &str) {
    assert_eq!(page.status, 200, "searching {typed:?}:\n{}", page.text());
    for shown in ["tidepool", Persona::Dmitri.did()] {
        assert!(
            page.shows(shown),
            "WHAT: searching {typed:?} did not show {shown:?}.\n\
             WHY: a short philosophy name must find the same claims as its full \
             object id (ADR-015 D6).\n\
             HOW: resolve the typed philosophy before searching the index.\n\
             Page:\n{}",
            page.text()
        );
    }
}

/// THEN the index was last asked for exactly `expected`.
fn then_the_index_was_asked_for(index: &FakeIndex, expected: &str, typed: &str) {
    let asked = index.philosophies_asked_for();
    assert_eq!(
        asked.last().map(String::as_str),
        Some(expected),
        "WHAT: typing {typed:?} searched the index for {:?}, not {expected:?}.\n\
         WHY: the app resolves a philosophy name, alias or object id to the one \
         object id claims are stored under (ADR-015 D6).\n\
         HOW: choose the searched value in `review-domain` before the query.\n\
         Every search so far: {asked:?}",
        asked.last()
    );
}

/// The value the search box holds now.
fn the_search_box(page: &Page) -> String {
    html::forms(&page.html)
        .iter()
        .flat_map(|form| form.fields.clone())
        .find(|(name, _)| name == "q")
        .map(|(_, value)| value)
        .unwrap_or_default()
}

/// ```gherkin
/// Scenario: A philosophy's short name finds what its full id finds
///   Given Dmitri published that priyaraman/tidepool embodies memory-safety
///   When a visitor searches for "memory-safety" and for its full object id
///   Then both show his claim, and both asked the index for the full id
/// ```
#[test]
fn a_short_philosophy_name_finds_the_same_claims_as_the_full_object_id() {
    let (world, index) = given_the_index_holds(vec![claim_that_tidepool_embodies(MEMORY_SAFETY)]);

    for typed in [MEMORY_SAFETY, "memory-safety"] {
        let page = when_searches_a_philosophy(&world, typed);

        then_the_claim_shows(&page, typed);
        then_the_index_was_asked_for(&index, MEMORY_SAFETY, typed);
    }
}

/// ```gherkin
/// Scenario Outline: An alias, in any letter case, finds the philosophy
///   Given Dmitri published that tidepool embodies memory-safety
///   When a visitor searches for <typed>
///   Then his claim shows, and the index was asked for memory-safety's object id
/// ```
#[test]
fn an_alias_in_any_letter_case_finds_the_philosophy_it_names() {
    let (world, index) = given_the_index_holds(vec![claim_that_tidepool_embodies(MEMORY_SAFETY)]);

    for typed in ["mem-safety", "MEM-SAFETY", "Memory-Safety", "memory-safe"] {
        let page = when_searches_a_philosophy(&world, typed);

        then_the_claim_shows(&page, typed);
        then_the_index_was_asked_for(&index, MEMORY_SAFETY, typed);
    }
}

/// ```gherkin
/// Scenario: A claim stored under an alias id stays findable
///   Given a claim about tidepool was published under the alias object id
///   When a visitor searches for that full object id
///   Then the claim shows: the id was searched exactly as typed
/// ```
#[test]
fn a_full_object_id_is_searched_exactly_as_typed() {
    let (world, index) =
        given_the_index_holds(vec![claim_that_tidepool_embodies(MEMORY_SAFETY_ALIAS_ID)]);

    let page = when_searches_a_philosophy(&world, MEMORY_SAFETY_ALIAS_ID);

    then_the_claim_shows(&page, MEMORY_SAFETY_ALIAS_ID);
    then_the_index_was_asked_for(&index, MEMORY_SAFETY_ALIAS_ID, MEMORY_SAFETY_ALIAS_ID);
}

/// ```gherkin
/// Scenario: A name no philosophy knows is searched as typed
///   Given the index holds one claim about memory-safety
///   When a visitor searches for "zero-trust-mesh"
///   Then the index was asked for that very word and nothing matched
/// ```
#[test]
fn a_name_no_philosophy_knows_is_searched_as_typed() {
    let (world, index) = given_the_index_holds(vec![claim_that_tidepool_embodies(MEMORY_SAFETY)]);

    let page = when_searches_a_philosophy(&world, "zero-trust-mesh");

    assert_eq!(page.status, 200, "{}", page.text());
    then_the_index_was_asked_for(&index, "zero-trust-mesh", "zero-trust-mesh");
    assert!(
        !page.shows("tidepool"),
        "WHAT: an unknown name matched a claim about another philosophy.\n\
         WHY: no match means the value is searched as typed (ADR-015 D6).\n\
         HOW: leave an unresolved value untouched.\nPage:\n{}",
        page.text()
    );
}

/// ```gherkin
/// Scenario: The search box keeps what the person typed
///   Given Dmitri published that tidepool embodies memory-safety
///   When a visitor searches for "mem-safety"
///   Then the box still reads "mem-safety", not the object id behind it
/// ```
#[test]
fn the_search_box_keeps_what_the_person_typed() {
    let (world, _index) = given_the_index_holds(vec![claim_that_tidepool_embodies(MEMORY_SAFETY)]);

    let page = when_searches_a_philosophy(&world, "mem-safety");

    assert_eq!(
        the_search_box(&page),
        "mem-safety",
        "WHAT: the search box did not keep the typed text.\n\
         WHY: a person reads back what they typed, not the id it resolved to \
         (ADR-015 D6).\n\
         HOW: render the typed value and search the resolved one.\nPage:\n{}",
        page.text()
    );
}

/// ```gherkin
/// Scenario: Only the philosophy dimension resolves a name
///   Given Dmitri published a claim about priyaraman/tidepool
///   When a visitor searches the repo dimension for that repo
///   Then the index was asked for the repo exactly as typed
/// ```
#[test]
fn another_dimension_is_searched_exactly_as_typed() {
    let (world, index) = given_the_index_holds(vec![claim_that_tidepool_embodies(MEMORY_SAFETY)]);

    let mut reader = world.browser();
    let page = reader.open(&format!("/search?subject={TIDEPOOL}")).clone();

    assert_eq!(page.status, 200, "{}", page.text());
    assert!(page.shows("tidepool"), "{}", page.text());
    assert_eq!(
        index
            .asked()
            .last()
            .map(|a| (a.dimension.clone(), a.value.clone())),
        Some(("subject".to_string(), TIDEPOOL.to_string())),
        "WHAT: the repo dimension was not searched as typed.\n\
         WHY: ADR-015 D6 changes the philosophy dimension alone.\n\
         HOW: resolve only the philosophy dimension.\nAsked: {:?}",
        index.asked()
    );
}

// =============================================================================
// The example in the empty box fits what is searched
// =============================================================================

/// What each choice of the Dimension menu searches, and the example the empty
/// box shows for it.
const EXAMPLES: [(&str, &str); 3] = [
    ("object", "org.openlore.philosophy.test-driven"),
    ("subject", "github:owner/repo"),
    ("contributor", "did:plc:ewvi7nxzyoun6zhxrhs64oiz"),
];

/// The example (placeholder) of the search box, as the page was served.
fn the_example_shown(page: &Page) -> String {
    let input = page
        .html
        .split("<input id=\"q\"")
        .nth(1)
        .and_then(|rest| rest.split('>').next())
        .unwrap_or_else(|| panic!("no search box on:\n{}", page.html));
    input
        .split("placeholder=\"")
        .nth(1)
        .and_then(|rest| rest.split('"').next())
        .unwrap_or_default()
        .to_string()
}

/// ```gherkin
/// Scenario Outline: A page opened on a dimension shows that dimension's example
///   When a visitor opens the search page on <dimension> with an empty box
///   Then the box shows an example of <dimension>
/// ```
#[test]
fn the_box_shows_an_example_of_the_dimension_the_page_was_opened_on() {
    let world = ReviewWorld::new();
    let mut reader = world.browser();
    for (dimension, example) in EXAMPLES {
        let page = reader.open(&format!("/search?dim={dimension}&q=")).clone();
        assert_eq!(page.status, 200, "{}", page.text());
        assert_eq!(the_example_shown(&page), example, "{dimension}");
        // What the page's script needs to show another dimension's example.
        for (value, example) in EXAMPLES {
            let option = format!("<option value=\"{value}\" data-example=\"{example}\"");
            assert!(page.html.contains(&option), "{option}\n{}", page.html);
        }
        assert!(page.html.contains("<script src=\"/assets/search.js\">"));
    }
    assert_eq!(reader.open("/assets/search.js").status, 200);
}

/// ```gherkin
/// Scenario: The example follows the menu
///   Given a visitor on the search page
///   When they choose another dimension, and then another, and the first again
///   Then the empty box shows an example of the chosen dimension each time
///   And text they typed stays in the box
/// ```
///
/// Runs the page the app serves, with the scripts the app serves, in real
/// headless Chromium.
#[test]
#[ignore = "requires headless chromium on PATH (run in local-dev)"]
fn the_example_follows_the_menu_and_typed_text_stays() {
    let world = ReviewWorld::new();
    let mut reader = world.browser();
    let mut html = reader.open("/search").html.clone();
    // The page's own scripts, inlined from the app's own answers.
    while let Some(start) = html.find("<script src=\"/assets/") {
        let end = start + html[start..].find("</script>").expect("a closed script") + 9;
        let path = html[start..end]
            .split('"')
            .nth(1)
            .expect("a src")
            .to_string();
        let script = reader.open(&path).clone();
        assert_eq!(script.status, 200, "the page asks for {path}");
        let inlined = if path.ends_with("htmx.js") {
            String::new()
        } else {
            format!("<script>{}</script>", script.html)
        };
        html.replace_range(start..end, &inlined);
    }
    let driver = r#"<pre id="out">PENDING</pre><script>
        var dim = document.getElementById('dim'), q = document.getElementById('q'), seen = [];
        function choose(value) {
          dim.value = value;
          dim.dispatchEvent(new Event('change', { bubbles: true }));
          seen.push(value + '=' + q.placeholder);
        }
        ['subject', 'contributor', 'object'].forEach(choose);
        q.value = 'typed';
        choose('subject');
        seen.push('value=' + q.value);
        document.getElementById('out').textContent = seen.join('\n');
    </script></body>"#;
    let dir = tempfile::tempdir().expect("page dir");
    let file = dir.path().join("search.html");
    std::fs::write(&file, html.replace("</body>", driver)).expect("write page");
    let output = std::process::Command::new("chromium")
        .args(["--headless", "--no-sandbox", "--disable-gpu"])
        .args(["--virtual-time-budget=5000", "--dump-dom"])
        .arg(format!("file://{}", file.display()))
        .output()
        .expect("run chromium");
    let dom = String::from_utf8_lossy(&output.stdout);
    let report = dom
        .split("<pre id=\"out\">")
        .nth(1)
        .and_then(|rest| rest.split("</pre>").next())
        .unwrap_or_else(|| panic!("no report:\n{dom}"));

    assert_eq!(
        report,
        "subject=github:owner/repo\n\
         contributor=did:plc:ewvi7nxzyoun6zhxrhs64oiz\n\
         object=org.openlore.philosophy.test-driven\n\
         subject=github:owner/repo\n\
         value=typed",
        "the example in the box must follow the menu"
    );
}
