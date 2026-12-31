//! Sign-in, the return from the user's PDS, the signed-in queue and sign
//! out (US-BRA-001). HTTP concerns only (cookies, CSRF, `Origin`); every
//! business decision is a `review_domain::signin` function. A sign-in that
//! does not complete changes nothing and holds no session.

use std::sync::Arc;

use hyper::{Method, StatusCode};
use ports::IdentityLookupError;
use rand::rngs::OsRng;
use rand::RngCore;
use review_domain::session::{may_serve, AuthorityNeed, AuthorityVerdict};
use review_domain::signin::{
    parse_handle, read_pds_return, sign_in_pin, PdsReturn, SignInFailure, SignInPin,
};
use review_domain::views;
use review_ports::{CompleteAuthorizationError, NewWebSession, PdsCallback};
use sha2::{Digest, Sha256};

use crate::http::{App, PageRequest, Reply};
use crate::limiter::unix_now_secs;
use crate::routes::{
    counter, github, github_link, github_oauth, imports, manual_claim, profile, publish, repo_page,
    repos, retract, review, scan, search, settings, share,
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
    /// She asks to sign in with GitHub, signed out (ADR-003 §1).
    GithubSignIn,
    /// GitHub sends her back with her answer (ADR-003 §2).
    GithubCallback,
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
    /// Anyone may read one public repo's page (ADR-014 D1).
    RepoPage,
    Search,
    Philosophies,
    About,
    McpGuide,
    SharePreview,
    ConfirmShare,
    RetractPreview,
    ConfirmRetract,
    CounterForm,
    CounterPreview,
    ConfirmCounter,
    NewClaimForm,
    PreviewManualClaim,
    ConfirmManualClaim,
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
        ("POST", views::SIGN_IN_WITH_GITHUB_ACTION) => Some(PageRoute::GithubSignIn),
        ("GET", "/github/oauth/callback") => Some(PageRoute::GithubCallback),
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
        ("GET", views::COUNTER_PATH) => Some(PageRoute::CounterForm),
        ("POST", views::COUNTER_PREVIEW_ACTION) => Some(PageRoute::CounterPreview),
        ("POST", views::COUNTER_PUBLISH_ACTION) => Some(PageRoute::ConfirmCounter),
        ("GET", views::NEW_CLAIM_PATH) => Some(PageRoute::NewClaimForm),
        ("POST", views::MANUAL_CLAIM_PREVIEW_ACTION) => Some(PageRoute::PreviewManualClaim),
        ("POST", views::MANUAL_CLAIM_PUBLISH_ACTION) => Some(PageRoute::ConfirmManualClaim),
        ("GET", views::REPOS_PATH) => Some(PageRoute::ChooseRepos),
        ("POST", views::REPOS_PATH) => Some(PageRoute::SaveRepoChoice),
        ("POST", views::IMPORTS_PATH) => Some(PageRoute::AddImport),
        ("POST", views::REMOVE_IMPORT_PATH) => Some(PageRoute::RemoveImportConfirm),
        ("POST", views::CONFIRM_REMOVE_IMPORT_PATH) => Some(PageRoute::RemoveImport),
        ("GET", "/settings") => Some(PageRoute::Settings),
        ("GET", "/settings/forget") => Some(PageRoute::ForgetMePreview),
        ("POST", "/settings/forget") => Some(PageRoute::ConfirmForgetMe),
        ("GET", views::SEARCH_PATH) => Some(PageRoute::Search),
        ("GET", views::PHILOSOPHIES_PATH) => Some(PageRoute::Philosophies),
        ("GET", views::ABOUT_PATH) => Some(PageRoute::About),
        ("GET", views::MCP_GUIDE_PATH) => Some(PageRoute::McpGuide),
        ("GET" | "HEAD", profile) if profile.starts_with("/@") => Some(PageRoute::Profile),
        // Singular `/repo/`: the signed-in "Choose repos" lives at `/repos`.
        ("GET" | "HEAD", repo) if repo.starts_with(review_domain::repo_page::REPO_PAGE_PREFIX) => {
            Some(PageRoute::RepoPage)
        }
        _ => None,
    }
}

/// What one route needs of the REQUEST before its handler runs: ONE record
/// per route, so a need added later is a field here over the same single
/// list, never a second list of routes that could drift from this one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct RouteNeeds {
    /// Where the request must come from.
    pub(crate) origin: OriginNeed,
    /// What the browser's session must be.
    pub(crate) authority: AuthorityNeed,
}

