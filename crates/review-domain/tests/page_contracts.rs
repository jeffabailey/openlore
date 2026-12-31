//! Page contracts asserted at the crate boundary (DELIVER Phase 5): every
//! page is a whole document that shows what it was given — the anti-forgery
//! token and plan id on each state-changing form, the reason of each
//! failure, the address of each written record, the way back.

use review_domain::failed_write::FailedWrite;
use review_domain::lifecycle::Tally;
use review_domain::ownership::OwnershipRefusal;
use review_domain::plans::{publish_plan, retract_plan, ClaimDraft, PublishPlan};
use review_domain::repo_scope::LimitRefusal;
use review_domain::selection::BatchFailure;
use review_domain::signin::{PermissionMode, SignInFailure};
use review_domain::views::*;
use review_ports::{ScanCounts, ScanRun, ScanStatus, Suggestion, SuggestionKey};

const OWNER: &str = "did:plc:owner";
const CSRF: &str = "csrf-token-7";
const PROFILE_PATH: &str = "/@priyaraman.bsky.social";
const AT_URI: &str = "at://did:plc:owner/org.openlore.claim/bafywritten";
const BACK_TO_QUEUE: &str = r#"<a href="/review">Back to your review queue</a>"#;
const MEMORY_SAFETY: &str = "org.openlore.philosophy.memory-safety";

fn key() -> SuggestionKey {
    SuggestionKey {
        subject: "github:priyaraman/tidepool".to_string(),
        predicate: "embodiesPhilosophy".to_string(),
        object: MEMORY_SAFETY.to_string(),
    }
}

/// A permit minted the production way, through `may_sign`, over facts where
/// `did`'s listed account owns `subject`'s repo and its bio holds `did`
/// (ADR-089: a publish plan needs one).
fn permit_for(did: &str, subject: &str) -> ports::claim_domain::authority::SigningPermit {
    use ports::claim_domain::authority::{may_sign, OwnerProofRead, RepoRead};
    let owner_account = 4_210_001;
    let facts = ports::RepoFacts {
        repo_id: 1,
        full_name: subject.trim_start_matches("github:").to_string(),
        owner_id: owner_account,
        owner_login: "owner".to_string(),
        owner_kind: ports::RepoOwnerKind::User,
        fork: false,
        archived: false,
    };
    may_sign(
        did,
        subject,
        &[owner_account],
        RepoRead::Found(&facts),
        OwnerProofRead::Proof {
            bio: Some(did),
            social_accounts: &[],
            resolutions: &[],
            oauth: ports::claim_domain::authority::OauthProof::Absent,
        },
    )
    .expect("a listed user owner whose bio holds the DID")
}

fn plan() -> PublishPlan {
    let draft = ClaimDraft {
        key: key(),
        evidence: vec!["https://github.com/priyaraman/tidepool/".to_string()],
        confidence_bp: 2500,
    };
    publish_plan(
        &permit_for(OWNER, &draft.key.subject),
        &draft,
        "2026-10-04T15:02:11Z",
    )
    .expect("plan")
}

fn suggestion() -> Suggestion {
    Suggestion {
        key: key(),
        confidence_bp: 2500,
        evidence: vec!["https://github.com/priyaraman/tidepool/".to_string()],
        why: vec!["Cargo.lock pins every dependency".to_string()],
        source_repo: "priyaraman/tidepool".to_string(),
    }
}

