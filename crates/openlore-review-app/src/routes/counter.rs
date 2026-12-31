//! `GET /counter`, `POST /counter/preview`, and `POST /counter/publish`:
//! the UI counter-claim pathway (ADR-008 §1).
//!
//! A counter-claim is a new self-attested record in the viewer's own PDS
//! carrying a `counters` reference to the target claim's CID and a mandatory
//! NFC-normalized reason. It never overwrites or modifies the target claim.
//!
//! Authority:
//! - `GET /counter` and `POST /counter/preview`: `AnySession` (so a user with a
//!   GitHub-only session can inspect and compose a preview, then hit 403 Step-Up
//!   on publish).
//! - `POST /counter/publish`: `SameOriginPost` + `Atproto` (`PdsWriteWitness`).

use hyper::StatusCode;
use ports::claim_domain::{RecordOrigin, UnsignedClaim};
use ports::ResolvedIdentity;
use review_domain::failed_write::FailedWrite;
use review_domain::plans::{
    counter_plan, plan_expires_at, restore_counter_plan, rfc3339_utc, PlanError,
};
use review_domain::public_repo::{claim_record_repos, ClaimRepos};
use review_domain::views::{self, live_published_claim, CounterComposeView, CounterPreviewView};
use review_ports::PlanKind;

use crate::executor::execute_counter;
use crate::http::{App, PageRequest, Reply};
use crate::limiter::unix_now_secs;
use crate::routes::confirm::take_confirmed_plan;
use crate::routes::review::{confirmed_public, not_found};
use crate::routes::signin::{csrf_token_for, current_session, field, signed_in_post, to_landing};

const SELF_COUNTER_NOTICE: &str =
    "You cannot publish a counter-claim against your own claim. Use Retract on your profile instead.";
const BLANK_REASON_NOTICE: &str =
    "Enter a reason explaining why you disagree (1 to 1000 characters).";
const REASON_NAMES_HIDDEN_REPO_NOTICE: &str =
    "Your reason names a repo that is not public, or that we could not check. Take the repo out of your reason and try again.";
const EXPIRED_NOTICE: &str =
    "This preview has expired. Nothing was published; open Counter this claim again.";
const NOT_PREPARED_NOTICE: &str =
    "We couldn't prepare your counter-claim right now. Nothing was published; try again shortly.";

/// `GET /counter?target=<cid>&author=<did>`: compose form for a counter-claim.
/// Refuses self-countering with 400 Bad Request before showing a compose form.
pub(crate) async fn counter_form(app: &App, request: &PageRequest) -> Reply {
    let Some((cookie, session)) = current_session(app, request) else {
        return to_landing();
    };
    let target_cid = field(&request.query, "target").unwrap_or_default();
    let author_did = field(&request.query, "author").unwrap_or_default();
    if target_cid.is_empty() || author_did.is_empty() {
        return not_found();
    }
    if author_did == session.owner_did {
        return Reply::page(
            StatusCode::BAD_REQUEST,
            views::counter_refused_page(
                "Cannot counter your own claim",
                SELF_COUNTER_NOTICE,
                None,
                &format!("/@{}", session.handle),
            ),
        );
    }
    let (identity, target) = match load_target(app, &author_did, &target_cid).await {
        Ok(found) => found,
        Err(reply) => return reply,
    };
    if !shown(app, &target).await {
        return not_found();
    }
    let back_path = format!("/@{}", identity.verified_handle);
    Reply::page(
        StatusCode::OK,
        views::counter_compose_page(&CounterComposeView {
            target_cid: &target_cid,
            target_author_did: &identity.did,
            target: &target,
            reason: "",
            notice: None,
            csrf_token: &csrf_token_for(&cookie),
            back_path: &back_path,
        }),
    )
}

