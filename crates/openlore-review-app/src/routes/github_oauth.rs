//! GitHub at GitHub itself (ADR-002 §1, ADR-003): the two presses that
//! start an authorization — proving an account, and signing in with one —
//! and the ONE return that answers whichever it was. HTTP concerns only; every decision is a pure
//! `review_domain::github_auth` function, and the account write belongs to
//! the GitHub step's route, which stays its one holder.
//!
//! What this route owns: the state secret (generated here, in the effect
//! shell), the browser cookie it is bound to, and the ORDER of the three
//! refusals — a return in a browser the authorization was not bound to
//! spends NOTHING, so a stranger holding a valid code cannot use up her
//! authorization.

use review_domain::github_auth::{
    before_spending, may_act, pending, purpose_of, GithubAct, GithubAnswer, GithubAuthPurpose,
    GithubAuthRefusal, ReturnStep, SpentGithubAuth,
};
use review_domain::signin::SignInFailure;
use review_domain::views::{self, OwnershipOutcome};
use review_ports::{ConnectedOwner, NewWebSession, WebSession};

use crate::http::{App, PageRequest, Reply};
use crate::limiter::unix_now_secs;
use crate::routes::github::github_page;
use crate::routes::signin::{
    csrf_token_for, current_session, failed, field, random_token, session_cookie, sha256_hex,
    signed_in_post, to_landing,
};
use crate::wiring::{emit, Counted, LogEvent};

/// The cookie binding one authorization to one browser (data-models §3.2):
/// host-only by its prefix, as the session cookie is.
pub(crate) const STATE_COOKIE: &str = "__Host-ol_gh_state";

/// Where GitHub sends her back. One address for the whole deployment, so
/// the application registered at GitHub names exactly this one.
fn return_address(app: &App) -> String {
    format!("{}/github/oauth/callback", app.origin)
}

/// `POST /github/connect`: start an identity-only authorization for the
/// signed-in DID and send her browser to GitHub's own screen.
pub(crate) async fn start_connect(app: &App, request: &PageRequest) -> Reply {
    let (cookie_value, session) = match signed_in_post(app, request) {
        Ok(signed_in) => signed_in,
        Err(refused) => return refused,
    };
    let Some(oauth) = app.github_oauth.clone() else {
        // No GitHub application is configured, so no page offered this
        // press: nothing to tell her beyond her own page.
        return github_page(app, &session, &cookie_value, None).await;
    };
    let now = unix_now_secs();
    let started = pending(
        GithubAuthPurpose::Connect {
            owner_did: session.owner_did.clone(),
        },
        random_token(),
        now,
    );
    // Only the HASH of the secret is kept: a reader of the store file
    // cannot replay an authorization in flight (ADR-003 §2).
    let kept = app.github_auth.start_github_auth(
        &sha256_hex(&started.state_secret),
        started.purpose.as_str(),
        started.purpose.owner_did(),
        started.expires_at,
        now,
    );
    if kept.is_err() {
        return not_connected(
            app,
            &session,
            &cookie_value,
            GithubAuthRefusal::GithubUnavailable,
        )
        .await;
    }
    emit(LogEvent::GithubConnectStarted);
    Reply::Redirect {
        location: oauth.authorize_url(&started.state_secret, &return_address(app)),
        set_cookies: vec![state_cookie(&started.state_secret)],
    }
}

/// `POST /github/signin`: start a sign-in authorization for whoever is at
/// this browser and send them to GitHub's own screen. It names no DID,
/// because which account it opens is not known until GitHub says whose
/// account approved it — and the row it writes cannot name one either
/// (`GithubAuthPurpose::SignIn` carries no DID).
pub(crate) async fn start_sign_in(app: &App, request: &PageRequest) -> Reply {
    // A sign-in start reads nothing of hers: no session, no form field.
    let _ = request;
    let Some(oauth) = app.github_oauth.clone() else {
        // This deployment offers no GitHub door, so no page offered this
        // press: the landing page is the whole answer.
        return to_landing();
    };
    let now = unix_now_secs();
    let started = pending(GithubAuthPurpose::SignIn, random_token(), now);
    let kept = app.github_auth.start_github_auth(
        &sha256_hex(&started.state_secret),
        started.purpose.as_str(),
        started.purpose.owner_did(),
        started.expires_at,
        now,
    );
    if kept.is_err() {
        return failed(app, SignInFailure::TemporarilyUnavailable);
    }
    emit(LogEvent::GithubSignInStarted);
    Reply::Redirect {
        location: oauth.authorize_url(&started.state_secret, &return_address(app)),
        set_cookies: vec![state_cookie(&started.state_secret)],
    }
}

