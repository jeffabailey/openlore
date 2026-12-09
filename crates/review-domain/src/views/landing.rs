//! The public landing page and the sign-in copy (US-BRA-001).

use maud::{html, Markup};

use super::page;
use crate::signin::{PermissionMode, SignInFailure};

/// The name an ATProto server shows when the app asks for permission.
pub const APP_NAME: &str = "OpenLore review";

/// What the app is for, in one line.
pub const APP_PURPOSE: &str =
    "Review the philosophy claims OpenLore suggests from your public GitHub repos, \
     and publish only the ones you approve to your own ATProto repo.";

/// The three never-commitments (AC-001.2), shown under the sign-in buttons.
pub const NEVER_COMMITMENTS: [&str; 3] = [
    "OpenLore never publishes a suggestion you have not approved.",
    "OpenLore never shows your pending or declined suggestions to anyone.",
    "OpenLore never posts to Bluesky unless you press Post.",
];

/// The public-data banner (NFR-BRA-8).
pub const PUBLIC_DATA_NOTICE: &str =
    "Only public GitHub data is read: your public profile and your public repos.";

/// Why the broad permission is requested in fallback mode (ADR-073).
pub const BROAD_PERMISSION_NOTICE: &str =
    "Your ATProto server does not yet support asking for claim and post creation alone, \
     so OpenLore asks for the broader permission. It still only creates claims, and posts \
     only when you press Post.";

/// The sign-in form's button label, and the link back to it: it names the
/// kind of account she signs in with, never one provider of it (F411).
pub const SIGN_IN_LABEL: &str = "Sign in with your ATProto account";

/// What the handle field asks for: a handle, wherever its server is.
pub const HANDLE_FIELD_LABEL: &str = "Your ATProto handle";

/// That any ATProto server answers for its own handles, with a second
/// provider named as an example, so nobody reads one server as required.
pub const ANY_SERVER_NOTICE: &str =
    "A handle on any ATProto server signs in: bsky.social, blacksky.app, or a server of \
     your own. OpenLore asks the server your own handle names, and no other.";

/// The GitHub door's button label (ADR-003 §1).
pub const SIGN_IN_WITH_GITHUB_LABEL: &str = "Sign in with GitHub";

/// Where that press goes.
pub const SIGN_IN_WITH_GITHUB_ACTION: &str = "/github/signin";

/// What the GitHub door is for, so she knows which accounts it opens.
pub const SIGN_IN_WITH_GITHUB_NOTE: &str =
    "If you have connected a GitHub account to your OpenLore account, you can sign in with \
     it. Publishing to your own repo always asks for your ATProto account.";

/// The sign-out button label.
pub const SIGN_OUT_LABEL: &str = "Sign out";

/// What a person sees when a sign-in did not complete.
pub fn sign_in_failure_message(failure: SignInFailure) -> &'static str {
    match failure {
        SignInFailure::HandleNotFound => {
            "We couldn't find that handle on any ATProto server. Check the spelling."
        }
        SignInFailure::TemporarilyUnavailable => {
            "Signing in is temporarily unavailable. Nothing changed. \
             Please try again in a few minutes."
        }
        SignInFailure::Cancelled => "No access granted. Nothing changed.",
        SignInFailure::ExchangeFailed => {
            "Signing in failed: your ATProto server did not complete the sign-in. \
             Nothing changed. Please try again."
        }
        SignInFailure::AccountMismatch => {
            "Your ATProto server answered for a different account than the handle you \
             entered, so you were not signed in. Nothing changed."
        }
        SignInFailure::ReturnNotRecognised => {
            "That sign-in link has expired or was already used. Nothing changed."
        }
        SignInFailure::GithubConnectedToSeveral => {
            "That GitHub account is connected to more than one OpenLore account, so we cannot \
             tell which one it opens. Nothing changed, and nothing was opened. Sign in with \
             your ATProto handle below, then remove that GitHub account from every OpenLore \
             account but the one it belongs to."
        }
        SignInFailure::GithubNotConnected => {
            "That GitHub account is not connected to an OpenLore account, so there is nothing \
             to open. Nothing changed. Sign in with your ATProto handle below, then connect \
             the account on your GitHub page."
        }
    }
}

/// The handle field and its sign-in button: the ATProto door, on the
/// landing page and on the page that asks her to step up to it.
pub fn atproto_sign_in_form() -> Markup {
    html! {
        form method="post" action="/signin" {
            label for="handle" { (HANDLE_FIELD_LABEL) }
            div class="typeahead" {
                input id="handle" name="handle" type="text" role="combobox"
                    aria-autocomplete="list" aria-expanded="false"
                    aria-controls="handle-suggestions"
                    autocomplete="off" autocapitalize="none" spellcheck="false"
                    placeholder="you.bsky.social" required;
                ul id="handle-suggestions" class="typeahead-list" role="listbox"
                    aria-label="Matching ATProto accounts" hidden {}
            }
            button type="submit" { (SIGN_IN_LABEL) }
            p { (ANY_SERVER_NOTICE) }
        }
        script src="/assets/handle.js" {}
    }
}

/// The heading of the part that says what the app does and never does.
pub const ABOUT_HEADING: &str = "What OpenLore does";

/// The public landing page: the sign-in doors first, then what the app does
/// and never does (AC-001.2). `failure` explains a sign-in that did not
/// complete, above the doors so she sees it where she tries again.
pub fn landing_page(mode: PermissionMode, failure: Option<SignInFailure>) -> String {
    page(
        "Welcome",
        html! {
            h1 { (APP_NAME) }
            @if let Some(failure) = failure {
                p role="alert" { (sign_in_failure_message(failure)) }
            }
            @if mode == PermissionMode::BroadFallback {
                p { (BROAD_PERMISSION_NOTICE) }
            }
            (atproto_sign_in_form())
            form method="post" action=(SIGN_IN_WITH_GITHUB_ACTION) {
                button type="submit" { (SIGN_IN_WITH_GITHUB_LABEL) }
                p { (SIGN_IN_WITH_GITHUB_NOTE) }
            }
            section aria-labelledby="about" {
                h2 id="about" { (ABOUT_HEADING) }
                p { (APP_PURPOSE) }
                ul {
                    @for commitment in NEVER_COMMITMENTS {
                        li { (commitment) }
                    }
                }
                p { (PUBLIC_DATA_NOTICE) }
                p {
                    a href=(super::SEARCH_PATH) { "Search network claims" }
                    " · "
                    a href=(super::MCP_GUIDE_PATH) { (super::MCP_GUIDE_LABEL) }
                }
            }
        },
    )
}
