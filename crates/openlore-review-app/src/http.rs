//! The HTTP driving port: a hand-rolled hyper 1.x server (ADR-072; axum is
//! banned). Routing and responses are pure; the accept loop and the page
//! handlers' port calls are the only I/O. Every response, on every listener,
//! carries the security headers.

use std::convert::Infallible;
use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use http_body_util::{BodyExt, Full, Limited};
use hyper::body::Incoming;
use hyper::header::{HeaderName, HeaderValue, CACHE_CONTROL, CONTENT_TYPE, LOCATION, SET_COOKIE};
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper::{Method, Request, Response, StatusCode};
use hyper_util::rt::{TokioIo, TokioTimer};
use ports::{
    GithubIdentityOAuthPort, GithubPort, IdentityLookupPort, IndexQueryPort, PublicRepoGatePort,
    RepoListingPort,
};
use review_domain::signin::PermissionMode;
use review_ports::{
    AccountListingNote, AccountStatusWrite, ForgetPort, GithubAccountsWrite, GithubAuthRequestPort,
    GithubLinkPort, ImportedReposRead, ImportedReposWrite, KpiCounterPort, OAuthPort,
    PublishPlanPort, RepoChoiceRead, RepoChoiceWrite, ReviewStateRead, ReviewStateWrite,
    ScanPlanRead, ScanRunPort, ScopeMovePort, ScopeRemovalPort, SessionPort, UserRepoReadPort,
    UserRepoWritePort,
};
use scraper_domain::SignalPredicateMapping;
use tokio::net::TcpListener;
use tokio::sync::Semaphore;

use crate::admin;
use crate::limiter::{ScanLimiter, ShareAllowance};
use crate::public_repo_gate::PublicRepoGate;
use crate::public_scans::PublicRepoScans;
use crate::routes::github::VerifyAttempts;
use crate::routes::signin;
use crate::wiring::{PageReads, ScopeLocks};

/// Sent on every response (AC-000.2, NFR-BRA-2): HTTPS only, own scripts
/// only, never framed, no MIME sniffing, no cross-origin referrer.
///
/// `form-action` also governs where a form submission is redirected, and the
/// sign-in form's `/signin` answers 303 to the person's own authorization
/// server, which can be any HTTPS origin; with `'self'` alone browsers drop
/// that redirect and signing in does nothing. `connect-src` lets the handle
/// field's typeahead ask Bluesky's public AppView, straight from the browser,
/// and `img-src` lets pages show avatars from Bluesky's image CDN (handle
/// typeahead) and GitHub's avatar CDN (verified public profile card, ADR-093).
/// Styles fall back to `'self'`: the one linked stylesheet.
pub(crate) const SECURITY_HEADERS: [(&str, &str); 4] = [
    (
        "strict-transport-security",
        "max-age=63072000; includeSubDomains",
    ),
    (
        "content-security-policy",
        "default-src 'self'; connect-src 'self' https://public.api.bsky.app; \
         img-src 'self' https://cdn.bsky.app https://avatars.githubusercontent.com; \
         frame-ancestors 'none'; base-uri 'none'; form-action 'self' https:",
    ),
    ("x-content-type-options", "nosniff"),
    ("referrer-policy", "same-origin"),
];

/// The largest form body a page accepts.
const MAX_FORM_BYTES: usize = 8 * 1024;

/// What the public listener serves, rendered once at startup.
pub(crate) struct Surface {
    pub(crate) landing: String,
    pub(crate) client_metadata: String,
    pub(crate) jwks: String,
}

