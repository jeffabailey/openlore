//! Wire → probe → use (ADR-009 / ADR-072). The root builds every adapter
//! from the validated configuration, runs every hard probe arm, and only
//! then serves. Any failure is one `health.startup.refused` event naming the
//! failing probe, then a non-zero exit — never a half-wired app.
//!
//! Log events are a closed catalogue ([`LogEvent`]): the allowlist of event
//! names and fields is the type, so no token, key or user data can be logged.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use adapter_atproto_did::IdentityLookup;
use adapter_atproto_ingest::AtProtoIngestAdapter;
use adapter_atproto_oauth::{ClientKey, OAuthClientAdapter, Upstreams};
use adapter_github::client::{
    token_days_left, token_expiry_needs_warning, TOKEN_EXPIRATION_HEADER,
};
use adapter_github::{GithubAdapter, GithubIdentityOAuth};
use adapter_index_query::HttpIndexQueryAdapter;
use adapter_review_store::{DataKey, DuckDbCaps, ReviewStore, StoreFaults};
#[cfg(debug_assertions)]
use adapter_review_store::{MigrationFault, ScanWriteFault};
use ports::claim_domain::authority::SigningRefusal;
use ports::{GithubIdentityOAuthPort, IndexQueryPort, ProbeOutcome};
use review_domain::budget::{admit_page_requests, PageReadAdmission};
use review_domain::kpi::{
    account_check_event, approval_events, decline_events, outside_default_events,
    publish_refusal_events, publish_refusal_label, rollup_day, seconds_until_next_rollup,
    sign_in_refusal_event, sum_counters, utc_day, AccountAddRefused, ActedOrigin, KpiEvent,
};
use review_domain::signin::{permission_mode, SignInFailure};
use review_domain::views::ScanRefused;
use review_ports::{
    AccountCheckOutcome, KpiTally, OAuthPort, OutsideDefault, ReviewStorePort, RevokeOutcome,
    ScanRunPort, ScanStatus, SecretStorePort,
};
use scraper_domain::{load_mapping, SignalPredicateMapping, EMBEDDED_MAPPING_YAML};
use serde_json::{json, Map, Value};

use crate::config::{
    parse_config, parse_data_key, parse_secrets, AppConfig, BuildProfile, DataKeyMaterial,
    GithubToken, RawSecrets, TestFault, DEFAULT_OAUTH_SCOPES, GITHUB_OAUTH_CLIENT_SECRET_FILE,
};
use crate::http::{self, App, Surface};
use crate::limiter::{ScanLimiter, ShareAllowance};
use crate::public_repo_gate::PublicRepoGate;
use crate::public_scans::PublicRepoScans;
use crate::routes::github::VerifyAttempts;

/// Exit code when the app refuses to start.
const EXIT_REFUSED: u8 = 2;

/// The startup probes, by the name the operator sees.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Probe {
    Config,
    Secrets,
    OAuthClient,
    ReviewStore,
    GithubToken,
    Listeners,
}

impl Probe {
    fn name(self) -> &'static str {
        match self {
            Self::Config => "config",
            Self::Secrets => "secrets",
            Self::OAuthClient => "oauth-client",
            Self::ReviewStore => "review-store",
            Self::GithubToken => "github-token",
            Self::Listeners => "listeners",
        }
    }
}

/// Why startup stopped: the probe and an operator-safe explanation.
#[derive(Debug)]
pub(crate) struct Refusal {
    probe: Probe,
    detail: String,
}

fn refusal(probe: Probe) -> impl FnOnce(String) -> Refusal {
    move |detail| Refusal { probe, detail }
}

/// What the operator does about a v1 copy the app could not delete.
const V1_COPY_FIX: &str = "delete the review-app.v1.<secs>.bak file beside the review store; \
     the store is already upgraded";