/// `GET /github/oauth/callback`: the return from GitHub. Nothing is spent,
/// read or written unless this browser is the one the authorization was
/// bound to; then the authorization is taken ONCE, and what it may do is
/// the pure core's call.
pub(crate) async fn callback(app: &App, request: &PageRequest) -> Reply {
    let returned_state = field(&request.query, "state").unwrap_or_default();
    let held = field(&request.cookies, STATE_COOKIE);
    if let ReturnStep::Nothing(why) = before_spending(held.as_deref(), &returned_state) {
        // Not this browser's authorization: it is not spent, not read and
        // not recorded — whoever holds the code learns nothing (B4).
        return refused(app, request, why).await;
    }
    let code = field(&request.query, "code").unwrap_or_default();
    let answer = if code.is_empty() {
        GithubAnswer::Declined
    } else {
        GithubAnswer::Approved
    };
    let spent = app
        .github_auth
        .take_github_auth(&sha256_hex(&returned_state))
        .ok()
        .flatten()
        .and_then(|row| {
            purpose_of(&row.purpose, row.owner_did_expected.as_deref()).map(|purpose| {
                SpentGithubAuth {
                    purpose,
                    expires_at: row.expires_at,
                }
            })
        });
    match may_act(spent, answer, unix_now_secs()) {
        GithubAct::Nothing(why) => refused(app, request, why).await,
        GithubAct::Connect { owner_did } => connect(app, request, &owner_did, &code).await,
        GithubAct::SignIn => sign_in(app, request, &code).await,
    }
}

/// Spend the approved authorization: ONE exchange, ONE reading of who
/// approved it, then the account write the GitHub step's route owns. The
/// session in this browser must still be the DID the authorization was
/// started for, so an approval cannot land on another person's list.
async fn connect(app: &App, request: &PageRequest, owner_did: &str, code: &str) -> Reply {
    let Some((cookie_value, session)) = current_session(app, request) else {
        return to_landing();
    };
    if session.owner_did != owner_did {
        return not_connected(
            app,
            &session,
            &cookie_value,
            GithubAuthRefusal::NotThisBrowser,
        )
        .await;
    }
    let Some(oauth) = app.github_oauth.clone() else {
        return github_page(app, &session, &cookie_value, None).await;
    };
    let identity = match oauth.identity_of_code(code, &return_address(app)).await {
        Ok(profile) => profile,
        Err(_) => {
            emit(LogEvent::GithubConnectRefused("github_unavailable"));
            return not_connected(
                app,
                &session,
                &cookie_value,
                GithubAuthRefusal::GithubUnavailable,
            )
            .await;
        }
    };
    // The authorization is over either way, so this browser's binding goes
    // with the answer.
    with_cleared_state(
        crate::routes::github::record_connection(app, &session, &cookie_value, &identity).await,
    )
}

/// Spend the approved sign-in: ONE exchange, ONE reading of who approved
/// it, then the ONE DID that account was connected to (ADR-002 §1) — and a
/// session for exactly that DID. An account no DID has connected opens
/// nothing and records nothing: she is sent to the ATProto door, which is
/// the only way an account gets connected in the first place.
async fn sign_in(app: &App, request: &PageRequest, code: &str) -> Reply {
    let Some(oauth) = app.github_oauth.clone() else {
        return refused(app, request, GithubAuthRefusal::GithubUnavailable).await;
    };
    let identity = match oauth.identity_of_code(code, &return_address(app)).await {
        Ok(profile) => profile,
        Err(_) => return refused(app, request, GithubAuthRefusal::GithubUnavailable).await,
    };
    match app.links.oauth_connected_owner(identity.id) {
        Ok(ConnectedOwner::Owner(owner_did)) => open_session(app, &owner_did, identity.id),
        Ok(ConnectedOwner::NobodyConnected) => {
            refuse_sign_in(app, SignInFailure::GithubNotConnected)
        }
        // Several DIDs answer for the one GitHub account, so which one it
        // proves is unknown (ADR-002 §1 broken): no session is opened for
        // either of them, and she is told what stands in the way.
        Ok(ConnectedOwner::Several) => refuse_sign_in(app, SignInFailure::GithubConnectedToSeveral),
        Err(_) => refused(app, request, GithubAuthRefusal::GithubUnavailable).await,
    }
}

/// A GitHub sign-in that opens nothing: the reason is recorded and shown,
/// and the authorization's own state cookie is cleared with it.
fn refuse_sign_in(app: &App, failure: SignInFailure) -> Reply {
    emit(LogEvent::SignInRefused(failure));
    with_cleared_state(failed(app, failure))
}

