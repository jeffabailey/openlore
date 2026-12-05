//! Sign-in, the return from the user's PDS, the signed-in queue and sign
//! out (US-BRA-001). HTTP concerns only (cookies, CSRF, `Origin`); every
//! business decision is a `review_domain::signin` function. A sign-in that
//! does not complete changes nothing and holds no session.

use std::sync::Arc;

use hyper::{Method, StatusCode};
use ports::IdentityLookupError;
use rand::rngs::OsRng;
use rand::RngCore;
use review_domain::signin::{
    parse_handle, read_pds_return, sign_in_pin, PdsReturn, SignInFailure, SignInPin,
};
use review_domain::views;
use review_ports::{CompleteAuthorizationError, NewWebSession, PdsCallback};
use sha2::{Digest, Sha256};

use crate::http::{App, PageRequest, Reply};
use crate::limiter::unix_now_secs;
use crate::routes::{
    github, github_link, github_oauth, imports, profile, publish, repos, retract, review, scan,
    settings, share,
};
use crate::wiring::{emit, observe, Counted, LogEvent};

/// The browser-session cookie (data-models §3.2): host-only by its prefix.
pub(crate) const SESSION_COOKIE: &str = "__Host-ol_session";

/// A session lives 30 days.
const SESSION_MAX_AGE_SECS: u32 = 30 * 24 * 60 * 60;

/// The pages that talk to the driven ports.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PageRoute {
    SignIn,
    PdsReturn,
    Review,
    SignOut,
    GithubStep,
    VerifyGithub,
    /// She asks to prove an account at GitHub itself (ADR-002 §1).
    ConnectGithub,
    /// GitHub sends her back with her answer (ADR-003 §2).
    GithubReturn,
    PreviewLink,
    PublishLink,
    RemoveAccountConfirm,
    RemoveAccount,
    StartScan,
    ScanStatus,
    ApproveSuggestion,
    EditSuggestion,
    PreviewEdit,
    DeclineSuggestion,
    UndoDecline,
    ConfirmPublish,
    ApproveSelected,
    ConfirmPublishSelected,
    Profile,
    SharePreview,
    ConfirmShare,
    RetractPreview,
    ConfirmRetract,
    ChooseRepos,
    SaveRepoChoice,
    AddImport,
    RemoveImportConfirm,
    RemoveImport,
    Settings,
    ForgetMePreview,
    ConfirmForgetMe,
}

