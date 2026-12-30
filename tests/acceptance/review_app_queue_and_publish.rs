//! bluesky-claim-review-app — the private queue and approve-to-publish
//! (US-BRA-003, US-BRA-004; walking-skeleton release).
//!
//! Focused scenarios behind WS-3/WS-4: scan outcomes (ownership re-check,
//! empty result, GitHub busy with partial results kept), the exact-record
//! preview (Plan-value pattern: preview == write), and every publish failure
//! (PDS unreachable / erroring / session expired) leaving the suggestion
//! pending with no partial record.
//!
//! Driving port: the REAL `openlore-review-app` over HTTP. Fakes: ATProto
//! network + GitHub. Layer 4: example-only (Mandate 9/11). `#[ignore]`d for
//! one-at-a-time DELIVER.

#[path = "support/review_app/mod.rs"]
mod review_app;

use openlore_test_support::{WritePosture, CLAIM_COLLECTION, POST_COLLECTION};
use review_app::state_delta::{assert_state_delta, Delta};
use review_app::*;

// =============================================================================
// US-BRA-003 — the private suggestion queue
// =============================================================================

/// QP-1
/// ```gherkin
/// @US-BRA-003 @AC-003.2 @BR-3 @contract-shape:pure-function
/// Scenario: Every suggestion card carries its evidence
///   Given Priya has verified github.com/priyaraman
///   When the scan finishes
///   Then each of her 5 cards shows the subject, the philosophy, 0.25 with its "speculative" label,
///        the signal that produced it and at least one evidence link into her repo
///   And her fork of serde produced no card
/// ```
#[test]
fn every_suggestion_card_carries_its_signal_and_evidence() {
    let world = ReviewWorld::new();
    let browser = given_pending_suggestions(&world, Persona::Priya);
    for s in priya::FIRST_SCAN {
        let card =
            html::cards_containing(&browser.page.html, &[&s.repo_path(), s.philosophy.slug()])
                .first()
                .map(|c| c.to_string())
                .unwrap_or_else(|| panic!("a card for {}", s.phrase()));
        let text = html::visible_text(&card);
        assert!(
            text.contains("0.25") && text.contains("speculative"),
            "{}: {text}",
            s.phrase()
        );
        assert!(
            text.contains("Why:"),
            "the producing signal is explained: {text}"
        );
        assert!(
            card.contains(&format!("https://github.com/{}/", s.repo_path())),
            "an evidence link into {}: {card}",
            s.repo_path()
        );
    }
    assert!(
        !browser.page.text().contains("priyaraman/serde"),
        "forks are skipped (BR-3)"
    );
}

/// QP-2
/// ```gherkin
/// @US-BRA-003 @AC-003.1 @I-BRA-4 @error @contract-shape:unbounded-preservation
/// Scenario: Ownership is re-checked right before the first scan
///   Given Priya verified github.com/priyaraman and then removed her DID from the bio
///   When the scan is about to start
///   Then no repo is read and no suggestion is created
///   And she sees that neither her bio nor a Bluesky link proves her DID, and how to verify again
/// ```
#[test]
fn ownership_is_re_checked_right_before_the_first_scan() {
    let world = ReviewWorld::new();
    let mut browser = given_github_verified(&world, Persona::Priya);
    removes_did_from_bio(&world, Persona::Priya);
    let status = when_scan_finishes(&mut browser);
    assert_eq!(status, "ownership_failed");
    assert_eq!(world.github.scrape_reads_of("priyaraman"), 0);
    assert!(browser.page.pending_cards().is_empty());
    let text = browser.page.text();
    assert!(
        text.contains(
            "github.com/priyaraman no longer proves your DID, in neither its bio nor a \
             Bluesky link among its social accounts"
        ) && text.contains("verify"),
        "{text}"
    );
}

/// QP-3
/// ```gherkin
/// @US-BRA-003 @AC-003.6 @edge @contract-shape:unbounded-preservation
/// Scenario: An empty result guides Aisha
///   Given Aisha's GitHub has only forked repos
///   When her scan finishes
///   Then she sees that no suggestions were found and that forks and archived repos are skipped
/// ```
#[test]
fn an_empty_scan_explains_that_forks_and_archived_repos_are_skipped() {
    let world = ReviewWorld::new();
    let mut aisha = given_github_verified(&world, Persona::Aisha);
    assert_eq!(when_scan_finishes(&mut aisha), "completed");
    assert!(aisha.page.pending_cards().is_empty());
    assert!(
        aisha.page.shows("We didn't find suggestions in your owned, public repos. Forks and archived repos are skipped"),
        "{}",
        aisha.page.text()
    );
}

/// QP-4
/// ```gherkin
/// @US-BRA-003 @AC-003.7 @infrastructure-failure @C7a @contract-shape:bounded-change
/// Scenario: When GitHub is busy, partial results are kept and the scan resumes
///   Given Priya has verified github.com/priyaraman
///   And GitHub's remaining request budget is below the app's floor after her first repo
///   When the scan runs
///   Then it stops with "GitHub is busy, resuming at …" and the suggestions found so far are kept
///   And when the budget recovers and she resumes, the rest arrive without duplicates
/// ```
#[test]
fn when_github_is_busy_partial_results_are_kept_and_the_scan_resumes() {
    let world = ReviewWorld::new();
    let mut browser = given_github_verified(&world, Persona::Priya);
    world.github.set_remaining(120);
    let status = when_scan_finishes(&mut browser);
    assert_eq!(status, "rate_limited");
    assert!(
        browser.page.shows("GitHub is busy, resuming at"),
        "{}",
        browser.page.text()
    );
    let partial = browser.page.pending_cards();
    world.github.set_remaining(4_990);
    assert_eq!(when_scan_finishes(&mut browser), "completed");
    let all = browser.page.pending_cards();
    assert_eq!(
        all,
        phrases(&priya::FIRST_SCAN),
        "no duplicates, nothing lost"
    );
    assert!(
        partial.iter().all(|p| all.contains(p)),
        "partial results were kept"
    );
}

