//! owner-only-signing — slice 4 remainder: the review app's share draft
//! quotes only claims whose authority still holds (UC-21, ADR-086 §8).
//!
//! Reconciliation (DISTILL 2026-10-20, `distill/wave-decisions.md` Upstream
//! Issues): the rest of slice 4 already shipped — the publish-time owner
//! check (ADR-089, `review_app_repos_and_accounts_several.rs` AP-1/AP-2/AP-4,
//! `review_app_publish_permit_alone.rs`) and the identity-link prompt
//! (github-did-identity-link slice 3, `review_app_identity_link.rs`). Only the
//! share-draft narrowing is new here.
//!
//! "Attested" in the app (which keeps no CLI check store, C-OOS-4) is the
//! owner tier holding NOW — ruling P-OOS-2 (accepted 2026-10-20, resolves
//! U-OOS-4): the share request re-reads the user's bio and each quoted repo's
//! owner, as publish does (ADR-089 §4), quotes a claim only if that read
//! permits it, and lists a repo whose read fails or no longer holds as
//! "not counted: authority not proven".
//!
//! Driving port: the REAL `openlore-review-app` over HTTP. Fakes:
//! `FakeGithubAccounts`, the ATProto network. Layer 4: example-only.

#[path = "support/review_app/mod.rs"]
mod review_app;

use review_app::repos_and_accounts::repos::*;
use review_app::repos_and_accounts::*;
use review_app::*;

/// SA-1
/// ```gherkin
/// @driving_port @real-io @uc-21 @adr-086-8 @p-oos-2 @s-oos-8 @contract-shape:unbounded-preservation
/// Scenario: Priya's share post names only claims about repos she still owns
///   Given Priya published "tidepool is test-driven" and "kelp pins its dependencies"
///   And she then transferred kelp to tidal-labs
///   When she opens the share preview, which looks again at her bio and at who owns each repo
///   Then the draft names test-driven and not dependency-pinning
///   And the page names kelp nowhere, because GitHub no longer serves a
///     public repo under that name (ADR-016 D3, I-PUB-1)
///   And nothing has been posted
/// ```
#[test]
fn priyas_share_post_names_only_claims_about_repos_she_still_owns() {
    // The gate holds no answer, so the transfer below is seen at the share
    // preview at once instead of after the 5 minutes of ADR-016 D1.
    let world = rra_world_with_settings(|settings| {
        settings.extra_env.push((
            "REVIEW_APP_TEST_FAULT".to_string(),
            "gate_holds_nothing".to_string(),
        ));
    });
    let mut browser = given_owner_verified(&world, Account::Priyaraman);
    given_scanned(&world, &mut browser);
    given_published_one(
        &world,
        &mut browser,
        TIDEPOOL.embodies(Philosophy::TestDriven),
    );
    given_published_one(
        &world,
        &mut browser,
        KELP.embodies(Philosophy::DependencyPinning),
    );
    world
        .github
        .transfer_repo(KELP.owner, KELP.name, KELP_AT_TIDAL_LABS.owner);

    when_opens_share_preview(&mut browser, Persona::Priya);

    let draft = browser
        .forms()
        .iter()
        .flat_map(|f| f.fields.clone())
        .find(|(k, _)| k == "text")
        .map(|(_, v)| v)
        .unwrap_or_else(|| panic!("an editable post text:\n{}", browser.page.text()));
    assert!(draft.contains("test-driven"), "{draft}");
    assert!(!draft.contains("dependency-pinning"), "{draft}");
    let page = browser.page.text();
    // Changed 2026-12-30 for ADR-016 D3 / I-PUB-1. This used to assert the
    // page LISTS kelp's claim as "not counted: authority not proven",
    // naming the repo. After the transfer GitHub serves no public repo
    // under `priyaraman/kelp`, so no page of this app may name it — the
    // claim is left out of the listing instead. What the scenario is about
    // is unchanged and still asserted above: the draft does not quote it.
    assert!(
        !page.contains(&KELP.full()),
        "a name GitHub no longer serves as public may not show:\n{page}"
    );
    assert!(
        posts_in_pds(&world, Persona::Priya).is_empty(),
        "nothing posted"
    );
}