/// Where a request for one route may come from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum OriginNeed {
    /// A state change: refused outright unless the post came from this app
    /// itself (NFR-BRA-2), before the handler, the session or the CSRF
    /// token is looked at.
    SameOriginPost,
    /// A read, or a return another host sends her browser to: served
    /// whatever `Origin` says, or does not say.
    Any,
}

fn needs(origin: OriginNeed, authority: AuthorityNeed) -> RouteNeeds {
    RouteNeeds { origin, authority }
}

/// Every route's needs, exhaustively (PURE): one arm per route, no wildcard
/// arm, so a new route cannot be served without saying where it may come
/// from AND what session it needs (L2). The `every_page_route_declares_its_
/// authority` architecture check keeps this match whole.
pub(crate) fn needs_of(route: PageRoute) -> RouteNeeds {
    use AuthorityNeed::{AnySession, Atproto, Public};
    use OriginNeed::{Any, SameOriginPost};
    match route {
        // The two doors and the two returns from them: whoever is at them
        // is not signed in yet. A return carries no `Origin` of ours — what
        // makes it hers is the state her browser carries (ADR-003 §2).
        PageRoute::SignIn => needs(SameOriginPost, Public),
        PageRoute::GithubSignIn => needs(SameOriginPost, Public),
        PageRoute::PdsReturn => needs(Any, Public),
        PageRoute::GithubCallback => needs(Any, Public),
        // Anyone may read a profile, search the public index, or read the MCP guide.
        PageRoute::Profile => needs(Any, Public),
        PageRoute::RepoPage => needs(Any, Public),
        PageRoute::Search => needs(Any, Public),
        PageRoute::Philosophies => needs(Any, Public),
        PageRoute::About => needs(Any, Public),
        PageRoute::McpGuide => needs(Any, Public),
        // Everything that writes to her own repo or changes who the app
        // knows her to be: her ATProto account, however she got here.
        PageRoute::ConfirmPublish => needs(SameOriginPost, Atproto),
        PageRoute::ApproveSelected => needs(SameOriginPost, Atproto),
        PageRoute::ConfirmPublishSelected => needs(SameOriginPost, Atproto),
        PageRoute::ConfirmShare => needs(SameOriginPost, Atproto),
        PageRoute::ConfirmRetract => needs(SameOriginPost, Atproto),
        PageRoute::ConfirmCounter => needs(SameOriginPost, Atproto),
        PageRoute::ConfirmManualClaim => needs(SameOriginPost, Atproto),
        PageRoute::VerifyGithub => needs(SameOriginPost, Atproto),
        PageRoute::ConnectGithub => needs(SameOriginPost, Atproto),
        PageRoute::PreviewLink => needs(SameOriginPost, Atproto),
        PageRoute::PublishLink => needs(SameOriginPost, Atproto),
        PageRoute::RemoveAccountConfirm => needs(SameOriginPost, Atproto),
        PageRoute::RemoveAccount => needs(SameOriginPost, Atproto),
        PageRoute::ForgetMePreview => needs(Any, Atproto),
        PageRoute::ConfirmForgetMe => needs(SameOriginPost, Atproto),
        // Her own queue: reading it, reviewing it and scanning her repos
        // publish nothing of hers, so GitHub alone is enough.
        PageRoute::Review => needs(Any, AnySession),
        PageRoute::SignOut => needs(SameOriginPost, AnySession),
        PageRoute::GithubStep => needs(Any, AnySession),
        PageRoute::StartScan => needs(SameOriginPost, AnySession),
        PageRoute::ScanStatus => needs(Any, AnySession),
        PageRoute::ApproveSuggestion => needs(SameOriginPost, AnySession),
        PageRoute::EditSuggestion => needs(SameOriginPost, AnySession),
        PageRoute::PreviewEdit => needs(SameOriginPost, AnySession),
        PageRoute::DeclineSuggestion => needs(SameOriginPost, AnySession),
        PageRoute::UndoDecline => needs(SameOriginPost, AnySession),
        PageRoute::SharePreview => needs(Any, AnySession),
        PageRoute::RetractPreview => needs(Any, AnySession),
        PageRoute::CounterForm => needs(Any, AnySession),
        PageRoute::CounterPreview => needs(SameOriginPost, AnySession),
        PageRoute::NewClaimForm => needs(Any, AnySession),
        PageRoute::PreviewManualClaim => needs(SameOriginPost, AnySession),
        PageRoute::ChooseRepos => needs(Any, AnySession),
        PageRoute::SaveRepoChoice => needs(SameOriginPost, AnySession),
        PageRoute::AddImport => needs(SameOriginPost, AnySession),
        PageRoute::RemoveImportConfirm => needs(SameOriginPost, AnySession),
        PageRoute::RemoveImport => needs(SameOriginPost, AnySession),
        PageRoute::Settings => needs(Any, AnySession),
    }
}

