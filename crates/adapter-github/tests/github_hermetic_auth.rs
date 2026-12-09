//! Hermetic authentication oracle for `adapter-github`.
//!
//! Constructing an adapter for an explicit API endpoint must stay anonymous
//! even when an ambient `GITHUB_TOKEN` is set in the process environment,
//! while environment-configured and explicit-token adapters keep their
//! respective authentication behaviour. No assertion message may echo a token.

#![forbid(unsafe_code)]

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex, MutexGuard};

use adapter_github::{take_last_auth_report, AuthReport, GithubAdapter};
use ports::{GithubPort, TargetKind};

const AMBIENT_SENTINEL_TOKEN: &str = "ghp_sentinel_ambient_token_do_not_leak";
const EXPLICIT_TEST_TOKEN: &str = "ghp_explicit_test_token_do_not_leak";
const PUBLIC_USER_LOGIN: &str = "octocat";
const PUBLIC_USER_BODY: &str = r#"{"login":"octocat","id":583231,"type":"User"}"#;
const RATE_LIMIT_HEADERS: &str = "X-RateLimit-Limit: 5000\r\nX-RateLimit-Remaining: 4982\r\n";

static ENV_LOCK: Mutex<()> = Mutex::new(());

/// Serializes process-environment changes within this test binary and restores
/// `GITHUB_TOKEN` to its prior state when dropped.
struct EnvTokenGuard {
    _lock: MutexGuard<'static, ()>,
    previous: Option<String>,
}

impl Drop for EnvTokenGuard {
    fn drop(&mut self) {
        match &self.previous {
            Some(value) => std::env::set_var("GITHUB_TOKEN", value),
            None => std::env::remove_var("GITHUB_TOKEN"),
        }
    }
}

/// Captures incoming HTTP requests on a local stub without exposing raw
/// `Authorization` header values through `Debug`.
struct CapturedRequest {
    path: String,
    authorization: Option<String>,
}

struct LocalGithubStub {
    base_url: String,
    requests: Arc<Mutex<Vec<CapturedRequest>>>,
}

impl LocalGithubStub {
    fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind local GitHub stub");
        let base_url = format!("http://{}", listener.local_addr().expect("stub local addr"));
        let requests = Arc::new(Mutex::new(Vec::new()));
        let log = Arc::clone(&requests);

        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let captured = read_request(&mut BufReader::new(
                    stream.try_clone().expect("clone stub stream"),
                ));
                let is_user_path = captured.path == format!("/users/{PUBLIC_USER_LOGIN}");
                log.lock().expect("lock request log").push(captured);

                let (status, headers, body) = if is_user_path {
                    ("200 OK", RATE_LIMIT_HEADERS, PUBLIC_USER_BODY)
                } else {
                    ("404 Not Found", "", r#"{"message":"Not Found"}"#)
                };

                let mut stream = stream;
                let _ = write!(
                    stream,
                    "HTTP/1.1 {status}\r\nContent-Type: application/json\r\n{headers}\
                     Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
            }
        });

        Self { base_url, requests }
    }

    fn base_url(&self) -> &str {
        &self.base_url
    }

    fn take_last_authorization(&self) -> Option<String> {
        let log = self.requests.lock().expect("lock request log");
        assert_eq!(
            log.len(),
            1,
            "WHAT: expected exactly 1 HTTP request to the local GitHub stub, observed {}; \
             WHY: resolving one user must issue a single public profile request; \
             HOW: ensure the adapter targets the configured local stub once.",
            log.len()
        );
        log[0].authorization.clone()
    }
}

fn read_request(reader: &mut impl BufRead) -> CapturedRequest {
    let mut line = String::new();
    let _ = reader.read_line(&mut line);
    let path = line
        .split_whitespace()
        .nth(1)
        .unwrap_or_default()
        .to_string();

    let mut authorization = None;
    line.clear();
    while reader.read_line(&mut line).is_ok_and(|n| n > 2) {
        if let Some((name, value)) = line.split_once(':') {
            if name.trim().eq_ignore_ascii_case("authorization") {
                authorization = Some(value.trim().to_string());
            }
        }
        line.clear();
    }

    CapturedRequest {
        path,
        authorization,
    }
}

/// Publicly observed authentication posture for one user-resolution call.
/// Never derives `Debug` so raw header bytes cannot be formatted into output.
struct ObservedAuth {
    is_authenticated: bool,
    auth_report: AuthReport,
    sent_authorization: Option<String>,
}

impl ObservedAuth {
    fn sent_any_authorization(&self) -> bool {
        self.sent_authorization.is_some()
    }

    fn sent_token(&self, token: &str) -> bool {
        self.sent_authorization
            .as_deref()
            .is_some_and(|header| header == format!("token {token}"))
    }
}

fn given_ambient_github_token(token: &str) -> EnvTokenGuard {
    let lock = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let previous = std::env::var("GITHUB_TOKEN").ok();
    std::env::set_var("GITHUB_TOKEN", token);
    EnvTokenGuard {
        _lock: lock,
        previous,
    }
}

fn given_local_github_stub() -> LocalGithubStub {
    LocalGithubStub::start()
}