/// Pure routing of the pages.
pub(crate) fn page_route(method: &Method, path: &str) -> Option<PageRoute> {
    match (method.as_str(), path) {
        ("POST", "/signin") => Some(PageRoute::SignIn),
        ("GET", "/oauth/callback") => Some(PageRoute::PdsReturn),
        ("GET", "/review") => Some(PageRoute::Review),
        ("POST", "/signout") => Some(PageRoute::SignOut),
        ("GET", "/github") => Some(PageRoute::GithubStep),
        ("POST", "/github") => Some(PageRoute::VerifyGithub),
        ("POST", views::CONNECT_GITHUB_ACTION) => Some(PageRoute::ConnectGithub),
        ("GET", "/github/oauth/callback") => Some(PageRoute::GithubReturn),
        ("POST", "/github/link") => Some(PageRoute::PreviewLink),
        ("POST", views::LINK_CONFIRM_ACTION) => Some(PageRoute::PublishLink),
        ("POST", views::REMOVE_ACCOUNT_ACTION) => Some(PageRoute::RemoveAccountConfirm),
        ("POST", views::CONFIRM_REMOVE_ACCOUNT_ACTION) => Some(PageRoute::RemoveAccount),
        ("POST", "/scan") => Some(PageRoute::StartScan),
        ("GET", "/scan/status") => Some(PageRoute::ScanStatus),
        ("POST", "/review/approve") => Some(PageRoute::ApproveSuggestion),
        ("POST", "/review/edit") => Some(PageRoute::EditSuggestion),
        ("POST", "/review/edit/preview") => Some(PageRoute::PreviewEdit),
        ("POST", "/review/decline") => Some(PageRoute::DeclineSuggestion),
        ("POST", "/review/undo") => Some(PageRoute::UndoDecline),
        ("POST", "/review/publish") => Some(PageRoute::ConfirmPublish),
        ("POST", "/review/approve-selected") => Some(PageRoute::ApproveSelected),
        ("POST", "/review/publish-selected") => Some(PageRoute::ConfirmPublishSelected),
        ("GET", "/share") => Some(PageRoute::SharePreview),
        ("POST", "/share") => Some(PageRoute::ConfirmShare),
        ("GET", "/retract") => Some(PageRoute::RetractPreview),
        ("POST", "/retract") => Some(PageRoute::ConfirmRetract),
        ("GET", views::REPOS_PATH) => Some(PageRoute::ChooseRepos),
        ("POST", views::REPOS_PATH) => Some(PageRoute::SaveRepoChoice),
        ("POST", views::IMPORTS_PATH) => Some(PageRoute::AddImport),
        ("POST", views::REMOVE_IMPORT_PATH) => Some(PageRoute::RemoveImportConfirm),
        ("POST", views::CONFIRM_REMOVE_IMPORT_PATH) => Some(PageRoute::RemoveImport),
        ("GET", "/settings") => Some(PageRoute::Settings),
        ("GET", "/settings/forget") => Some(PageRoute::ForgetMePreview),
        ("POST", "/settings/forget") => Some(PageRoute::ConfirmForgetMe),
        ("GET" | "HEAD", profile) if profile.starts_with("/@") => Some(PageRoute::Profile),
        _ => None,
    }
}

pub(crate) async fn handle(app: &Arc<App>, route: PageRoute, request: &PageRequest) -> Reply {
    let same_origin = request.origin.as_deref() == Some(app.origin.as_str());
    match route {
        PageRoute::SignIn if same_origin => begin_sign_in(app, request).await,
        PageRoute::SignOut if same_origin => sign_out(app, request),
        PageRoute::VerifyGithub if same_origin => github::verify(app, request).await,
        PageRoute::ConnectGithub if same_origin => github_oauth::start_connect(app, request).await,
        PageRoute::PreviewLink if same_origin => github_link::preview_link(app, request).await,
        PageRoute::PublishLink if same_origin => github_link::publish_link(app, request).await,
        PageRoute::RemoveAccountConfirm if same_origin => {
            github::remove_account_confirm(app, request)
        }
        PageRoute::RemoveAccount if same_origin => github::remove_account(app, request).await,
        PageRoute::StartScan if same_origin => scan::start_scan(app, request).await,
        PageRoute::ApproveSuggestion if same_origin => review::approve(app, request).await,
        PageRoute::EditSuggestion if same_origin => review::edit(app, request),
        PageRoute::PreviewEdit if same_origin => review::preview_edit(app, request).await,
        PageRoute::DeclineSuggestion if same_origin => review::decline_suggestion(app, request),
        PageRoute::UndoDecline if same_origin => review::undo_decline(app, request),
        PageRoute::ConfirmPublish if same_origin => publish::confirm_publish(app, request).await,
        PageRoute::ApproveSelected if same_origin => review::approve_selected(app, request).await,
        PageRoute::ConfirmPublishSelected if same_origin => {
            publish::confirm_publish_selected(app, request).await
        }
        PageRoute::ConfirmShare if same_origin => share::confirm_share(app, request).await,
        PageRoute::ConfirmRetract if same_origin => retract::confirm_retract(app, request).await,
        PageRoute::SaveRepoChoice if same_origin => repos::save_choice(app, request).await,
        PageRoute::AddImport if same_origin => imports::add_import(app, request).await,
        PageRoute::RemoveImportConfirm if same_origin => {
            imports::remove_import_confirm(app, request)
        }
        PageRoute::RemoveImport if same_origin => imports::remove_import(app, request).await,
        PageRoute::ConfirmForgetMe if same_origin => {
            settings::confirm_forget_me(app, request).await
        }
        PageRoute::SignIn
        | PageRoute::SignOut
        | PageRoute::VerifyGithub
        | PageRoute::ConnectGithub
        | PageRoute::PreviewLink
        | PageRoute::PublishLink
        | PageRoute::RemoveAccountConfirm
        | PageRoute::RemoveAccount
        | PageRoute::StartScan
        | PageRoute::ApproveSuggestion
        | PageRoute::EditSuggestion
        | PageRoute::PreviewEdit
        | PageRoute::DeclineSuggestion
        | PageRoute::UndoDecline
        | PageRoute::ConfirmPublish
        | PageRoute::ApproveSelected
        | PageRoute::ConfirmPublishSelected
        | PageRoute::ConfirmShare
        | PageRoute::ConfirmRetract
        | PageRoute::SaveRepoChoice
        | PageRoute::AddImport
        | PageRoute::RemoveImportConfirm
        | PageRoute::RemoveImport
        | PageRoute::ConfirmForgetMe => forbidden(),
        PageRoute::ChooseRepos => repos::choose_repos(app, request).await,
        PageRoute::Settings => settings::settings(app, request),
        PageRoute::ForgetMePreview => settings::forget_me_preview(app, request),
        PageRoute::PdsReturn => pds_return(app, request).await,
        // GitHub's redirect carries no `Origin`, as the PDS return does
        // not: what makes it hers is the state the browser carries, not
        // the header (ADR-003 §2).
        PageRoute::GithubReturn => github_oauth::callback(app, request).await,
        PageRoute::Review => review::review(app, request),
        PageRoute::GithubStep => github::github_step(app, request).await,
        PageRoute::ScanStatus => scan::scan_status(app, request),
        PageRoute::SharePreview => share::share_preview(app, request).await,
        PageRoute::RetractPreview => retract::retract_preview(app, request).await,
        PageRoute::Profile => {
            let viewer = current_session(app, request).map(|(_, session)| session.owner_did);
            let ports = profile::ProfilePorts {
                identity: app.identity.as_ref(),
                repos: app.repo_listing.as_ref(),
            };
            profile::profile(ports, &request.path, viewer.as_deref()).await
        }
    }
}

