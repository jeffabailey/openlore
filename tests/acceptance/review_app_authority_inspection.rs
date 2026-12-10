//! ui-cli-parity-and-mcp — Slice P2: UI authority inspection on `/@handle`
//! (ADR-008 §2, GDP-8).
//!
//! Driving port: the REAL `openlore-review-app` over HTTP, driven by a JS-less
//! browser. Driven-external doubles: `FakeAtprotoNetwork` and
//! `FakeGithubAccounts` (`openlore-test-support`). Nothing internal is faked
//! and `/@handle` holds no review-store port.
//!
//! Covers all three closed authority states for `github:` claims:
//! - `owner-verified`: GitHub repo owner proves the claim author's DID.
//! - `unverified-by-owner`: GitHub repo owner does not prove the author's DID;
//!   offers both "Counter this claim" (/counter) and "Connect GitHub to publish
//!   owner-verified claims" (/github) to non-owners.
//! - `indeterminate — GitHub unreachable`: GitHub cannot be read; profile still
//!   renders HTTP 200 with claims visible and never collapses indeterminate into
//!   verified or unverified.

#[path = "support/review_app/mod.rs"]
mod review_app;

use review_app::*;

/// ```gherkin
/// Scenario: Public profile shows owner-verified when GitHub proves the author
///   Given Priya published a claim about github:priyaraman/tidepool
///   And github.com/priyaraman's public bio proves Priya's DID
///   When a reader opens /@priyaraman.bsky.social
///   Then the page returns HTTP 200 and labels the claim "owner-verified"
/// ```
#[test]
fn public_profile_shows_owner_verified_when_github_proves_the_author() {
    let world = ReviewWorld::new();
    let _priya = given_published(
        &world,
        Persona::Priya,
        &[priya::TIDEPOOL_DEPENDENCY_PINNING],
    );

    let mut reader = world.browser();
    when_opens_profile(&mut reader, Persona::Priya);

    assert_eq!(reader.page.status, 200);
    assert!(
        reader.page.shows("owner-verified"),
        "WHAT: /@handle did not label Priya's proven repo claim \"owner-verified\".\nPage:\n{}",
        reader.page.text()
    );
    assert!(
        !reader.page.shows("unverified-by-owner"),
        "WHAT: proven claim was also labelled unverified-by-owner.\nPage:\n{}",
        reader.page.text()
    );
    assert!(
        !reader.page.shows("indeterminate"),
        "WHAT: proven claim was also labelled indeterminate.\nPage:\n{}",
        reader.page.text()
    );
}

/// ```gherkin
/// Scenario: Unverified claim about another person's repo shows unverified-by-owner and next steps
///   Given Sam's PDS holds a claim about github:priyaraman/tidepool (owned by Priya)
///   When Priya opens /@samortega.bsky.social
///   Then the claim is labelled "unverified-by-owner"
///   And the page offers both "Counter this claim" and
///       "Connect GitHub to publish owner-verified claims"
/// ```
#[test]
fn public_profile_shows_unverified_by_owner_and_next_steps_when_proof_is_absent() {
    let world = ReviewWorld::new();
    // Priya's bio proves Priya, NOT Sam; seed a claim authored by Sam about Priya's repo.
    puts_did_in_bio(&world, Persona::Priya);
    let claim_value = self_attested_claim_value(
        Persona::Sam.did(),
        priya::TIDEPOOL_DEPENDENCY_PINNING,
        5_000,
        &[],
    );
    seed_claim_record(&world.atproto, Persona::Sam.did(), claim_value, None);

    let mut priya = given_signed_in(&world, Persona::Priya);
    when_opens_profile(&mut priya, Persona::Sam);

    assert_eq!(priya.page.status, 200);
    assert!(
        priya.page.shows("unverified-by-owner"),
        "WHAT: Sam's claim about Priya's repo was not labelled \"unverified-by-owner\".\nPage:\n{}",
        priya.page.text()
    );
    assert!(
        priya.page.offers("Counter this claim"),
        "WHAT: unverified third-party claim did not offer \"Counter this claim\".\nPage:\n{}",
        priya.page.text()
    );
    assert!(
        priya
            .page
            .offers("Connect GitHub to publish owner-verified claims"),
        "WHAT: unverified third-party claim did not offer \"Connect GitHub to publish owner-verified claims\".\nPage:\n{}",
        priya.page.text()
    );
}

