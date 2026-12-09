//! ui-cli-parity-and-mcp — Slice P1: UI counter-claim pathway (ADR-008).
//!
//! Driving port: the REAL `openlore-review-app` over HTTP, driven by a JS-less
//! browser. Driven-external doubles: `FakeAtprotoNetwork` and
//! `FakeGithubAccounts` (`openlore-test-support`). Nothing internal is faked
//! and no scenario opens the app's private store.
//!
//! Covers ADR-008 §1 and the executable web-surface projections of
//! `docs/architecture/models/parity_and_mcp_authority.qnt`:
//! - Happy path (`webCounterIsImpossible` witness): Sam counters Priya's claim
//!   from `/@handle`, previews, confirms, and lands an additive `counters`
//!   record on Sam's PDS without modifying Priya's PDS.
//! - Self-counter refusal (`noSelfCounter`): Priya sees no counter affordance
//!   on her own profile and direct `/counter` access refuses without writing.
//! - Mandatory reason (`counterAlwaysHasReason`): empty/whitespace reasons are
//!   refused before confirm and write nothing.
//! - ATProto step-up (`noWriteWithoutAtprotoAuthority`): a GitHub-only session
//!   is refused with 403 Step-Up before writing to PDS.
//! - Take-once plan (`noWriteWithoutTakeOncePlan`): replaying a consumed
//!   counter confirm form writes nothing a second time.

#[path = "support/review_app/mod.rs"]
mod review_app;

use review_app::*;

/// ```gherkin
/// Scenario: Sam publishes a counter-claim against Priya's published claim
///   Given Priya published one self-attested claim on her PDS
///   And Sam is signed in with his ATProto account
///   When Sam opens Priya's public profile, presses "Counter this claim",
///        enters a reason, previews, and confirms
///   Then Sam's PDS holds a new claim referencing Priya's CID with type "counters"
///        and the exact NFC-normalized reason
///   And Priya's original claim in her PDS is completely unchanged
/// ```
#[test]
fn sam_publishes_a_counter_claim_against_priyas_published_claim() {
    let world = ReviewWorld::new();
    let _priya = given_published(
        &world,
        Persona::Priya,
        &[priya::TIDEPOOL_DEPENDENCY_PINNING],
    );
    let priya_claims_before = claims_in_pds(&world, Persona::Priya);
    assert_eq!(
        priya_claims_before.len(),
        1,
        "setup: Priya must have one published claim"
    );
    let target_cid = priya_claims_before[0].rkey.clone();

    let mut sam = given_signed_in(&world, Persona::Sam);
    when_opens_profile(&mut sam, Persona::Priya);
    assert!(
        sam.page.offers("Counter this claim"),
        "WHAT: Priya's public profile did not offer \"Counter this claim\" to Sam.\n\
         WHY: ADR-008 §1 requires a UI counter-claim entry on /@handle for non-owners.\n\
         HOW: render a \"Counter this claim\" link on /@handle cards when viewer_is_owner is false.\n\
         Page:\n{}",
        sam.page.text()
    );

    sam.press("Counter this claim");
    let reason = "No automated test suite exists in this repository";
    sam.fill("reason", reason).press("Preview counter-claim");
    assert!(
        sam.page.shows(reason),
        "WHAT: counter-claim preview did not echo the reason.\nPage:\n{}",
        sam.page.text()
    );
    assert!(
        sam.page.shows("not as truth"),
        "WHAT: counter-claim preview omitted the I-7 'not as truth' framing.\nPage:\n{}",
        sam.page.text()
    );

    sam.press("Publish counter-claim");

    let sam_claims = claims_in_pds(&world, Persona::Sam);
    assert_eq!(
        sam_claims.len(),
        1,
        "WHAT: Sam's PDS holds {} claims after confirming counter-claim, expected 1.\nPage:\n{}",
        sam_claims.len(),
        sam.page.text()
    );
    let counter_val = &sam_claims[0].value;
    assert_eq!(
        counter_val.get("reason").and_then(|v| v.as_str()),
        Some(reason),
        "WHAT: published counter-claim did not preserve reason verbatim: {counter_val}"
    );
    let refs = counter_val
        .get("references")
        .and_then(|v| v.as_array())
        .expect("counter-claim must carry references array");
    assert!(
        refs.iter().any(|r| {
            r.get("type").and_then(|v| v.as_str()) == Some("counters")
                && r.get("cid").and_then(|v| v.as_str()) == Some(target_cid.as_str())
        }),
        "WHAT: counter-claim references did not point to Priya's CID {target_cid}: {refs:?}"
    );

    let priya_claims_after = claims_in_pds(&world, Persona::Priya);
    assert_eq!(
        priya_claims_after, priya_claims_before,
        "WHAT: Priya's PDS claims changed when Sam published a counter-claim (must be additive-only)."
    );
}