/// The authority this route needs — the second field of its one record
/// (L2), named for the callers that ask only this.
pub(crate) fn required_authority(route: PageRoute) -> AuthorityNeed {
    needs_of(route).authority
}

pub(crate) async fn handle(app: &Arc<App>, route: PageRoute, request: &PageRequest) -> Reply {
    let same_origin = request.origin.as_deref() == Some(app.origin.as_str());
    if needs_of(route).origin == OriginNeed::SameOriginPost && !same_origin {
        return forbidden();
    }
    // One place decides it, before the handler: a session opened with
    // GitHub never reaches a handler that writes to her repo or changes who
    // she is, whatever that handler then does (L2). A request holding no
    // session is left to the handler's own answer, unchanged.
    if required_authority(route) == AuthorityNeed::Atproto {
        if let Some((_, session)) = current_session(app, request) {
            if may_serve(required_authority(route), Some(&session)) == AuthorityVerdict::StepUp {
                return step_up(&session);
            }
        }
    }
    match route {
        PageRoute::SignIn => begin_sign_in(app, request).await,
        PageRoute::GithubSignIn => github_oauth::start_sign_in(app, request).await,
        PageRoute::SignOut => sign_out(app, request),
        PageRoute::VerifyGithub => github::verify(app, request).await,
        PageRoute::ConnectGithub => github_oauth::start_connect(app, request).await,
        PageRoute::PreviewLink => github_link::preview_link(app, request).await,
        PageRoute::PublishLink => github_link::publish_link(app, request).await,
        PageRoute::RemoveAccountConfirm => github::remove_account_confirm(app, request),
        PageRoute::RemoveAccount => github::remove_account(app, request).await,
        PageRoute::StartScan => scan::start_scan(app, request).await,
        PageRoute::ApproveSuggestion => review::approve(app, request).await,
        PageRoute::EditSuggestion => review::edit(app, request).await,
        PageRoute::PreviewEdit => review::preview_edit(app, request).await,
        PageRoute::DeclineSuggestion => review::decline_suggestion(app, request).await,
        PageRoute::UndoDecline => review::undo_decline(app, request),
        PageRoute::ConfirmPublish => publish::confirm_publish(app, request).await,
        PageRoute::ApproveSelected => review::approve_selected(app, request).await,
        PageRoute::ConfirmPublishSelected => publish::confirm_publish_selected(app, request).await,
        PageRoute::ConfirmShare => share::confirm_share(app, request).await,
        PageRoute::ConfirmRetract => retract::confirm_retract(app, request).await,
        PageRoute::ConfirmCounter => counter::confirm_counter(app, request).await,
        PageRoute::CounterForm => counter::counter_form(app, request).await,
        PageRoute::CounterPreview => counter::counter_preview(app, request).await,
        PageRoute::NewClaimForm => manual_claim::new_claim_form(app, request),
        PageRoute::PreviewManualClaim => manual_claim::preview_manual_claim(app, request).await,
        PageRoute::ConfirmManualClaim => manual_claim::confirm_manual_claim(app, request).await,
        PageRoute::SaveRepoChoice => repos::save_choice(app, request).await,
        PageRoute::AddImport => imports::add_import(app, request).await,
        PageRoute::RemoveImportConfirm => imports::remove_import_confirm(app, request).await,
        PageRoute::RemoveImport => imports::remove_import(app, request).await,
        PageRoute::ConfirmForgetMe => settings::confirm_forget_me(app, request).await,
        PageRoute::ChooseRepos => repos::choose_repos(app, request).await,
        PageRoute::Settings => settings::settings(app, request),
        PageRoute::ForgetMePreview => settings::forget_me_preview(app, request),
        PageRoute::PdsReturn => pds_return(app, request).await,
        PageRoute::GithubCallback => github_oauth::callback(app, request).await,
        PageRoute::Review => review::review(app, request).await,
        PageRoute::GithubStep => github::github_step(app, request).await,
        PageRoute::ScanStatus => scan::scan_status(app, request),
        PageRoute::SharePreview => share::share_preview(app, request).await,
        PageRoute::RetractPreview => retract::retract_preview(app, request).await,
        PageRoute::Search => search::search(app, request).await,
        PageRoute::Philosophies => {
            let viewer = current_session(app, request);
            let csrf = viewer.as_ref().map(|(cookie, _)| csrf_token_for(cookie));
            let nav = match (&viewer, &csrf) {
                (Some((_, s)), Some(csrf_token)) => views::NavChrome::SignedIn {
                    handle: &s.handle,
                    csrf_token,
                    current: Some(views::NavSection::Philosophies),
                },
                _ => views::NavChrome::Public {
                    current: Some(views::NavSection::Philosophies),
                },
            };
            Reply::page(StatusCode::OK, views::philosophies_page_with_nav(nav))
        }
        PageRoute::About => {
            let viewer = current_session(app, request);
            let csrf = viewer.as_ref().map(|(cookie, _)| csrf_token_for(cookie));
            let nav = match (&viewer, &csrf) {
                (Some((_, s)), Some(csrf_token)) => views::NavChrome::SignedIn {
                    handle: &s.handle,
                    csrf_token,
                    current: Some(views::NavSection::About),
                },
                _ => views::NavChrome::Public {
                    current: Some(views::NavSection::About),
                },
            };
            Reply::page(StatusCode::OK, views::about_page_with_nav(nav))
        }
        PageRoute::McpGuide => {
            let viewer = current_session(app, request);
            let csrf = viewer.as_ref().map(|(cookie, _)| csrf_token_for(cookie));
            let (did, handle, nav) = match (&viewer, &csrf) {
                (Some((_, s)), Some(csrf_token)) => (
                    Some(s.owner_did.as_str()),
                    Some(s.handle.as_str()),
                    views::NavChrome::SignedIn {
                        handle: &s.handle,
                        csrf_token,
                        current: Some(views::NavSection::Mcp),
                    },
                ),
                _ => (
                    None,
                    None,
                    views::NavChrome::Public {
                        current: Some(views::NavSection::Mcp),
                    },
                ),
            };
            Reply::page(
                StatusCode::OK,
                views::mcp_guide_page_with_nav(did, handle, nav),
            )
        }
        PageRoute::Profile => {
            let viewer = current_session(app, request);
            let csrf = viewer.as_ref().map(|(cookie, _)| csrf_token_for(cookie));
            let viewer_session = match (&viewer, &csrf) {
                (Some((_, session)), Some(csrf_token)) => Some(profile::ProfileViewer {
                    did: &session.owner_did,
                    handle: &session.handle,
                    csrf_token,
                }),
                _ => None,
            };
            let ports = profile::ProfilePorts {
                identity: app.identity.as_ref(),
                repos: app.repo_listing.as_ref(),
                github: app.github.as_ref(),
                repo_gate: app.repo_gate.as_ref(),
                gate: &app.public_repos,
            };
            profile::profile(ports, &request.path, viewer_session).await
        }
        PageRoute::RepoPage => {
            let viewer = current_session(app, request);
            let csrf = viewer.as_ref().map(|(cookie, _)| csrf_token_for(cookie));
            let nav = match (&viewer, &csrf) {
                (Some((_, s)), Some(csrf_token)) => views::NavChrome::SignedIn {
                    handle: &s.handle,
                    csrf_token,
                    current: None,
                },
                _ => views::NavChrome::Public { current: None },
            };
            // Public read ports only: no store, no plans, no PDS write.
            let ports = repo_page::RepoPagePorts {
                github: app.github.as_ref(),
                repo_gate: app.repo_gate.as_ref(),
                gate: &app.public_repos,
                index: app.index_query.as_deref(),
                mapping: &app.mapping,
                scans: &app.public_scans,
            };
            repo_page::repo_page(ports, &request.path, nav, repo_page::SCAN_STEP_LIMIT).await
        }
    }
}