/// The app's driven ports and its static surface.
pub(crate) struct App {
    pub(crate) surface: Surface,
    pub(crate) origin: String,
    pub(crate) permission_mode: PermissionMode,
    pub(crate) identity: Arc<dyn IdentityLookupPort>,
    pub(crate) oauth: Arc<dyn OAuthPort>,
    pub(crate) sessions: Arc<dyn SessionPort>,
    pub(crate) github: Arc<dyn GithubPort>,
    /// The public-repo gate (ADR-016 D1): the ONE GitHub question every page
    /// asks before it may print a repo's name. Its own port, so the pages
    /// and the sweep cannot reach the rest of GitHub through it.
    pub(crate) repo_gate: Arc<dyn PublicRepoGatePort>,
    /// GitHub's own sign-in side (ADR-003 §1), where this deployment has a
    /// GitHub application; `None` means it offers no GitHub door.
    pub(crate) github_oauth: Option<Arc<dyn GithubIdentityOAuthPort>>,
    /// The GitHub authorizations in flight (ADR-003 §2).
    pub(crate) github_auth: Arc<dyn GithubAuthRequestPort>,
    pub(crate) links: Arc<dyn GithubLinkPort>,
    /// Held by the GitHub step's route only (add and verify again).
    pub(crate) accounts_write: Arc<dyn GithubAccountsWrite>,
    pub(crate) account_status: Arc<dyn AccountStatusWrite>,
    /// Held by the remove routes only (ADR-088 §8, ADR-082 precedent).
    pub(crate) scope_removal: Arc<dyn ScopeRemovalPort>,
    /// Held by the verify route and the scan only (BR-RRA-5 moves).
    pub(crate) scope_moves: Arc<dyn ScopeMovePort>,
    pub(crate) listing_note: Arc<dyn AccountListingNote>,
    pub(crate) scans: Arc<dyn ScanRunPort>,
    pub(crate) scan_plans: Arc<dyn ScanPlanRead>,
    pub(crate) review_read: Arc<dyn ReviewStateRead>,
    pub(crate) review_write: Arc<dyn ReviewStateWrite>,
    pub(crate) choices_read: Arc<dyn RepoChoiceRead>,
    /// Held by the choose page's Save only.
    pub(crate) choices_write: Arc<dyn RepoChoiceWrite>,
    pub(crate) imports_read: Arc<dyn ImportedReposRead>,
    /// Held by "Add repo" only.
    pub(crate) imports_write: Arc<dyn ImportedReposWrite>,
    pub(crate) plans: Arc<dyn PublishPlanPort>,
    pub(crate) repo_write: Arc<dyn UserRepoWritePort>,
    pub(crate) repo_read: Arc<dyn UserRepoReadPort>,
    pub(crate) repo_listing: Arc<dyn RepoListingPort>,
    /// Optional read-only HTTP XRPC indexer client for `/search` (ADR-009).
    pub(crate) index_query: Option<Arc<dyn IndexQueryPort>>,
    pub(crate) forget: Arc<dyn ForgetPort>,
    /// Held by the repo sweep only (ADR-016 D8): the one capability that
    /// deletes across owners what GitHub no longer serves publicly.
    pub(crate) repo_sweep: Arc<dyn review_ports::RepoSweepPort>,
    pub(crate) kpi: Arc<dyn KpiCounterPort>,
    pub(crate) mapping: SignalPredicateMapping,
    pub(crate) verify_attempts: VerifyAttempts,
    pub(crate) scan_limiter: ScanLimiter,
    pub(crate) share_allowance: ShareAllowance,
    /// Serializes one DID's scope changes (ADR-088 §10).
    pub(crate) scope_locks: ScopeLocks,
    /// One DID's page actions' recent GitHub requests (review R3).
    pub(crate) page_reads: PageReads,
    /// The public repo pages scanned recently and the hour's public
    /// allowance (ADR-014 D5).
    pub(crate) public_scans: PublicRepoScans,
    /// What GitHub said about repo names in the last 5 minutes: the gate
    /// every page passes a repo name through (ADR-016 D1, I-PUB-1).
    pub(crate) public_repos: PublicRepoGate,
}

/// The static public routes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Route {
    Landing,
    Healthz,
    Readyz,
    ClientMetadata,
    Jwks,
    CopyScript,
    TriageScript,
    HandleScript,
    SearchScript,
    Stylesheet,
    HtmxScript,
    AppIcon,
    NotFound,
}

/// Pure routing of the public listener's static surface.
pub(crate) fn route(method: &Method, path: &str) -> Route {
    if method != Method::GET && method != Method::HEAD {
        return Route::NotFound;
    }
    match path {
        "/" => Route::Landing,
        "/healthz" => Route::Healthz,
        "/readyz" => Route::Readyz,
        "/oauth/client-metadata.json" => Route::ClientMetadata,
        "/oauth/jwks.json" => Route::Jwks,
        "/assets/copy.js" => Route::CopyScript,
        "/assets/triage.js" => Route::TriageScript,
        "/assets/handle.js" => Route::HandleScript,
        "/assets/search.js" => Route::SearchScript,
        "/assets/app.css" => Route::Stylesheet,
        "/assets/htmx.js" => Route::HtmxScript,
        review_domain::views::APP_ICON_URL => Route::AppIcon,
        _ => Route::NotFound,
    }
}