/// The closed catalogue of events the app emits.
pub(crate) enum LogEvent<'a> {
    AppReady,
    StartupRefused(&'a Refusal),
    ProbePassed,
    SignInStarted,
    SignInCompleted,
    SignInRefused(SignInFailure),
    /// SPIKE finding 3: the OAuth library panicked in a code exchange and the
    /// panic was contained to that exchange.
    CallbackPanicIsolated,
    GithubVerified,
    /// An owner who lists an account pressed Verify on another (KPI-RRA-2).
    AccountAddStarted,
    /// That account was added, verified (counted with the add).
    AccountAdded,
    /// That account was not added (the reason only; never whose or which).
    AccountAddRefused(AccountAddRefused),
    /// An owner removed one of her accounts (counted with the removal;
    /// never whose or which, nor how many suggestions went with it).
    AccountRemoved,
    /// A GitHub ownership check did not pass (the refusal's label only).
    GithubVerifyRefused(&'static str),
    /// An owner was sent to GitHub to prove an account (ADR-002 §1; never
    /// whose, which account or any state value).
    GithubConnectStarted,
    /// Somebody was sent to GitHub to sign in (ADR-003 §1; never whose
    /// browser or any state value).
    GithubSignInStarted,
    /// A session opened with GitHub asked for something only an ATProto
    /// session may do and was asked to sign in with it first (never whose,
    /// nor which action).
    StepUpAsked,
    /// A return from GitHub connected nothing (the reason's label only: a
    /// state is a secret and is never logged).
    GithubConnectRefused(&'static str),
    /// An owner's GitHub connection was recorded (never whose or which).
    GithubConnected,
    /// An owner's confirmed identity link landed (never whose or which).
    GithubLinkPublished,
    /// A link confirm wrote nothing (the reason's label only, U-29).
    GithubLinkRefused(&'static str),
    ScanFinished(ScanStatus),
    /// A scan's bio check of one listed account ended (the outcome only;
    /// never whose or which account).
    ScanAccountChecked(AccountCheckOutcome),
    /// A scan read one repo, of an account whose check passed in that scan
    /// (KPI-RRA-5 audit; never which repo, account or whose).
    ScanRepoRead(AccountCheckOutcome),
    /// A GitHub failure ended a scan: the fixed label of its kind only
    /// ([`ports::GithubError::label`]) — never the error's own text, which
    /// names the repo it was reading, nor whose scan it was.
    ScanGithubFailed(&'static str),
    /// A scan was refused before it started (the reason only; never whose).
    ScanRefused(ScanRefused),
    /// A sweep took rows out or moved them (ADR-016 D8): how many of each
    /// kind, and never a name, an owner or a DID. A sweep that changed
    /// nothing says nothing at all.
    ReposSwept(review_ports::SweptCounts),
    /// A sweep GitHub did not answer: the fixed label of the failure's kind
    /// only ([`ports::GithubError::label`]), never the error's own text,
    /// which names the repo it was reading. Nothing was deleted.
    SweepGithubFailed(&'static str),
    /// The server GitHub token expires within the warning window (A-8).
    GithubTokenExpiring(i64),
    /// A v1 copy of the store is left beside the upgraded file and could
    /// not be deleted (re-review N4): the fix only, never the path.
    V1CopyNotRemoved,
    /// An owner declined a suggestion (KPI count; never which one or whose),
    /// with where it came from (KPI-RRA-1).
    SuggestionDeclined {
        origin: ActedOrigin,
    },
    /// A preview or confirm minted no signing permit (the reason only;
    /// never which repo or whose, KPI-RRA-4).
    PublishRefused(SigningRefusal),
    /// KPI-RRA-4 audit: a fresh owner and bio read in this request minted a
    /// signing permit (never which repo, account or whose).
    PublishCheckPassed,
    /// KPI-RRA-4 audit: that check minted no permit (the reason only).
    PublishCheckRefused(SigningRefusal),
    /// An owner confirmed a share post and it landed (KPI count; never the
    /// text, whose or where).
    SharePosted,
    /// An owner confirmed a retraction and it landed (KPI count; never which
    /// claim or whose).
    RetractPosted,
    /// An owner's approval landed in her repo (KPI count; `edited` when she
    /// changed it first; never which or whose).
    SuggestionApproved {
        edited: bool,
        /// Counted when today's top 5 would never have produced it
        /// (KPI-RRA-1); never logged.
        outside_default: Option<OutsideDefault>,
    },
    /// A person was forgotten (by herself or on request) and how the
    /// revocation at her PDS ended.
    Disconnect(RevokeOutcome),
    /// The daily anonymous counters of `day`.
    KpiRollup {
        day: String,
        counters: BTreeMap<&'static str, i64>,
    },
    /// A data-key rotation re-encrypted `rows` sealed blobs at startup.
    SecretsRekeyed(usize),
}

/// The counters one event adds (pure). Only the closed catalogue counts.
fn counters_of(event: &LogEvent<'_>) -> Vec<KpiEvent> {
    match event {
        LogEvent::SignInStarted => vec![KpiEvent::SignInStarted],
        LogEvent::SignInCompleted => vec![KpiEvent::SignInCompleted],
        LogEvent::SignInRefused(failure) => vec![sign_in_refusal_event(*failure)],
        LogEvent::GithubVerified => vec![KpiEvent::GithubVerifyOk],
        LogEvent::GithubVerifyRefused(_) => vec![KpiEvent::GithubVerifyFail],
        // An account proven at GitHub counts as the same proof of the same
        // account: the KPI asks how many owners got through the step, not
        // which of the two ways they used (KPI-RRA-2).
        LogEvent::GithubConnected => vec![KpiEvent::GithubVerifyOk],
        LogEvent::GithubConnectRefused(_) => vec![KpiEvent::GithubVerifyFail],
        LogEvent::AccountAddStarted => vec![KpiEvent::AccountAddStarted],
        LogEvent::AccountAdded => vec![KpiEvent::AccountAddVerified],
        LogEvent::AccountRemoved => vec![KpiEvent::AccountRemoved],
        LogEvent::AccountAddRefused(refused) => vec![refused.event()],
        LogEvent::ScanFinished(ScanStatus::Completed) => vec![KpiEvent::ScanCompleted],
        LogEvent::ScanAccountChecked(outcome) => {
            account_check_event(*outcome).into_iter().collect()
        }
        LogEvent::SuggestionDeclined { origin } => decline_events(*origin),
        LogEvent::PublishRefused(refusal) => publish_refusal_events(refusal),
        LogEvent::SuggestionApproved {
            edited,
            outside_default,
        } => approval_events(*edited)
            .into_iter()
            .chain(outside_default_events(*outside_default))
            .collect(),
        LogEvent::SharePosted => vec![KpiEvent::SharePosted],
        LogEvent::RetractPosted => vec![KpiEvent::RetractPosted],
        LogEvent::Disconnect(_) => vec![KpiEvent::Disconnect],
        _ => Vec::new(),
    }
}

/// The anonymous counters an event adds, for today (UTC), handed to the
/// store write the event describes so both land in one transaction.
pub(crate) struct Counted {
    day: String,
    events: Vec<&'static str>,
}

impl Counted {
    pub(crate) fn of(event: &LogEvent<'_>) -> Self {
        Self {
            day: utc_day(crate::limiter::unix_now_secs()),
            events: counters_of(event).iter().map(|c| c.name()).collect(),
        }
    }

    pub(crate) fn tally(&self) -> KpiTally<'_> {
        KpiTally {
            day: &self.day,
            events: &self.events,
        }
    }
}

/// Log `event` and add its anonymous counters for today (UTC), for an event
/// with no state change of its own (a state change hands [`Counted`] to its
/// store write instead). A counter that cannot be stored never fails the
/// request it describes.
pub(crate) fn observe(app: &App, event: LogEvent<'_>) {
    let counted = counters_of(&event);
    emit(event);
    let today = utc_day(crate::limiter::unix_now_secs());
    for counter in counted {
        let _ = app.kpi.count(&today, counter.name());
    }
}

/// The operator-facing name of why a sign-in did not complete.
fn refusal_reason(failure: SignInFailure) -> &'static str {
    match failure {
        SignInFailure::HandleNotFound => "handle_not_found",
        SignInFailure::TemporarilyUnavailable => "unavailable",
        SignInFailure::Cancelled => "cancelled",
        SignInFailure::ExchangeFailed => "exchange_failed",
        SignInFailure::AccountMismatch => "account_mismatch",
        SignInFailure::ReturnNotRecognised => "return_not_recognised",
        SignInFailure::GithubNotConnected => "github_not_connected",
        SignInFailure::GithubConnectedToSeveral => "github_connected_to_several",
    }
}

/// The operator-facing name of why a scan was refused.
fn scan_refusal_reason(refused: ScanRefused) -> &'static str {
    match refused {
        ScanRefused::AlreadyScanning => "already_scanning",
        ScanRefused::DailyLimitReached => "daily_limit",
        ScanRefused::AppBusy => "busy",
    }
}

/// How loud an event is.
#[derive(Debug, Clone, Copy)]
enum Level {
    Info,
    Warn,
    Error,
}

impl Level {
    fn as_str(self) -> &'static str {
        match self {
            Self::Info => "info",
            Self::Warn => "warn",
            Self::Error => "error",
        }
    }
}

/// An event's level, catalogue name and extra fields (pure). The fields are
/// the whole allowlist: nothing outside this table is ever logged.
/// The event name and the fields one log line carries, for the tests that
/// read what a line says (the level stays this module's own business).
#[cfg(test)]
pub(crate) fn line_of(event: LogEvent<'_>) -> (&'static str, Vec<(&'static str, Value)>) {
    let (_, name, fields) = describe(event);
    (name, fields)
}

fn describe(event: LogEvent<'_>) -> (Level, &'static str, Vec<(&'static str, Value)>) {
    use Level::{Error, Info, Warn};
    match event {
        LogEvent::AppReady => (Info, "app.ready", vec![]),
        LogEvent::ProbePassed => (Info, "health.probe.passed", vec![]),
        LogEvent::SignInStarted => (Info, "signin.started", vec![]),
        LogEvent::SignInCompleted => (Info, "signin.completed", vec![]),
        LogEvent::SignInRefused(failure) => (
            Info,
            "signin.refused",
            vec![("reason", json!(refusal_reason(failure)))],
        ),
        LogEvent::CallbackPanicIsolated => (Warn, "signin.callback_panic_isolated", vec![]),
        LogEvent::SuggestionDeclined { .. } => (Info, "suggestion.declined", vec![]),
        LogEvent::PublishRefused(refusal) => (
            Info,
            "publish.refused",
            vec![("reason", json!(publish_refusal_label(&refusal)))],
        ),
        LogEvent::PublishCheckPassed => (Info, "ownership.publish_check.passed", vec![]),
        LogEvent::PublishCheckRefused(refusal) => (
            Info,
            "ownership.publish_check.refused",
            vec![("reason", json!(publish_refusal_label(&refusal)))],
        ),
        LogEvent::SharePosted => (Info, "share.posted", vec![]),
        LogEvent::RetractPosted => (Info, "retract.posted", vec![]),
        LogEvent::SuggestionApproved { edited, .. } => {
            (Info, "suggestion.approved", vec![("edited", json!(edited))])
        }
        LogEvent::Disconnect(outcome) => (
            Info,
            "disconnect",
            vec![("revoke_outcome", json!(outcome.as_str()))],
        ),
        LogEvent::KpiRollup { day, counters } => (
            Info,
            "kpi.rollup",
            vec![("day", json!(day)), ("counters", json!(counters))],
        ),
        LogEvent::SecretsRekeyed(rows) => (Info, "secrets.rekeyed", vec![("rows", json!(rows))]),
        LogEvent::GithubVerified => (Info, "github.verified", vec![]),
        LogEvent::GithubConnectStarted => (Info, "github.connect.started", vec![]),
        LogEvent::GithubSignInStarted => (Info, "github.signin.started", vec![]),
        LogEvent::StepUpAsked => (Info, "signin.stepup.asked", vec![]),
        LogEvent::GithubConnected => (Info, "github.connect.verified", vec![]),
        LogEvent::GithubConnectRefused(reason) => (
            Info,
            "github.connect.refused",
            vec![("reason", json!(reason))],
        ),
        LogEvent::AccountAddStarted => (Info, "account.add.started", vec![]),
        LogEvent::AccountAdded => (Info, "account.add.verified", vec![]),
        LogEvent::AccountRemoved => (Info, "account.removed", vec![]),
        LogEvent::AccountAddRefused(refused) => (
            Info,
            "account.add.refused",
            vec![("reason", json!(refused.label()))],
        ),
        LogEvent::GithubVerifyRefused(reason) => (
            Info,
            "github.verify_refused",
            vec![("reason", json!(reason))],
        ),
        LogEvent::GithubLinkPublished => (Info, "github.link.published", vec![]),
        LogEvent::GithubLinkRefused(reason) => {
            (Info, "github.link.refused", vec![("reason", json!(reason))])
        }
        LogEvent::ScanFinished(status) => (
            Info,
            "scan.finished",
            vec![("status", json!(status.as_str()))],
        ),
        LogEvent::ScanAccountChecked(outcome) => (
            Info,
            "scan.account.checked",
            vec![("outcome", json!(outcome.as_str()))],
        ),
        LogEvent::ScanRepoRead(account_check) => (
            Info,
            "scan.repo.read",
            vec![("account_check", json!(account_check.as_str()))],
        ),
        LogEvent::ReposSwept(counts) => (
            Info,
            "repos.swept",
            vec![
                ("suggestions_deleted", json!(counts.suggestions_deleted)),
                ("imports_deleted", json!(counts.imports_deleted)),
                ("choices_deleted", json!(counts.choices_deleted)),
                ("scan_rows_deleted", json!(counts.scan_rows_deleted)),
                ("plans_deleted", json!(counts.plans_deleted)),
                ("renamed", json!(counts.renamed)),
            ],
        ),
        LogEvent::SweepGithubFailed(label) => (
            Warn,
            "repos.sweep.failed",
            vec![("github_error", json!(label))],
        ),
        LogEvent::ScanGithubFailed(label) => (
            Warn,
            "scan.github.failed",
            vec![("github_error", json!(label))],
        ),
        LogEvent::ScanRefused(refused) => (
            Info,
            "scan.refused",
            vec![("reason", json!(scan_refusal_reason(refused)))],
        ),
        LogEvent::GithubTokenExpiring(days_left) => (
            Warn,
            "github.token.expiring",
            vec![("days_left", json!(days_left))],
        ),
        LogEvent::V1CopyNotRemoved => (
            Warn,
            "store.v1_copy.not_removed",
            vec![("fix", json!(V1_COPY_FIX))],
        ),
        LogEvent::StartupRefused(r) => (
            Error,
            "health.startup.refused",
            vec![
                ("probe", json!(r.probe.name())),
                ("reason", json!(r.detail)),
            ],
        ),
    }
}

/// The JSON line of `event` at Unix second `ts` (pure).
fn event_line(ts: u64, event: LogEvent<'_>) -> Value {
    let (level, name, fields) = describe(event);
    let mut line = Map::new();
    line.insert("ts".into(), json!(ts));
    line.insert("level".into(), json!(level.as_str()));
    line.insert("event".into(), json!(name));
    line.extend(
        fields
            .into_iter()
            .map(|(key, value)| (key.to_string(), value)),
    );
    Value::Object(line)
}

/// Emit one structured JSON event on stdout.
pub(crate) fn emit(event: LogEvent<'_>) {
    println!("{}", event_line(crate::limiter::unix_now(), event));
}

/// Everything the app runs on, wired but not yet trusted.
struct Wired {
    config: AppConfig,
    oauth: Arc<OAuthClientAdapter>,
    store: Arc<ReviewStore>,
    identity: Arc<IdentityLookup>,
    github_token: GithubToken,
    /// GitHub's sign-in side, wired ONLY where this deployment has a GitHub
    /// application: no application, no door (ADR-003 §1).
    github_oauth: Option<Arc<GithubIdentityOAuth>>,
    mapping: SignalPredicateMapping,
}

/// Run a future on a single-threaded runtime.
pub(crate) fn block_on(work: impl std::future::Future<Output = u8>) -> u8 {
    match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime.block_on(work),
        Err(e) => refuse(&Refusal {
            probe: Probe::Listeners,
            detail: format!("cannot start the async runtime: {e}"),
        }),
    }
}

fn refuse(r: &Refusal) -> u8 {
    emit(LogEvent::StartupRefused(r));
    EXIT_REFUSED
}

/// `serve`: wire, probe, then serve until the listeners fail.
pub(crate) async fn serve(env: &BTreeMap<String, String>) -> u8 {
    let ready = match wire(env) {
        Ok(wired) => probe(&wired).await.map(|()| wired),
        Err(r) => Err(r),
    };
    let wired = match ready {
        Ok(wired) => wired,
        Err(r) => return refuse(&r),
    };
    let listeners = bind(&wired.config).await;
    let (public, admin) = match listeners {
        Ok(pair) => pair,
        Err(r) => return refuse(&r),
    };
    // Nothing survives a restart still running (data-models `scan_runs`);
    // those scans, and any paused for GitHub's budget, resume on their own.
    let interrupted = wired.store.interrupt_running_scans().unwrap_or_default();
    let paused = wired.store.owners_with_paused_scans().unwrap_or_default();
    let token_check = (
        wired.config.github_api_base.clone(),
        wired.github_token.clone(),
    );
    let sweep_every_secs = wired.config.sweep_every_secs;
    let app = Arc::new(app(wired));
    // ADR-016 D8: the store is swept BEFORE the first page is served, and
    // before an interrupted scan can write about a repo that is gone. A
    // GitHub that is silent or slow may hold neither back: after the budget
    // the sweep goes on in the background and the app serves, the gate
    // hiding every name nobody could check.
    let start = tokio::spawn(crate::repo_sweep::sweep_and_report(app.clone()));
    let _ = tokio::time::timeout(crate::repo_sweep::START_BUDGET, start).await;
    crate::repo_sweep::sweep_every(app.clone(), Duration::from_secs(sweep_every_secs));
    for owner_did in interrupted {
        crate::scan::resume_on_its_own(app.clone(), owner_did, true);
    }
    for owner_did in paused {
        crate::scan::resume_on_its_own(app.clone(), owner_did, false);
    }
    tokio::spawn(daily_signals(app.clone(), token_check));
    emit(LogEvent::AppReady);
    match http::serve(public, admin, app).await {
        Ok(()) => 0,
        Err(e) => refuse(&Refusal {
            probe: Probe::Listeners,
            detail: format!("a listener failed: {e}"),
        }),
    }
}

/// `probe`: wire and probe the real configuration, then exit.
pub(crate) async fn probe_only(env: &BTreeMap<String, String>) -> u8 {
    let outcome = match wire(env) {
        Ok(wired) => probe(&wired).await,
        Err(r) => Err(r),
    };
    match outcome {
        Ok(()) => {
            emit(LogEvent::ProbePassed);
            0
        }
        Err(r) => refuse(&r),
    }
}

/// `probe --self-test`: a throwaway client key and data key, an in-memory
/// store, no network. Proves the image can sign, seal and isolate owners.
pub(crate) fn self_test() -> u8 {
    let offline = Upstreams {
        plc_url: "https://self-test.invalid",
        handle_resolver_url: "https://self-test.invalid",
        policy: ports::net_policy::TransportPolicy::HttpsPublicOnly,
    };
    let checked = ReviewStore::open_in_memory(DataKey::generate())
        .map_err(|e| refusal(Probe::ReviewStore)(e.to_string()))
        .and_then(|store| {
            let store = Arc::new(store);
            let oauth = OAuthClientAdapter::new(
                ClientKey::generate("self-test"),
                "https://self-test.invalid",
                DEFAULT_OAUTH_SCOPES,
                offline,
                store.clone(),
            )
            .map_err(|e| refusal(Probe::OAuthClient)(e.to_string()))?;
            arm(Probe::OAuthClient, oauth.probe())?;
            arm(Probe::ReviewStore, store.probe())
        });
    match checked {
        Ok(()) => {
            emit(LogEvent::ProbePassed);
            0
        }
        Err(r) => refuse(&r),
    }
}

/// `gen-client-jwk`: print a fresh private client JWK.
pub(crate) fn gen_client_jwk() -> u8 {
    let issued = crate::limiter::unix_now();
    println!(
        "{}",
        ClientKey::generate(&format!("openlore-review-{issued}")).to_private_json()
    );
    0
}

/// Build every adapter from the environment and the secrets directory.
fn wire(env: &BTreeMap<String, String>) -> Result<Wired, Refusal> {
    let config = parse_config(env, BuildProfile::of_this_build())
        .map_err(|e| refusal(Probe::Config)(e.to_string()))?;
    crate::limiter::set_clock_skew(config.clock_skew_secs);
    let mapping = load_mapping(EMBEDDED_MAPPING_YAML)
        .map_err(|e| refusal(Probe::Config)(format!("signal mapping: {e}")))?;
    let secrets = parse_secrets(read_secrets(&config.secrets_dir))
        .map_err(|e| refusal(Probe::Secrets)(e.to_string()))?;
    let key = ClientKey::parse(&secrets.client_jwk)
        .map_err(|e| refusal(Probe::OAuthClient)(e.to_string()))?;
    let previous = read_secret(&config.secrets_dir, "data-key-previous")
        .map(|text| parse_data_key("data-key-previous", &text))
        .transpose()
        .map_err(|e| refusal(Probe::Secrets)(e.to_string()))?;
    let caps = DuckDbCaps {
        memory_limit_mb: Some(config.db_memory_limit_mb),
        threads: Some(config.db_threads),
    };
    let faults = config
        .test_fault
        .map_or_else(StoreFaults::none, store_faults);
    let store = ReviewStore::open_capped_with_faults(
        &config.review_db,
        data_key(secrets.data_key)?,
        caps,
        faults,
    )
    .map(Arc::new)
    .map_err(|e| refusal(Probe::ReviewStore)(e.to_string()))?;
    if let Some(previous) = previous {
        let rows = store
            .rekey(&data_key(previous)?)
            .map_err(|e| refusal(Probe::ReviewStore)(format!("data-key rotation: {e}")))?;
        emit(LogEvent::SecretsRekeyed(rows));
    }
    let upstreams = Upstreams {
        plc_url: &config.plc_url,
        handle_resolver_url: &config.handle_resolver_url,
        policy: config.atproto_address_policy,
    };
    let secret_store: Arc<dyn SecretStorePort> = store.clone();
    let oauth = OAuthClientAdapter::new(
        key,
        &config.origin,
        &config.oauth_scopes,
        upstreams,
        secret_store,
    )
    .map(Arc::new)
    .map_err(|e| refusal(Probe::OAuthClient)(e.to_string()))?;
    let identity = Arc::new(IdentityLookup::guarded_for_sign_in(
        &config.handle_resolver_url,
        &config.plc_url,
        config.atproto_address_policy,
    ));
    let github_oauth = github_sign_in_side(&config, secrets.github_oauth_client_secret)?;
    Ok(Wired {
        config,
        oauth,
        store,
        identity,
        github_token: secrets.github_token,
        github_oauth,
        mapping,
    })
}

/// The store faults a development build's test fault names (DWD-RRA-16):
/// each name asks the store for exactly one of them (pure, total).
#[cfg(debug_assertions)]
fn store_faults(fault: TestFault) -> StoreFaults {
    match fault {
        TestFault::MigrateBeforeCommit => StoreFaults {
            migration: Some(MigrationFault::StopBeforeCommit),
            ..StoreFaults::none()
        },
        TestFault::RefuseMarkRepoRead => StoreFaults {
            scan_write: Some(ScanWriteFault::RefuseMarkRepoRead),
            ..StoreFaults::none()
        },
        TestFault::RefuseMarkRepoReadAfterFirst => StoreFaults {
            scan_write: Some(ScanWriteFault::RefuseMarkRepoReadAfterFirst),
            ..StoreFaults::none()
        },
        TestFault::GateHoldsNothing => StoreFaults::none(),
        TestFault::RefuseRecordAccountChecks => StoreFaults {
            scan_write: Some(ScanWriteFault::RefuseRecordAccountChecks),
            ..StoreFaults::none()
        },
    }
}

/// A release build holds no test fault (the type has no values).
#[cfg(not(debug_assertions))]
fn store_faults(fault: TestFault) -> StoreFaults {
    match fault {}
}

/// The store opened at v2 and passed its probe: its v1 copies go (ADR-088,
/// user decision 2026-10-19: delete after upgrade). One that cannot be
/// deleted does not stop the app (the store is already upgraded and
/// probed): a startup warning is logged and every later start, `probe`
/// included, tries again (re-review N4). `None` when nothing is left.
fn discard_v1_backups(store: &ReviewStore, review_db: &Path) -> Option<LogEvent<'static>> {
    store
        .discard_v1_backups(review_db)
        .err()
        .map(|_| LogEvent::V1CopyNotRemoved)
}

/// Every hard arm; the first refusal wins. The v1 copies are discarded
/// only here, after the store opened at v2 (its migration committed) and
/// passed its probe, on `serve` and `probe` alike.
async fn probe(wired: &Wired) -> Result<(), Refusal> {
    arm(Probe::OAuthClient, wired.oauth.probe())?;
    arm(Probe::ReviewStore, wired.store.probe())?;
    if let Some(warning) = discard_v1_backups(&wired.store, &wired.config.review_db) {
        emit(warning);
    }
    github_token_arm(&wired.config.github_api_base, &wired.github_token).await
}

/// Once a day at 00:05 UTC: yesterday's anonymous counters as one
/// `kpi.rollup` line, and the server GitHub token's expiry re-checked so
/// `github.token.expiring` (alarm A-8, 14 days ahead) fires daily, not only
/// at startup.
async fn daily_signals(app: Arc<App>, (api_base, token): (String, GithubToken)) {
    loop {
        let now = crate::limiter::unix_now_secs();
        let wait = u64::try_from(seconds_until_next_rollup(now)).unwrap_or(1);
        tokio::time::sleep(Duration::from_secs(wait)).await;
        let at = crate::limiter::unix_now_secs();
        let day = rollup_day(at);
        if let Ok(rows) = app.kpi.counters_between(&day, &day) {
            emit(LogEvent::KpiRollup {
                counters: sum_counters(&rows),
                day,
            });
        }
        let _ = github_token_arm(&api_base, &token).await;
    }
}

fn arm(probe: Probe, outcome: ProbeOutcome) -> Result<(), Refusal> {
    match outcome {
        ProbeOutcome::Ok => Ok(()),
        ProbeOutcome::Refused { detail, .. } => Err(Refusal { probe, detail }),
    }
}

/// The server GitHub token must still be accepted (an expired or revoked
/// PAT would fail every scan). Unreachable GitHub is not a refusal: scans
/// report it to the user and retry.
async fn github_token_arm(api_base: &str, token: &GithubToken) -> Result<(), Refusal> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(5))
        .user_agent("openlore-review-app")
        .build()
        .map_err(|e| refusal(Probe::GithubToken)(e.to_string()))?;
    let response = client
        .get(format!("{api_base}/rate_limit"))
        .bearer_auth(token.expose())
        .send()
        .await;
    match response {
        Ok(r) if r.status() == reqwest::StatusCode::UNAUTHORIZED => Err(Refusal {
            probe: Probe::GithubToken,
            detail: "GitHub rejected the server token (HTTP 401): renew the PAT".into(),
        }),
        Ok(r) => {
            warn_if_token_expiring(r.headers());
            Ok(())
        }
        Err(_) => Ok(()),
    }
}