/// ```gherkin
/// Scenario: GitHub outage shows indeterminate without hiding claims (GDP-8)
///   Given Priya published a claim about github:priyaraman/tidepool
///   And GitHub profile reads fail with rate-limit/unavailable
///   When a reader opens /@priyaraman.bsky.social
///   Then the page still returns HTTP 200 with the claim visible
///   And the authority status is "indeterminate — GitHub unreachable"
///   And it is never labelled "owner-verified" or "unverified-by-owner"
/// ```
#[test]
fn public_profile_shows_indeterminate_when_github_is_unavailable_without_hiding_claims() {
    let world = ReviewWorld::new();
    let _priya = given_published(
        &world,
        Persona::Priya,
        &[priya::TIDEPOOL_DEPENDENCY_PINNING],
    );

    // Exhaust GitHub profile reads so authority verification cannot reach GitHub.
    world
        .github
        .rate_limit_profile_after(Persona::Priya.github_login(), 0);

    let mut reader = world.browser();
    when_opens_profile(&mut reader, Persona::Priya);

    assert_eq!(
        reader.page.status, 200,
        "WHAT: GitHub outage broke /@handle instead of degrading to indeterminate."
    );
    assert!(
        reader.page.shows("indeterminate — GitHub unreachable"),
        "WHAT: /@handle did not show \"indeterminate — GitHub unreachable\" during GitHub outage.\nPage:\n{}",
        reader.page.text()
    );
    assert!(
        !reader.page.shows("owner-verified"),
        "WHAT: indeterminate collapsed into owner-verified.\nPage:\n{}",
        reader.page.text()
    );
    assert!(
        !reader.page.shows("unverified-by-owner"),
        "WHAT: indeterminate collapsed into unverified-by-owner.\nPage:\n{}",
        reader.page.text()
    );
}

/// ```gherkin
/// Scenario: Signed-in nav links to public profile showing owned repos and distinct philosophies (ADR-011)
///   Given Priya published an owner-verified claim about github:priyaraman/tidepool
///   When Priya opens /review while signed in
///   Then the top nav links directly to /@priyaraman.bsky.social and the left nav holds user operations
///   And when an anonymous reader opens /@priyaraman.bsky.social
///   Then the public profile displays "Repos owned" with priyaraman/tidepool and "Philosophies surfaced" with dependency-pinning
///   And the anonymous page does not render the signed-in workspace-nav
/// ```
#[test]
fn signed_in_top_and_left_nav_reach_public_profile_with_owned_repos_and_philosophies() {
    let world = ReviewWorld::new();
    let mut priya = given_published(
        &world,
        Persona::Priya,
        &[priya::TIDEPOOL_DEPENDENCY_PINNING],
    );

    priya.open("/review");
    assert_eq!(priya.page.status, 200);
    assert!(
        priya.page.html.contains(r#"class="global-nav""#),
        "WHAT: /review missing top global-nav.\nHTML:\n{}",
        priya.page.html
    );
    assert!(
        priya
            .page
            .html
            .contains(&format!(r#"href="/@{}""#, Persona::Priya.handle())),
        "WHAT: top nav missing link to Priya's public profile.\nHTML:\n{}",
        priya.page.html
    );
    assert!(
        priya.page.html.contains(r#"class="workspace-nav""#),
        "WHAT: /review missing left workspace-nav.\nHTML:\n{}",
        priya.page.html
    );

    let mut reader = world.browser();
    when_opens_profile(&mut reader, Persona::Priya);
    assert_eq!(reader.page.status, 200);
    assert!(
        reader.page.shows("Repos owned"),
        "WHAT: public profile missing \"Repos owned\" summary.\nPage:\n{}",
        reader.page.text()
    );
    assert!(
        reader.page.shows("priyaraman/tidepool"),
        "WHAT: public profile missing owned repo priyaraman/tidepool.\nPage:\n{}",
        reader.page.text()
    );
    assert!(
        reader.page.shows("Philosophies surfaced"),
        "WHAT: public profile missing \"Philosophies surfaced\" summary.\nPage:\n{}",
        reader.page.text()
    );
    assert!(
        reader.page.shows("dependency-pinning"),
        "WHAT: public profile missing surfaced philosophy dependency-pinning.\nPage:\n{}",
        reader.page.text()
    );
    assert!(
        !reader.page.html.contains(r#"class="workspace-nav""#),
        "WHAT: anonymous public profile should not render signed-in workspace-nav.\nHTML:\n{}",
        reader.page.html
    );
}
