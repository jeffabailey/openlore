//! ui-cli-parity-and-mcp — Slice P4: UI manual claim authoring (`/claims/new`,
//! ADR-008 §3).
//!
//! Verifies:
//! 1. Signed-in ATProto user authors, previews, and publishes a non-github claim
//!    to their PDS.
//! 2. Non-owner attempting to author a claim for someone else's `github:` repo
//!    is refused by the owner-only `SigningPermit` gate; zero PDS writes.
//! 3. GitHub-only session hits 403 Step-Up on `POST /claims/publish`.

#[path = "support/review_app/mod.rs"]
mod review_app;

use review_app::*;

#[test]
fn priya_authors_and_publishes_a_manual_claim_to_her_pds() {
    let world = ReviewWorld::new();
    let mut priya = given_signed_in(&world, Persona::Priya);

    priya.open("/claims/new");
    assert_eq!(priya.page.status, 200);
    assert!(priya.page.shows("not as truth"));

    priya
        .fill("subject", "https://www.rust-lang.org/")
        .fill("object", "org.openlore.philosophy.memory-safety")
        .fill("confidence", "0.90")
        .fill("evidence", "https://www.rust-lang.org/")
        .press("Preview claim");

    assert_eq!(priya.page.status, 200);
    assert!(priya.page.offers("Publish claim"));
    priya.press("Publish claim");

    let claims = claims_in_pds(&world, Persona::Priya);
    assert_eq!(claims.len(), 1);
    assert_eq!(
        claims[0].value.get("subject").and_then(|v| v.as_str()),
        Some("https://www.rust-lang.org/")
    );
    assert_eq!(
        claims[0].value.get("object").and_then(|v| v.as_str()),
        Some("org.openlore.philosophy.memory-safety")
    );
    assert_eq!(
        claims[0].value.get("confidence").and_then(|v| v.as_i64()),
        Some(9_000)
    );
}

#[test]
fn non_owner_cannot_author_a_manual_claim_for_another_persons_github_repo() {
    let world = ReviewWorld::new();
    puts_did_in_bio(&world, Persona::Priya);
    let mut sam = given_signed_in(&world, Persona::Sam);

    sam.open("/claims/new");
    sam.fill("subject", "github:priyaraman/tidepool")
        .fill("object", "org.openlore.philosophy.test-driven")
        .fill("confidence", "0.80")
        .press("Preview claim");

    assert!(
        !sam.page.offers("Publish claim"),
        "WHAT: non-owner Sam reached Publish claim for Priya's GitHub repo.\nPage:\n{}",
        sam.page.text()
    );
    assert!(claims_in_pds(&world, Persona::Sam).is_empty());
}

#[test]
fn github_only_session_hits_403_step_up_on_manual_claim_publish() {
    let world = given_github_can_be_connected(Persona::Sam);
    let mut sam_atproto = given_github_account_connected(&world, Persona::Sam);
    when_signs_out(&mut sam_atproto);

    let mut sam_gh = given_signed_in_with_github(&world, Persona::Sam);
    sam_gh.open("/claims/new");
    sam_gh
        .fill("subject", "https://www.rust-lang.org/")
        .fill("object", "org.openlore.philosophy.memory-safety")
        .fill("confidence", "0.75")
        .press("Preview claim");
    assert!(sam_gh.page.offers("Publish claim"));

    sam_gh.press("Publish claim");
    assert_eq!(sam_gh.page.status, 403);
    assert!(offers_atproto_sign_in(&sam_gh.page));
    assert!(records_in_her_repo(&world, Persona::Sam).is_empty());
}
