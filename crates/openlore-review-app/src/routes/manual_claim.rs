//! `GET /claims/new`, `POST /claims/preview`, and `POST /claims/publish`:
//! manual claim authoring in the hosted review app (ADR-008 §3).
//!
//! Enforces owner-only signing (`PublishChecks::permit`) for every `github:`
//! subject, allows non-github subjects via `exempt_permit`, and requires
//! `Atproto` authority (`PdsWriteWitness`) + take-once `PlanKind::Publish` plan
//! to execute via `execute_publish`.

use hyper::StatusCode;
use ports::claim_domain::authority::{
    exempt_permit, requirement, ClaimShape, Requirement, SigningPermit,
};
use review_domain::edits::parse_confidence;
use review_domain::plans::{plan_expires_at, publish_plan, restore_plan, rfc3339_utc, ClaimDraft};
use review_domain::public_repo::ClaimRepos;
use review_domain::views::{self, ManualClaimComposeView, ManualClaimPreviewView};
use review_ports::{PlanKind, SuggestionKey};

use crate::executor::execute_publish;
use crate::http::{App, PageRequest, Reply};
use crate::limiter::unix_now_secs;
use crate::routes::confirm::take_confirmed_plan;
use crate::routes::review::{confirmed_public, not_found, PublishChecks};
use crate::routes::signin::{csrf_token_for, current_session, field, signed_in_post, to_landing};

const PREDICATE: &str = "embodiesPhilosophy";
const INVALID_SUBJECT_NOTICE: &str =
    "Enter a valid subject (e.g. github:owner/repo or https://...).";
const INVALID_CONFIDENCE_NOTICE: &str = "Enter a number from 0.00 to 1.00.";
/// ADR-016 D3, I-PUB-1: what the form says instead of the text it refuses.
/// It names no repo and does not say which of the two it is.
const HIDDEN_REPO_NOTICE: &str =
    "That repo is not public, or we could not check it. Nothing was published.";

/// `GET /claims/new`: compose a manual claim.
pub(crate) fn new_claim_form(app: &App, request: &PageRequest) -> Reply {
    let Some((cookie, session)) = current_session(app, request) else {
        return to_landing();
    };
    let csrf = csrf_token_for(&cookie);
    Reply::page(
        StatusCode::OK,
        views::manual_claim_compose_page_with_nav(
            &ManualClaimComposeView {
                subject: "",
                object: "org.openlore.philosophy.test-driven",
                confidence: "0.75",
                evidence: "",
                notice: None,
                csrf_token: &csrf,
            },
            views::NavChrome::SignedIn {
                handle: &session.handle,
                csrf_token: &csrf,
                current: Some(views::NavSection::NewClaim),
            },
        ),
    )
}

/// `POST /claims/preview`: validate fields, check `SigningPermit` for `github:`
/// subjects, store a take-once `PlanKind::Publish` plan, and render preview.
pub(crate) async fn preview_manual_claim(app: &App, request: &PageRequest) -> Reply {
    let (cookie, session) = match signed_in_post(app, request) {
        Ok(signed_in) => signed_in,
        Err(refused) => return refused,
    };
    let csrf = csrf_token_for(&cookie);
    let nav = views::NavChrome::SignedIn {
        handle: &session.handle,
        csrf_token: &csrf,
        current: Some(views::NavSection::NewClaim),
    };
    let subject = field(&request.form, "subject").unwrap_or_default();
    let subject = subject.trim();
    let object = field(&request.form, "object").unwrap_or_default();
    let object = object.trim();
    let confidence_raw = field(&request.form, "confidence").unwrap_or_default();
    let evidence_raw = field(&request.form, "evidence").unwrap_or_default();
    // ADR-016 D3, I-PUB-1: the gate answers over EVERY text this page can
    // print back — the subject, the philosophy, the confidence and the
    // evidence all return in the refill below — and it answers before the
    // first of those pages is built, before a plan is stored, and before
    // `PublishChecks::refused`, which prints the subject.
    if !confirmed_public(
        app,
        &composed_repos(subject, object, &confidence_raw, &evidence_raw),
    )
    .await
    {
        return Reply::page(
            StatusCode::UNPROCESSABLE_ENTITY,
            views::manual_claim_compose_page_with_nav(
                &ManualClaimComposeView {
                    subject: "",
                    object: "",
                    confidence: "",
                    evidence: "",
                    notice: Some(HIDDEN_REPO_NOTICE),
                    csrf_token: &csrf,
                },
                nav,
            ),
        );
    }
    if subject.is_empty() || object.is_empty() {
        return Reply::page(
            StatusCode::UNPROCESSABLE_ENTITY,
            views::manual_claim_compose_page_with_nav(
                &ManualClaimComposeView {
                    subject,
                    object,
                    confidence: &confidence_raw,
                    evidence: &evidence_raw,
                    notice: Some(INVALID_SUBJECT_NOTICE),
                    csrf_token: &csrf,
                },
                nav,
            ),
        );
    }
    let Ok(confidence_bp) = parse_confidence(&confidence_raw) else {
        return Reply::page(
            StatusCode::UNPROCESSABLE_ENTITY,
            views::manual_claim_compose_page_with_nav(
                &ManualClaimComposeView {
                    subject,
                    object,
                    confidence: &confidence_raw,
                    evidence: &evidence_raw,
                    notice: Some(INVALID_CONFIDENCE_NOTICE),
                    csrf_token: &csrf,
                },
                nav,
            ),
        );
    };
    let permit = match obtain_permit(app, &session.owner_did, subject).await {
        Ok(permit) => permit,
        Err(reply) => return reply,
    };
    let evidence = if evidence_raw.trim().is_empty() {
        Vec::new()
    } else {
        vec![evidence_raw.trim().to_string()]
    };
    let draft = ClaimDraft {
        key: SuggestionKey {
            subject: subject.to_string(),
            predicate: PREDICATE.to_string(),
            object: object.to_string(),
        },
        evidence,
        confidence_bp,
    };
    let now = unix_now_secs();
    let Ok(plan) = publish_plan(&permit, &draft, &rfc3339_utc(now)) else {
        return Reply::page(
            StatusCode::UNPROCESSABLE_ENTITY,
            views::manual_claim_compose_page_with_nav(
                &ManualClaimComposeView {
                    subject,
                    object,
                    confidence: &confidence_raw,
                    evidence: &evidence_raw,
                    notice: Some(INVALID_SUBJECT_NOTICE),
                    csrf_token: &csrf,
                },
                nav,
            ),
        );
    };
    if app
        .plans
        .put_publish_plan(&session.owner_did, &plan.stored(), plan_expires_at(now))
        .is_err()
    {
        return Reply::page(
            StatusCode::SERVICE_UNAVAILABLE,
            views::manual_claim_compose_page_with_nav(
                &ManualClaimComposeView {
                    subject,
                    object,
                    confidence: &confidence_raw,
                    evidence: &evidence_raw,
                    notice: Some("Could not prepare preview right now. Nothing was published."),
                    csrf_token: &csrf,
                },
                nav,
            ),
        );
    }
    Reply::page(
        StatusCode::OK,
        views::manual_claim_preview_page_with_nav(
            &ManualClaimPreviewView {
                plan: &plan,
                csrf_token: &csrf,
            },
            nav,
        ),
    )
}