async fn begin_sign_in(app: &App, request: &PageRequest) -> Reply {
    let typed = field(&request.form, "handle").unwrap_or_default();
    let Some(handle) = parse_handle(&typed) else {
        return failed(app, SignInFailure::HandleNotFound);
    };
    let identity = match app.identity.resolve_identity(handle.as_str()).await {
        Ok(identity) => identity,
        Err(IdentityLookupError::NotFound) => return failed(app, SignInFailure::HandleNotFound),
        Err(IdentityLookupError::Unavailable { .. }) => {
            return failed(app, SignInFailure::TemporarilyUnavailable)
        }
    };
    match app.oauth.begin_authorization(&identity).await {
        Ok(consent_screen) => {
            observe(app, LogEvent::SignInStarted);
            Reply::redirect(&consent_screen)
        }
        Err(_) => failed(app, SignInFailure::TemporarilyUnavailable),
    }
}

async fn pds_return(app: &App, request: &PageRequest) -> Reply {
    match read_pds_return(&request.query) {
        PdsReturn::Declined { state } => {
            if let Some(state) = state {
                app.oauth.abandon_authorization(&state);
            }
            failed(app, SignInFailure::Cancelled)
        }
        PdsReturn::Malformed => failed(app, SignInFailure::ReturnNotRecognised),
        PdsReturn::Approved {
            code,
            state,
            issuer,
        } => {
            let callback = PdsCallback {
                code,
                state,
                issuer,
            };
            match app.oauth.complete_authorization(callback).await {
                Ok(signed_in) => {
                    match sign_in_pin(&signed_in.token_subject, &signed_in.expected.did) {
                        SignInPin::Accepted => start_session(app, &signed_in.expected),
                        SignInPin::Refused => {
                            app.oauth.forget_session(&signed_in.token_subject);
                            failed(app, SignInFailure::AccountMismatch)
                        }
                    }
                }
                Err(CompleteAuthorizationError::NotRecognised) => {
                    failed(app, SignInFailure::ReturnNotRecognised)
                }
                Err(CompleteAuthorizationError::ExchangeFailed) => {
                    failed(app, SignInFailure::ExchangeFailed)
                }
                Err(CompleteAuthorizationError::ExchangePanicContained) => {
                    emit(LogEvent::CallbackPanicIsolated);
                    failed(app, SignInFailure::ExchangeFailed)
                }
            }
        }
    }
}