/// The operator listener serves no public page or asset: its only routes
/// are [`admin::admin_route`]'s.
fn admin_route(_method: &Method, _path: &str) -> Route {
    Route::NotFound
}

/// A page request, already read: query, cookies, form and `Origin`.
#[derive(Debug, Clone, Default)]
pub(crate) struct PageRequest {
    pub(crate) path: String,
    pub(crate) query: Vec<(String, String)>,
    pub(crate) cookies: Vec<(String, String)>,
    pub(crate) form: Vec<(String, String)>,
    pub(crate) origin: Option<String>,
}

/// What a page handler answers (a value; [`render`] makes it a response).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Reply {
    Page {
        status: StatusCode,
        html: String,
        /// The cookies this reply sets, in order; one `Set-Cookie` header
        /// each. A reply can both start a session and clear the binding the
        /// authorization it finished was carried on.
        set_cookies: Vec<String>,
    },
    Redirect {
        location: String,
        set_cookies: Vec<String>,
    },
}

impl Reply {
    /// A page with no cookie change.
    pub(crate) fn page(status: StatusCode, html: String) -> Self {
        Self::Page {
            status,
            html,
            set_cookies: Vec::new(),
        }
    }

    /// A redirect with no cookie change.
    pub(crate) fn redirect(location: &str) -> Self {
        Self::Redirect {
            location: location.to_string(),
            set_cookies: Vec::new(),
        }
    }

    /// The same reply, also setting `cookie`.
    pub(crate) fn with_cookie(self, cookie: String) -> Self {
        match self {
            Self::Page {
                status,
                html,
                mut set_cookies,
            } => {
                set_cookies.push(cookie);
                Self::Page {
                    status,
                    html,
                    set_cookies,
                }
            }
            Self::Redirect {
                location,
                mut set_cookies,
            } => {
                set_cookies.push(cookie);
                Self::Redirect {
                    location,
                    set_cookies,
                }
            }
        }
    }
}

fn secured(mut response: Response<Full<Bytes>>) -> Response<Full<Bytes>> {
    let headers = response.headers_mut();
    for (name, value) in SECURITY_HEADERS {
        headers.insert(
            HeaderName::from_static(name),
            HeaderValue::from_static(value),
        );
    }
    response
}

/// Pure response for a static route, with the security headers applied.
pub(crate) fn respond(surface: &Surface, route: Route) -> Response<Full<Bytes>> {
    let html = "text/html; charset=utf-8";
    let json = "application/json";
    let text = "text/plain; charset=utf-8";
    let (status, content_type, body) = match route {
        Route::Landing => (StatusCode::OK, html, surface.landing.clone()),
        Route::Healthz | Route::Readyz => (StatusCode::OK, text, "ok".to_string()),
        Route::ClientMetadata => (StatusCode::OK, json, surface.client_metadata.clone()),
        Route::Jwks => (StatusCode::OK, json, surface.jwks.clone()),
        Route::CopyScript => (
            StatusCode::OK,
            "text/javascript; charset=utf-8",
            review_domain::views::COPY_SCRIPT.to_string(),
        ),
        Route::TriageScript => (
            StatusCode::OK,
            "text/javascript; charset=utf-8",
            review_domain::views::TRIAGE_SCRIPT.to_string(),
        ),
        Route::HandleScript => (
            StatusCode::OK,
            "text/javascript; charset=utf-8",
            review_domain::views::HANDLE_SCRIPT.to_string(),
        ),
        Route::SearchScript => (
            StatusCode::OK,
            "text/javascript; charset=utf-8",
            review_domain::views::SEARCH_SCRIPT.to_string(),
        ),
        Route::HtmxScript => (
            StatusCode::OK,
            "text/javascript; charset=utf-8",
            review_domain::views::HTMX_SCRIPT.to_string(),
        ),
        Route::Stylesheet => (
            StatusCode::OK,
            "text/css; charset=utf-8",
            review_domain::views::APP_STYLESHEET.to_string(),
        ),
        Route::AppIcon => (
            StatusCode::OK,
            "image/svg+xml",
            review_domain::views::APP_ICON.to_string(),
        ),
        Route::NotFound => (StatusCode::NOT_FOUND, text, "not found".to_string()),
    };
    plain(status, content_type, body)
}

/// Pure response with a body of `content_type`, security headers applied.
pub(crate) fn plain(
    status: StatusCode,
    content_type: &'static str,
    body: String,
) -> Response<Full<Bytes>> {
    let mut response = Response::new(Full::new(Bytes::from(body)));
    *response.status_mut() = status;
    response
        .headers_mut()
        .insert(CONTENT_TYPE, HeaderValue::from_static(content_type));
    secured(response)
}

