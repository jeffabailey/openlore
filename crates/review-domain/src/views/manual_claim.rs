//! Manual claim authoring UI views (`GET /claims/new`, `POST /claims/preview`,
//! `POST /claims/publish`; ADR-008 §3).

use maud::html;

use super::*;
use crate::edits::philosophy_choices;
use crate::plans::PublishPlan;

pub const NEW_CLAIM_PATH: &str = "/claims/new";
pub const MANUAL_CLAIM_PREVIEW_ACTION: &str = "/claims/preview";
pub const MANUAL_CLAIM_PUBLISH_ACTION: &str = "/claims/publish";

pub const PREVIEW_MANUAL_CLAIM_LABEL: &str = "Preview claim";
pub const PUBLISH_MANUAL_CLAIM_LABEL: &str = "Publish claim";

pub const MANUAL_CLAIM_FRAMING: &str =
    "A claim is published to your own ATProto repo as your recorded view, not as truth.";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ManualClaimComposeView<'a> {
    pub subject: &'a str,
    pub object: &'a str,
    pub confidence: &'a str,
    pub evidence: &'a str,
    pub notice: Option<&'a str>,
    pub csrf_token: &'a str,
}

pub fn manual_claim_compose_page(view: &ManualClaimComposeView<'_>) -> String {
    manual_claim_compose_page_with_nav(
        view,
        NavChrome::Public {
            current: Some(NavSection::NewClaim),
        },
    )
}

pub fn manual_claim_compose_page_with_nav(
    view: &ManualClaimComposeView<'_>,
    nav: NavChrome<'_>,
) -> String {
    let choices = philosophy_choices(view.object);
    page_with_nav(
        "Author a claim",
        nav,
        html! {
            h1 { "Author a claim" }
            p { (MANUAL_CLAIM_FRAMING) }
            @if let Some(notice) = view.notice {
                p role="alert" { (notice) }
            }
            form method="post" action=(MANUAL_CLAIM_PREVIEW_ACTION) {
                (csrf_field(view.csrf_token))
                label for="subject" { "Subject (e.g. github:owner/repo or https://...)" }
                input id="subject" name="subject" type="text" value=(view.subject) required;
                label for="object" { "Philosophy" }
                select id="object" name="object" {
                    @for choice in &choices {
                        option value=(choice) selected[view.object == choice] {
                            (choice)
                        }
                    }
                }
                label for="confidence" { "Confidence (0.00 to 1.00)" }
                input id="confidence" name="confidence" type="text" value=(view.confidence) required;
                label for="evidence" { "Evidence URL (optional)" }
                input id="evidence" name="evidence" type="text" value=(view.evidence);
                button type="submit" { (PREVIEW_MANUAL_CLAIM_LABEL) }
            }
            p { a href="/review" { (CANCEL_LABEL) } }
        },
    )
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ManualClaimPreviewView<'a> {
    pub plan: &'a PublishPlan,
    pub csrf_token: &'a str,
}

pub fn manual_claim_preview_page(view: &ManualClaimPreviewView<'_>) -> String {
    manual_claim_preview_page_with_nav(
        view,
        NavChrome::Public {
            current: Some(NavSection::NewClaim),
        },
    )
}

pub fn manual_claim_preview_page_with_nav(
    view: &ManualClaimPreviewView<'_>,
    nav: NavChrome<'_>,
) -> String {
    page_with_nav(
        "Preview claim",
        nav,
        html! {
            h1 { "Preview claim" }
            p { (claim_headline(&view.plan.claim().subject, &view.plan.claim().object)) }
            p { strong { (MANUAL_CLAIM_FRAMING) } }
            p {
                "Confidence " (confidence_with_bucket(view.plan.claim().confidence.basis_points() as u16))
            }
            p { "This claim will be created at " code { (view.plan.at_uri()) } "." }
            p { "Nothing has been published yet." }
            (plan_form(MANUAL_CLAIM_PUBLISH_ACTION, view.plan.rkey(), view.csrf_token, PUBLISH_MANUAL_CLAIM_LABEL))
            p { a href=(NEW_CLAIM_PATH) { (CANCEL_LABEL) } }
        },
    )
}