/// What a session opened with GitHub gets for an action only her ATProto
/// account may take: the door she needs, and what this request did not do.
/// No port was called, so there is nothing to undo.
pub(crate) fn step_up(session: &review_ports::WebSession) -> Reply {
    emit(LogEvent::StepUpAsked);
    Reply::page(StatusCode::FORBIDDEN, views::step_up_page(&session.handle))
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
                        SignInPin::Accepted => start_session(app, request, &signed_in.expected),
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

/// Her ATProto sign-in completed: a FRESH session, and the one her browser
/// came with is ended. A session she had opened with GitHub is never given
/// more rights — the cookie she held before carries no authority after
/// (L9) — and the new row is written before the old one is ended, so a
/// store that refuses the new session leaves her exactly as she was.
fn start_session(app: &App, request: &PageRequest, identity: &ports::ResolvedIdentity) -> Reply {
    let came_with = current_session(app, request);
    let cookie_value = random_token();
    let session = NewWebSession::Atproto {
        session_hash: sha256_hex(&cookie_value),
        csrf_hash: sha256_hex(&csrf_token_for(&cookie_value)),
        owner_did: identity.did.clone(),
        handle: identity.verified_handle.clone(),
        pds_endpoint: identity.pds_endpoint.clone(),
    };
    let counted = Counted::of(&LogEvent::SignInCompleted);
    let ended = came_with.map(|(held, held_session)| (sha256_hex(&held), held_session.owner_did));
    match replace_session(
        app.sessions.as_ref(),
        &session,
        ended
            .as_ref()
            .map(|(hash, did)| (hash.as_str(), did.as_str())),
        unix_now_secs(),
        counted.tally(),
    ) {
        Ok(()) => {
            emit(LogEvent::SignInCompleted);
            Reply::Redirect {
                location: "/review".to_string(),
                set_cookies: vec![session_cookie(&cookie_value)],
            }
        }
        Err(_) => {
            app.oauth.forget_session(&identity.did);
            failed(app, SignInFailure::TemporarilyUnavailable)
        }
    }
}

/// Start `fresh` and end the session the browser came with, in that order
/// (L9): the new row is written first, so a store that refuses it leaves
/// her holding exactly what she had, and the old row is DELETED rather than
/// changed — a cookie never carries an authority it was not written with.
fn replace_session(
    sessions: &dyn review_ports::SessionPort,
    fresh: &NewWebSession,
    ended: Option<(&str, &str)>,
    now: i64,
    tally: review_ports::KpiTally<'_>,
) -> Result<(), review_ports::ReviewStoreError> {
    sessions.start_session(fresh, now, tally)?;
    if let Some((session_hash, owner_did)) = ended {
        // Her old session is over either way: a store that will not delete
        // it does not keep her out of the one she just opened.
        let _ = sessions.end_session(session_hash, owner_did);
    }
    Ok(())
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
        set_cookies: vec![cleared_session_cookie()],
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
pub(crate) fn failed(app: &App, failure: SignInFailure) -> Reply {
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
        SignInFailure::AccountMismatch
        | SignInFailure::GithubNotConnected
        | SignInFailure::GithubConnectedToSeveral => StatusCode::FORBIDDEN,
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

pub(crate) fn session_cookie(value: &str) -> String {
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
    use adapter_review_store::{DataKey, ReviewStore};
    use proptest::prelude::*;
    use review_domain::session::{authority_of, SessionAuthority};
    use review_ports::{KpiTally, SessionPort};
    use std::collections::BTreeMap;

    /// A fixed instant well inside every session's life.
    const NOW: i64 = 1_700_000_000;

    /// Every page the app routes, written down here rather than read from
    /// the code under test: this list is the population of the authority
    /// law (L2). [`name_of`] below names each variant without a wildcard,
    /// so a new route cannot be added without an arm there — and whoever
    /// adds it lands in this list.
    const EVERY_ROUTE: [PageRoute; 47] = [
        PageRoute::SignIn,
        PageRoute::GithubSignIn,
        PageRoute::PdsReturn,
        PageRoute::GithubCallback,
        PageRoute::Profile,
        PageRoute::RepoPage,
        PageRoute::Search,
        PageRoute::Philosophies,
        PageRoute::About,
        PageRoute::McpGuide,
        PageRoute::ConfirmPublish,
        PageRoute::ApproveSelected,
        PageRoute::ConfirmPublishSelected,
        PageRoute::ConfirmShare,
        PageRoute::ConfirmRetract,
        PageRoute::ConfirmCounter,
        PageRoute::ConfirmManualClaim,
        PageRoute::VerifyGithub,
        PageRoute::ConnectGithub,
        PageRoute::PreviewLink,
        PageRoute::PublishLink,
        PageRoute::RemoveAccountConfirm,
        PageRoute::RemoveAccount,
        PageRoute::ForgetMePreview,
        PageRoute::ConfirmForgetMe,
        PageRoute::Review,
        PageRoute::SignOut,
        PageRoute::GithubStep,
        PageRoute::StartScan,
        PageRoute::ScanStatus,
        PageRoute::ApproveSuggestion,
        PageRoute::EditSuggestion,
        PageRoute::PreviewEdit,
        PageRoute::DeclineSuggestion,
        PageRoute::UndoDecline,
        PageRoute::SharePreview,
        PageRoute::RetractPreview,
        PageRoute::CounterForm,
        PageRoute::CounterPreview,
        PageRoute::NewClaimForm,
        PageRoute::PreviewManualClaim,
        PageRoute::ChooseRepos,
        PageRoute::SaveRepoChoice,
        PageRoute::AddImport,
        PageRoute::RemoveImportConfirm,
        PageRoute::RemoveImport,
        PageRoute::Settings,
    ];

    /// The pages that need her ATProto account, as the product names them:
    /// everything that writes to her repo or changes who the app knows her
    /// to be.
    const ATPROTO_ONLY: [PageRoute; 15] = [
        PageRoute::VerifyGithub,
        PageRoute::PreviewLink,
        PageRoute::PublishLink,
        PageRoute::RemoveAccountConfirm,
        PageRoute::RemoveAccount,
        PageRoute::ConfirmPublish,
        PageRoute::ConfirmPublishSelected,
        PageRoute::ApproveSelected,
        PageRoute::ConfirmShare,
        PageRoute::ConfirmRetract,
        PageRoute::ConfirmCounter,
        PageRoute::ConfirmManualClaim,
        PageRoute::ConfirmForgetMe,
        PageRoute::ForgetMePreview,
        PageRoute::ConnectGithub,
    ];

    /// The pages anybody may have, signed in or not: the two doors, the two
    /// returns from them, a public profile, network search, and the MCP guide.
    const PUBLIC_PAGES: [PageRoute; 10] = [
        PageRoute::SignIn,
        PageRoute::PdsReturn,
        PageRoute::GithubSignIn,
        PageRoute::GithubCallback,
        PageRoute::Profile,
        PageRoute::RepoPage,
        PageRoute::Search,
        PageRoute::Philosophies,
        PageRoute::About,
        PageRoute::McpGuide,
    ];

    /// The name of one route, exhaustively and with NO wildcard arm: a new
    /// `PageRoute` variant does not compile until it is named here.
    fn name_of(route: PageRoute) -> &'static str {
        match route {
            PageRoute::SignIn => "SignIn",
            PageRoute::GithubSignIn => "GithubSignIn",
            PageRoute::PdsReturn => "PdsReturn",
            PageRoute::GithubCallback => "GithubCallback",
            PageRoute::Profile => "Profile",
            PageRoute::RepoPage => "RepoPage",
            PageRoute::Search => "Search",
            PageRoute::Philosophies => "Philosophies",
            PageRoute::About => "About",
            PageRoute::McpGuide => "McpGuide",
            PageRoute::Review => "Review",
            PageRoute::SignOut => "SignOut",
            PageRoute::GithubStep => "GithubStep",
            PageRoute::VerifyGithub => "VerifyGithub",
            PageRoute::ConnectGithub => "ConnectGithub",
            PageRoute::PreviewLink => "PreviewLink",
            PageRoute::PublishLink => "PublishLink",
            PageRoute::RemoveAccountConfirm => "RemoveAccountConfirm",
            PageRoute::RemoveAccount => "RemoveAccount",
            PageRoute::StartScan => "StartScan",
            PageRoute::ScanStatus => "ScanStatus",
            PageRoute::ApproveSuggestion => "ApproveSuggestion",
            PageRoute::EditSuggestion => "EditSuggestion",
            PageRoute::PreviewEdit => "PreviewEdit",
            PageRoute::DeclineSuggestion => "DeclineSuggestion",
            PageRoute::UndoDecline => "UndoDecline",
            PageRoute::ConfirmPublish => "ConfirmPublish",
            PageRoute::ApproveSelected => "ApproveSelected",
            PageRoute::ConfirmPublishSelected => "ConfirmPublishSelected",
            PageRoute::SharePreview => "SharePreview",
            PageRoute::ConfirmShare => "ConfirmShare",
            PageRoute::RetractPreview => "RetractPreview",
            PageRoute::ConfirmRetract => "ConfirmRetract",
            PageRoute::CounterForm => "CounterForm",
            PageRoute::CounterPreview => "CounterPreview",
            PageRoute::ConfirmCounter => "ConfirmCounter",
            PageRoute::NewClaimForm => "NewClaimForm",
            PageRoute::PreviewManualClaim => "PreviewManualClaim",
            PageRoute::ConfirmManualClaim => "ConfirmManualClaim",
            PageRoute::ChooseRepos => "ChooseRepos",
            PageRoute::SaveRepoChoice => "SaveRepoChoice",
            PageRoute::AddImport => "AddImport",
            PageRoute::RemoveImportConfirm => "RemoveImportConfirm",
            PageRoute::RemoveImport => "RemoveImport",
            PageRoute::Settings => "Settings",
            PageRoute::ForgetMePreview => "ForgetMePreview",
            PageRoute::ConfirmForgetMe => "ConfirmForgetMe",
        }
    }

    /// The population is whole: every route is listed exactly once, and the
    /// list is as long as the closed route set — a variant added to the
    /// enum fails `name_of` to compile, and one added to the enum but not
    /// to `EVERY_ROUTE` fails this count.
    #[test]
    fn every_route_is_listed_exactly_once() {
        let mut names: Vec<&str> = EVERY_ROUTE.iter().copied().map(name_of).collect();
        names.sort_unstable();
        let listed = names.len();
        names.dedup();
        assert_eq!(
            names.len(),
            listed,
            "a route is listed twice in EVERY_ROUTE: {names:?}"
        );
        assert_eq!(
            listed, 47,
            "EVERY_ROUTE must name every page the app routes"
        );
    }

    /// Every page declares the authority it needs, and the sets are exactly
    /// the ones the product names (L2): the thirteen ATProto-only pages,
    /// the five public ones, and every other page any live session of her
    /// own. Nothing is left undeclared, and nothing extra slipped into the
    /// ATProto-only set.
    #[test]
    fn every_page_needs_exactly_the_authority_the_product_names() {
        for route in EVERY_ROUTE {
            let expected = if ATPROTO_ONLY.contains(&route) {
                AuthorityNeed::Atproto
            } else if PUBLIC_PAGES.contains(&route) {
                AuthorityNeed::Public
            } else {
                AuthorityNeed::AnySession
            };
            assert_eq!(
                required_authority(route),
                expected,
                "{} needs {:?}, not {:?}",
                name_of(route),
                required_authority(route),
                expected
            );
        }
        for route in ATPROTO_ONLY {
            assert!(
                !PUBLIC_PAGES.contains(&route),
                "{} cannot be both public and ATProto-only",
                name_of(route)
            );
        }
    }

    /// Every route the path table resolves is one of the listed pages, so
    /// no page is served that the authority law never saw.
    #[test]
    fn every_routed_path_is_a_listed_page() {
        for (method, path) in [
            (Method::POST, "/signin"),
            (Method::POST, "/github/signin"),
            (Method::GET, "/oauth/callback"),
            (Method::GET, "/github/oauth/callback"),
            (Method::GET, "/review"),
            (Method::POST, "/review/publish"),
            (Method::GET, "/settings/forget"),
            (Method::POST, "/settings/forget"),
            (Method::GET, "/@priya.test"),
            (Method::GET, "/repo/priyaraman/tidepool"),
            (Method::HEAD, "/repo/priyaraman/tidepool"),
        ] {
            let route = page_route(&method, path).expect("a routed path");
            assert!(
                EVERY_ROUTE.contains(&route),
                "{path} routes to {}, which EVERY_ROUTE does not list",
                name_of(route)
            );
        }
    }

    /// The two DIDs the events happen to.
    const DIDS: [&str; 2] = ["did:plc:priya", "did:plc:sam"];

    /// One thing that happens to one browser.
    #[derive(Debug, Clone, Copy)]
    enum Event {
        /// She comes through the ATProto door (a sign-in, or the step-up
        /// out of a GitHub session).
        AtprotoDoor { browser: usize, did: usize },
        /// She comes through the GitHub door, with an account connected to
        /// that DID.
        GithubDoor { browser: usize, did: usize },
        /// She signs out.
        SignOut { browser: usize },
    }

    fn event() -> impl Strategy<Value = Event> {
        prop_oneof![
            (0usize..2, 0usize..2).prop_map(|(browser, did)| Event::AtprotoDoor { browser, did }),
            (0usize..2, 0usize..2).prop_map(|(browser, did)| Event::GithubDoor { browser, did }),
            (0usize..2).prop_map(|browser| Event::SignOut { browser }),
        ]
    }

    fn atproto(cookie: &str, did: &str) -> NewWebSession {
        NewWebSession::Atproto {
            session_hash: sha256_hex(cookie),
            csrf_hash: sha256_hex(&csrf_token_for(cookie)),
            owner_did: did.to_string(),
            handle: format!("{}.test", did.trim_start_matches("did:plc:")),
            pds_endpoint: "https://pds.test".to_string(),
        }
    }

    fn github(cookie: &str, did: &str) -> NewWebSession {
        NewWebSession::Github {
            session_hash: sha256_hex(cookie),
            csrf_hash: sha256_hex(&csrf_token_for(cookie)),
            owner_did: did.to_string(),
            github_user_id: 4_242,
        }
    }

    proptest! {
        /// Universe: sequences of sign-ins, step-ups and sign-outs over two
        /// DIDs and two browsers, through [`replace_session`] — what every
        /// completed sign-in does — against a real store.
        ///
        /// No cookie ever carries an authority it was not written with
        /// (L9): each one resolves to the authority its own row was started
        /// with, or to nothing at all. A cookie held before a step-up
        /// resolves to NOTHING afterwards: the step-up starts a new row and
        /// deletes the old one, so the GitHub session she came with is
        /// never given the right to write.
        #[test]
        fn no_cookie_resolves_to_an_authority_it_was_not_written_with(
            events in prop::collection::vec(event(), 1..=6),
        ) {
            let store = ReviewStore::open_in_memory(DataKey::generate()).unwrap();
            // Both DIDs are people the app already knows: a GitHub session
            // opens an account that was connected while signed in with
            // ATProto, never one the app has never seen.
            for (did_index, did) in DIDS.iter().enumerate() {
                let seed = format!("seed-{did_index}");
                replace_session(&store, &atproto(&seed, did), None, NOW, KpiTally::NONE).unwrap();
                store.end_session(&sha256_hex(&seed), did).unwrap();
            }
            // What each cookie was written with, and what each browser holds.
            let mut written: BTreeMap<String, SessionAuthority> = BTreeMap::new();
            let mut held: [Option<(String, String)>; 2] = [None, None];
            let mut stepped_over: Vec<String> = Vec::new();
            for (step, event) in events.iter().enumerate() {
                match *event {
                    Event::AtprotoDoor { browser, did }
                    | Event::GithubDoor { browser, did } => {
                        let cookie = format!("cookie-{step}-{browser}");
                        let did = DIDS[did];
                        let (fresh, authority) = match event {
                            Event::GithubDoor { .. } => {
                                (github(&cookie, did), SessionAuthority::Github)
                            }
                            _ => (atproto(&cookie, did), SessionAuthority::Atproto),
                        };
                        let came_with = held[browser].clone();
                        replace_session(
                            &store,
                            &fresh,
                            came_with
                                .as_ref()
                                .map(|(hash, owner)| (hash.as_str(), owner.as_str())),
                            NOW,
                            KpiTally::NONE,
                        )
                        .unwrap();
                        if let Some((hash, _)) = came_with {
                            stepped_over.push(hash);
                        }
                        written.insert(cookie.clone(), authority);
                        held[browser] = Some((sha256_hex(&cookie), did.to_string()));
                    }
                    Event::SignOut { browser } => {
                        if let Some((hash, owner)) = held[browser].take() {
                            store.end_session(&hash, &owner).unwrap();
                        }
                    }
                }
            }
            // The expectation comes from the model map, never from the
            // code under test.
            for (cookie, authority) in &written {
                let resolved = store.resolve_session(&sha256_hex(cookie), NOW).unwrap();
                match resolved {
                    None => (),
                    Some(session) => prop_assert_eq!(
                        authority_of(&session),
                        Some(*authority),
                        "{} was written with {:?}",
                        cookie,
                        authority
                    ),
                }
            }
            // Every session a later sign-in stepped over is gone.
            for hash in &stepped_over {
                prop_assert_eq!(
                    store.resolve_session(hash, NOW).unwrap(),
                    None,
                    "a session presented after a step-up resolved to something"
                );
            }
        }
    }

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
