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
