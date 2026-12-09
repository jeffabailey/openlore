//! Counter-claim UI views (ADR-008 §1): compose, preview, publish confirmation,
//! and refusal pages. Additive: never overwrites the target claim.

use maud::html;

use super::*;
use crate::failed_write::FailedWrite;
use crate::plans::CounterPlan;
use ports::claim_domain::UnsignedClaim;

/// Route paths for the counter-claim flow.
pub const COUNTER_PATH: &str = "/counter";
pub const COUNTER_PREVIEW_ACTION: &str = "/counter/preview";
pub const COUNTER_PUBLISH_ACTION: &str = "/counter/publish";

/// Link label on public `/@handle` cards for non-owners.
pub const COUNTER_CLAIM_LABEL: &str = "Counter this claim";

/// Button label on the compose form.
pub const PREVIEW_COUNTER_LABEL: &str = "Preview counter-claim";

/// Button label on the preview form (triggers Step-Up for GitHub-only sessions).
pub const PUBLISH_COUNTER_LABEL: &str = "Publish counter-claim";

/// Framing notice carrying the cross-feature I-7 "not as truth" literal.
pub const COUNTER_FRAMING_NOTICE: &str = "A counter-claim is published to your own ATProto repo \
     as your recorded disagreement, not as truth. It never overwrites or removes the original claim.";

/// Compose view for `GET /counter` (and re-render on invalid reason).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CounterComposeView<'a> {
    pub target_cid: &'a str,
    pub target_author_did: &'a str,
    pub target: &'a UnsignedClaim,
    pub reason: &'a str,
    pub notice: Option<&'a str>,
    pub csrf_token: &'a str,
    pub back_path: &'a str,
}

pub fn counter_compose_page(view: &CounterComposeView<'_>) -> String {
    page(
        "Counter this claim",
        html! {
            h1 { "Counter this claim" }
            p { (claim_headline(&view.target.subject, &view.target.object)) }
            p { (COUNTER_FRAMING_NOTICE) }
            @if let Some(notice) = view.notice {
                p role="alert" { (notice) }
            }
            form method="post" action=(COUNTER_PREVIEW_ACTION) {
                (csrf_field(view.csrf_token))
                input type="hidden" name="target" value=(view.target_cid);
                input type="hidden" name="author" value=(view.target_author_did);
                label for="reason" { "Why do you disagree with this claim?" }
                textarea id="reason" name="reason" rows="4" required { (view.reason) }
                button type="submit" { (PREVIEW_COUNTER_LABEL) }
            }
            p { a href=(view.back_path) { (CANCEL_LABEL) } }
        },
    )
}

/// Preview view for `POST /counter/preview`: shows exact record URI, target CID,
/// normalized reason, I-7 framing, and the one confirm button. Nothing is written.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CounterPreviewView<'a> {
    pub plan: &'a CounterPlan,
    pub csrf_token: &'a str,
    pub back_path: &'a str,
}

pub fn counter_preview_page(view: &CounterPreviewView<'_>) -> String {
    page(
        "Preview counter-claim",
        html! {
            h1 { "Preview counter-claim" }
            p { (claim_headline(&view.plan.claim().subject, &view.plan.claim().object)) }
            p { strong { (COUNTER_FRAMING_NOTICE) } }
            p { "Reason: " (view.plan.reason()) }
            p {
                "This counter-claim will be created at " code { (view.plan.at_uri()) }
                " referencing " code { (view.plan.target_cid()) } "."
            }
            p { "Nothing has been published yet." }
            (plan_form(COUNTER_PUBLISH_ACTION, view.plan.rkey(), view.csrf_token, PUBLISH_COUNTER_LABEL))
            p { a href=(view.back_path) { (CANCEL_LABEL) } }
        },
    )
}

/// Published confirmation view for `POST /counter/publish`.
pub fn counter_published_page(at_uri: &str, back_path: &str) -> String {
    page(
        "Counter-claim published",
        html! {
            h1 { "Counter-claim published" }
            p { "Your counter-claim is in your repo at " code { (at_uri) } "." }
            p { "The original claim stays untouched; your counter-claim coexists alongside it." }
            p { a href=(back_path) { "Back" } }
        },
    )
}

/// Refusal / failure view for counter-claim errors (self-counter, expired, PDS failure).
pub fn counter_refused_page(
    heading: &str,
    reason: &str,
    written: Option<FailedWrite>,
    back_path: &str,
) -> String {
    let title = match written {
        Some(FailedWrite::MayHaveStored) => "Your counter-claim may have been saved",
        _ => heading,
    };
    page(
        title,
        html! {
            h1 { (title) }
            p role="alert" { (reason) }
            p { a href=(back_path) { "Back" } }
        },
    )
}
