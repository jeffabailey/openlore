//! Page renderers (maud). Each page is chrome + body, as in ADR-032.
//! Copy constants here are the single source of truth for the app's text.
//!
//! One submodule per surface; every page, view and copy constant is
//! re-exported here, so callers name them `views::…`. The fragments several
//! pages share (chrome, anti-forgery field, plan forms, headlines,
//! confidence text) live in this module.

use maud::{html, Markup, DOCTYPE};
use review_ports::SuggestionKey;

use crate::lifecycle::BASIS_POINTS;
use crate::philosophy_slug;

mod about;
mod counter;
mod github;
mod landing;
mod manual_claim;
mod mcp;
mod philosophies;
mod profile;
mod publish;
mod queue;
/// public-repo-page (ADR-014): the public repo page.
mod repo;
mod repos;
mod retract;
mod search;
mod settings;
mod share;

pub use about::*;
pub use counter::*;
pub use github::*;
pub use landing::*;
pub use manual_claim::*;
pub use mcp::*;
pub use philosophies::*;
pub use profile::*;
pub use publish::*;
pub use queue::*;
pub use repo::*;
pub use repos::*;
pub use retract::*;
pub use search::*;
pub use settings::*;
pub use share::*;

pub use crate::selection::{card_id, selection_value, MAX_SELECTED, SELECTION_FIELD};

/// The region a page's outcome lives in: htmx swaps it into a card (an
/// inline Approve) or in place (Publish on an inline preview).
const OUTCOME_REGION: &str = ".outcome";

pub use crate::network_claim::{network_claim_row, NetworkClaimRow};

pub use crate::search_query::{SearchFindings, SearchNothing, SearchWayOn};

pub use crate::published::{
    live_published_claim, profile_subject, published_claims, ProfileSubject, PublishedClaim,
};

/// The way back from a form to where the person was.
pub const CANCEL_LABEL: &str = "Cancel";

/// The link text back to the signed-in queue.
const BACK_TO_QUEUE: &str = "Back to your review queue";

/// The link text back to the owner's own profile.
const BACK_TO_PROFILE: &str = "Back to your profile";

/// Active navigation destination for `aria-current="page"` (ADR-011).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NavSection {
    Queue,
    Repos,
    NewClaim,
    Github,
    Share,
    Search,
    Philosophies,
    About,
    Mcp,
    Settings,
    Profile,
}

/// Closed navigation chrome ADT (ADR-011). Unauthenticated pages cannot render
/// a personal profile link, a CSRF-bearing Sign out form, or the left workspace nav.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NavChrome<'a> {
    Public {
        current: Option<NavSection>,
    },
    SignedIn {
        handle: &'a str,
        csrf_token: &'a str,
        current: Option<NavSection>,
    },
}

/// The ordered signed-in user operations in the left workspace nav (ADR-011).
/// Sharing stays on `/@{handle}` once claims are published (US-BRA-008).
const WORKSPACE_NAV_ITEMS: [(NavSection, &str, &str); 8] = [
    (NavSection::Queue, "/review", "Review queue"),
    (NavSection::Repos, REPOS_PATH, CHOOSE_REPOS_LABEL),
    (NavSection::NewClaim, NEW_CLAIM_PATH, "New claim"),
    (NavSection::Github, "/github", "GitHub"),
    (NavSection::Search, SEARCH_PATH, "Search"),
    (
        NavSection::Philosophies,
        PHILOSOPHIES_PATH,
        PHILOSOPHIES_LABEL,
    ),
    (NavSection::Mcp, MCP_GUIDE_PATH, "MCP"),
    (NavSection::Settings, "/settings", "Settings"),
];

fn global_nav(nav: NavChrome<'_>) -> Markup {
    let brand_href = match nav {
        NavChrome::SignedIn { .. } => "/review",
        NavChrome::Public { .. } => "/",
    };
    html! {
        header class="global-nav" {
            a class="brand" href=(brand_href) {
                img src=(APP_ICON_URL) alt="" width="24" height="24";
                strong { (APP_NAME) }
            }
            nav class="global-nav-actions" aria-label="Account" {
                @match nav {
                    NavChrome::SignedIn { handle, csrf_token, current } => {
                        a href=(ABOUT_PATH)
                            aria-current=[matches!(current, Some(NavSection::About)).then_some("page")] {
                            (ABOUT_LABEL)
                        }
                        a class="profile-link"
                            href=(format!("/@{handle}"))
                            aria-current=[matches!(current, Some(NavSection::Profile)).then_some("page")] {
                            "@" (handle)
                        }
                        form class="signout-form" method="post" action="/signout" {
                            (csrf_field(csrf_token))
                            button class="button-utility" type="submit" { (SIGN_OUT_LABEL) }
                        }
                    }
                    NavChrome::Public { current } => {
                        a href=(ABOUT_PATH)
                            aria-current=[matches!(current, Some(NavSection::About)).then_some("page")] {
                            (ABOUT_LABEL)
                        }
                        a href=(SEARCH_PATH)
                            aria-current=[matches!(current, Some(NavSection::Search)).then_some("page")] {
                            "Search"
                        }
                        a href=(PHILOSOPHIES_PATH)
                            aria-current=[matches!(current, Some(NavSection::Philosophies)).then_some("page")] {
                            (PHILOSOPHIES_LABEL)
                        }
                        a href=(MCP_GUIDE_PATH)
                            aria-current=[matches!(current, Some(NavSection::Mcp)).then_some("page")] {
                            "MCP"
                        }
                        a class="button-utility" href="/" { "Sign in" }
                    }
                }
            }
        }
    }
}