/// GitHub's sign-in side, wired from the application this deployment is
/// (ADR-003 §1). The id and the secret are one credential in two places, so
/// they are paired HERE and nowhere else:
///
/// * no client id — this deployment offers no GitHub door, and the secret
///   file, present or not, configures nothing: it serves without it;
/// * a client id and no secret — startup is REFUSED: the door is configured
///   but every approval behind it would fail at the exchange, which is a
///   configuration defect, not a thing to discover in production.
fn github_sign_in_side(
    config: &AppConfig,
    client_secret: Option<GithubToken>,
) -> Result<Option<Arc<GithubIdentityOAuth>>, Refusal> {
    match (&config.github_oauth_client_id, client_secret) {
        (None, _) => Ok(None),
        (Some(_), None) => Err(refusal(Probe::Secrets)(format!(
            "{GITHUB_OAUTH_CLIENT_SECRET_FILE} is not set, but a GitHub application is \
             configured: write the application's client secret to that file in the secrets \
             directory, or unset GITHUB_OAUTH_CLIENT_ID to serve without the GitHub door"
        ))),
        (Some(client_id), Some(secret)) => Ok(Some(Arc::new(GithubIdentityOAuth::new(
            config.github_oauth_base.as_str(),
            config.github_api_base.as_str(),
            client_id.as_str(),
            secret.expose(),
        )))),
    }
}