/// QP-4b
/// ```gherkin
/// @US-BRA-003 @AC-003.7 @ADR-076 @contract-shape:bounded-change
/// Scenario: A scan paused for GitHub's budget picks up again on its own
///   Given Priya's scan paused because GitHub's budget ran low, resetting in 2 seconds
///   When the budget has recovered by then
///   Then the scan finishes without her pressing anything, with every suggestion once
/// ```
#[test]
fn a_paused_scan_picks_up_again_on_its_own() {
    let world = ReviewWorld::new();
    let mut browser = given_github_verified(&world, Persona::Priya);
    world.github.set_remaining(120);
    world.github.set_reset_in(2);
    assert_eq!(when_scan_finishes(&mut browser), "rate_limited");
    assert!(
        browser.page.shows("picks up again on its own"),
        "{}",
        browser.page.text()
    );
    world.github.set_remaining(4_990);
    assert_eq!(
        then_scan_reaches_on_its_own(&mut browser, "completed", 30),
        "completed"
    );
    assert_eq!(browser.page.pending_cards(), phrases(&priya::FIRST_SCAN));
}

/// QP-4c
/// ```gherkin
/// @US-BRA-003 @AC-003.7 @ADR-076 @contract-shape:bounded-change
/// Scenario: A paused scan whose reset passed while the app was down resumes at startup
///   Given Priya's scan paused because GitHub's budget ran low, resetting in an hour
///   And the app restarts after the reset has passed
///   Then the scan finishes without her pressing anything
/// ```
#[test]
fn a_paused_scan_resumes_when_the_app_comes_back_after_its_reset() {
    let world = ReviewWorld::new();
    let mut browser = given_github_verified(&world, Persona::Priya);
    world.github.set_remaining(120);
    assert_eq!(when_scan_finishes(&mut browser), "rate_limited");
    world.github.set_remaining(4_990);
    let _world = world.restart_app_later(3_700);
    assert_eq!(
        then_scan_reaches_on_its_own(&mut browser, "completed", 30),
        "completed"
    );
    assert_eq!(browser.page.pending_cards(), phrases(&priya::FIRST_SCAN));
}

/// QP-4d
/// ```gherkin
/// @US-BRA-003 @ADR-076 @infrastructure-failure @contract-shape:unbounded-preservation
/// Scenario: GitHub being unreachable interrupts a scan without doubting ownership
///   Given Priya has verified github.com/priyaraman
///   And GitHub cannot be reached when her scan re-checks ownership
///   Then the scan stops as interrupted, and her link stays verified
/// ```
#[test]
fn github_being_unreachable_interrupts_a_scan_without_doubting_ownership() {
    let world = ReviewWorld::new();
    let mut browser = given_github_verified(&world, Persona::Priya);
    world.github.set_offline(true);
    assert_eq!(when_scan_finishes(&mut browser), "interrupted");
    world.github.set_offline(false);
    browser.open("/review");
    assert!(
        browser.page.offers("Resume scan"),
        "the link stays verified, so the scan can resume:\n{}",
        browser.page.text()
    );
}

/// QP-5
/// ```gherkin
/// @US-BRA-003 @AC-003.8 @NFR-BRA-6 @accessibility @contract-shape:pure-function
/// Scenario: Every review page is navigable by keyboard with labelled controls
///   Given Priya has pending suggestions
///   When she opens the start page, the GitHub step, her queue and a preview
///   Then every page has a descriptive title and a language
///   And every input has a label and no action is removed from the keyboard order
///   And the queue documents the A/E/N/J/K triage keys
/// ```
#[test]
fn every_review_page_is_navigable_by_keyboard_with_labelled_controls() {
    let world = ReviewWorld::new();
    let mut browser = given_pending_suggestions(&world, Persona::Priya);
    let mut pages = Vec::new();
    for path in ["/", "/github", "/review"] {
        pages.push(browser.open(path).clone());
    }
    pages.push(when_previews_approval(&mut browser, priya::TIDEPOOL_DEPENDENCY_PINNING).clone());
    for page in &pages {
        let title = html::elements(&page.html, "title")
            .first()
            .map(|t| html::visible_text(t))
            .unwrap_or_default();
        assert!(title.len() > 3, "a descriptive title on {}", page.url);
        assert!(
            page.html.contains("<html lang="),
            "a page language on {}",
            page.url
        );
        for (_, input) in html::opening_tags(&page.html, "input") {
            if html::attr(input, "type").as_deref() == Some("hidden") {
                continue;
            }
            let id = html::attr(input, "id").unwrap_or_default();
            let labelled = html::attr(input, "aria-label").is_some()
                || (!id.is_empty() && page.html.contains(&format!("for=\"{id}\"")));
            assert!(labelled, "an unlabelled input on {}: {input}", page.url);
        }
        assert!(
            !page.html.contains("tabindex=\"-1\""),
            "no action is removed from tab order on {}",
            page.url
        );
    }
    assert!(
        pages[2].html.contains("data-triage-keys"),
        "the queue documents its A/E/N/J/K triage keys"
    );
}