/// `POST /counter/preview`: validate reason and target, store a take-once
/// `PlanKind::Counter` plan, and show the exact preview. Writes nothing to PDS.
pub(crate) async fn counter_preview(app: &App, request: &PageRequest) -> Reply {
    let (cookie, session) = match signed_in_post(app, request) {
        Ok(signed_in) => signed_in,
        Err(refused) => return refused,
    };
    let target_cid = field(&request.form, "target").unwrap_or_default();
    let author_did = field(&request.form, "author").unwrap_or_default();
    let reason = field(&request.form, "reason").unwrap_or_default();
    if target_cid.is_empty() || author_did.is_empty() {
        return not_found();
    }
    if author_did == session.owner_did {
        return Reply::page(
            StatusCode::BAD_REQUEST,
            views::counter_refused_page(
                "Cannot counter your own claim",
                SELF_COUNTER_NOTICE,
                None,
                &format!("/@{}", session.handle),
            ),
        );
    }
    let (identity, target) = match load_target(app, &author_did, &target_cid).await {
        Ok(found) => found,
        Err(reply) => return reply,
    };
    if !shown(app, &target).await {
        return not_found();
    }
    let back_path = format!("/@{}", identity.verified_handle);
    // The reason is printed back and published, so it is held to the same
    // rule. The page does not repeat it (I-PUB-1: its writer included).
    if !confirmed_public(app, &ClaimRepos::of(&target.subject, &[&reason])).await {
        return Reply::page(
            StatusCode::UNPROCESSABLE_ENTITY,
            views::counter_refused_page(
                "Nothing was published",
                REASON_NAMES_HIDDEN_REPO_NOTICE,
                None,
                &back_path,
            ),
        );
    }
    let now = unix_now_secs();
    let plan = match counter_plan(
        &session.owner_did,
        &target_cid,
        &target,
        &reason,
        &rfc3339_utc(now),
    ) {
        Ok(plan) => plan,
        Err(PlanError::SelfCounter) => {
            return Reply::page(
                StatusCode::BAD_REQUEST,
                views::counter_refused_page(
                    "Cannot counter your own claim",
                    SELF_COUNTER_NOTICE,
                    None,
                    &back_path,
                ),
            );
        }
        Err(PlanError::InvalidReason) => {
            return Reply::page(
                StatusCode::UNPROCESSABLE_ENTITY,
                views::counter_compose_page(&CounterComposeView {
                    target_cid: &target_cid,
                    target_author_did: &identity.did,
                    target: &target,
                    reason: &reason,
                    notice: Some(BLANK_REASON_NOTICE),
                    csrf_token: &csrf_token_for(&cookie),
                    back_path: &back_path,
                }),
            );
        }
        Err(_) => return not_found(),
    };
    if app
        .plans
        .put_publish_plan(&session.owner_did, &plan.stored(), plan_expires_at(now))
        .is_err()
    {
        return Reply::page(
            StatusCode::SERVICE_UNAVAILABLE,
            views::counter_refused_page(
                "Nothing was published",
                NOT_PREPARED_NOTICE,
                Some(FailedWrite::Definite),
                &back_path,
            ),
        );
    }
    Reply::page(
        StatusCode::OK,
        views::counter_preview_page(&CounterPreviewView {
            plan: &plan,
            csrf_token: &csrf_token_for(&cookie),
            back_path: &back_path,
        }),
    )
}

/// `POST /counter/publish`: consume the take-once `PlanKind::Counter` plan and
/// create the counter-claim record in the viewer's own PDS via `PdsWriteWitness`.
pub(crate) async fn confirm_counter(app: &App, request: &PageRequest) -> Reply {
    let confirmed = match take_confirmed_plan(app, request, PlanKind::Counter) {
        Ok(confirmed) => confirmed,
        Err(refused) => return refused,
    };
    if confirmed.expired() {
        return Reply::page(
            StatusCode::GONE,
            views::counter_refused_page(
                "Preview expired",
                EXPIRED_NOTICE,
                Some(FailedWrite::Definite),
                "/review",
            ),
        );
    }
    let Ok(plan) = restore_counter_plan(confirmed.owner_did(), &confirmed.stored) else {
        return not_found();
    };
    // The repo may have gone private between the preview and this press.
    // Nothing is written to a PDS before the gate confirms it again.
    if !shown(app, plan.claim()).await {
        return not_found();
    }
    match execute_counter(
        app.repo_write.as_ref(),
        app.repo_read.as_ref(),
        &confirmed.witness,
        &plan,
    )
    .await
    {
        Ok(at_uri) => Reply::page(
            StatusCode::OK,
            views::counter_published_page(&at_uri, "/review"),
        ),
        Err(failure) => {
            let _ =
                app.plans
                    .put_publish_plan(plan.owner_did(), &plan.stored(), confirmed.expires_at);
            Reply::page(
                StatusCode::BAD_GATEWAY,
                views::counter_refused_page(
                    "Nothing was published",
                    failure.message(),
                    Some(failure.failed_write()),
                    "/review",
                ),
            )
        }
    }
}

/// Whether a counter page may render this claim at all (ADR-016 D3,
/// I-PUB-1). A counter page is about ANOTHER person's claim, so a claim
/// about a repo GitHub has not just called public is simply not found:
/// the page cannot name the repo, and nobody learns that it exists.
async fn shown(app: &App, target: &UnsignedClaim) -> bool {
    confirmed_public(app, &claim_record_repos(target)).await
}

/// Resolve `author_did` and fetch the live published claim `target_cid` from
/// the author's PDS.
async fn load_target(
    app: &App,
    author_did: &str,
    target_cid: &str,
) -> Result<(ResolvedIdentity, UnsignedClaim), Reply> {
    let identity = app.identity.resolve_did(author_did).await.map_err(|_| {
        Reply::page(
            StatusCode::SERVICE_UNAVAILABLE,
            views::counter_refused_page(
                "Cannot load claim",
                views::DIRECTORY_UNREACHABLE_NOTICE,
                None,
                "/review",
            ),
        )
    })?;
    let listing = app
        .repo_listing
        .list_repo_claims(&identity.pds_endpoint, &identity.did)
        .await
        .map_err(|_| {
            Reply::page(
                StatusCode::SERVICE_UNAVAILABLE,
                views::counter_refused_page(
                    "Cannot load claim",
                    views::PDS_UNREACHABLE_NOTICE,
                    None,
                    &format!("/@{}", identity.verified_handle),
                ),
            )
        })?;
    let origin = RecordOrigin::of(&listing.fetched_from, &identity.pds_endpoint);
    let claim = live_published_claim(&identity.did, &listing.records, origin, target_cid)
        .ok_or_else(not_found)?;
    Ok((identity, claim))
}