/// A token close to expiry still serves; the operator is warned (A-8).
fn warn_if_token_expiring(headers: &reqwest::header::HeaderMap) {
    let now = crate::limiter::unix_now_secs();
    let days_left = headers
        .get(TOKEN_EXPIRATION_HEADER)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| token_days_left(value, now))
        .filter(|days| token_expiry_needs_warning(*days));
    if let Some(days_left) = days_left {
        emit(LogEvent::GithubTokenExpiring(days_left));
    }
}

/// The store key of a configured data key.
fn data_key(material: DataKeyMaterial) -> Result<DataKey, Refusal> {
    DataKey::new(&material.kid, material.key)
        .ok_or_else(|| refusal(Probe::Secrets)("data-key: unusable key id".into()))
}

/// One optional secrets file; absent or empty is `None`.
fn read_secret(dir: &Path, name: &str) -> Option<String> {
    std::fs::read_to_string(dir.join(name))
        .ok()
        .filter(|text| !text.trim().is_empty())
}

/// Read each secrets file; an absent file is `None`.
fn read_secrets(dir: &Path) -> RawSecrets {
    let read = |name: &str| std::fs::read_to_string(dir.join(name)).ok();
    RawSecrets {
        client_jwk: read("client-jwk"),
        data_key: read("data-key"),
        github_token: read("github-token"),
        github_oauth_client_secret: read(GITHUB_OAUTH_CLIENT_SECRET_FILE),
        log_salt: read("log-salt"),
    }
}