// =============================================================================
// US-BRA-004 — approve into my own PDS
// =============================================================================

/// QP-6
/// ```gherkin
/// @US-BRA-004 @AC-004.1 @AC-004.4 @AC-004.5 @NFR-BRA-7 @I-BRA-3 @contract-shape:unbounded-preservation
/// Scenario: The preview shows exactly what will be written, and writes nothing
///   Given Priya has the pending suggestion "priyaraman/tidepool embodies dependency-pinning"
///   When she presses Approve
///   Then she sees the destination (her repo on her PDS), every field to be written,
///        confidence as 0.25 and as stored 2500, provenance "self-attested", and the words "not as truth"
///   And nothing is written until she confirms
/// ```
#[test]
fn the_preview_shows_exactly_what_will_be_written_and_writes_nothing() {
    let world = ReviewWorld::new();
    let mut browser = given_pending_suggestions(&world, Persona::Priya);
    let before = capture(&world, &mut browser, Persona::Priya);
    when_previews_approval(&mut browser, priya::TIDEPOOL_DEPENDENCY_PINNING);
    let text = browser.page.text();
    for expected in [
        Persona::Priya.did(),
        "github:priyaraman/tidepool",
        "embodiesPhilosophy",
        "org.openlore.philosophy.dependency-pinning",
        // MIGRATED: the lockfile is read from the repo's file list now that
        // ADR-015 D2 asks whether it is at the ROOT, and production links a
        // file it found in that list at `HEAD`. The obligation — the preview
        // shows the evidence URL that will be written, byte for byte — is
        // unchanged; only which read answered is.
        "https://github.com/priyaraman/tidepool/blob/HEAD/Cargo.lock",
        "0.25",
        "2500",
        "self-attested",
        "not as truth",
    ] {
        assert!(
            text.contains(expected),
            "preview shows {expected:?}:\n{text}"
        );
    }
    let after = capture(&world, &mut browser, Persona::Priya);
    assert_state_delta(&before, &after, &universe(), &Delta::new());
}

/// QP-7
/// ```gherkin
/// @US-BRA-004 @AC-004.4 @BR-4 @property @contract-shape:bounded-change
/// Scenario: The published record is the previewed record, field for field
///   Given Priya previewed "priyaraman/tidepool embodies test-driven"
///   When she confirms "Publish to my repo"
///   Then the record in her PDS carries exactly the subject, predicate, object, evidence and confidence the preview showed
///   And no display label is stored
/// ```
#[test]
fn the_published_record_is_the_previewed_record_field_for_field() {
    let world = ReviewWorld::new();
    let mut browser = given_pending_suggestions(&world, Persona::Priya);
    let preview = when_previews_approval(&mut browser, priya::TIDEPOOL_TEST_DRIVEN).text();
    when_confirms_publish(&mut browser);
    let record = then_pds_holds_self_attested_claim(
        &world,
        Persona::Priya,
        &priya::TIDEPOOL_TEST_DRIVEN.subject(),
        Philosophy::TestDriven,
        2500,
    );
    for field in ["subject", "predicate", "object", "composedAt"] {
        let value = record.value[field].as_str().unwrap_or_default().to_string();
        assert!(
            preview.contains(&value),
            "the preview showed the written {field} {value:?}"
        );
    }
    for evidence in record.value["evidence"].as_array().expect("evidence list") {
        assert!(
            preview.contains(evidence.as_str().unwrap_or_default()),
            "evidence {evidence} was previewed"
        );
    }
    let keys: Vec<&String> = record.value.as_object().unwrap().keys().collect();
    for key in &keys {
        assert!(
            [
                "$type",
                "subject",
                "predicate",
                "object",
                "evidence",
                "confidence",
                "author",
                "composedAt",
                "references"
            ]
            .contains(&key.as_str()),
            "only lexicon keys are written; found {key}"
        );
    }
}

/// QP-8
/// ```gherkin
/// @US-BRA-004 @AC-004.5 @AC-004.7 @kpi-bra-1 @contract-shape:bounded-change
/// Scenario: The confirmation names the record and the way back, and the queue moves on
///   Given Priya has 5 pending suggestions
///   When she publishes "priyaraman/quill-docs embodies documentation-first"
///   Then she sees its at:// address and how to retract it
///   And her queue shows the 4 remaining suggestions and 1 published
/// ```
#[test]
fn the_confirmation_names_the_record_and_the_way_back_and_the_queue_moves_on() {
    let world = ReviewWorld::new();
    let mut browser = given_pending_suggestions(&world, Persona::Priya);
    when_previews_approval(&mut browser, priya::QUILL_DOCS_DOCUMENTATION_FIRST);
    let confirmation = when_confirms_publish(&mut browser).text();
    let record = claims_in_pds(&world, Persona::Priya)
        .pop()
        .expect("a record");
    assert!(confirmation.contains(&record.uri()));
    assert!(confirmation.to_lowercase().contains("retract"));
    let remaining = pending_on_queue(&mut browser);
    assert_eq!(remaining.len(), priya::FIRST_SCAN.len() - 1);
    assert!(!remaining.contains(&priya::QUILL_DOCS_DOCUMENTATION_FIRST.phrase()));
    assert!(browser.page.shows("1 published"), "{}", browser.page.text());
}