/// `POST /claims/publish`: consume the take-once plan, re-verify permit, and
/// execute the PDS write through `execute_publish` with `PdsWriteWitness`.
pub(crate) async fn confirm_manual_claim(app: &App, request: &PageRequest) -> Reply {
    let confirmed = match take_confirmed_plan(app, request, PlanKind::Publish) {
        Ok(confirmed) => confirmed,
        Err(refused) => return refused,
    };
    if confirmed.expired() {
        return Reply::page(StatusCode::GONE, views::plan_expired_page());
    }
    let subject = confirmed.stored.key.subject.clone();
    // ADR-016 D3, I-PUB-1: the repo may have turned private since the
    // preview, so the gate answers again — over the record about to be
    // written, evidence links included — before anything reaches the PDS.
    // The plan goes back under its own deadline, and the refusal is the
    // same "not found" every other hidden repo gets.
    if !confirmed_public(app, &stored_repos(&confirmed.stored)).await {
        let _ = app.plans.put_publish_plan(
            confirmed.owner_did(),
            &confirmed.stored,
            confirmed.expires_at,
        );
        return not_found();
    }
    let permit = match obtain_permit(app, confirmed.owner_did(), &subject).await {
        Ok(permit) => permit,
        Err(reply) => {
            let _ = app.plans.put_publish_plan(
                confirmed.owner_did(),
                &confirmed.stored,
                confirmed.expires_at,
            );
            return reply;
        }
    };
    let Ok(plan) = restore_plan(&permit, &confirmed.stored) else {
        return not_found();
    };
    match execute_publish(
        app.repo_write.as_ref(),
        app.repo_read.as_ref(),
        &confirmed.witness,
        &plan,
    )
    .await
    {
        Ok(at_uri) => Reply::page(StatusCode::OK, views::published_page(&at_uri)),
        Err(failure) => {
            let _ = app.plans.put_publish_plan(
                confirmed.owner_did(),
                &confirmed.stored,
                confirmed.expires_at,
            );
            Reply::page(
                StatusCode::BAD_GATEWAY,
                views::counter_refused_page(
                    "Nothing was published",
                    failure.message(),
                    Some(failure.failed_write()),
                    views::NEW_CLAIM_PATH,
                ),
            )
        }
    }
}

/// Every repo the composed claim names (ADR-016 D2): its subject and every
/// other field the form prints back.
fn composed_repos<'a>(
    subject: &'a str,
    object: &'a str,
    confidence: &'a str,
    evidence: &'a str,
) -> ClaimRepos {
    ClaimRepos::of(subject, &[object, confidence, evidence])
}

/// Every repo the record of a stored plan names (ADR-016 D2): its subject,
/// its philosophy, and any address inside the record itself — the evidence
/// links the preview took are part of what a confirm writes.
fn stored_repos(stored: &review_ports::StoredPublishPlan) -> ClaimRepos {
    ClaimRepos::of(
        &stored.key.subject,
        &[&stored.key.object, &stored.record_json],
    )
}

/// Mint a `SigningPermit`: `github:` subjects MUST pass owner-only
/// `PublishChecks::permit`; non-github subjects are exempt.
async fn obtain_permit(app: &App, owner_did: &str, subject: &str) -> Result<SigningPermit, Reply> {
    let shape = ClaimShape {
        subject,
        predicate: PREDICATE,
        reference_types: &[],
    };
    match requirement(shape) {
        Requirement::Exempt => exempt_permit(owner_did, shape).ok_or_else(not_found),
        Requirement::Repo { .. } | Requirement::Person(_) => {
            let mut checks = PublishChecks::new(app, owner_did);
            match checks.permit(subject).await {
                Ok(permit) => Ok(permit),
                Err(refusal) => Err(checks.refused(subject, refusal).await),
            }
        }
        Requirement::Malformed => Err(not_found()),
    }
}