async fn bind(
    config: &AppConfig,
) -> Result<(tokio::net::TcpListener, tokio::net::TcpListener), Refusal> {
    let bind = |addr| async move {
        tokio::net::TcpListener::bind(addr)
            .await
            .map_err(|e| refusal(Probe::Listeners)(format!("cannot listen on {addr}: {e}")))
    };
    Ok((bind(config.listen).await?, bind(config.admin_listen).await?))
}

/// The public-repo gate, holding nothing when the test fault says so.
#[cfg(debug_assertions)]
fn public_repo_gate(fault: Option<TestFault>) -> PublicRepoGate {
    match fault {
        Some(TestFault::GateHoldsNothing) => PublicRepoGate::holding_nothing(),
        _ => PublicRepoGate::default(),
    }
}

/// A release build knows no test fault: its gate is the gate.
#[cfg(not(debug_assertions))]
fn public_repo_gate(_fault: Option<TestFault>) -> PublicRepoGate {
    PublicRepoGate::default()
}

/// The app the listeners serve: the static surface, rendered once, and the
/// driven ports the pages use.
fn app(wired: Wired) -> App {
    let mode = permission_mode(&wired.config.oauth_scopes);
    let scan_limiter = scan_limiter(&wired.config);
    // ADR-016 D1/D9: the public-repo gate is its own effect shell, asked by
    // the pages and the sweep through `PublicRepoGatePort`. Same base
    // address and same token as the adapter beside it, so the web app
    // behaves exactly as before.
    let repo_gate = adapter_github_visibility::GithubVisibilityGate::connect(
        wired.config.github_api_base.as_str(),
        adapter_github_visibility::SecretToken::of(wired.github_token.expose()),
    )
    .unwrap_or_else(|err| {
        // The gate is a client over the same address the adapter beside it
        // uses: it can only fail to build if the HTTPS client itself cannot
        // be built, which the adapter would hit too.
        panic!("the public-repo gate could not be built: {err}")
    });
    let github = GithubAdapter::with_token(
        wired.config.github_api_base.as_str(),
        wired.github_token.expose(),
    );
    App {
        surface: Surface {
            landing: review_domain::views::landing_page(mode, None),
            client_metadata: wired.oauth.client_metadata().to_string(),
            jwks: wired.oauth.public_jwks().to_string(),
        },
        origin: wired.config.origin,
        permission_mode: mode,
        identity: wired.identity,
        repo_write: wired.oauth.clone(),
        repo_read: wired.oauth.clone(),
        repo_listing: Arc::new(AtProtoIngestAdapter::guarded_for_page_loads(
            "",
            wired.config.atproto_address_policy,
        )),
        index_query: wired
            .config
            .indexer_url
            .map(|url| Arc::new(HttpIndexQueryAdapter::for_url(url)) as Arc<dyn IndexQueryPort>),
        oauth: wired.oauth,
        sessions: wired.store.clone(),
        github: Arc::new(github),
        repo_gate: Arc::new(repo_gate),
        github_oauth: wired
            .github_oauth
            .map(|oauth| oauth as Arc<dyn GithubIdentityOAuthPort>),
        github_auth: wired.store.clone(),
        links: wired.store.clone(),
        accounts_write: wired.store.clone(),
        account_status: wired.store.clone(),
        scope_removal: wired.store.clone(),
        scope_moves: wired.store.clone(),
        listing_note: wired.store.clone(),
        scans: wired.store.clone(),
        scan_plans: wired.store.clone(),
        review_read: wired.store.clone(),
        choices_read: wired.store.clone(),
        choices_write: wired.store.clone(),
        imports_read: wired.store.clone(),
        imports_write: wired.store.clone(),
        plans: wired.store.clone(),
        forget: wired.store.clone(),
        repo_sweep: wired.store.clone(),
        kpi: wired.store.clone(),
        review_write: wired.store,
        mapping: wired.mapping,
        verify_attempts: VerifyAttempts::default(),
        share_allowance: ShareAllowance::default(),
        scan_limiter,
        scope_locks: ScopeLocks::default(),
        page_reads: PageReads::default(),
        public_repos: public_repo_gate(wired.config.test_fault),
        public_scans: PublicRepoScans::default(),
    }
}