/// QP-9
/// ```gherkin
/// @US-BRA-004 @AC-004.6 @contract-shape:unbounded-preservation
/// Scenario: Backing out of the preview writes nothing
///   Given Priya is on the preview of a suggestion
///   When she presses Back
///   Then nothing is written and the suggestion is still pending
/// ```
#[test]
fn backing_out_of_the_preview_writes_nothing() {
    let world = ReviewWorld::new();
    let mut browser = given_pending_suggestions(&world, Persona::Priya);
    let before = capture(&world, &mut browser, Persona::Priya);
    when_previews_approval(&mut browser, priya::TIDEPOOL_DEPENDENCY_PINNING);
    browser.press("Back");
    let after = capture(&world, &mut browser, Persona::Priya);
    assert_state_delta(&before, &after, &universe(), &Delta::new());
}

/// QP-10 — parametrised over the ways a publish can fail at the PDS.
/// ```gherkin
/// @US-BRA-004 @AC-004.6 @NFR-BRA-5 @error @infrastructure-failure @C6b @contract-shape:unbounded-preservation
/// Scenario Outline: A failed publish leaves the suggestion pending with no partial record
///   Given Priya's PDS <fails>
///   When she confirms publishing "priyaraman/tidepool embodies dependency-pinning"
///   Then she sees "We couldn't reach your PDS. Nothing was published." (or the matching reason) with a retry
///        (a server error says the claim may have been saved: U-45)
///   And the suggestion is still pending and her repo holds no record
///   Examples: | is unreachable | answers with a server error | has expired her session |
/// ```
#[test]
fn a_failed_publish_leaves_the_suggestion_pending_with_no_partial_record() {
    enum Failure {
        Unreachable,
        ServerError,
        ExpiredSession,
    }
    for failure in [
        Failure::Unreachable,
        Failure::ServerError,
        Failure::ExpiredSession,
    ] {
        let world = ReviewWorld::new();
        let mut browser = given_pending_suggestions(&world, Persona::Priya);
        when_previews_approval(&mut browser, priya::TIDEPOOL_DEPENDENCY_PINNING);
        let expected_message = match failure {
            Failure::Unreachable => {
                world.atproto.set_host_reachable(PdsHost::BSKY, false);
                "We couldn't reach your PDS. Nothing was published."
            }
            Failure::ServerError => {
                world
                    .atproto
                    .set_write_posture(Persona::Priya.did(), WritePosture::ServerError);
                MAY_HAVE_BEEN_SAVED
            }
            Failure::ExpiredSession => {
                world
                    .atproto
                    .set_write_posture(Persona::Priya.did(), WritePosture::ExpiredSession);
                "Sign in again"
            }
        };
        when_confirms_publish(&mut browser);
        assert!(
            browser.page.shows(expected_message),
            "{}",
            browser.page.text()
        );
        assert!(browser.page.offers("Retry") || offers_atproto_sign_in(&browser.page));
        world.atproto.set_host_reachable(PdsHost::BSKY, true);
        assert!(
            claims_in_pds(&world, Persona::Priya).is_empty(),
            "no partial record"
        );
        assert!(
            pending_on_queue(&mut browser).contains(&priya::TIDEPOOL_DEPENDENCY_PINNING.phrase())
        );
    }
}

