//! github-public-info-and-profile-card — Slice G2 executable oracle (ADR-093).
//!
//! Driving port: the REAL `openlore-review-app` over HTTP, driven by a JS-less
//! browser. Driven-external doubles: `FakeAtprotoNetwork` and
//! `FakeGithubAccounts` (`openlore-test-support`). Zero `review-store` access
//! and zero PDS writes (`I-BRA-5`).
//!
//! Covers:
//! - Live verified public GitHub card on `GET /@{handle}` for an owner-verified
//!   GitHub account (displaying `@login`, bio, and live-from-GitHub provenance).
//! - Omission of the GitHub card when a profile only holds unverified
//!   third-party claims (never leaks another owner's bio).
//! - Graceful degradation when GitHub is unreachable (HTTP 200 with PDS claims
//!   intact and a neutral unavailable notice instead of a verified card).

#[path = "support/review_app/mod.rs"]
mod review_app;

use review_app::*;

/// ```gherkin
/// Scenario: Public profile renders a live verified GitHub card for an owner-verified account
///   Given Priya published a claim about github:priyaraman/tidepool
///   And github.com/priyaraman's public bio proves Priya's DID
///   When a reader opens /@priyaraman.bsky.social
///   Then HTTP 200 is returned with a live GitHub profile card (class="github-profile-card")
///   And the card shows @priyaraman and Priya's public GitHub bio
///   And the card is labeled as live public GitHub data
/// ```
#[test]
fn public_profile_shows_verified_github_card_for_owner_verified_account() {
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
        reader.page.html.contains(r#"class="github-profile-card""#),
        "WHAT: /@handle did not render a verified github-profile-card.\nHTML:\n{}",
        reader.page.html
    );
    assert!(
        reader
            .page
            .shows(&format!("@{}", Persona::Priya.github_login())),
        "WHAT: github-profile-card did not show Priya's @login.\nPage:\n{}",
        reader.page.text()
    );
    assert!(
        reader.page.shows("GitHub"),
        "WHAT: github-profile-card did not label its live GitHub provenance.\nPage:\n{}",
        reader.page.text()
    );
}

/// ```gherkin
/// Scenario: Unverified third-party claim never renders another owner's GitHub card
///   Given Sam's PDS holds a claim about github:priyaraman/tidepool (owned by Priya)
///   When a reader opens /@samortega.bsky.social
///   Then HTTP 200 is returned with Sam's claim labelled "unverified-by-owner"
///   And no github-profile-card is rendered on Sam's profile
/// ```
#[test]
fn public_profile_omits_github_card_for_unverified_third_party_claim() {
    let world = ReviewWorld::new();
    puts_did_in_bio(&world, Persona::Priya);
    let claim_value = self_attested_claim_value(
        Persona::Sam.did(),
        priya::TIDEPOOL_DEPENDENCY_PINNING,
        5_000,
        &[],
    );
    seed_claim_record(&world.atproto, Persona::Sam.did(), claim_value, None);

    let mut reader = world.browser();
    when_opens_profile(&mut reader, Persona::Sam);

    assert_eq!(reader.page.status, 200);
    assert!(
        reader.page.shows("unverified-by-owner"),
        "WHAT: Sam's claim was not labelled unverified-by-owner.\nPage:\n{}",
        reader.page.text()
    );
    assert!(
        !reader.page.html.contains(r#"class="github-profile-card""#),
        "WHAT: unverified third-party claim leaked a github-profile-card onto Sam's profile.\nHTML:\n{}",
        reader.page.html
    );
}

/// ```gherkin
/// Scenario: GitHub outage degrades the profile card without hiding published PDS claims
///   Given Priya published a claim about github:priyaraman/tidepool
///   And GitHub profile reads are unavailable
///   When a reader opens /@priyaraman.bsky.social
///   Then HTTP 200 is returned with Priya's published claim visible
///   And no verified github-profile-card is rendered
///   And a neutral GitHub-unavailable notice is displayed
/// ```
#[test]
fn public_profile_degrades_github_card_when_github_is_unreachable() {
    let world = ReviewWorld::new();
    let _priya = given_published(
        &world,
        Persona::Priya,
        &[priya::TIDEPOOL_DEPENDENCY_PINNING],
    );

    world
        .github
        .rate_limit_profile_after(Persona::Priya.github_login(), 0);

    let mut reader = world.browser();
    when_opens_profile(&mut reader, Persona::Priya);

    assert_eq!(reader.page.status, 200);
    assert!(
        reader.page.shows("dependency-pinning"),
        "WHAT: GitHub outage hid Priya's published PDS claims.\nPage:\n{}",
        reader.page.text()
    );
    assert!(
        !reader.page.html.contains(r#"class="github-profile-card""#),
        "WHAT: unreachable GitHub rendered a verified github-profile-card.\nHTML:\n{}",
        reader.page.html
    );
    assert!(
        reader
            .page
            .html
            .contains(r#"class="github-profile-unavailable""#),
        "WHAT: unreachable GitHub did not render the neutral github-profile-unavailable notice.\nHTML:\n{}",
        reader.page.html
    );
}

/// ```gherkin
/// Scenario: Public profile CSP allows the verified GitHub avatar image to load
///   Given Priya published a claim about github:priyaraman/tidepool
///   And github.com/priyaraman has avatar_url https://avatars.githubusercontent.com/u/583231?v=4
///   When a reader opens /@priyaraman.bsky.social
///   Then HTTP 200 is returned with the avatar <img> rendered in the GitHub card
///   And the response Content-Security-Policy img-src directive allows https://avatars.githubusercontent.com
/// ```
#[test]
fn public_profile_csp_allows_verified_github_avatar_origin() {
    let world = ReviewWorld::new();
    let _priya = given_published(
        &world,
        Persona::Priya,
        &[priya::TIDEPOOL_DEPENDENCY_PINNING],
    );
    let avatar_url = "https://avatars.githubusercontent.com/u/583231?v=4";
    world.github.set_profile_details(
        Persona::Priya.github_login(),
        Some("Priya Raman"),
        None,
        None,
        None,
        Some(avatar_url),
    );

    let mut reader = world.browser();
    when_opens_profile(&mut reader, Persona::Priya);

    assert_eq!(reader.page.status, 200);
    assert!(
        reader.page.html.contains(&format!(r#"src="{avatar_url}""#)),
        "WHAT: /@handle did not render the verified GitHub avatar <img>.\nHTML:\n{}",
        reader.page.html
    );
    let csp = reader
        .page
        .headers
        .iter()
        .find(|(k, _)| k == "content-security-policy")
        .map(|(_, v)| v.as_str())
        .expect("WHAT: response is missing content-security-policy header");
    let img_src: Vec<&str> = csp
        .split(';')
        .map(str::trim)
        .find_map(|d| d.strip_prefix("img-src"))
        .map(|rest| rest.split_whitespace().collect())
        .unwrap_or_default();
    assert!(
        img_src.contains(&"https://avatars.githubusercontent.com"),
        "WHAT: Content-Security-Policy img-src blocks GitHub avatars.\nCSP: {csp}\nimg-src: {img_src:?}"
    );
    assert!(
        !img_src.contains(&"*") && !img_src.contains(&"https:"),
        "WHAT: img-src widened beyond specific avatar CDNs.\nimg-src: {img_src:?}"
    );
}