/// Where a request on a listener goes past the static surface.
enum Handler {
    Page(signin::PageRoute),
    Operator(admin::AdminRoute),
}

/// Pure response for a page reply. Pages are never cached.
pub(crate) fn render(reply: Reply) -> Response<Full<Bytes>> {
    let (status, body, location, set_cookies) = match reply {
        Reply::Page {
            status,
            html,
            set_cookies,
        } => (status, html, None, set_cookies),
        Reply::Redirect {
            location,
            set_cookies,
        } => (
            StatusCode::SEE_OTHER,
            String::new(),
            Some(location),
            set_cookies,
        ),
    };
    let mut response = Response::new(Full::new(Bytes::from(body)));
    *response.status_mut() = status;
    let headers = response.headers_mut();
    headers.insert(
        CONTENT_TYPE,
        HeaderValue::from_static("text/html; charset=utf-8"),
    );
    headers.insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    let mut put = |name, value: Option<String>| {
        if let Some(value) = value.and_then(|v| HeaderValue::from_str(&v).ok()) {
            headers.insert(name, value);
        }
    };
    put(LOCATION, location);
    for cookie in set_cookies {
        if let Ok(value) = HeaderValue::from_str(&cookie) {
            headers.append(SET_COOKIE, value);
        }
    }
    secured(response)
}

/// Maximum concurrent HTTP connections across public and admin listeners so a
/// burst of slowloris/idle sockets cannot exhaust the 192 MB / 128-PID container.
const MAX_CONCURRENT_CONNECTIONS: usize = 64;

/// Maximum time a client has to send HTTP/1 request headers before the
/// connection is closed.
const HEADER_READ_TIMEOUT: Duration = Duration::from_secs(10);

/// Grace period for in-flight HTTP connections to drain on SIGTERM / SIGINT.
const SHUTDOWN_DRAIN_TIMEOUT: Duration = Duration::from_secs(5);

/// Serve the public and the operator listener until either fails or a shutdown
/// signal (`SIGTERM` / `SIGINT`) arrives, draining in-flight connections cleanly.
pub(crate) async fn serve(
    public: TcpListener,
    admin: TcpListener,
    app: Arc<App>,
) -> std::io::Result<()> {
    let permits = Arc::new(Semaphore::new(MAX_CONCURRENT_CONNECTIONS));
    let outcome = tokio::select! {
        result = accept_loop(public, app.clone(), Listener::Public, permits.clone()) => result,
        result = accept_loop(admin, app, Listener::Admin, permits.clone()) => result,
        () = shutdown_signal() => Ok(()),
    };
    let _ = tokio::time::timeout(
        SHUTDOWN_DRAIN_TIMEOUT,
        permits.acquire_many(MAX_CONCURRENT_CONNECTIONS as u32),
    )
    .await;
    outcome
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let terminate = async {
        if let Ok(mut sig) =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            sig.recv().await;
        } else {
            std::future::pending::<()>().await;
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        () = ctrl_c => {}
        () = terminate => {}
    }
}

#[derive(Debug, Clone, Copy)]
enum Listener {
    Public,
    Admin,
}

async fn accept_loop(
    listener: TcpListener,
    app: Arc<App>,
    kind: Listener,
    permits: Arc<Semaphore>,
) -> std::io::Result<()> {
    loop {
        let Ok(permit) = permits.clone().acquire_owned().await else {
            return Ok(());
        };
        let (stream, _) = listener.accept().await?;
        let app = app.clone();
        tokio::spawn(async move {
            let _permit = permit;
            let service = service_fn(move |request: Request<Incoming>| {
                let app = app.clone();
                async move { Ok::<_, Infallible>(answer(&app, kind, request).await) }
            });
            // A broken client connection ends only that connection.
            let _ = http1::Builder::new()
                .timer(TokioTimer::new())
                .header_read_timeout(HEADER_READ_TIMEOUT)
                .serve_connection(TokioIo::new(stream), service)
                .await;
        });
    }
}