/// QP-10b (error, infrastructure-failure, table; follow-up NF-1, ruling U-45)
///
/// The link pages' rule (U-42/U-43) holds for every claim write: a 5xx or a
/// lost answer may hide a stored record, so the page says it may have been
/// saved; a 4xx refusal or a host never reached stored nothing, so the page
/// says nothing was published, retracted or posted. The lost answer is the
/// fake's `StoreThenServerError` (stored, then answered 500), as in RA-12.
/// The retry offer is unchanged in every row.
/// ```gherkin
/// @US-BRA-004 @US-BRA-008 @US-BRA-011 @error @infrastructure-failure @u-45 @nf-1 @contract-shape:unbounded-preservation
/// Scenario Outline: A failed claim write says "may have been saved" only when the PDS may have stored it
///   Given Priya is on the <write> preview
///   And her PDS <fails>
///   When she confirms
///   Then she sees <wording>
///   And she can try again
///   Examples:
///     | write   | fails                              | wording                       |
///     | publish | answers a server error             | may have been saved           |
///     | publish | stores it but its answer is lost   | may have been saved           |
///     | publish | refuses the record                 | Nothing was published.        |
///     | publish | cannot be reached                  | Nothing was published.        |
///     | retract | (the same four)                    | ... / Nothing was retracted.  |
///     | share   | (the same four)                    | ... / wasn't published        |
/// ```
#[test]
fn a_failed_claim_write_says_may_have_been_saved_only_when_the_pds_may_have_stored_it() {
    #[derive(Debug, Clone, Copy)]
    enum Write {
        Publish,
        Retract,
        Share,
    }
    #[derive(Debug, Clone, Copy)]
    enum Failure {
        ServerError,
        AnswerLost,
        Refused,
        Unreachable,
    }
    for write in [Write::Publish, Write::Retract, Write::Share] {
        for failure in [
            Failure::ServerError,
            Failure::AnswerLost,
            Failure::Refused,
            Failure::Unreachable,
        ] {
            let row = format!("{write:?} / {failure:?}");
            let world = ReviewWorld::new();
            let (mut browser, confirm, collection, stored_nothing, try_again) = match write {
                Write::Publish => {
                    let mut browser = given_pending_suggestions(&world, Persona::Priya);
                    when_previews_approval(&mut browser, priya::TIDEPOOL_DEPENDENCY_PINNING);
                    (
                        browser,
                        "Publish to my repo",
                        CLAIM_COLLECTION,
                        NOTHING_PUBLISHED,
                        "Retry",
                    )
                }
                Write::Retract => {
                    let mut browser =
                        given_published(&world, Persona::Priya, &[priya::TIDEPOOL_TEST_DRIVEN]);
                    when_opens_retract_preview(
                        &mut browser,
                        Persona::Priya,
                        priya::TIDEPOOL_TEST_DRIVEN,
                    );
                    (
                        browser,
                        "Confirm retraction",
                        CLAIM_COLLECTION,
                        "Nothing was retracted.",
                        "Retry",
                    )
                }
                Write::Share => {
                    let mut browser =
                        given_published(&world, Persona::Priya, &[priya::TIDEPOOL_MEMORY_SAFETY]);
                    when_opens_share_preview(&mut browser, Persona::Priya);
                    (
                        browser,
                        "Post to Bluesky",
                        POST_COLLECTION,
                        "wasn't published",
                        "Post to Bluesky",
                    )
                }
            };
            let may_have_stored = match failure {
                Failure::ServerError => {
                    world
                        .atproto
                        .set_write_posture(Persona::Priya.did(), WritePosture::ServerError);
                    true
                }
                Failure::AnswerLost => {
                    world.atproto.set_write_posture(
                        Persona::Priya.did(),
                        WritePosture::StoreThenServerError,
                    );
                    true
                }
                Failure::Refused => {
                    world.atproto.set_write_posture(
                        Persona::Priya.did(),
                        WritePosture::RefuseCollection(collection.to_string()),
                    );
                    false
                }
                Failure::Unreachable => {
                    world
                        .atproto
                        .set_host_reachable(Persona::Priya.pds_host(), false);
                    false
                }
            };

            browser.press(confirm);

            let page = &browser.page;
            assert_eq!(
                page.shows(MAY_HAVE_BEEN_SAVED),
                may_have_stored,
                "[{row}] \"{MAY_HAVE_BEEN_SAVED}\" exactly when the PDS may have stored it:\n{}",
                page.text()
            );
            assert_eq!(
                page.shows(stored_nothing),
                !may_have_stored,
                "[{row}] \"{stored_nothing}\" exactly when the PDS stored nothing:\n{}",
                page.text()
            );
            assert!(
                page.offers(try_again),
                "[{row}] {try_again:?} is still offered:\n{}",
                page.text()
            );
        }
    }
}

/// QP-11
/// ```gherkin
/// @US-BRA-004 @AC-004.6 @C4a @contract-shape:bounded-change
/// Scenario: Retrying after a failure publishes exactly once
///   Given Priya's publish failed because her PDS was unreachable
///   When her PDS is back and she presses Retry
///   Then her repo holds exactly one record for the suggestion
/// ```
#[test]
fn retrying_after_a_failure_publishes_exactly_once() {
    let world = ReviewWorld::new();
    let mut browser = given_pending_suggestions(&world, Persona::Priya);
    when_previews_approval(&mut browser, priya::TIDEPOOL_DEPENDENCY_PINNING);
    world.atproto.set_host_reachable(PdsHost::BSKY, false);
    when_confirms_publish(&mut browser);
    world.atproto.set_host_reachable(PdsHost::BSKY, true);
    browser.press("Retry");
    then_pds_holds_self_attested_claim(
        &world,
        Persona::Priya,
        &priya::TIDEPOOL_DEPENDENCY_PINNING.subject(),
        Philosophy::DependencyPinning,
        2500,
    );
}

/// QP-12
/// ```gherkin
/// @US-BRA-004 @I-BRA-3 @C4a @adversarial @contract-shape:bounded-change
/// Scenario: Confirming the same preview twice writes one record
///   Given Priya confirmed "priyaraman/tidepool embodies dependency-pinning"
///   When the same confirmation is submitted again (double click, back-and-resubmit)
///   Then her repo still holds exactly one record for it
/// ```
#[test]
fn confirming_the_same_preview_twice_writes_one_record() {
    let world = ReviewWorld::new();
    let mut browser = given_pending_suggestions(&world, Persona::Priya);
    when_previews_approval(&mut browser, priya::TIDEPOOL_DEPENDENCY_PINNING);
    let confirm_form = browser
        .forms()
        .into_iter()
        .find(|f| {
            f.buttons
                .iter()
                .any(|(l, _, _)| html::label_matches(l, "Publish to my repo"))
        })
        .expect("the confirm form");
    when_confirms_publish(&mut browser);
    browser.submit(&confirm_form, Some("Publish to my repo"));
    assert_eq!(claims_in_pds(&world, Persona::Priya).len(), 1);
}