/// ADR-088 §10: save, import, add or remove an account, remove an import
/// and the BR-RRA-5 move of one DID run one at a time, so the pure limit
/// check and its write never interleave with another tab's change. The app
/// is one container (ADR-075), so an in-process lock per DID suffices;
/// other DIDs never wait.
#[derive(Default)]
pub(crate) struct ScopeLocks {
    by_owner: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
}

/// Held while one scope change of a DID checks and writes its store rows.
/// No GitHub request is made while it is held (review R2): a change reads
/// GitHub first, then holds the scope to re-check and write.
pub(crate) type ScopeGuard = tokio::sync::OwnedMutexGuard<()>;

/// How long a scope change waits for another change of the same DID before
/// it is refused, nothing changed (review R2).
pub(crate) const SCOPE_WAIT: Duration = Duration::from_secs(10);

/// The DID's scope stayed held by another change past the wait.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ScopeBusy;

impl ScopeLocks {
    /// Wait at most `wait` for `owner_did`'s scope to be free and hold it,
    /// else [`ScopeBusy`]. A DID's entry is dropped once nobody holds or
    /// waits for it.
    pub(crate) async fn hold_within(
        &self,
        owner_did: &str,
        wait: Duration,
    ) -> Result<ScopeGuard, ScopeBusy> {
        let lock = {
            let mut by_owner = self.by_owner.lock().unwrap_or_else(PoisonError::into_inner);
            by_owner.retain(|_, lock| Arc::strong_count(lock) > 1);
            Arc::clone(by_owner.entry(owner_did.to_string()).or_default())
        };
        tokio::time::timeout(wait, lock.lock_owned())
            .await
            .map_err(|_| ScopeBusy)
    }

