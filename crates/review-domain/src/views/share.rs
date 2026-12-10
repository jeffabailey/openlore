//! The opt-in share post (US-BRA-008): previewed, editable, posted on
//! confirm.

use maud::html;

use super::*;
use crate::failed_write::FailedWrite;

/// The owner's way from their profile to the share preview.
pub const SHARE_LABEL: &str = "Share on Bluesky…";

/// The only button that posts.
pub const POST_LABEL: &str = "Post to Bluesky";

/// Leaving the preview without posting.
pub const DONT_POST_LABEL: &str = "Don't post";

/// What a share past the day's allowance is told (ADR-076 §2: 5 a day).
pub const SHARE_LIMIT_NOTICE: &str = "You have shared 5 times today, the most a day allows. \
     Nothing was posted; please come back tomorrow.";

/// The share preview: the editable text, the profile link it carries, and
/// the one button that posts. `notice` explains why an earlier press did
/// not post (too long, refused by the PDS); the owner's text is kept.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SharePreview<'a> {
    pub plan_id: &'a str,
    pub csrf_token: &'a str,
    pub text: &'a str,
    pub profile_url: &'a str,
    pub profile_path: &'a str,
    pub notice: Option<&'a str>,
}

pub fn share_preview_page(view: &SharePreview<'_>) -> String {
    share_preview_page_listing(view, &[])
}

/// The share preview listing `not_counted`: the published claims the draft
/// does not quote, the owner's authority over their repo not proven in this
/// request (P-OOS-2).
pub fn share_preview_page_listing(
    view: &SharePreview<'_>,
    not_counted: &[PublishedClaim],
) -> String {
    share_preview_page_listing_with_nav(
        view,
        not_counted,
        NavChrome::Public {
            current: Some(NavSection::Share),
        },
    )
}

/// Share preview page with explicit navigation chrome (ADR-011).
pub fn share_preview_page_listing_with_nav(
    view: &SharePreview<'_>,
    not_counted: &[PublishedClaim],
    nav: NavChrome<'_>,
) -> String {
    page_with_nav(
        "Share on Bluesky",
        nav,
        html! {
            h1 { "Share on Bluesky" }
            @if let Some(notice) = view.notice {
                p role="alert" { (notice) }
            }
            p {
                "Nothing has been posted yet. Edit the text if you like; it is posted to \
                 Bluesky only when you press " (POST_LABEL) "."
            }
            p { "Your post links to your profile: " a href=(view.profile_url) { (view.profile_url) } }
            @if !not_counted.is_empty() {
                ul {
                    @for claim in not_counted {
                        li {
                            (claim.subject.trim_start_matches("github:")) " — "
                            (claim.object.rsplit('.').next().unwrap_or(&claim.object)) ": "
                            (crate::share::NOT_COUNTED)
                        }
                    }
                }
            }
            form method="post" action="/share" {
                (csrf_field(view.csrf_token))
                input type="hidden" name="plan" value=(view.plan_id);
                label for="share-text" { "Post text" }
                textarea id="share-text" name="text" rows="6" cols="60" { (view.text) }
                button type="submit" { (POST_LABEL) }
            }
            p { a href=(view.profile_path) { (DONT_POST_LABEL) } }
        },
    )
}

/// The post landed in the owner's repo.
pub fn share_posted_page(at_uri: &str, profile_path: &str) -> String {
    page(
        "Posted",
        html! {
            h1 { "Posted." }
            p { "Your post is in your repo at " code { (at_uri) } }
            (back_to_profile(profile_path))
        },
    )
}

/// Why a confirmed post did not land, and how to try again. A post the PDS
/// may have stored (`written`) is never called unpublished (U-45); its key
/// is the PDS's own, so posting again may post twice.
pub fn share_failed_notice(reason: &str, written: FailedWrite) -> String {
    match written {
        FailedWrite::Definite => format!(
            "Your post wasn't published: {reason} Your profile and claims are unchanged. \
             Press {POST_LABEL} to try again."
        ),
        FailedWrite::MayHaveStored => format!(
            "Your post may have been saved: {reason} Your profile and claims are unchanged. \
             Check Bluesky before you press {POST_LABEL} again, or it may post twice."
        ),
    }
}

/// Nothing to share (no live published claim), or the preview expired.
pub fn share_unavailable_page(reason: &str) -> String {
    page(
        "Nothing to share",
        html! {
            h1 { "Nothing to share" }
            p role="alert" { (reason) }
            p { a href="/review" { (REVIEW_SUGGESTIONS_LABEL) } }
        },
    )
}