/// Her session, opened by the GitHub account that proved who she is: a
/// GitHub-authority row naming the account that opened it, and nothing of
/// hers written — the sign-in adds no account and re-proves none.
fn open_session(app: &App, owner_did: &str, github_user_id: u64) -> Reply {
    let cookie_value = random_token();
    let session = NewWebSession::Github {
        session_hash: sha256_hex(&cookie_value),
        csrf_hash: sha256_hex(&csrf_token_for(&cookie_value)),
        owner_did: owner_did.to_string(),
        github_user_id,
    };
    let counted = Counted::of(&LogEvent::SignInCompleted);
    match app
        .sessions
        .start_session(&session, unix_now_secs(), counted.tally())
    {
        Ok(()) => {
            emit(LogEvent::SignInCompleted);
            with_cleared_state(Reply::Redirect {
                location: "/review".to_string(),
                set_cookies: vec![session_cookie(&cookie_value)],
            })
        }
        Err(_) => with_cleared_state(failed(app, SignInFailure::TemporarilyUnavailable)),
    }
}

/// A return that connected nothing, told to whoever is signed in here. With
/// no session there is nothing of hers to show, so the landing page it is.
async fn refused(app: &App, request: &PageRequest, why: GithubAuthRefusal) -> Reply {
    emit(LogEvent::GithubConnectRefused(label_of(why)));
    match current_session(app, request) {
        Some((cookie_value, session)) => not_connected(app, &session, &cookie_value, why).await,
        // Nobody is signed in here (a refused sign-in): the authorization
        // is over, so its binding goes with the answer and this browser is
        // left holding nothing at all.
        None => with_cleared_state(failed(app, SignInFailure::ReturnNotRecognised)),
    }
}

/// Her GitHub page, saying what the return did not do, with the browser's
/// binding cleared: that authorization is over either way.
async fn not_connected(
    app: &App,
    session: &WebSession,
    cookie_value: &str,
    why: GithubAuthRefusal,
) -> Reply {
    let shown = OwnershipOutcome::NotConnected(why);
    let message = views::ownership_message(shown, "", &session.owner_did, &session.handle);
    let page = github_page(app, session, cookie_value, Some((shown, &message))).await;
    with_cleared_state(page)
}

/// The counted label of a refusal (never a state value: a state is a
/// secret).
fn label_of(why: GithubAuthRefusal) -> &'static str {
    match why {
        GithubAuthRefusal::NotInFlight => "not_in_flight",
        GithubAuthRefusal::Expired => "expired",
        GithubAuthRefusal::NotThisBrowser => "not_this_browser",
        GithubAuthRefusal::Declined => "declined",
        GithubAuthRefusal::GithubUnavailable => "github_unavailable",
    }
}

/// The binding of one authorization to this browser: host-only, Secure,
/// HttpOnly and `SameSite=Lax`, so it is sent on the return from GitHub and
/// on nothing else. It outlives the authorization by nothing: ten minutes.
fn state_cookie(value: &str) -> String {
    format!(
        "{STATE_COOKIE}={value}; Path=/; Secure; HttpOnly; SameSite=Lax; Max-Age={}",
        review_domain::github_auth::GITHUB_AUTH_LIFE_SECS
    )
}

fn cleared_state_cookie() -> String {
    format!("{STATE_COOKIE}=; Path=/; Secure; HttpOnly; SameSite=Lax; Max-Age=0")
}

/// The same reply, also clearing this browser's binding. It is ADDED to
/// whatever the reply already sets, so a return that opens a session both
/// starts it and ends the authorization it was carried on.
fn with_cleared_state(reply: Reply) -> Reply {
    reply.with_cookie(cleared_state_cookie())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// bypass: the cookie's attributes are not a page body, so no scenario
    /// reads them; they are what makes the binding a binding (NFR-BRA-2).
    #[test]
    fn the_state_cookie_is_host_only_secure_and_short_lived() {
        let cookie = state_cookie("abc");
        for attribute in [
            "__Host-ol_gh_state=abc",
            "Path=/",
            "Secure",
            "HttpOnly",
            "SameSite=Lax",
            "Max-Age=600",
        ] {
            assert!(
                cookie.contains(attribute),
                "the state cookie must carry {attribute}: {cookie}"
            );
        }
        assert!(
            !cookie.contains("Domain"),
            "host-only: no Domain attribute: {cookie}"
        );
        assert!(cleared_state_cookie().contains("Max-Age=0"));
    }
}