fn workspace_nav(current: Option<NavSection>) -> Markup {
    html! {
        nav class="workspace-nav" aria-label="Workspace" {
            ul {
                @for (section, href, label) in WORKSPACE_NAV_ITEMS {
                    li {
                        a href=(href)
                            aria-current=[matches!(current, Some(active) if active == section).then_some("page")] {
                            (label)
                        }
                    }
                }
            }
        }
    }
}

/// The shared page chrome with explicit top/left navigation (ADR-011).
pub(crate) fn page_with_nav(title: &str, nav: NavChrome<'_>, body: Markup) -> String {
    html! {
        (DOCTYPE)
        html lang="en" {
            head {
                meta charset="utf-8";
                meta name="viewport" content="width=device-width, initial-scale=1";
                meta name="color-scheme" content="light dark";
                title { (title) " · " (APP_NAME) }
                link rel="icon" href=(APP_ICON_URL) type="image/svg+xml";
                link rel="stylesheet" href="/assets/app.css";
                meta name="htmx-config" content="includeIndicatorCSS:false";
                script src="/assets/htmx.js" defer {}
            }
            body {
                (global_nav(nav))
                @match nav {
                    NavChrome::SignedIn { current, .. } => {
                        div class="app-shell" {
                            (workspace_nav(current))
                            main { (body) }
                        }
                    }
                    NavChrome::Public { .. } => {
                        main { (body) }
                    }
                }
            }
        }
    }
    .into_string()
}

/// The shared page chrome for public or standalone pages.
fn page(title: &str, body: Markup) -> String {
    page_with_nav(title, NavChrome::Public { current: None }, body)
}

/// The hidden anti-forgery field every state-changing form carries.
fn csrf_field(csrf_token: &str) -> Markup {
    html! { input type="hidden" name="csrf" value=(csrf_token); }
}

/// A one-button form that confirms (or retries) the kept plan `plan_id`.
fn plan_form(action: &str, plan_id: &str, csrf_token: &str, label: &str) -> Markup {
    html! {
        form method="post" action=(action) {
            (csrf_field(csrf_token))
            input type="hidden" name="plan" value=(plan_id);
            button type="submit" { (label) }
        }
    }
}

/// The paragraph linking back to the signed-in queue.
fn back_to_queue() -> Markup {
    html! { p { a href="/review" { (BACK_TO_QUEUE) } } }
}

/// The paragraph linking back to the owner's profile at `profile_path`.
fn back_to_profile(profile_path: &str) -> Markup {
    html! { p { a href=(profile_path) { (BACK_TO_PROFILE) } } }
}

/// `priyaraman/tidepool` of `github:priyaraman/tidepool`.
fn repo_path(subject: &str) -> &str {
    subject.strip_prefix("github:").unwrap_or(subject)
}

/// `https://github.com/priyaraman/tidepool/` of `github:priyaraman/tidepool`.
fn github_repo_url(subject: &str) -> String {
    format!("https://github.com/{}/", repo_path(subject))
}

/// Where the repo of claim `subject` opens: its page here when the subject
/// names exactly one repo, else that repo on GitHub (ADR-014 R3). The
/// fallback is what every headline linked to before this slice.
fn claim_repo_href(subject: &str) -> String {
    crate::repo_page::repo_page_path(subject).unwrap_or_else(|| github_repo_url(subject))
}

/// "<owner>/<repo> embodies <slug>", with the repo linked where
/// [`claim_repo_href`] says: the headline of a public search result.
fn claim_headline_opening_page(subject: &str, object: &str) -> Markup {
    claim_headline_linking(subject, object, &claim_repo_href(subject))
}

/// "<owner>/<repo> embodies <slug>", with the repo linked to `href`. Only
/// the two headlines around it call this, each with its own subject's link.
fn claim_headline_linking(subject: &str, object: &str, href: &str) -> Markup {
    html! {
        a href=(href) { (repo_path(subject)) }
        " embodies " (philosophy_slug(object))
    }
}