fn csrf_input() -> String {
    format!(r#"<input type="hidden" name="csrf" value="{CSRF}">"#)
}

fn plan_input(plan_id: &str) -> String {
    format!(r#"<input type="hidden" name="plan" value="{plan_id}">"#)
}

fn back_to_profile() -> String {
    format!(r#"<a href="{PROFILE_PATH}">Back to your profile</a>"#)
}

fn button(label: &str) -> String {
    format!(r#"<button type="submit">{label}</button>"#)
}

/// A whole document whose `<h1>` (or first heading text) is `heading`.
fn assert_page(html: &str, heading: &str, shows: &[&str]) {
    assert!(html.starts_with("<!DOCTYPE html>"), "{html}");
    assert!(html.contains(heading), "missing heading {heading}: {html}");
    for shown in shows {
        assert!(html.contains(shown), "missing {shown}: {html}");
    }
}

fn headline_of_tidepool() -> [&'static str; 2] {
    [
        r#"<a href="https://github.com/priyaraman/tidepool/">priyaraman/tidepool</a>"#,
        " embodies memory-safety",
    ]
}

// ------------------------------------------------------------ helpers' text

#[test]
fn a_confidence_shows_its_display_bucket() {
    for (basis_points, bucket) in [
        (0, "speculative"),
        (2500, "speculative"),
        (5000, "weighted"),
        (8000, "well-evidenced"),
        (10_000, "triangulated"),
    ] {
        assert_eq!(bucket_label(basis_points), bucket, "{basis_points}");
    }
}

#[test]
fn a_clock_shows_hours_and_minutes_utc() {
    assert_eq!(utc_clock(13 * 3600 + 7 * 60 + 59), "13:07");
    assert_eq!(utc_clock(86_400 + 3600 + 60), "01:01");
    assert_eq!(utc_clock(-60), "23:59");
}

// ------------------------------------------------------------ simple pages

#[test]
fn the_not_found_pages_say_so_and_lead_back() {
    assert_page(&not_found_page(), "<h1>Not found</h1>", &[BACK_TO_QUEUE]);
    assert_page(
        &profile_not_found_page(),
        "<h1>Profile not found</h1>",
        &[r#"<a href="/">"#],
    );
    assert_page(
        &scan_status_page("running"),
        r#"data-scan-status="running""#,
        &[BACK_TO_QUEUE],
    );
}

#[test]
fn the_settings_pages_name_the_account_and_carry_the_token() {
    assert_page(
        &settings_page(
            "priyaraman.bsky.social",
            "did:plc:priyaraman7777777777777777",
        ),
        "<h1>Settings</h1>",
        &[
            "Signed in as @priyaraman.bsky.social",
            FORGET_ME_LABEL,
            BACK_TO_QUEUE,
        ],
    );
    assert_page(
        &forget_me_page(CSRF),
        "<h1>Disconnect and forget me?</h1>",
        &[
            &csrf_input(),
            &button(CONFIRM_FORGET_ME_LABEL),
            FORGET_ME_NOTICE,
        ],
    );
    assert_page(
        &forget_me_failed_page(),
        "<h1>We could not finish forgetting you</h1>",
        &[FORGET_ME_LABEL],
    );
}

#[test]
fn the_landing_page_explains_and_shows_the_sign_in_failure() {
    // Every reason a sign-in can fail, so a new one cannot be added without a
    // message of its own and a page that shows it.
    let failures = [
        SignInFailure::HandleNotFound,
        SignInFailure::TemporarilyUnavailable,
        SignInFailure::Cancelled,
        SignInFailure::ExchangeFailed,
        SignInFailure::AccountMismatch,
        SignInFailure::ReturnNotRecognised,
        SignInFailure::GithubNotConnected,
        SignInFailure::GithubConnectedToSeveral,
    ];
    let messages: std::collections::BTreeSet<&str> = failures
        .iter()
        .map(|f| sign_in_failure_message(*f))
        .collect();
    assert_eq!(
        messages.len(),
        failures.len(),
        "each failure is explained distinctly"
    );
    for failure in failures {
        // What the message says is nobody's test to pin (no provider name, no
        // phrase): what is read here is that each reason has words of its own
        // and that the page the person lands on carries them.
        let message = sign_in_failure_message(failure);
        assert!(
            !message.trim().is_empty(),
            "{failure:?} is explained by nothing at all"
        );
        assert_page(
            &landing_page(PermissionMode::BroadFallback, Some(failure)),
            "<h1>OpenLore review</h1>",
            &[message, BROAD_PERMISSION_NOTICE, &button(SIGN_IN_LABEL)],
        );
    }
}

/// The handle field offers Bluesky accounts as you type (the typeahead other
/// Bluesky apps have): a combobox listing avatar, name and handle, from the
/// app's own script, with the browser's own username autofill off so it does
/// not cover the suggestions.
#[test]
fn the_handle_field_offers_bluesky_accounts_as_you_type() {
    let html = landing_page(PermissionMode::Granular, None);
    for part in [
        r#"role="combobox""#,
        r#"aria-controls="handle-suggestions""#,
        r#"aria-expanded="false""#,
        r#"autocomplete="off""#,
        r#"autocapitalize="none""#,
        r#"<ul id="handle-suggestions" class="typeahead-list" role="listbox""#,
        r#"<script src="/assets/handle.js"></script>"#,
    ] {
        assert!(html.contains(part), "landing page lacks {part}\n{html}");
    }
    for part in [
        "https://public.api.bsky.app/xrpc/app.bsky.actor.searchActorsTypeahead?limit=8&q=",
        "encodeURIComponent(q)",
        "getElementById('handle-suggestions')",
        "input.value = actors[i].handle",
        "if (q !== latest) return;",
        "q.length < 2",
        "a.avatar.indexOf(AVATAR) === 0",
        "'https://cdn.bsky.app/img/avatar/plain/'",
        "aria-activedescendant",
        "event.key === 'Escape'",
    ] {
        assert!(HANDLE_SCRIPT.contains(part), "typeahead lacks {part}");
    }
    assert!(
        !HANDLE_SCRIPT.contains("innerHTML"),
        "suggestions are text, never parsed as HTML"
    );
}

/// Every page links the one stylesheet, which styles the typeahead and keeps
/// its design tokens on `:root` with a dark-mode set.
#[test]
fn every_page_links_the_one_stylesheet() {
    for html in [
        landing_page(PermissionMode::Granular, None),
        not_found_page(),
    ] {
        assert!(
            html.contains(r#"<link rel="stylesheet" href="/assets/app.css">"#),
            "page lacks the stylesheet\n{html}"
        );
    }
    for part in [
        ":root {",
        "@media (prefers-color-scheme: dark)",
        ".typeahead-list[hidden] { display: none; }",
        r#".typeahead-option[aria-selected="true"]"#,
    ] {
        assert!(APP_STYLESHEET.contains(part), "stylesheet lacks {part}");
    }
}

// ------------------------------------------------------------ github

/// Live 2026-10-12: "already verified for another Bluesky account" showed in
/// the same green status box as a success, so a refusal read as if it had
/// worked. A refusal is an alert; only a verified account is a status.
#[test]
fn a_refused_verify_is_an_alert_and_only_success_is_a_status() {
    let verified = github_step_page(
        OWNER,
        CSRF,
        Some((OwnershipOutcome::Verified, "Verified")),
        None,
        &[],
    );
    assert!(
        verified.contains(r#"<p role="status">Verified</p>"#),
        "{verified}"
    );
    assert!(!verified.contains(r#"role="alert""#), "{verified}");
    for refusal in [
        OwnershipRefusal::LinkedToAnotherAccount,
        OwnershipRefusal::DidMissing,
        OwnershipRefusal::RateLimited,
    ] {
        let refused = github_step_page(
            OWNER,
            CSRF,
            Some((OwnershipOutcome::Refused(&refusal), "No")),
            None,
            &[],
        );
        assert!(
            refused.contains(r#"<p role="alert">No</p>"#),
            "{refusal:?}: {refused}"
        );
        assert!(
            !refused.contains(r#"role="status""#),
            "{refusal:?}: {refused}"
        );
    }
    assert!(!github_step_page(OWNER, CSRF, None, None, &[]).contains("role="));
}

#[test]
fn the_github_page_shows_the_did_the_token_and_the_message() {
    assert_page(
        &github_step_page(
            OWNER,
            CSRF,
            Some((OwnershipOutcome::Verified, "Verified: yes")),
            None,
            &[],
        ),
        "<h1>Prove your GitHub account is yours</h1>",
        &[
            OWNER,
            &csrf_input(),
            "Verified: yes",
            &button(VERIFY_LABEL),
            BACK_TO_QUEUE,
        ],
    );
}

#[test]
fn each_ownership_outcome_is_explained_with_the_account_it_concerns() {
    let verified = ownership_message(
        OwnershipOutcome::Verified,
        "priyaraman",
        OWNER,
        "priyaraman.bsky.social",
    );
    assert!(
        verified.contains("github.com/priyaraman") && verified.contains("@priyaraman.bsky.social")
    );
    let different = OwnershipRefusal::DifferentDid("did:plc:someone".into());
    let message = ownership_message(
        OwnershipOutcome::Refused(&different),
        "priyaraman",
        OWNER,
        "h",
    );
    assert!(
        message.contains("did:plc:someone") && message.contains(OWNER),
        "{message}"
    );
    let missing = ownership_message(
        OwnershipOutcome::Refused(&OwnershipRefusal::DidMissing),
        "priyaraman",
        OWNER,
        "h",
    );
    assert!(
        missing.contains("github.com/priyaraman") && missing.contains("Verify"),
        "{missing}"
    );
}

// ------------------------------------------------------------ publish

#[test]
fn the_approval_preview_shows_the_exact_record_and_confirms_its_plan() {
    let publish = plan();
    let [repo_link, embodies] = headline_of_tidepool();
    assert_page(
        &approval_preview_page(&publish, CSRF),
        "<h1>Preview before publishing</h1>",
        &[
            OWNER,
            &publish.at_uri(),
            &plan_input(publish.rkey()),
            &csrf_input(),
            &button(PUBLISH_LABEL),
            "0.25 (speculative)",
            repo_link,
            embodies,
            NOT_AS_TRUTH_NOTICE,
        ],
    );
}

#[test]
fn the_publish_outcome_pages_show_the_record_or_the_reason_and_next_step() {
    assert_page(
        &published_page(AT_URI),
        "<h1>Published to your repo</h1>",
        &[AT_URI, BACK_TO_QUEUE],
    );
    let retry = PublishRetry {
        plan_id: "plan-9",
        csrf_token: CSRF,
    };
    assert_page(
        &publish_failed_page(
            "PDS refused",
            FailedWrite::Definite,
            PublishNextStep::Retry(retry),
        ),
        "<h1>Nothing was published</h1>",
        &[
            "PDS refused",
            &plan_input("plan-9"),
            &csrf_input(),
            &button(RETRY_LABEL),
            BACK_TO_QUEUE,
        ],
    );
    assert_page(
        &publish_failed_page(
            "session ended",
            FailedWrite::Definite,
            PublishNextStep::SignInAgain,
        ),
        "<h1>Nothing was published</h1>",
        &["session ended", SIGN_IN_LABEL],
    );
    assert_page(
        &plan_expired_page(),
        "<h1>This preview has expired</h1>",
        &["30 minutes", BACK_TO_QUEUE],
    );
}

// ------------------------------------------------------------ retract

#[test]
fn the_retract_pages_show_the_retraction_and_lead_back_to_the_profile() {
    let publish = plan();
    let retraction = retract_plan(
        OWNER,
        publish.rkey(),
        publish.claim(),
        "2026-10-05T09:00:00Z",
    )
    .expect("retract");
    let [repo_link, embodies] = headline_of_tidepool();
    assert_page(
        &retract_preview_page(&RetractPreview {
            plan: &retraction,
            retracted: publish.claim(),
            gate: &gate_confirming(publish.claim()),
            csrf_token: CSRF,
            profile_path: PROFILE_PATH,
        }),
        "<h1>Retract this claim?</h1>",
        &[
            &retraction.at_uri(),
            retraction.retracted_cid(),
            &plan_input(retraction.rkey()),
            &csrf_input(),
            &button(CONFIRM_RETRACTION_LABEL),
            &format!(r#"<a href="{PROFILE_PATH}">"#),
            repo_link,
            embodies,
        ],
    );
    assert_page(
        &retracted_page(Some(AT_URI), PROFILE_PATH),
        "<h1>Retracted</h1>",
        &[AT_URI, &back_to_profile()],
    );
    assert_page(
        &retracted_page(None, PROFILE_PATH),
        "<h1>Retracted</h1>",
        &["already retracted", &back_to_profile()],
    );
    let retry = PublishRetry {
        plan_id: "plan-r",
        csrf_token: CSRF,
    };
    assert_page(
        &retract_failed_page("PDS down", FailedWrite::Definite, Some(retry), PROFILE_PATH),
        "<h1>Nothing was retracted</h1>",
        &[
            "PDS down",
            &plan_input("plan-r"),
            &csrf_input(),
            &back_to_profile(),
        ],
    );
}

// ------------------------------------------------------------ share

#[test]
fn the_share_pages_show_the_draft_the_link_and_the_outcome() {
    let preview = SharePreview {
        plan_id: "share-1",
        csrf_token: CSRF,
        text: "How I build",
        profile_url: "https://openlore.example/@p",
        profile_path: PROFILE_PATH,
        notice: Some("try again"),
    };
    assert_page(
        &share_preview_page(&preview),
        "<h1>Share on Bluesky</h1>",
        &[
            &plan_input("share-1"),
            &csrf_input(),
            "How I build",
            "https://openlore.example/@p",
            PROFILE_PATH,
            "try again",
        ],
    );
    assert_page(
        &share_posted_page(AT_URI, PROFILE_PATH),
        "<h1>Posted.</h1>",
        &[AT_URI, &back_to_profile()],
    );
    assert_page(
        &share_unavailable_page("nothing yet"),
        "<h1>Nothing to share</h1>",
        &["nothing yet"],
    );
    let notice = share_failed_notice("PDS refused.", FailedWrite::Definite);
    assert!(
        notice.contains("PDS refused.") && notice.contains(POST_LABEL),
        "{notice}"
    );
}

// ------------------------------------------------------------ failed writes

/// U-45 (NF-1). Universe: the claim publish, retraction and share failure
/// views × what the app knows after the failed write. Each says "may have
/// been saved" exactly when the PDS may have stored the record, and its
/// "nothing was ..." sentence exactly when it did not; the way to try again
/// is offered either way.
#[test]
fn a_failed_write_page_says_may_have_been_saved_exactly_when_the_pds_may_have_stored_it() {
    let retry = PublishRetry {
        plan_id: "plan-f",
        csrf_token: CSRF,
    };
    for written in [FailedWrite::Definite, FailedWrite::MayHaveStored] {
        let pages = [
            (
                publish_failed_page("PDS trouble.", written, PublishNextStep::Retry(retry)),
                "Nothing was published",
                button(RETRY_LABEL),
            ),
            (
                retract_failed_page("PDS trouble.", written, Some(retry), PROFILE_PATH),
                "Nothing was retracted",
                button(RETRY_LABEL),
            ),
            (
                share_failed_notice("PDS trouble.", written),
                "wasn't published",
                POST_LABEL.to_string(),
            ),
        ];
        let may_have_stored = written == FailedWrite::MayHaveStored;
        for (html, stored_nothing, try_again) in pages {
            assert_eq!(
                html.contains("may have been saved"),
                may_have_stored,
                "{written:?}: {html}"
            );
            assert_eq!(
                html.contains(stored_nothing),
                !may_have_stored,
                "{written:?}: {html}"
            );
            assert!(html.contains("PDS trouble."), "{written:?}: {html}");
            assert!(html.contains(&try_again), "{written:?}: {html}");
        }
    }
}

// ------------------------------------------------------------ queue

fn verified_queue(
    latest_scan: Option<ScanRun>,
    pending: &[Suggestion],
    tally: Tally,
    notice: Option<QueueNotice<'_>>,
) -> String {
    review_page(&QueueView {
        handle: "priyaraman.bsky.social",
        csrf_token: CSRF,
        github: GithubStep::Verified {
            login: "priyaraman",
        },
        latest_scan,
        pending,
        tally,
        notice,
    })
}

fn run(status: ScanStatus) -> ScanRun {
    ScanRun {
        status,
        resume_after: Some(13 * 3600 + 7 * 60),
        counts: ScanCounts {
            new: 3,
            already_published: 0,
            declined_hidden: 0,
            withdrawn: 0,
        },
        repos_read: Some(5),
    }
}

#[test]
fn a_pending_suggestion_is_a_card_with_its_evidence_and_three_actions() {
    let pending = [suggestion()];
    let html = verified_queue(
        Some(run(ScanStatus::Completed)),
        &pending,
        Tally::default(),
        None,
    );
    let [repo_link, embodies] = headline_of_tidepool();
    for shown in [
        repo_link,
        embodies,
        "Confidence 0.25 (speculative)",
        "Why: Cargo.lock pins every dependency",
        r#"<input type="hidden" name="subject" value="github:priyaraman/tidepool">"#,
        r#"<input type="hidden" name="object" value="org.openlore.philosophy.memory-safety">"#,
        r#"<form method="post" action="/review/approve" hx-post="/review/approve" hx-target="closest article" hx-select=".outcome" hx-swap="innerHTML">"#,
        r#"<button type="submit" data-key="a">Approve</button>"#,
        r#"<button type="submit" data-key="e">Edit</button>"#,
        r#"<button type="submit" data-key="n">Not me</button>"#,
        r#"<article id="card-6d571eb846ce58c5" hx-morph-skip-children>"#,
    ] {
        assert!(html.contains(shown), "missing {shown}: {html}");
    }
    assert_eq!(
        html.matches(&csrf_input()).count(),
        7,
        "add repo, three card forms, scan, approve selected, sign out"
    );
}

/// Each card can be ticked for "Approve selected": its box names the card's
/// key, belongs to that one form, and says which suggestion it selects.
#[test]
fn each_card_can_be_ticked_for_approve_selected() {
    let pending = [suggestion()];
    let html = verified_queue(
        Some(run(ScanStatus::Completed)),
        &pending,
        Tally::default(),
        None,
    );
    for part in [
        r#"<form id="approve-selected" method="post" action="/review/approve-selected">"#,
        &button(APPROVE_SELECTED_LABEL),
        r#"<input type="checkbox" name="selected" value="github:priyaraman/tidepool embodiesPhilosophy org.openlore.philosophy.memory-safety" form="approve-selected" aria-label="Select priyaraman/tidepool embodies memory-safety">"#,
    ] {
        assert!(html.contains(part), "missing {part}: {html}");
    }
    let empty = verified_queue(
        Some(run(ScanStatus::Completed)),
        &[],
        Tally::default(),
        None,
    );
    assert!(
        !empty.contains("approve-selected"),
        "no selection form without cards"
    );
}

#[test]
fn the_scan_action_follows_the_latest_scan() {
    let label_shown = |latest: Option<ScanRun>| {
        [SCAN_LABEL, SCAN_AGAIN_LABEL, RESUME_SCAN_LABEL]
            .into_iter()
            .filter(|label| {
                verified_queue(latest, &[], Tally::default(), None).contains(&button(label))
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(label_shown(None), vec![SCAN_LABEL]);
    assert_eq!(
        label_shown(Some(run(ScanStatus::Running))),
        Vec::<&str>::new()
    );
    assert_eq!(
        label_shown(Some(run(ScanStatus::RateLimited))),
        vec![RESUME_SCAN_LABEL]
    );
    assert_eq!(
        label_shown(Some(run(ScanStatus::Interrupted))),
        vec![RESUME_SCAN_LABEL]
    );
    assert_eq!(
        label_shown(Some(run(ScanStatus::Completed))),
        vec![SCAN_AGAIN_LABEL]
    );
    assert_eq!(
        label_shown(Some(run(ScanStatus::OwnershipFailed))),
        vec![SCAN_AGAIN_LABEL]
    );
}

#[test]
fn only_a_completed_scan_shows_its_summary() {
    let summary = scan_summary(run(ScanStatus::Completed).counts);
    assert!(verified_queue(
        Some(run(ScanStatus::Completed)),
        &[],
        Tally::default(),
        None
    )
    .contains(&summary));
    for status in [
        ScanStatus::Running,
        ScanStatus::RateLimited,
        ScanStatus::Interrupted,
        ScanStatus::OwnershipFailed,
    ] {
        assert!(
            !verified_queue(Some(run(status)), &[], Tally::default(), None).contains(&summary),
            "{status:?}"
        );
    }
}

/// Live 2026-10-12: the scan finished in 20 s but the queue kept saying
/// "Scanning your repos…" until the person reloaded. While a scan runs the
/// queue region re-fetches itself with htmx and morphs in place (cards appear
/// as each repo lands, focus survives); the page itself never reloads. Once
/// the scan has stopped, for whatever reason, the region stops polling.
#[test]
fn while_a_scan_runs_the_queue_polls_itself_in_place() {
    const POLLING: &str = r##"<div id="queue" hx-get="/review" hx-trigger="every 2s" hx-select="#queue" hx-swap="outerMorph">"##;
    let pending = [suggestion()];
    let running = verified_queue(
        Some(run(ScanStatus::Running)),
        &pending,
        Tally::default(),
        None,
    );
    assert!(running.contains(POLLING), "{running}");
    assert!(
        running.contains("Scanning your repos… 1 suggestion so far"),
        "{running}"
    );
    assert!(
        !running.contains("http-equiv"),
        "no full-page reload: {running}"
    );
    for latest in [
        None,
        Some(run(ScanStatus::Completed)),
        Some(run(ScanStatus::RateLimited)),
        Some(run(ScanStatus::Interrupted)),
        Some(run(ScanStatus::OwnershipFailed)),
    ] {
        let html = verified_queue(latest, &[], Tally::default(), None);
        assert!(html.contains(r#"<div id="queue">"#), "{latest:?}: {html}");
        assert!(!html.contains("hx-trigger"), "{latest:?}: {html}");
    }
}

/// Pressing Scan swaps the queue region in place instead of loading a new
/// page; without JavaScript the same form still posts and redirects.
#[test]
fn the_scan_button_swaps_the_queue_in_place() {
    let html = verified_queue(None, &[], Tally::default(), None);
    assert!(
        html.contains(r##"<form method="post" action="/scan" hx-post="/scan" hx-target="#queue" hx-select="#queue" hx-swap="outerMorph">"##),
        "{html}"
    );
}

/// Every page loads the vendored htmx 4 from the app itself, after parsing,
/// with htmx's own indicator CSS off (the CSP allows only the app's sheet).
#[test]
fn every_page_loads_htmx_from_the_app_with_its_css_off() {
    for html in [
        landing_page(PermissionMode::Granular, None),
        not_found_page(),
    ] {
        assert!(
            html.contains(r#"<meta name="htmx-config" content="includeIndicatorCSS:false">"#)
                && html.contains(r#"<script src="/assets/htmx.js" defer></script>"#),
            "{html}"
        );
    }
    assert!(HTMX_SCRIPT.contains(r#"this.version="4.0.0""#));
}

#[test]
fn a_paused_scan_says_when_it_resumes() {
    let html = verified_queue(
        Some(run(ScanStatus::RateLimited)),
        &[],
        Tally::default(),
        None,
    );
    assert!(html.contains("resuming at 13:07 UTC"), "{html}");
}

/// A verified owner reaches the GitHub page, where her link is published or
/// retracted, from the queue: before this, only an unverified owner was
/// offered the way there.
#[test]
fn a_verified_queue_leads_to_the_github_page() {
    let html = verified_queue(
        Some(run(ScanStatus::Completed)),
        &[],
        Tally::default(),
        None,
    );
    assert!(
        html.contains(r#"<a href="/github">Manage your GitHub link</a>"#),
        "{html}"
    );
}

#[test]
fn a_queue_with_cards_on_screen_never_says_all_were_reviewed() {
    let pending = [suggestion()];
    let tally = Tally {
        pending: 0,
        declined: 1,
        published: 1,
        retracted: 0,
    };
    let html = verified_queue(Some(run(ScanStatus::Completed)), &pending, tally, None);
    assert!(!html.contains(&all_reviewed_notice(&tally)), "{html}");
    let unsettled = verified_queue(
        Some(run(ScanStatus::Completed)),
        &pending,
        Tally::default(),
        None,
    );
    assert!(!unsettled.contains(EMPTY_SCAN_NOTICE), "{unsettled}");
}

#[test]
fn a_refused_scan_and_a_decline_are_reported_on_the_queue() {
    let refusals = [
        ScanRefused::AlreadyScanning,
        ScanRefused::DailyLimitReached,
        ScanRefused::AppBusy,
    ];
    let messages: std::collections::BTreeSet<&str> =
        refusals.iter().map(|r| scan_refused_message(*r)).collect();
    assert_eq!(messages.len(), refusals.len());
    for refused in refusals {
        let html = verified_queue(
            None,
            &[],
            Tally::default(),
            Some(QueueNotice::ScanRefused(refused)),
        );
        assert!(
            html.contains(scan_refused_message(refused))
                && scan_refused_message(refused).contains("scan")
        );
    }
    let declined = key();
    let html = verified_queue(
        None,
        &[],
        Tally::default(),
        Some(QueueNotice::Declined(&declined)),
    );
    for shown in [
        DECLINED_NOTICE,
        r#"<form method="post" action="/review/undo">"#,
        r#"<input type="hidden" name="subject" value="github:priyaraman/tidepool">"#,
        &button(UNDO_LABEL),
    ] {
        assert!(html.contains(shown), "missing {shown}: {html}");
    }
}

#[test]
fn the_edit_page_offers_each_philosophy_by_slug_and_shows_the_guidance() {
    let suggestion = suggestion();
    let choices = vec![
        MEMORY_SAFETY.to_string(),
        "org.openlore.philosophy.test-driven".to_string(),
    ];
    let html = edit_page(&EditView {
        suggestion: &suggestion,
        csrf_token: CSRF,
        choices: &choices,
        chosen: MEMORY_SAFETY,
        typed_confidence: "0.4",
        guidance: Some("Use 0.00 to 1.00"),
    });
    let [repo_link, embodies] = headline_of_tidepool();
    assert_page(
        &html,
        "<h1>Edit before approving</h1>",
        &[
            &csrf_input(),
            r#"<option value="org.openlore.philosophy.memory-safety" selected>memory-safety</option>"#,
            r#"<option value="org.openlore.philosophy.test-driven">test-driven</option>"#,
            r#"value="0.4""#,
            "Use 0.00 to 1.00",
            repo_link,
            embodies,
            &button(PREVIEW_LABEL),
        ],
    );
}

// ------------------------------------------------------------ inline + batch

/// Every publish outcome is one `.outcome` region, so an inline Approve can
/// show the preview inside its card and Publish can swap it in place.
#[test]
fn every_publish_outcome_is_one_swappable_region() {
    let preview = approval_preview_page(&plan(), CSRF);
    assert!(
        preview.contains(r#"<form method="post" action="/review/publish" hx-post="/review/publish" hx-target="closest .outcome" hx-select=".outcome" hx-swap="outerHTML">"#),
        "{preview}"
    );
    for html in [
        preview,
        published_page("at://did:plc:owner/org.openlore.claim/x"),
        publish_failed_page(
            "PDS down.",
            FailedWrite::MayHaveStored,
            PublishNextStep::BackToQueue,
        ),
        plan_expired_page(),
        not_found_page(),
    ] {
        assert_eq!(
            html.matches(r#"<section class="outcome">"#).count(),
            1,
            "{html}"
        );
    }
}

/// The batch preview shows the exact record of every plan, and its one
/// confirm names each plan; nothing else is offered.
#[test]
fn the_batch_preview_shows_every_record_and_confirms_them_all() {
    let first = plan();
    let html = batch_preview_page(&[first.clone(), first.clone()], CSRF);
    assert!(
        html.contains("<h1>Preview 2 claims before publishing</h1>"),
        "{html}"
    );
    assert_eq!(html.matches("<dt>subject</dt>").count(), 2, "{html}");
    assert_eq!(html.matches(&plan_input(first.rkey())).count(), 2, "{html}");
    assert!(html.contains(r#"<form method="post" action="/review/publish-selected">"#));
    assert!(html.contains(&button("Publish 2 to my repo")));
    assert!(html.contains(NOT_AS_TRUTH_NOTICE));
}

/// Mutation pin (Phase 5): each confirm names the suggestion its plan
/// publishes, so a confirm re-aimed at another suggestion publishes nothing.
#[test]
fn each_confirm_names_the_suggestion_its_plan_publishes() {
    let first = plan();
    let named = format!(
        r#"name="suggestion" value="{}""#,
        review_domain::selection::selection_value(first.key())
    );
    let single = approval_preview_page(&first, CSRF);
    assert_eq!(single.matches(&named).count(), 1, "{single}");
    let batch = batch_preview_page(&[first.clone(), first.clone()], CSRF);
    assert_eq!(batch.matches(&named).count(), 2, "{batch}");
}

/// U-45 on the batch page: a write the PDS may have stored is never called
/// "Not published"; it says it may have been saved and that Retry checks.
#[test]
fn a_batch_failure_says_not_published_only_when_nothing_was_stored() {
    let page_for = |written| {
        batch_published_page(&BatchOutcome {
            published: &[],
            failures: &[BatchFailure {
                reason: "Your PDS did not answer.".to_string(),
                written,
            }],
            retry_plan_ids: &["plan-b".to_string()],
            expired: 0,
            needs_sign_in: false,
            csrf_token: CSRF,
        })
    };
    let maybe = page_for(FailedWrite::MayHaveStored);
    assert!(maybe.contains(
        r#"<p role="alert">May have been saved: Your PDS did not answer. Press Retry to check; it never publishes a second copy.</p>"#
    ), "{maybe}");
    assert!(!maybe.contains("Not published"), "{maybe}");
    let definite = page_for(FailedWrite::Definite);
    assert!(definite.contains(
        r#"<p role="alert">Not published: Your PDS did not answer. That suggestion is still pending.</p>"#
    ), "{definite}");
    assert!(!definite.contains("May have been saved"), "{definite}");
}

/// The batch result names each landed record; a failure is an alert with
/// the suggestion still pending, and Retry re-submits only the kept plans.
#[test]
fn the_batch_result_names_what_landed_and_offers_retry_for_the_rest() {
    let published = ["at://did:plc:owner/org.openlore.claim/a".to_string()];
    let failures = [BatchFailure {
        reason: "Your PDS could not be reached.".to_string(),
        written: FailedWrite::Definite,
    }];
    let retry = ["plan-b".to_string()];
    let html = batch_published_page(&BatchOutcome {
        published: &published,
        failures: &failures,
        retry_plan_ids: &retry,
        expired: 1,
        needs_sign_in: false,
        csrf_token: CSRF,
    });
    for part in [
        "<h1>Published 1 to your repo</h1>",
        "<code>at://did:plc:owner/org.openlore.claim/a</code>",
        r#"<p role="alert">Not published: Your PDS could not be reached. That suggestion is still pending.</p>"#,
        "1 of these previews had expired",
        &plan_input("plan-b"),
        &button(RETRY_LABEL),
    ] {
        assert!(html.contains(part), "missing {part}: {html}");
    }
    let signed_out = batch_published_page(&BatchOutcome {
        published: &[],
        failures: &failures,
        retry_plan_ids: &retry,
        expired: 0,
        needs_sign_in: true,
        csrf_token: CSRF,
    });
    assert!(!signed_out.contains(RETRY_LABEL) && signed_out.contains(SIGN_IN_LABEL));
    assert!(!signed_out.contains("To retract one"));
    assert!(!signed_out.contains("had expired"));
}

/// Every [`ScanRefused`] variant, in declaration order. The successor match
/// is exhaustive, so a new variant fails to compile until it is chained in.
fn every_scan_refusal() -> Vec<ScanRefused> {
    fn successor(refused: ScanRefused) -> Option<ScanRefused> {
        match refused {
            ScanRefused::AlreadyScanning => Some(ScanRefused::DailyLimitReached),
            ScanRefused::DailyLimitReached => Some(ScanRefused::AppBusy),
            ScanRefused::AppBusy => None,
        }
    }
    std::iter::successors(Some(ScanRefused::AlreadyScanning), |r| successor(*r)).collect()
}

/// The queue leads to "Choose repos" (US-RRA-001) for every GitHub step
/// (not linked with and without listed imports, needs re-verify, verified),
/// every latest scan (none, or a run in each [`ScanStatus`]) and every notice
/// (none, nothing to scan, each [`ScanRefused`], one over-limit refusal, a
/// decline).
///
/// `imports_listed` changes the page only for `NotLinked`, so the other steps
/// run once. `NotLinked` without listed imports and `NeedsReverify` render no
/// notices: those rows check the footer link only (the nothing-to-scan alert's
/// own link is pinned by `the_nothing_to_scan_notice_links_choose_repos`).
#[test]
fn every_queue_state_links_choose_repos() {
    let link = format!(r#"<a href="{REPOS_PATH}">{CHOOSE_REPOS_LABEL}</a>"#);
    let steps = [
        (GithubStep::NotLinked, false),
        (GithubStep::NotLinked, true),
        (
            GithubStep::NeedsReverify {
                login: "priyaraman",
            },
            false,
        ),
        (
            GithubStep::Verified {
                login: "priyaraman",
            },
            false,
        ),
    ];
    let scans = std::iter::once(None).chain(ScanStatus::ALL.into_iter().map(|s| Some(run(s))));
    let declined = key();
    let pending = [suggestion()];
    let over_limit = LimitRefusal {
        limit: 10,
        total: 11,
        excess: 1,
    };
    let notices = [
        None,
        Some(QueueNotice::NothingToScan),
        Some(QueueNotice::ScanOverLimit(over_limit)),
        Some(QueueNotice::Declined(&declined)),
    ]
    .into_iter()
    .chain(
        every_scan_refusal()
            .into_iter()
            .map(|refused| Some(QueueNotice::ScanRefused(refused))),
    )
    .collect::<Vec<_>>();
    for latest_scan in scans {
        for (github, imports_listed) in steps {
            for &notice in &notices {
                let html = review_page_of_scan(
                    &QueueView {
                        handle: "priyaraman.bsky.social",
                        csrf_token: CSRF,
                        github,
                        latest_scan,
                        pending: &pending,
                        tally: Tally::default(),
                        notice,
                    },
                    &ScanDetails {
                        imports_listed,
                        ..ScanDetails::default()
                    },
                );
                assert!(
                    html.contains(&link),
                    "{github:?} {imports_listed} {latest_scan:?} {notice:?}: {html}"
                );
            }
        }
    }
}

/// The refusal of a scan with nothing to read carries its fix: one click to
/// "Choose repos" (AC-002.5).
#[test]
fn the_nothing_to_scan_notice_links_choose_repos() {
    let html = verified_queue(
        None,
        &[],
        Tally::default(),
        Some(QueueNotice::NothingToScan),
    );
    let alert = format!(
        r#"<p role="alert">{NOTHING_TO_SCAN_MESSAGE} <a href="{REPOS_PATH}">{CHOOSE_REPOS_LABEL}</a></p>"#
    );
    assert!(html.contains(&alert), "{html}");
}

/// "Add a public repo" appears at the top of `/repos`, above the owned repo
/// checklist, so users do not have to scroll past all owned repos to add one.
#[test]
fn add_repo_form_is_at_the_top_of_repos_page() {
    let html = repos_page(&ReposView {
        csrf_token: CSRF,
        accounts: Vec::new(),
        imports: &[],
        chosen: 0,
        notice: None,
    });
    let add_form_pos = html
        .find(&format!(r#"action="{IMPORTS_PATH}""#))
        .expect("Add a public repo form present on /repos");
    let tick_prompt_pos = html
        .find("Tick the repos your next scan reads.")
        .expect("owned repo checklist intro present on /repos");
    assert!(
        add_form_pos < tick_prompt_pos,
        "Add a public repo form should appear above the repo checklist: {html}"
    );
}

/// The signed-in front page (`/review`) also exposes the "Add a public repo"
/// form with its CSRF token and accessible label.
#[test]
fn add_repo_form_is_on_the_review_front_page() {
    let html = verified_queue(None, &[], Tally::default(), None);
    for expected in [
        format!(r#"<form method="post" action="{IMPORTS_PATH}">"#),
        r#"aria-label="Add a public repo""#.to_string(),
        format!(r#"<button type="submit">{ADD_REPO_LABEL}</button>"#),
    ] {
        assert!(html.contains(&expected), "missing {expected}: {html}");
    }
}

/// ADR-011 (Slice N1): signed-in pages render the Canzan `global-nav` with
/// direct profile link (`/@{handle}`) + Sign out, and the persistent left
/// `workspace-nav` containing the 7 always-available user operations with one
/// active item.
#[test]
fn signed_in_pages_render_top_nav_with_profile_link_and_left_workspace_nav() {
    let html = verified_queue(None, &[], Tally::default(), None);
    for expected in [
        r#"<header class="global-nav">"#,
        r#"href="/@priyaraman.bsky.social""#,
        r#"action="/signout""#,
        r#"<nav class="workspace-nav" aria-label="Workspace">"#,
        r#"href="/review""#,
        r#"href="/repos""#,
        r#"href="/claims/new""#,
        r#"href="/github""#,
        r#"href="/search""#,
        r#"href="/philosophies""#,
        r#"href="/mcp""#,
        r#"href="/settings""#,
    ] {
        assert!(html.contains(expected), "missing {expected}: {html}");
    }
    assert_eq!(
        html.matches(r#"aria-current="page""#).count(),
        1,
        "exactly one active nav item on /review: {html}"
    );
}

/// ADR-011 (Slice N1): public pages render `global-nav` with Sign in and never
/// render the signed-in `workspace-nav` or `/signout`.
#[test]
fn public_pages_never_render_workspace_nav_or_signout() {
    let html = landing_page(PermissionMode::Granular, None);
    assert!(html.contains(r#"<header class="global-nav">"#), "{html}");
    assert!(html.contains("Sign in"), "{html}");
    assert!(!html.contains("workspace-nav"), "{html}");
    assert!(!html.contains(r#"action="/signout""#), "{html}");
}

/// ADR-012 (Slice V1): `/philosophies` renders every embedded seed philosophy
/// with its canonical object ID, description, and search link, and marks
/// `Philosophies` active in the signed-in left nav.
#[test]
fn philosophies_page_renders_all_seed_philosophies_with_descriptions() {
    let html = philosophies_page_with_nav(NavChrome::SignedIn {
        handle: "priyaraman.bsky.social",
        csrf_token: CSRF,
        current: Some(NavSection::Philosophies),
    });
    assert!(
        html.contains(r#"<nav class="workspace-nav" aria-label="Workspace">"#),
        "{html}"
    );
    assert!(
        html.contains(r#"href="/philosophies" aria-current="page""#),
        "{html}"
    );
    let seeds = ports::lexicon::philosophy::seeds();
    assert!(
        html.contains(&format!("<strong>{} philosophies</strong>", seeds.len())),
        "missing total count at top of /philosophies: {html}"
    );
    for seed in seeds {
        let id = ports::lexicon::philosophy::object_id(&seed.name);
        assert!(
            html.contains(&format!(r#"id="{}""#, seed.name)),
            "missing anchor for {}",
            seed.name
        );
        assert!(
            html.contains(&id),
            "missing object id {id} for {}",
            seed.name
        );
        assert!(
            html.contains(&format!(r#"href="/search?dim=object&amp;q={id}""#)),
            "missing search link for {id}"
        );
        assert!(
            html.contains(&seed.description[..seed.description.len().min(32)]),
            "missing description for {}",
            seed.name
        );
    }
}

/// Top nav includes an "About" link on both public and signed-in pages, and
/// `/about` explains what OpenLore is, what it does, and why it's useful.
#[test]
fn about_page_is_linked_from_top_nav_and_explains_openlore() {
    let public_html = about_page();
    for expected in [
        r#"<header class="global-nav">"#,
        r#"href="/about" aria-current="page""#,
        "About OpenLore",
        "What OpenLore is",
        "What it does",
        "Why it's useful",
    ] {
        assert!(
            public_html.contains(expected),
            "missing {expected}: {public_html}"
        );
    }
    assert!(!public_html.contains("workspace-nav"), "{public_html}");

    let signed_in_html = about_page_with_nav(NavChrome::SignedIn {
        handle: "priyaraman.bsky.social",
        csrf_token: CSRF,
        current: Some(NavSection::About),
    });
    assert!(
        signed_in_html.contains(r#"href="/about" aria-current="page""#),
        "{signed_in_html}"
    );
    assert!(
        signed_in_html.contains(r#"<nav class="workspace-nav" aria-label="Workspace">"#),
        "{signed_in_html}"
    );
}

/// ADR-016 D3: what the gate says when GitHub just called every repo this
/// record names public — the answer these page contracts assume.
fn gate_confirming(
    claim: &ports::claim_domain::UnsignedClaim,
) -> review_domain::public_repo::PublicRepoAnswer {
    let public = review_domain::public_repo::claim_record_repos(claim)
        .names()
        .map(|name| {
            let full_name = name.full_name();
            (
                name.clone(),
                ports::PublicRepo {
                    repo_id: 1,
                    full_name,
                },
            )
        })
        .collect();
    review_domain::public_repo::PublicRepoAnswer::of(public)
}