    /// [`Self::hold_within`] the app's [`SCOPE_WAIT`].
    pub(crate) async fn hold(&self, owner_did: &str) -> Result<ScopeGuard, ScopeBusy> {
        self.hold_within(owner_did, SCOPE_WAIT).await
    }
}

/// Each DID's page-action GitHub requests in the last hour, and everyone's
/// together (in memory; resets on restart, like
/// [`crate::routes::github::VerifyAttempts`]).
#[derive(Default)]
pub(crate) struct PageReads(Mutex<PageRequestTimes>);

#[derive(Default)]
struct PageRequestTimes {
    by_owner: HashMap<String, Vec<std::time::Instant>>,
    app: Vec<std::time::Instant>,
}

/// The ages, in whole seconds at `now`, of `times`.
fn ages_at(now: std::time::Instant, times: &[std::time::Instant]) -> Vec<u64> {
    times
        .iter()
        .map(|at| now.duration_since(*at).as_secs())
        .collect()
}

impl PageReads {
    /// Admit `wanted` GitHub requests by `owner_did` against her hourly
    /// allowance and the app's ([`admit_page_requests`]); admitted requests
    /// are spent from both.
    pub(crate) fn admit(&self, owner_did: &str, wanted: usize) -> PageReadAdmission {
        let mut spent = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let PageRequestTimes { by_owner, app } = &mut *spent;
        let now = std::time::Instant::now();
        let hour = Duration::from_secs(review_domain::budget::HOUR_SECS);
        let in_hour = |at: &std::time::Instant| now.duration_since(*at) < hour;
        by_owner.retain(|_, times| {
            times.retain(in_hour);
            !times.is_empty()
        });
        app.retain(in_hour);
        let owner = by_owner.get(owner_did).map_or(&[][..], Vec::as_slice);
        let admission = admit_page_requests(&ages_at(now, owner), &ages_at(now, app), wanted);
        if admission == PageReadAdmission::Admitted {
            by_owner
                .entry(owner_did.to_string())
                .or_default()
                .extend(std::iter::repeat_n(now, wanted));
            app.extend(std::iter::repeat_n(now, wanted));
        }
        admission
    }

    /// Give back `unused` of `owner_did`'s admitted requests that were never
    /// made (a listing admitted for its page limit took fewer pages).
    pub(crate) fn refund(&self, owner_did: &str, unused: usize) {
        let mut spent = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let PageRequestTimes { by_owner, app } = &mut *spent;
        if let Some(times) = by_owner.get_mut(owner_did) {
            let given_back = unused.min(times.len());
            times.truncate(times.len() - given_back);
            app.truncate(app.len().saturating_sub(given_back));
        }
    }
}

/// The scan limiter, admitting as many concurrent scans as the config allows.
fn scan_limiter(config: &AppConfig) -> ScanLimiter {
    ScanLimiter::new(config.scan_concurrency)
}

#[cfg(test)]
mod tests {
    use super::*;
    use review_domain::budget::ScanAdmission;

    /// The limiter the app is wired with, from this environment.
    fn wired_limiter(scan_concurrency: Option<&str>) -> ScanLimiter {
        let mut env =
            BTreeMap::from([("APP_ORIGIN".to_string(), "https://app.example".to_string())]);
        if let Some(value) = scan_concurrency {
            env.insert(
                "OPENLORE_REVIEW_SCAN_CONCURRENCY".to_string(),
                value.to_string(),
            );
        }
        let config = parse_config(&env, BuildProfile::Release).expect("a valid config");
        scan_limiter(&config)
    }

    #[test]
    fn the_configured_scan_concurrency_reaches_the_limiter() {
        let one = wired_limiter(Some("1"));
        assert_eq!(one.admit("did:plc:first"), ScanAdmission::Admitted);
        assert_eq!(one.admit("did:plc:second"), ScanAdmission::AppBusy);
        one.release("did:plc:first");
        assert_eq!(one.admit("did:plc:second"), ScanAdmission::Admitted);

        let default = wired_limiter(None);
        assert_eq!(default.admit("did:plc:first"), ScanAdmission::Admitted);
        assert_eq!(default.admit("did:plc:second"), ScanAdmission::Admitted);
        assert_eq!(default.admit("did:plc:third"), ScanAdmission::AppBusy);
    }

    #[test]
    fn a_refused_scan_logs_its_reason_and_nothing_else() {
        for (refused, reason) in [
            (ScanRefused::AlreadyScanning, "already_scanning"),
            (ScanRefused::DailyLimitReached, "daily_limit"),
            (ScanRefused::AppBusy, "busy"),
        ] {
            let line = event_line(7, LogEvent::ScanRefused(refused));
            assert_eq!(
                line,
                json!({"ts": 7, "level": "info", "event": "scan.refused", "reason": reason})
            );
            assert!(counters_of(&LogEvent::ScanRefused(refused)).is_empty());
        }
    }

    /// ADR-088 §10: a DID's second scope change waits for the first; another
    /// DID's change does not, and the first DID is free again once released.
    #[tokio::test]
    async fn a_scope_change_waits_only_for_the_same_did() {
        let locks = ScopeLocks::default();
        let wait = Duration::from_millis(50);
        let first = locks.hold("did:plc:first").await;
        assert!(tokio::time::timeout(wait, locks.hold("did:plc:first"))
            .await
            .is_err());
        assert!(tokio::time::timeout(wait, locks.hold("did:plc:second"))
            .await
            .is_ok());
        drop(first);
        assert!(tokio::time::timeout(wait, locks.hold("did:plc:first"))
            .await
            .is_ok());
    }