/// QP-13
/// ```gherkin
/// @US-BRA-004 @I-BRA-3 @adversarial @C6b @contract-shape:unbounded-preservation
/// Scenario: A confirmation for something never previewed is refused
///   Given Priya is signed in with pending suggestions
///   When a confirmation arrives for a record she never previewed
///   Then it is refused and nothing is written
/// ```
#[test]
fn a_confirmation_for_something_never_previewed_is_refused() {
    let world = ReviewWorld::new();
    let mut browser = given_pending_suggestions(&world, Persona::Priya);
    let token = csrf_token(&browser);
    browser.post(
        "/plans/bafyreinever0previewed0000000000000000000000000000000000/confirm",
        &[("csrf", token.as_str())],
    );
    assert!(
        browser.page.status == 404 || browser.page.status == 400,
        "status {}",
        browser.page.status
    );
    assert!(world.atproto.write_attempts().is_empty());
}

/// QP-14
/// ```gherkin
/// @US-BRA-004 @AC-004.2 @I-BRA-7 @contract-shape:bounded-change
/// Scenario: Dmitri's approval lands in his self-hosted PDS
///   Given Dmitri has verified github.com/dvolkov and has a pending suggestion
///   When he publishes "dvolkov/ferrite embodies dependency-pinning"
///   Then the claim is in his repo on his own PDS
///   And no write reached any other PDS
/// ```
#[test]
fn dmitris_approval_lands_in_his_self_hosted_pds() {
    let world = ReviewWorld::new();
    let mut browser = given_pending_suggestions(&world, Persona::Dmitri);
    when_previews_approval(&mut browser, dmitri::FERRITE_DEPENDENCY_PINNING);
    when_confirms_publish(&mut browser);
    then_pds_holds_self_attested_claim(
        &world,
        Persona::Dmitri,
        &dmitri::FERRITE_DEPENDENCY_PINNING.subject(),
        Philosophy::DependencyPinning,
        2500,
    );
    assert!(world
        .atproto
        .write_attempts()
        .iter()
        .all(|w| w.host == PdsHost::VOLKOV));
}

/// QP-15
/// ```gherkin
/// @US-BRA-004 @NFR-BRA-5 @SPIKE-2-finding-4 @contract-shape:bounded-change
/// Scenario: Publishing still works after the PDS access has quietly expired
///   Given Priya has pending suggestions
///   And the access her PDS granted has expired since she signed in
///   When she publishes a suggestion
///   Then it lands in her PDS without asking her to sign in again
/// ```
#[test]
fn publishing_still_works_after_the_pds_access_has_quietly_expired() {
    let world = ReviewWorld::new();
    let mut browser = given_pending_suggestions(&world, Persona::Priya);
    world.atproto.expire_access_tokens(Persona::Priya.did());
    when_previews_approval(&mut browser, priya::TIDEPOOL_MEMORY_SAFETY);
    when_confirms_publish(&mut browser);
    then_pds_holds_self_attested_claim(
        &world,
        Persona::Priya,
        &priya::TIDEPOOL_MEMORY_SAFETY.subject(),
        Philosophy::MemorySafety,
        2500,
    );
}

/// QP-16
/// ```gherkin
/// @US-BRA-003 @NFR-BRA-5 @C7b @contract-shape:unbounded-preservation
/// Scenario: Her queue survives signing out and the app restarting
///   Given Priya has 5 pending suggestions and declined one
///   When she signs out, the app restarts, and she signs in again
///   Then she sees the same 4 pending suggestions and the decline still holds
/// ```
#[test]
fn her_queue_survives_signing_out_and_the_app_restarting() {
    let world = ReviewWorld::new();
    let mut browser = given_pending_suggestions(&world, Persona::Priya);
    when_declines(&mut browser, priya::QUILL_DOCS_DOCUMENTATION_FIRST);
    let before = pending_on_queue(&mut browser);
    when_signs_out(&mut browser);
    let world = world.restart_app();
    let mut again = given_signed_in(&world, Persona::Priya);
    assert_eq!(pending_on_queue(&mut again), before);
    assert_eq!(before.len(), priya::FIRST_SCAN.len() - 1);
}

/// QP-17
/// ```gherkin
/// @US-BRA-003 @ADR-076 @C1b @error @contract-shape:unbounded-preservation
/// Scenario: The seventh scan in a day is politely refused
///   Given Priya has scanned 6 times today
///   When she starts another scan
///   Then she is told to come back tomorrow, and no repo is read
///   And the operator's log records one refused scan with its reason and nothing about her
/// ```
#[test]
fn the_seventh_scan_in_a_day_is_politely_refused() {
    let world = ReviewWorld::new();
    let mut browser = given_github_verified(&world, Persona::Priya);
    for _ in 0..6 {
        assert_eq!(when_scan_finishes(&mut browser), "completed");
    }
    let reads = world.github.scrape_reads_of("priyaraman");
    browser.open("/review");
    let _ = browser.try_press("Scan again");
    assert!(browser.page.shows("tomorrow"), "{}", browser.page.text());
    assert_eq!(world.github.scrape_reads_of("priyaraman"), reads);

    let logs = world.app.logs();
    let refused: Vec<serde_json::Value> = logs
        .lines()
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
        .filter(|line| line["event"] == "scan.refused")
        .collect();
    assert_eq!(refused.len(), 1, "one scan.refused line:\n{logs}");
    let line = refused[0].as_object().expect("a JSON object");
    assert_eq!(line["reason"], "daily_limit", "{line:?}");
    let mut keys: Vec<&str> = line.keys().map(String::as_str).collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        ["event", "level", "reason", "ts"],
        "nothing about her"
    );
}