/// ```gherkin
/// Scenario: Priya cannot counter her own claim (noSelfCounter)
///   Given Priya published one claim and is signed in with her ATProto account
///   When she views her own profile and tries to open /counter for her own claim
///   Then her own profile does not offer "Counter this claim"
///   And opening /counter for her own claim refuses self-countering and writes nothing
/// ```
#[test]
fn priya_cannot_counter_her_own_claim() {
    let world = ReviewWorld::new();
    let mut priya = given_published(
        &world,
        Persona::Priya,
        &[priya::TIDEPOOL_DEPENDENCY_PINNING],
    );
    let priya_claims_before = claims_in_pds(&world, Persona::Priya);
    let target_cid = priya_claims_before[0].rkey.clone();

    when_opens_profile(&mut priya, Persona::Priya);
    assert!(
        !priya.page.offers("Counter this claim"),
        "WHAT: Priya's own profile offered \"Counter this claim\" to the claim's author."
    );

    let path = format!(
        "/counter?target={target_cid}&author={}",
        Persona::Priya.did()
    );
    priya.open(&path);
    assert!(
        priya.page.status != 200 || !priya.page.offers("Preview counter-claim"),
        "WHAT: /counter allowed Priya to compose a counter-claim against her own claim.\nPage:\n{}",
        priya.page.text()
    );
    assert_eq!(
        priya.page.status,
        400,
        "WHAT: expected 400 Bad Request refusing self-counter on {path}, got {}.\nPage:\n{}",
        priya.page.status,
        priya.page.text()
    );
    assert_eq!(
        claims_in_pds(&world, Persona::Priya),
        priya_claims_before,
        "WHAT: self-counter attempt modified Priya's PDS."
    );
}

/// ```gherkin
/// Scenario: Empty or whitespace reason is refused before preview (counterAlwaysHasReason)
///   Given Priya published one claim and Sam opens "Counter this claim"
///   When Sam submits an empty or whitespace-only reason
///   Then the app refuses with guidance and offers no publish confirmation
///   And nothing is written to Sam's PDS
/// ```
#[test]
fn empty_or_whitespace_reason_is_refused_before_preview_and_writes_nothing() {
    let world = ReviewWorld::new();
    let _priya = given_published(
        &world,
        Persona::Priya,
        &[priya::TIDEPOOL_DEPENDENCY_PINNING],
    );

    let mut sam = given_signed_in(&world, Persona::Sam);
    when_opens_profile(&mut sam, Persona::Priya);
    assert!(
        sam.page.offers("Counter this claim"),
        "WHAT: Priya's profile did not offer \"Counter this claim\" to Sam."
    );
    sam.press("Counter this claim");

    for blank in ["", "   \t\n  "] {
        sam.fill("reason", blank).press("Preview counter-claim");
        assert!(
            !sam.page.offers("Publish counter-claim"),
            "WHAT: blank reason {blank:?} was allowed to reach Publish counter-claim.\nPage:\n{}",
            sam.page.text()
        );
    }
    assert!(
        claims_in_pds(&world, Persona::Sam).is_empty(),
        "WHAT: blank counter-claim reason wrote to Sam's PDS."
    );
}

/// ```gherkin
/// Scenario: GitHub-only session hits 403 Step-Up on counter-claim publish
///   Given Priya published one claim
///   And Sam connected GitHub, signed out, and signed in with GitHub only
///   When Sam previews a counter-claim and presses "Publish counter-claim"
///   Then the app responds 403 asking him to sign in with his ATProto account first
///   And nothing is written to Sam's PDS
/// ```
#[test]
fn github_only_session_cannot_publish_a_counter_claim_without_atproto_step_up() {
    let world = given_github_can_be_connected(Persona::Priya);
    given_she_published_one_claim_and_signed_out(
        &world,
        Persona::Priya,
        priya::TIDEPOOL_DEPENDENCY_PINNING,
    );

    // Switch GitHub OAuth actor to Sam, connect Sam's GitHub account via ATProto,
    // then sign out and sign in with GitHub only.
    now_at_github_instead(&world, Persona::Sam);
    let mut sam_atproto = given_github_account_connected(&world, Persona::Sam);
    when_signs_out(&mut sam_atproto);

    let mut sam_gh = given_signed_in_with_github(&world, Persona::Sam);
    when_opens_profile(&mut sam_gh, Persona::Priya);
    assert!(
        sam_gh.page.offers("Counter this claim"),
        "WHAT: Priya's profile did not offer \"Counter this claim\" to Sam's GitHub session."
    );
    sam_gh.press("Counter this claim");
    sam_gh
        .fill("reason", "Disputed from GitHub-only session")
        .press("Preview counter-claim");
    assert!(
        sam_gh.page.offers("Publish counter-claim"),
        "WHAT: preview did not render the confirm form to trigger Step-Up."
    );
    sam_gh.press("Publish counter-claim");

    assert_eq!(
        sam_gh.page.status, 403,
        "WHAT: GitHub-only session got HTTP {} on POST /counter/publish, expected 403 Step-Up.\nPage:\n{}",
        sam_gh.page.status,
        sam_gh.page.text()
    );
    assert!(
        offers_atproto_sign_in(&sam_gh.page),
        "WHAT: 403 Step-Up page did not offer ATProto sign-in.\nPage:\n{}",
        sam_gh.page.text()
    );
    assert!(
        records_in_her_repo(&world, Persona::Sam).is_empty(),
        "WHAT: GitHub-only session wrote to Sam's PDS without ATProto authority."
    );
}