fn start_session(app: &App, identity: &ports::ResolvedIdentity) -> Reply {
    let cookie_value = random_token();
    let session = NewWebSession {
        session_hash: sha256_hex(&cookie_value),
        csrf_hash: sha256_hex(&csrf_token_for(&cookie_value)),
        owner_did: identity.did.clone(),
        handle: identity.verified_handle.clone(),
        pds_endpoint: identity.pds_endpoint.clone(),
    };
    let counted = Counted::of(&LogEvent::SignInCompleted);
    match app
        .sessions
        .start_session(&session, unix_now_secs(), counted.tally())
    {
        Ok(()) => {
            emit(LogEvent::SignInCompleted);
            Reply::Redirect {
                location: "/review".to_string(),
                set_cookie: Some(session_cookie(&cookie_value)),
            }
        }
        Err(_) => {
            app.oauth.forget_session(&identity.did);
            failed(app, SignInFailure::TemporarilyUnavailable)
        }
    }
}

fn sign_out(app: &App, request: &PageRequest) -> Reply {
    let (cookie_value, session) = match signed_in_post(app, request) {
        Ok(signed_in) => signed_in,
        Err(refused) => return refused,
    };
    match app
        .sessions
        .end_session(&sha256_hex(&cookie_value), &session.owner_did)
    {
        Ok(()) => signed_out(),
        Err(_) => failed(app, SignInFailure::TemporarilyUnavailable),
    }
}

/// Back to the landing page, the session cookie cleared.
pub(crate) fn signed_out() -> Reply {
    Reply::Redirect {
        location: "/".to_string(),
        set_cookie: Some(cleared_session_cookie()),
    }
}

/// The submitted CSRF token is the session's.
pub(crate) fn csrf_matches(request: &PageRequest, session: &review_ports::WebSession) -> bool {
    let submitted = field(&request.form, "csrf").unwrap_or_default();
    sha256_hex(&submitted) == session.csrf_hash
}

/// The live session named by the request's cookie, with the cookie value.
pub(crate) fn current_session(
    app: &App,
    request: &PageRequest,
) -> Option<(String, review_ports::WebSession)> {
    let cookie_value = field(&request.cookies, SESSION_COOKIE)?;
    let session = app
        .sessions
        .resolve_session(&sha256_hex(&cookie_value), unix_now_secs())
        .ok()??;
    Some((cookie_value, session))
}

/// The landing page explaining why the sign-in did not complete.
fn failed(app: &App, failure: SignInFailure) -> Reply {
    observe(app, LogEvent::SignInRefused(failure));
    Reply::page(
        failure_status(failure),
        views::landing_page(app.permission_mode, Some(failure)),
    )
}

fn failure_status(failure: SignInFailure) -> StatusCode {
    match failure {
        SignInFailure::Cancelled => StatusCode::OK,
        SignInFailure::TemporarilyUnavailable => StatusCode::SERVICE_UNAVAILABLE,
        SignInFailure::AccountMismatch => StatusCode::FORBIDDEN,
        SignInFailure::HandleNotFound
        | SignInFailure::ExchangeFailed
        | SignInFailure::ReturnNotRecognised => StatusCode::BAD_REQUEST,
    }
}

pub(crate) fn forbidden() -> Reply {
    Reply::page(StatusCode::FORBIDDEN, "Forbidden".to_string())
}