/// QP-18
/// ```gherkin
/// @US-BRA-003 @C7c @concurrency @contract-shape:bounded-change
/// Scenario: Two people scanning at the same time each get only their own suggestions
///   Given Priya and Dmitri have both verified their GitHub accounts
///   When both scans run at the same time
///   Then Priya sees only her repos' suggestions and Dmitri only his
/// ```
#[test]
fn two_people_scanning_at_the_same_time_each_get_only_their_own_suggestions() {
    let world = ReviewWorld::new();
    let mut priya_browser = given_github_verified(&world, Persona::Priya);
    let mut dmitri_browser = given_github_verified(&world, Persona::Dmitri);
    let (p, d) = std::thread::scope(|scope| {
        let p = scope.spawn(|| when_scan_finishes(&mut priya_browser));
        let d = scope.spawn(|| when_scan_finishes(&mut dmitri_browser));
        (p.join().unwrap(), d.join().unwrap())
    });
    assert_eq!((p.as_str(), d.as_str()), ("completed", "completed"));
    assert_eq!(
        priya_browser.page.pending_cards(),
        phrases(&priya::FIRST_SCAN)
    );
    assert_eq!(
        dmitri_browser.page.pending_cards(),
        phrases(&[dmitri::FERRITE_DEPENDENCY_PINNING])
    );
}

// =============================================================================
// Approving several suggestions at once (2026-10-13, user request)
// =============================================================================

/// QP-B1
/// ```gherkin
/// @US-BRA-004 @AC-004.4 @BR-4 @contract-shape:bounded-change
/// Scenario: Approving several at once previews every record, then publishes them together
///   Given Priya has 5 pending suggestions
///   When she ticks 3 of them and presses "Approve selected"
///   Then one preview shows the exact record of each of the 3, and nothing is written yet
///   When she presses "Publish 3 to my repo"
///   Then her PDS holds those 3 claims, the confirmation names each record,
///        and her queue shows the 2 remaining and 3 published
/// ```
#[test]
fn approving_several_at_once_previews_every_record_then_publishes_them_together() {
    let world = ReviewWorld::new();
    let mut browser = given_pending_suggestions(&world, Persona::Priya);
    let chosen = [
        priya::TIDEPOOL_DEPENDENCY_PINNING,
        priya::TIDEPOOL_TEST_DRIVEN,
        priya::QUILL_DOCS_DOCUMENTATION_FIRST,
    ];
    let before = capture(&world, &mut browser, Persona::Priya);
    let preview = when_previews_selected(&mut browser, &chosen).text();
    for s in &chosen {
        assert!(
            preview.contains(&s.phrase()),
            "previews {}:\n{preview}",
            s.phrase()
        );
    }
    for expected in [
        Persona::Priya.did(),
        "embodiesPhilosophy",
        "2500",
        "self-attested",
        "not as truth",
    ] {
        assert!(
            preview.contains(expected),
            "preview shows {expected:?}:\n{preview}"
        );
    }
    let confirm = browser
        .forms()
        .into_iter()
        .find(|f| {
            f.buttons
                .iter()
                .any(|(l, _, _)| html::label_matches(l, "Publish 3 to my repo"))
        })
        .expect("the batch confirm form");
    let previewed = capture(&world, &mut browser, Persona::Priya);
    assert_state_delta(&before, &previewed, &universe(), &Delta::new());

    let confirmation = browser
        .submit(&confirm, Some("Publish 3 to my repo"))
        .text();
    let records = claims_in_pds(&world, Persona::Priya);
    assert_eq!(records.len(), 3, "{confirmation}");
    for record in &records {
        assert!(
            confirmation.contains(&record.uri()),
            "names {}:\n{confirmation}",
            record.uri()
        );
    }
    let remaining = pending_on_queue(&mut browser);
    assert_eq!(remaining.len(), priya::FIRST_SCAN.len() - chosen.len());
    for s in &chosen {
        assert!(!remaining.contains(&s.phrase()));
    }
    assert!(browser.page.shows("3 published"), "{}", browser.page.text());
}

/// QP-B2
/// ```gherkin
/// @US-BRA-004 @I-BRA-3 @adversarial @contract-shape:unbounded-preservation
/// Scenario: A selection can only approve the owner's own visible suggestions
///   Given Priya is signed in with pending suggestions
///   When "Approve selected" arrives naming a suggestion she does not have
///   Then nothing is previewed or written
/// ```
#[test]
fn a_selection_can_only_approve_the_owners_own_suggestions() {
    let world = ReviewWorld::new();
    let mut browser = given_pending_suggestions(&world, Persona::Priya);
    browser.open("/review");
    let form = browser
        .forms()
        .into_iter()
        .find(|f| f.action == "/review/approve-selected")
        .expect("the Approve selected form");
    let forged = Browser::with_field(
        &form,
        "selected",
        "github:someone/else embodiesPhilosophy org.openlore.philosophy.memory-safety",
    );
    let before = capture(&world, &mut browser, Persona::Priya);
    let page = browser.submit(&forged, Some("Approve selected")).text();
    assert!(!page.contains("Publish"), "nothing to publish:\n{page}");
    let after = capture(&world, &mut browser, Persona::Priya);
    assert_state_delta(&before, &after, &universe(), &Delta::new());
}