async fn answer(
    app: &Arc<App>,
    kind: Listener,
    request: Request<Incoming>,
) -> Response<Full<Bytes>> {
    let (parts, body) = request.into_parts();
    let path = parts.uri.path();
    let handler = match kind {
        Listener::Public => signin::page_route(&parts.method, path).map(Handler::Page),
        Listener::Admin => admin::admin_route(&parts.method, path).map(Handler::Operator),
    };
    let Some(handler) = handler else {
        let routes = match kind {
            Listener::Public => route,
            Listener::Admin => admin_route,
        };
        return respond(&app.surface, routes(&parts.method, path));
    };
    let body = match Limited::new(body, MAX_FORM_BYTES).collect().await {
        Ok(collected) => collected.to_bytes(),
        Err(_) => return respond(&app.surface, Route::NotFound),
    };
    let query = pairs(parts.uri.query().unwrap_or("").as_bytes());
    let page = match handler {
        Handler::Operator(operator) => return admin::handle(app, operator, &query, &body).await,
        Handler::Page(page) => page,
    };
    let form = pairs(&body);
    let header = |name: &str| {
        parts
            .headers
            .get_all(name)
            .iter()
            .filter_map(|v| v.to_str().ok())
            .collect::<Vec<_>>()
    };
    let request = PageRequest {
        path: path.to_string(),
        query,
        cookies: header("cookie")
            .into_iter()
            .flat_map(cookie_pairs)
            .collect(),
        form,
        origin: header("origin").first().map(|o| o.to_string()),
    };
    render(signin::handle(app, page, &request).await)
}

/// `application/x-www-form-urlencoded` pairs (query strings and forms).
fn pairs(encoded: &[u8]) -> Vec<(String, String)> {
    url::form_urlencoded::parse(encoded)
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect()
}