async fn resolve_and_observe(
    adapter: &GithubAdapter,
    stub: &LocalGithubStub,
    login: &str,
) -> ObservedAuth {
    let _ = take_last_auth_report();
    let resolved = adapter.resolve_target(login).await;
    assert_eq!(
        resolved,
        Ok(TargetKind::User {
            user: login.to_string()
        }),
        "WHAT: resolving public user '{login}' did not succeed; \
         WHY: the local stub serves a valid 200 user profile; \
         HOW: ensure the adapter reads from the configured API base."
    );
    ObservedAuth {
        is_authenticated: adapter.is_authenticated(),
        auth_report: take_last_auth_report(),
        sent_authorization: stub.take_last_authorization(),
    }
}

async fn when_explicit_endpoint_adapter_resolves_user(
    stub: &LocalGithubStub,
    login: &str,
) -> ObservedAuth {
    let adapter = GithubAdapter::for_api_base(stub.base_url());
    resolve_and_observe(&adapter, stub, login).await
}

async fn when_explicit_token_adapter_resolves_user(
    stub: &LocalGithubStub,
    token: &str,
    login: &str,
) -> ObservedAuth {
    let adapter = GithubAdapter::with_token(stub.base_url(), token);
    resolve_and_observe(&adapter, stub, login).await
}

fn when_environment_adapter_is_constructed() -> bool {
    GithubAdapter::from_env().is_authenticated()
}

fn then_adapter_remained_anonymous(observed: &ObservedAuth) {
    assert!(
        !observed.is_authenticated,
        "WHAT: expected explicit-endpoint adapter to be anonymous (is_authenticated == false), \
         observed authenticated; \
         WHY: explicit-endpoint adapters must stay hermetic and ignore ambient GITHUB_TOKEN; \
         HOW: initialize explicit-endpoint adapters with anonymous auth posture."
    );
    assert!(
        !observed.sent_any_authorization(),
        "WHAT: expected no Authorization header on wire, observed an Authorization header; \
         WHY: an anonymous adapter must never transmit an ambient GITHUB_TOKEN to a test endpoint; \
         HOW: omit ambient GITHUB_TOKEN when constructing an explicit-endpoint adapter."
    );
    assert_eq!(
        observed.auth_report,
        AuthReport::Anonymous,
        "WHAT: expected anonymous auth report after resolving a user; \
         WHY: rate-limit headers must not be reported as authenticated without an explicit token; \
         HOW: keep explicit-endpoint adapters anonymous regardless of ambient GITHUB_TOKEN."
    );
}

fn then_environment_adapter_saw_ambient_token(is_authenticated: bool) {
    assert!(
        is_authenticated,
        "WHAT: expected environment-configured adapter to be authenticated when GITHUB_TOKEN is set, \
         observed anonymous; \
         WHY: production environment construction must continue honoring GITHUB_TOKEN; \
         HOW: keep ambient GITHUB_TOKEN loading in environment-based construction."
    );
}

fn then_adapter_used_only_explicit_token(
    observed: &ObservedAuth,
    explicit_token: &str,
    ambient_token: &str,
) {
    assert!(
        observed.is_authenticated,
        "WHAT: expected explicit-token adapter to be authenticated, observed anonymous; \
         WHY: an adapter configured with an explicit token must remain authenticated; \
         HOW: preserve explicit token authentication."
    );
    assert!(
        observed.sent_token(explicit_token) && !observed.sent_token(ambient_token),
        "WHAT: expected wire Authorization header to carry only the explicit token; \
         WHY: an explicit token must take precedence over any ambient GITHUB_TOKEN; \
         HOW: send the configured explicit token without consulting ambient GITHUB_TOKEN."
    );
    assert_eq!(
        observed.auth_report,
        AuthReport::Authenticated {
            remaining: 4982,
            limit: 5000,
        },
        "WHAT: expected authenticated rate budget report for explicit-token request; \
         WHY: a 200 response with rate-limit headers on an explicit-token adapter must report its budget; \
         HOW: preserve auth-report recording when an explicit token is configured."
    );
}

#[tokio::test]
async fn explicit_endpoint_stays_anonymous_when_ambient_github_token_is_set() {
    let _env = given_ambient_github_token(AMBIENT_SENTINEL_TOKEN);
    let stub = given_local_github_stub();

    let observed = when_explicit_endpoint_adapter_resolves_user(&stub, PUBLIC_USER_LOGIN).await;

    then_adapter_remained_anonymous(&observed);
}

#[test]
fn environment_adapter_authenticates_when_ambient_github_token_is_set() {
    let _env = given_ambient_github_token(AMBIENT_SENTINEL_TOKEN);

    let is_authenticated = when_environment_adapter_is_constructed();

    then_environment_adapter_saw_ambient_token(is_authenticated);
}

#[tokio::test]
async fn explicit_token_adapter_uses_only_its_own_token_when_ambient_github_token_is_set() {
    let _env = given_ambient_github_token(AMBIENT_SENTINEL_TOKEN);
    let stub = given_local_github_stub();

    let observed =
        when_explicit_token_adapter_resolves_user(&stub, EXPLICIT_TEST_TOKEN, PUBLIC_USER_LOGIN)
            .await;

    then_adapter_used_only_explicit_token(&observed, EXPLICIT_TEST_TOKEN, AMBIENT_SENTINEL_TOKEN);
}