pub(crate) fn to_landing() -> Reply {
    Reply::redirect("/")
}

pub(crate) fn field(pairs: &[(String, String)], name: &str) -> Option<String> {
    pairs
        .iter()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.clone())
}

/// The numeric id a form names in `name` (a GitHub account or repo id).
pub(crate) fn id_field(pairs: &[(String, String)], name: &str) -> Option<u64> {
    field(pairs, name)?.parse().ok()
}

/// Every value of a repeated field, in submitted order.
pub(crate) fn fields(pairs: &[(String, String)], name: &str) -> Vec<String> {
    pairs
        .iter()
        .filter(|(key, _)| key == name)
        .map(|(_, value)| value.clone())
        .collect()
}

/// 256 random bits, hex.
pub(crate) fn random_token() -> String {
    let mut bytes = [0u8; 32];
    OsRng.fill_bytes(&mut bytes);
    hex(&bytes)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub(crate) fn sha256_hex(text: &str) -> String {
    hex(&Sha256::digest(text.as_bytes()))
}

/// The CSRF token of a session, derived from its cookie value so only its
/// hash needs storing (the page re-derives it on render).
pub(crate) fn csrf_token_for(cookie_value: &str) -> String {
    sha256_hex(&format!("csrf:{cookie_value}"))
}

/// The anti-forgery token of the request's session cookie.
pub(crate) fn csrf_token_of(request: &PageRequest) -> String {
    field(&request.cookies, SESSION_COOKIE)
        .map(|cookie| csrf_token_for(&cookie))
        .unwrap_or_default()
}

/// The session of a state-changing request (with its cookie value), or the
/// reply that refuses it: no session goes to the landing page, a missing or
/// forged anti-forgery token is forbidden.
pub(crate) fn signed_in_post(
    app: &App,
    request: &PageRequest,
) -> Result<(String, review_ports::WebSession), Reply> {
    let (cookie_value, session) = current_session(app, request).ok_or_else(to_landing)?;
    if csrf_matches(request, &session) {
        Ok((cookie_value, session))
    } else {
        Err(forbidden())
    }
}

fn session_cookie(value: &str) -> String {
    format!(
        "{SESSION_COOKIE}={value}; Path=/; Secure; HttpOnly; SameSite=Lax; Max-Age={SESSION_MAX_AGE_SECS}"
    )
}

pub(crate) fn cleared_session_cookie() -> String {
    format!("{SESSION_COOKIE}=; Path=/; Secure; HttpOnly; SameSite=Lax; Max-Age=0")
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        /// Universe: cookie values. Every session cookie the app sets is
        /// `__Host-` prefixed, host-only (no Domain), Secure, HttpOnly,
        /// SameSite=Lax and scoped to `/` (NFR-BRA-2).
        #[test]
        fn every_session_cookie_is_out_of_reach_of_scripts_and_other_hosts(value in "[0-9a-f]{64}") {
            for cookie in [session_cookie(&value), cleared_session_cookie()] {
                let lower = cookie.to_ascii_lowercase();
                prop_assert!(cookie.starts_with("__Host-"));
                prop_assert!(!lower.contains("domain="));
                for flag in ["; secure", "; httponly", "; samesite=lax", "; path=/"] {
                    prop_assert!(lower.contains(flag), "{} in {}", flag, cookie);
                }
            }
        }

        /// Universe: pairs of cookie values. The stored hashes never equal the
        /// cookie or its CSRF token, and distinct cookies never share a CSRF token.
        #[test]
        fn stored_hashes_never_reveal_the_cookie_or_its_csrf_token(a in "[0-9a-f]{64}", b in "[0-9a-f]{64}") {
            prop_assert_ne!(sha256_hex(&a), a.clone());
            prop_assert_ne!(sha256_hex(&csrf_token_for(&a)), csrf_token_for(&a));
            prop_assert_eq!(csrf_token_for(&a) == csrf_token_for(&b), a == b);
        }
    }
}