/// "<owner>/<repo> embodies <slug>", linking the repo on GitHub. The
/// signed-in surfaces (queue, counter, manual claim, retract and a
/// profile's claim cards) all read this one.
fn claim_headline(subject: &str, object: &str) -> Markup {
    claim_headline_linking(subject, object, &github_repo_url(subject))
}

/// A suggestion's headline: "<repo> embodies <philosophy>".
fn suggestion_headline(key: &SuggestionKey) -> Markup {
    claim_headline(&key.subject, &key.object)
}

/// `0.25` of 2500 basis points.
pub fn confidence_text(basis_points: u16) -> String {
    format!(
        "{}.{:02}",
        basis_points / BASIS_POINTS,
        (basis_points % BASIS_POINTS) / 100
    )
}

/// The display-only bucket label of a confidence (WD-10).
pub fn bucket_label(basis_points: u16) -> &'static str {
    use ports::claim_domain::{confidence_bucket, ConfidenceBucket};
    match confidence_bucket(f64::from(basis_points) / f64::from(BASIS_POINTS)) {
        ConfidenceBucket::Speculative => "speculative",
        ConfidenceBucket::Weighted => "weighted",
        ConfidenceBucket::WellEvidenced => "well-evidenced",
        ConfidenceBucket::Triangulated => "triangulated",
    }
}

/// "Confidence as shown": `0.25 (speculative)`.
fn confidence_with_bucket(basis_points: u16) -> Markup {
    html! { (confidence_text(basis_points)) " (" (bucket_label(basis_points)) ")" }
}

/// A page that does not exist for this person (never says whose it is).
pub fn not_found_page() -> String {
    page(
        "Not found",
        html! {
            section class="outcome" {
                h1 { "Not found" }
                (back_to_queue())
            }
        },
    )
}

/// The page script: copy a `data-copy` value to the clipboard.
pub const COPY_SCRIPT: &str = "document.querySelectorAll('[data-copy]').forEach(function (el) {\n\
  el.addEventListener('click', function (event) {\n\
    event.preventDefault();\n\
    navigator.clipboard.writeText(el.getAttribute('data-copy'));\n\
  });\n\
});\n";

/// The handle field's typeahead: after a short pause, ask Bluesky's public
/// AppView for matching accounts and list them, avatar, name and handle,
/// under the field as an ARIA combobox (arrow keys, Enter, Escape, click).
/// Results are built as text nodes (never parsed as HTML), only
/// `cdn.bsky.app` avatars are shown, a stale answer is dropped, and any
/// failure leaves a plain text field.
pub const HANDLE_SCRIPT: &str = include_str!("handle.js");

/// The search page's script: the example in the empty box follows the
/// Dimension menu. Without it the page keeps the example it was served with.
pub const SEARCH_SCRIPT: &str = include_str!("search.js");

/// htmx 4.0.0 (0BSD), vendored from unpkg.com/htmx.org@4.0.0/dist/htmx.min.js
/// and served by the app itself at `/assets/htmx.js`; its SHA-256 is pinned
/// in the review app's tests. Pages use only attributes, never `hx-on` or
/// `js:` values, which would need `eval` the CSP refuses.
pub const HTMX_SCRIPT: &str = include_str!("htmx.min.js");

/// The one stylesheet every page links (`/assets/app.css`). Design tokens
/// are custom properties on `:root`, with a dark-mode set.
pub const APP_STYLESHEET: &str = include_str!("app.css");

/// Where the app serves [`APP_ICON`]: the header mark and the favicon.
pub const APP_ICON_URL: &str = "/assets/icon.svg";

/// The Canzan OpenLore app icon, copied unchanged from the brand kit
/// (`canzan-core/brand/logos/07-product-icons/canzan-openlore-app-icon.svg`).
/// Replace the file to change it; never edit the mark.
pub const APP_ICON: &str = include_str!("openlore-icon.svg");

/// The queue's keyboard triage (A approve, E edit, N not me, J/K move).
pub const TRIAGE_SCRIPT: &str = "(function () {\n\
  var cards = function () { return Array.prototype.slice.call(document.querySelectorAll('article')); };\n\
  var current = 0;\n\
  var focus = function (i) { var c = cards(); if (!c.length) return; current = Math.max(0, Math.min(i, c.length - 1)); var b = c[current].querySelector('button'); if (b) b.focus(); };\n\
  document.addEventListener('keydown', function (event) {\n\
    if (event.target && event.target.tagName === 'INPUT') return;\n\
    var key = event.key.toLowerCase();\n\
    if (key === 'j') focus(current + 1);\n\
    else if (key === 'k') focus(current - 1);\n\
    else { var c = cards()[current]; var b = c && c.querySelector('[data-key=\"' + key + '\"]'); if (b) b.click(); }\n\
  });\n\
})();\n";