    /// U-RRA-D5: a decline is counted with KPI-RRA-1's counters of its
    /// origin, in the decline's own tally.
    #[test]
    fn a_decline_carries_the_kpi_rra_1_counters_of_its_origin() {
        for origin in [
            ActedOrigin::Default,
            ActedOrigin::Imported,
            ActedOrigin::Outside(OutsideDefault::OwnedChoice),
            ActedOrigin::Outside(OutsideDefault::OtherAccount),
        ] {
            assert_eq!(
                counters_of(&LogEvent::SuggestionDeclined { origin }),
                decline_events(origin),
                "{origin:?}"
            );
        }
    }

    /// Review R2: a scope change waits for another of the same DID at most
    /// its bound, then is refused; once the scope is free it is held, and
    /// another DID never waits.
    #[tokio::test]
    async fn a_scope_change_waits_for_another_only_within_its_bound() {
        let locks = ScopeLocks::default();
        let held = locks
            .hold("did:plc:priya")
            .await
            .expect("a free scope is held");
        let short = Duration::from_millis(50);

        assert_eq!(
            locks.hold_within("did:plc:priya", short).await.err(),
            Some(ScopeBusy),
            "a held scope refuses after the wait"
        );
        assert!(
            locks.hold_within("did:plc:dmitri", short).await.is_ok(),
            "another DID's scope is its own"
        );
        drop(held);
        assert!(locks.hold_within("did:plc:priya", short).await.is_ok());
    }

    /// Re-review N4: a v1 copy that cannot be deleted does not stop the
    /// start: a warning naming the fix (never the path) is logged, and a
    /// later start deletes the copy once it can.
    #[test]
    fn a_v1_copy_that_cannot_be_deleted_warns_and_a_later_start_deletes_it() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let review_db = dir.path().join("review-app.duckdb");
        let store = ReviewStore::open(&review_db, DataKey::generate()).expect("a v2 store");
        let stuck = dir.path().join("review-app.v1.1700000000.bak");
        std::fs::create_dir(&stuck).expect("a copy that will not go");

        let warning = discard_v1_backups(&store, &review_db).expect("a warning");
        let line = event_line(7, warning);
        assert_eq!(line["level"], "warn");
        assert_eq!(line["event"], "store.v1_copy.not_removed");
        assert!(!line.to_string().contains(&*dir.path().to_string_lossy()));

        std::fs::remove_dir(&stuck).expect("cleared");
        std::fs::write(&stuck, b"v1").expect("a deletable copy");
        assert!(discard_v1_backups(&store, &review_db).is_none());
        assert!(!stuck.exists(), "the later start deleted it");
    }

    /// Re-review N2: every DID's page requests share the app's hourly
    /// share; once spent, a DID with allowance left is refused too, and a
    /// refund gives back only what that DID spent.
    #[test]
    fn page_requests_of_every_did_share_the_apps_hourly_share() {
        use review_domain::budget::{APP_PAGE_READS_PER_HOUR, PAGE_READS_PER_HOUR};
        let reads = PageReads::default();
        let owners = APP_PAGE_READS_PER_HOUR / PAGE_READS_PER_HOUR;
        for n in 0..owners {
            assert_eq!(
                reads.admit(&format!("did:plc:owner{n}"), PAGE_READS_PER_HOUR),
                PageReadAdmission::Admitted
            );
        }
        let late = "did:plc:late";
        assert_eq!(reads.admit(late, 1), PageReadAdmission::AppAllowanceSpent);
        reads.refund(late, 5);
        assert_eq!(reads.admit(late, 1), PageReadAdmission::AppAllowanceSpent);
        reads.refund("did:plc:owner0", 3);
        assert_eq!(reads.admit(late, 3), PageReadAdmission::Admitted);
        assert_eq!(reads.admit(late, 1), PageReadAdmission::AppAllowanceSpent);
        assert_eq!(
            reads.admit("did:plc:owner1", 1),
            PageReadAdmission::OwnerAllowanceSpent
        );
    }

    /// Review R3: admitted page requests are spent against the DID's hourly
    /// allowance; a refusal spends nothing; another DID has its own.
    #[test]
    fn page_requests_are_spent_only_when_admitted() {
        let reads = PageReads::default();
        let allowance = review_domain::budget::PAGE_READS_PER_HOUR;
        let priya = "did:plc:priya";
        assert_eq!(
            reads.admit(priya, allowance - 1),
            PageReadAdmission::Admitted
        );
        assert_eq!(
            reads.admit(priya, 2),
            PageReadAdmission::OwnerAllowanceSpent
        );
        assert_eq!(reads.admit(priya, 1), PageReadAdmission::Admitted);
        assert_eq!(
            reads.admit(priya, 1),
            PageReadAdmission::OwnerAllowanceSpent
        );
        assert_eq!(
            reads.admit("did:plc:dmitri", 1),
            PageReadAdmission::Admitted
        );
    }

    /// Mutation pin (re-review re-run): a refund gives the DID back the
    /// requests it was admitted for but never made.
    #[test]
    fn a_refund_gives_the_did_back_its_unused_requests() {
        let reads = PageReads::default();
        let allowance = review_domain::budget::PAGE_READS_PER_HOUR;
        let priya = "did:plc:priya";
        assert_eq!(reads.admit(priya, allowance), PageReadAdmission::Admitted);
        reads.refund(priya, 3);
        assert_eq!(reads.admit(priya, 3), PageReadAdmission::Admitted);
        assert_eq!(
            reads.admit(priya, 1),
            PageReadAdmission::OwnerAllowanceSpent
        );
    }

    /// Mutation pin (Phase 5): an account add's start and each scan's bio
    /// check reach the KPI counters.
    #[test]
    fn an_add_start_and_a_scans_account_checks_are_counted() {
        assert_eq!(
            counters_of(&LogEvent::AccountAddStarted),
            [KpiEvent::AccountAddStarted]
        );
        let checked = |outcome| counters_of(&LogEvent::ScanAccountChecked(outcome));
        assert_eq!(checked(AccountCheckOutcome::Passed), Vec::<KpiEvent>::new());
        assert_eq!(
            checked(AccountCheckOutcome::Failed),
            [KpiEvent::ScanAccountFailed]
        );
        assert_eq!(
            checked(AccountCheckOutcome::NotReached),
            [KpiEvent::ScanAccountUnfinished]
        );
    }

    /// Mutation pin (Phase 5): a DID's lock is dropped once nobody holds
    /// or waits for it, so the map does not grow with every DID seen.
    #[tokio::test]
    async fn a_free_scope_lock_is_dropped() {
        let locks = ScopeLocks::default();
        drop(locks.hold("did:plc:first").await);
        let held = locks.hold("did:plc:second").await;
        let owners: Vec<String> = locks
            .by_owner
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .keys()
            .cloned()
            .collect();
        assert_eq!(owners, ["did:plc:second"]);
        drop(held);
    }
}