/// The `name=value` pairs of one `Cookie` header.
fn cookie_pairs(header: &str) -> Vec<(String, String)> {
    header
        .split(';')
        .filter_map(|pair| pair.trim().split_once('='))
        .map(|(k, v)| (k.trim().to_string(), v.trim().to_string()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn surface() -> Surface {
        Surface {
            landing: "<html></html>".into(),
            client_metadata: "{}".into(),
            jwks: "{\"keys\":[]}".into(),
        }
    }

    fn method() -> impl Strategy<Value = Method> {
        prop_oneof![
            Just(Method::GET),
            Just(Method::HEAD),
            Just(Method::POST),
            Just(Method::PUT),
            Just(Method::DELETE),
        ]
    }

    fn path() -> impl Strategy<Value = String> {
        prop_oneof![
            Just("/".to_string()),
            Just("/healthz".to_string()),
            Just("/readyz".to_string()),
            Just("/oauth/client-metadata.json".to_string()),
            Just("/oauth/jwks.json".to_string()),
            "/[a-z/._-]{0,30}",
        ]
    }

    fn reply() -> impl Strategy<Value = Reply> {
        let cookies = proptest::collection::vec("[a-zA-Z_=;-]{1,20}", 0..3);
        prop_oneof![
            (any::<bool>(), ".{0,40}", cookies.clone()).prop_map(|(ok, html, set_cookies)| {
                Reply::Page {
                    status: if ok {
                        StatusCode::OK
                    } else {
                        StatusCode::BAD_REQUEST
                    },
                    html,
                    set_cookies,
                }
            }),
            ("/[a-z/]{0,20}", cookies).prop_map(|(location, set_cookies)| Reply::Redirect {
                location,
                set_cookies,
            }),
        ]
    }

    fn csp_directive(name: &str) -> Vec<&'static str> {
        let (_, csp) = SECURITY_HEADERS
            .iter()
            .find(|(header, _)| *header == "content-security-policy")
            .expect("a CSP is sent");
        csp.split(';')
            .map(str::trim)
            .find_map(|d| d.strip_prefix(name).filter(|rest| rest.starts_with(' ')))
            .map(|rest| rest.split_whitespace().collect())
            .unwrap_or_default()
    }

    /// Go-live 2026-10-12: `form-action 'self'` made the browser drop the
    /// sign-in form's 303 to the person's authorization server, so pressing
    /// "Sign in with Bluesky" did nothing. Any HTTPS server may be theirs.
    #[test]
    fn the_sign_in_form_may_redirect_to_any_https_authorization_server_and_nowhere_else() {
        assert_eq!(csp_directive("form-action"), vec!["'self'", "https:"]);
    }

    /// The handle typeahead may call Bluesky's public AppView, and pages may
    /// show avatars from Bluesky's and GitHub's image CDNs, and nothing else
    /// off-origin; scripts and styles stay the app's own.
    #[test]
    fn pages_may_only_connect_to_the_app_and_the_public_bluesky_appview() {
        assert_eq!(
            csp_directive("connect-src"),
            vec!["'self'", "https://public.api.bsky.app"]
        );
        assert_eq!(
            csp_directive("img-src"),
            vec![
                "'self'",
                "https://cdn.bsky.app",
                "https://avatars.githubusercontent.com",
            ]
        );
        assert!(
            csp_directive("style-src").is_empty(),
            "styles fall back to 'self'"
        );
        assert_eq!(csp_directive("default-src"), vec!["'self'"]);
        assert!(
            csp_directive("script-src").is_empty(),
            "scripts fall back to 'self'"
        );
        assert_eq!(csp_directive("frame-ancestors"), vec!["'none'"]);
        assert_eq!(csp_directive("base-uri"), vec!["'none'"]);
    }

    #[test]
    fn the_handle_typeahead_script_is_served_as_javascript() {
        assert_eq!(
            route(&Method::GET, "/assets/handle.js"),
            Route::HandleScript
        );
        assert_eq!(route(&Method::POST, "/assets/handle.js"), Route::NotFound);
        let response = respond(&surface(), Route::HandleScript);
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers().get(CONTENT_TYPE).unwrap(),
            "text/javascript; charset=utf-8"
        );
    }

    #[test]
    fn the_search_example_script_is_served_as_javascript() {
        assert_eq!(
            route(&Method::GET, "/assets/search.js"),
            Route::SearchScript
        );
        assert_eq!(route(&Method::POST, "/assets/search.js"), Route::NotFound);
        let response = respond(&surface(), Route::SearchScript);
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers().get(CONTENT_TYPE).unwrap(),
            "text/javascript; charset=utf-8"
        );
    }

    /// The vendored htmx is exactly htmx 4.0.0's `dist/htmx.min.js`
    /// (unpkg.com/htmx.org@4.0.0): a changed byte fails here, not in a browser.
    #[test]
    fn htmx_is_the_pinned_4_0_0_build_served_as_javascript() {
        use sha2::{Digest, Sha256};
        let digest = Sha256::digest(review_domain::views::HTMX_SCRIPT.as_bytes());
        let hex: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
        assert_eq!(
            hex,
            "e484d9171a9db30a39c8f16e3d709d4137f3211c659f8e6125816635033d593f"
        );
        assert_eq!(route(&Method::GET, "/assets/htmx.js"), Route::HtmxScript);
        let response = respond(&surface(), Route::HtmxScript);
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers().get(CONTENT_TYPE).unwrap(),
            "text/javascript; charset=utf-8"
        );
    }

    #[test]
    fn the_stylesheet_is_served_as_css() {
        assert_eq!(route(&Method::GET, "/assets/app.css"), Route::Stylesheet);
        assert_eq!(route(&Method::POST, "/assets/app.css"), Route::NotFound);
        let response = respond(&surface(), Route::Stylesheet);
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers().get(CONTENT_TYPE).unwrap(),
            "text/css; charset=utf-8"
        );
    }

    #[test]
    fn the_app_icon_is_served_as_svg() {
        assert_eq!(route(&Method::GET, "/assets/icon.svg"), Route::AppIcon);
        assert_eq!(route(&Method::POST, "/assets/icon.svg"), Route::NotFound);
        let response = respond(&surface(), Route::AppIcon);
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers().get(CONTENT_TYPE).unwrap(),
            "image/svg+xml"
        );
    }

    proptest! {
        /// Universe: every (method, path) on either listener. Every response
        /// carries every security header with exactly its declared value.
        #[test]
        fn every_response_on_every_route_carries_the_security_headers(
            method in method(), path in path(), on_admin in any::<bool>()
        ) {
            let routes: fn(&Method, &str) -> Route = if on_admin { admin_route } else { route };
            let response = respond(&surface(), routes(&method, &path));
            for (name, value) in SECURITY_HEADERS {
                prop_assert_eq!(response.headers().get(name).map(|v| v.to_str().unwrap()), Some(value));
            }
        }

        /// Universe: every page reply. Rendered pages carry the security
        /// headers too, and are never cached.
        #[test]
        fn every_page_reply_carries_the_security_headers_and_is_not_cached(reply in reply()) {
            let response = render(reply);
            for (name, value) in SECURITY_HEADERS {
                prop_assert_eq!(response.headers().get(name).map(|v| v.to_str().unwrap()), Some(value));
            }
            prop_assert_eq!(response.headers().get(CACHE_CONTROL).map(|v| v.to_str().unwrap()), Some("no-store"));
        }
    }
}