/// QP-B3
/// ```gherkin
/// @US-BRA-004 @AC-004.4 @contract-shape:bounded-change
/// Scenario: Confirming the same batch twice writes each record once
///   Given Priya previewed 2 selected suggestions
///   When the confirmation arrives twice
///   Then her PDS holds exactly 2 claims
/// ```
#[test]
fn confirming_the_same_batch_twice_writes_each_record_once() {
    let world = ReviewWorld::new();
    let mut browser = given_pending_suggestions(&world, Persona::Priya);
    when_previews_selected(
        &mut browser,
        &[
            priya::TIDEPOOL_MEMORY_SAFETY,
            priya::TIDEPOOL_SEMANTIC_VERSIONING,
        ],
    );
    let confirm = browser
        .forms()
        .into_iter()
        .find(|f| {
            f.buttons
                .iter()
                .any(|(l, _, _)| html::label_matches(l, "Publish 2 to my repo"))
        })
        .expect("the batch confirm form");
    browser.press("Publish 2 to my repo");
    browser.submit(&confirm, Some("Publish 2 to my repo"));
    assert_eq!(claims_in_pds(&world, Persona::Priya).len(), 2);
}

/// QP-19
/// ```gherkin
/// @US-BRA-004 @ADR-074 @AC-004.6 @contract-shape:unbounded-preservation
/// Scenario: A preview confirmed after it expired writes nothing
///   Given Priya previewed one suggestion
///   And 31 minutes pass (a preview is confirmable for 30)
///   When she presses "Publish to my repo"
///   Then she is told the preview expired, nothing is written, and it stays pending
/// ```
#[test]
fn a_preview_confirmed_after_it_expired_writes_nothing() {
    let world = ReviewWorld::new();
    let mut browser = given_pending_suggestions(&world, Persona::Priya);
    when_previews_approval(&mut browser, priya::TIDEPOOL_MEMORY_SAFETY);
    let world = world.restart_app_later(31 * 60);
    when_confirms_publish(&mut browser);
    assert!(
        browser.page.shows("This preview has expired"),
        "{}",
        browser.page.text()
    );
    assert!(claims_in_pds(&world, Persona::Priya).is_empty());
    assert!(pending_on_queue(&mut browser).contains(&priya::TIDEPOOL_MEMORY_SAFETY.phrase()));
}

/// QP-B5
/// ```gherkin
/// @US-BRA-004 @ADR-074 @AC-004.6 @contract-shape:unbounded-preservation
/// Scenario: A batch confirmed after its previews expired writes nothing
///   Given Priya previewed 2 selected suggestions
///   And 31 minutes pass (a preview is confirmable for 30)
///   When she presses "Publish 2 to my repo"
///   Then she is told both previews expired, nothing is written, and both stay pending
/// ```
#[test]
fn a_batch_confirmed_after_its_previews_expired_writes_nothing() {
    let world = ReviewWorld::new();
    let mut browser = given_pending_suggestions(&world, Persona::Priya);
    let chosen = [priya::TIDEPOOL_MEMORY_SAFETY, priya::TIDEPOOL_TEST_DRIVEN];
    when_previews_selected(&mut browser, &chosen);
    let world = world.restart_app_later(31 * 60);
    browser.press("Publish 2 to my repo");
    assert!(
        browser.page.shows("2 of these previews had expired"),
        "{}",
        browser.page.text()
    );
    assert!(!browser.page.offers("Retry"), "{}", browser.page.text());
    assert!(claims_in_pds(&world, Persona::Priya).is_empty());
    let pending = pending_on_queue(&mut browser);
    for s in &chosen {
        assert!(
            pending.contains(&s.phrase()),
            "{} stays pending",
            s.phrase()
        );
    }
}

/// QP-B4
/// ```gherkin
/// @US-BRA-004 @AC-004.6 @contract-shape:unbounded-preservation
/// Scenario: A batch that meets an ended PDS session writes nothing and asks to sign in again
///   Given Priya previewed 2 selected suggestions
///   And her PDS session has ended
///   When she presses "Publish 2 to my repo"
///   Then nothing is written, both stay pending, and she is asked to sign in again
/// ```
#[test]
fn a_batch_that_meets_an_ended_session_writes_nothing_and_asks_to_sign_in() {
    let world = ReviewWorld::new();
    let mut browser = given_pending_suggestions(&world, Persona::Priya);
    let chosen = [priya::TIDEPOOL_MEMORY_SAFETY, priya::TIDEPOOL_TEST_DRIVEN];
    when_previews_selected(&mut browser, &chosen);
    world
        .atproto
        .set_write_posture(Persona::Priya.did(), WritePosture::ExpiredSession);
    browser.press("Publish 2 to my repo");
    assert!(
        browser.page.shows("Sign in again"),
        "{}",
        browser.page.text()
    );
    assert!(
        offers_atproto_sign_in(&browser.page),
        "{}",
        browser.page.text()
    );
    assert!(!browser.page.offers("Retry"), "{}", browser.page.text());
    assert!(claims_in_pds(&world, Persona::Priya).is_empty());
    let pending = pending_on_queue(&mut browser);
    for s in &chosen {
        assert!(pending.contains(&s.phrase()));
    }
}
