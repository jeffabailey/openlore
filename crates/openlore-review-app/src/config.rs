//! The app's configuration contract (DWD-7): environment names and secrets
//! files. Parsing is PURE and TOTAL — every environment maps to a config or
//! a named error; reading the environment and the secrets directory is the
//! wiring's job.

use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::ops::RangeInclusive;
use std::path::PathBuf;

use ports::duckdb_caps::DuckDbCap;
use ports::net_policy::TransportPolicy as AddressPolicy;
use review_domain::budget::DEFAULT_CONCURRENT_SCANS;

/// The granular scope set (ADR-073 / SPIKE-3): claim and post creation only.
pub(crate) const DEFAULT_OAUTH_SCOPES: &str =
    "atproto repo:org.openlore.claim?action=create repo:app.bsky.feed.post?action=create";

/// DuckDB's memory limit for the private store, in MiB (B11).
pub(crate) const DB_MEMORY_LIMIT_MB_VAR: &str = "REVIEW_DB_MEMORY_LIMIT_MB";
/// DuckDB's worker threads for the private store (B11).
pub(crate) const DB_THREADS_VAR: &str = "REVIEW_DB_THREADS";
/// The admissible ranges, as literals: the property tests' oracle for the
/// shared [`DuckDbCap::range`].
#[cfg(test)]
const DB_MEMORY_LIMIT_MB_RANGE: RangeInclusive<u64> = 16..=1024;
#[cfg(test)]
const DB_THREADS_RANGE: RangeInclusive<u64> = 1..=4;
/// Scans the app runs at once (fix-go-live-runbook-gaps S6): the memory
/// gate's fail path lowers it to 1.
pub(crate) const SCAN_CONCURRENCY_VAR: &str = "OPENLORE_REVIEW_SCAN_CONCURRENCY";

/// The test seam that runs a development build's clock ahead, in seconds.
pub(crate) const CLOCK_SKEW_VAR: &str = "REVIEW_APP_CLOCK_SKEW_SECS";

/// The test seam that makes a development build hold a named fault
/// (DWD-RRA-16) — a start cut off at a migration point, or a scan write the
/// store refuses; a release build refuses to start with it set.
pub(crate) const TEST_FAULT_VAR: &str = "REVIEW_APP_TEST_FAULT";

/// Env var shortening the repo sweep's 15 minutes (ADR-016 D8), so a
/// scenario can watch a periodic sweep without waiting a quarter of an hour.
/// A test seam: a release build refuses it, like every other one.
pub(crate) const TEST_SWEEP_SECS_VAR: &str = "REVIEW_APP_TEST_SWEEP_SECS";

/// How long the app waits between repo sweeps (ADR-016 D8).
pub(crate) const SWEEP_EVERY_SECS: u64 = 15 * 60;

/// A fault a development build can be asked to hold.
#[cfg(debug_assertions)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TestFault {
    /// The v1 → v2 store update stops just before COMMIT; the start fails.
    MigrateBeforeCommit,
    /// The store refuses to mark a planned repo read, every time a scan asks
    /// it to; every other read and write behaves normally.
    RefuseMarkRepoRead,
    /// The store admits the first repo a run marks read and refuses every
    /// later one of that run, so the run saves one read and then ends
    /// interrupted; every other read and write behaves normally.
    RefuseMarkRepoReadAfterFirst,
    /// The store refuses to record a run's account checks, every time a scan
    /// asks it to; every other read and write behaves normally.
    RefuseRecordAccountChecks,
    /// The public-repo gate holds no answer, as if every one were already 5
    /// minutes old: it can only make the gate ask more, never show more.
    GateHoldsNothing,
}

/// In a release build the type has no values: a release binary cannot hold
/// a fault (and refuses to start with the seam set at all).
#[cfg(not(debug_assertions))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TestFault {}

/// How far ahead the clock seam may run: up to 60 days, past ADR-073's
/// 30-day server-side session expiry (U-38).
const CLOCK_SKEW_RANGE: RangeInclusive<u64> = 0..=60 * 24 * 3600;
const SCAN_CONCURRENCY_RANGE: RangeInclusive<u64> = 1..=4;
/// The production sizes (architecture-design §3): 48 MiB, one thread.
const DEFAULT_DB_MEMORY_LIMIT_MB: u64 = 48;
const DEFAULT_DB_THREADS: u64 = 1;

/// Which kind of binary is running. Only a development build may accept
/// plain-HTTP loopback origins and upstreams (the test seam).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BuildProfile {
    Release,
    Development,
}

impl BuildProfile {
    pub(crate) fn of_this_build() -> Self {
        if cfg!(debug_assertions) {
            Self::Development
        } else {
            Self::Release
        }
    }
}

/// Which URLs the app accepts for itself and its upstreams.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TransportPolicy {
    HttpsOnly,
    HttpsOrLoopbackHttp,
}

/// A configuration the app refuses to start with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ConfigError {
    Missing(&'static str),
    Invalid {
        name: &'static str,
        reason: &'static str,
    },
    /// A number outside its range (or not a number), with the value given.
    OutOfRange {
        name: &'static str,
        value: String,
        range: RangeInclusive<u64>,
    },
    /// `REVIEW_APP_ALLOW_LOOPBACK_HTTP` in a release build.
    LoopbackHttpInRelease,
    /// `REVIEW_APP_CLOCK_SKEW_SECS` in a release build.
    ClockSkewInRelease,
    /// `REVIEW_APP_TEST_FAULT` in a release build.
    TestFaultInRelease,
    /// `REVIEW_APP_TEST_SWEEP_SECS` in a release build.
    SweepSecsInRelease,
}

impl std::fmt::Display for ConfigError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Missing(name) => write!(f, "{name} is not set"),
            Self::Invalid { name, reason } => write!(f, "{name} is invalid: {reason}"),
            Self::OutOfRange { name, value, range } => write!(
                f,
                "{name} is invalid: {value:?} must be a whole number from {} to {}",
                range.start(),
                range.end()
            ),
            Self::LoopbackHttpInRelease => write!(
                f,
                "REVIEW_APP_ALLOW_LOOPBACK_HTTP is a test seam; a release build refuses it"
            ),
            Self::ClockSkewInRelease => write!(
                f,
                "{CLOCK_SKEW_VAR} is a test seam; a release build refuses it"
            ),
            Self::TestFaultInRelease => write!(
                f,
                "{TEST_FAULT_VAR} is a test seam; a release build refuses it"
            ),
            Self::SweepSecsInRelease => write!(
                f,
                "{TEST_SWEEP_SECS_VAR} is a test seam; a release build refuses it"
            ),
        }
    }
}

/// Env var naming GitHub's sign-in side; the test seam of the scenarios
/// that drive an authorize screen (ADR-003 §1).
pub(crate) const GITHUB_OAUTH_BASE_VAR: &str = "OPENLORE_GITHUB_OAUTH_BASE";

/// Env var naming the GitHub application this deployment is.
pub(crate) const GITHUB_OAUTH_CLIENT_ID_VAR: &str = "GITHUB_OAUTH_CLIENT_ID";

/// The secrets file holding that application's client secret.
pub(crate) const GITHUB_OAUTH_CLIENT_SECRET_FILE: &str = "github-oauth-client-secret";

/// The validated environment configuration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AppConfig {
    /// The public origin, without a trailing slash (`https://app.…`).
    pub(crate) origin: String,
    pub(crate) listen: SocketAddr,
    /// The operator listener; always loopback.
    pub(crate) admin_listen: SocketAddr,
    pub(crate) review_db: PathBuf,
    /// DuckDB `memory_limit` for the private store, in MiB (B11).
    pub(crate) db_memory_limit_mb: u64,
    /// DuckDB `threads` for the private store (B11).
    pub(crate) db_threads: u64,
    /// Scans that may run at once (`OPENLORE_REVIEW_SCAN_CONCURRENCY`).
    pub(crate) scan_concurrency: usize,
    /// Seconds a development build's clock runs ahead (the expiry test
    /// seam); always 0 in a release build.
    pub(crate) clock_skew_secs: u64,
    /// The fault a development build stops at; always `None` in a release
    /// build.
    pub(crate) test_fault: Option<TestFault>,
    /// Seconds between repo sweeps (ADR-016 D8): a quarter of an hour, or
    /// what the test seam says in a development build.
    pub(crate) sweep_every_secs: u64,
    pub(crate) secrets_dir: PathBuf,
    pub(crate) oauth_scopes: String,
    pub(crate) github_api_base: String,
    /// GitHub's own SIGN-IN side (ADR-003 §1), which is not the API base:
    /// `github.com/login/oauth/*` in production.
    pub(crate) github_oauth_base: String,
    /// The application GitHub knows this deployment as, when one is
    /// configured. Absent means this deployment offers no GitHub sign-in
    /// door at all; its secret is the `github-oauth-client-secret` file.
    pub(crate) github_oauth_client_id: Option<String>,
    /// PLC directory base for sign-in's DID lookups.
    pub(crate) plc_url: String,
    /// `resolveHandle` base for sign-in's handle lookups.
    pub(crate) handle_resolver_url: String,
    /// Optional read-only network indexer XRPC base URL (ADR-009).
    pub(crate) indexer_url: Option<String>,
    /// The SSRF guard on reads of a signed-in owner's own PDS, whose URL
    /// comes from their DID document (F-6), and on sign-in's identity
    /// lookups: the handle resolver, the PLC directory and any `did:web`
    /// host (U-49).
    pub(crate) atproto_address_policy: AddressPolicy,
}

/// Parse the environment (pure, total).
pub(crate) fn parse_config(
    env: &BTreeMap<String, String>,
    profile: BuildProfile,
) -> Result<AppConfig, ConfigError> {
    let get = |name: &str| env.get(name).map(|v| v.trim()).filter(|v| !v.is_empty());
    let policy = match (get("REVIEW_APP_ALLOW_LOOPBACK_HTTP") == Some("1"), profile) {
        (false, _) => TransportPolicy::HttpsOnly,
        (true, BuildProfile::Development) => TransportPolicy::HttpsOrLoopbackHttp,
        (true, BuildProfile::Release) => return Err(ConfigError::LoopbackHttpInRelease),
    };
    let clock_skew_secs = match (get(CLOCK_SKEW_VAR), profile) {
        (None, _) => 0,
        (Some(_), BuildProfile::Release) => return Err(ConfigError::ClockSkewInRelease),
        (Some(value), BuildProfile::Development) => clock_skew(value)?,
    };
    let sweep_every_secs = match (get(TEST_SWEEP_SECS_VAR), profile) {
        (None, _) => SWEEP_EVERY_SECS,
        (Some(_), BuildProfile::Release) => return Err(ConfigError::SweepSecsInRelease),
        (Some(value), BuildProfile::Development) => whole_seconds(TEST_SWEEP_SECS_VAR, value)?,
    };
    let test_fault = match (get(TEST_FAULT_VAR), profile) {
        (None, _) => None,
        (Some(_), BuildProfile::Release) => return Err(ConfigError::TestFaultInRelease),
        (Some(value), BuildProfile::Development) => Some(test_fault(value)?),
    };
    if !matches!(get("LOG_FORMAT"), None | Some("json")) {
        return Err(ConfigError::Invalid {
            name: "LOG_FORMAT",
            reason: "only json is supported",
        });
    }
    let url = |name: &'static str, default: &str| {
        checked_base_url(name, get(name).unwrap_or(default), policy)
    };
    let origin = get("APP_ORIGIN").ok_or(ConfigError::Missing("APP_ORIGIN"))?;
    let admin_listen = socket_addr(
        "ADMIN_LISTEN_ADDR",
        get("ADMIN_LISTEN_ADDR").unwrap_or("127.0.0.1:8081"),
    )?;
    if !admin_listen.ip().is_loopback() {
        return Err(ConfigError::Invalid {
            name: "ADMIN_LISTEN_ADDR",
            reason: "the operator listener must be loopback",
        });
    }
    Ok(AppConfig {
        origin: checked_origin(origin, policy)?,
        listen: socket_addr("LISTEN_ADDR", get("LISTEN_ADDR").unwrap_or("0.0.0.0:8080"))?,
        admin_listen,
        review_db: PathBuf::from(get("REVIEW_DB").unwrap_or("/data/review-app.duckdb")),
        db_memory_limit_mb: db_cap(
            DB_MEMORY_LIMIT_MB_VAR,
            get(DB_MEMORY_LIMIT_MB_VAR),
            DuckDbCap::MemoryLimitMb,
            DEFAULT_DB_MEMORY_LIMIT_MB,
        )?,
        db_threads: db_cap(
            DB_THREADS_VAR,
            get(DB_THREADS_VAR),
            DuckDbCap::Threads,
            DEFAULT_DB_THREADS,
        )?,
        scan_concurrency: scan_concurrency(get(SCAN_CONCURRENCY_VAR))?,
        clock_skew_secs,
        sweep_every_secs,
        test_fault,
        secrets_dir: PathBuf::from(get("SECRETS_DIR").unwrap_or("/run/secrets")),
        oauth_scopes: get("OAUTH_SCOPES")
            .unwrap_or(DEFAULT_OAUTH_SCOPES)
            .to_string(),
        github_api_base: url("OPENLORE_GITHUB_API_BASE", "https://api.github.com")?,
        github_oauth_base: url(GITHUB_OAUTH_BASE_VAR, "https://github.com")?,
        github_oauth_client_id: get(GITHUB_OAUTH_CLIENT_ID_VAR).map(str::to_string),
        plc_url: url("REVIEW_APP_PLC_URL", "https://plc.directory")?,
        handle_resolver_url: url("REVIEW_APP_HANDLE_RESOLVER_URL", "https://bsky.social")?,
        indexer_url: get("OPENLORE_INDEXER_URL")
            .map(|raw| checked_base_url("OPENLORE_INDEXER_URL", raw, policy))
            .transpose()?,
        atproto_address_policy: atproto_address_policy(policy),
    })
}

/// The address policy for every AT Protocol host the app reads (pure): the
/// owner's PDS and sign-in's identity lookups. Production refuses private,
/// loopback and link-local addresses, not only plain HTTP; the loopback test
/// seam admits loopback HTTP and nothing else private.
fn atproto_address_policy(policy: TransportPolicy) -> AddressPolicy {
    match policy {
        TransportPolicy::HttpsOnly => AddressPolicy::HttpsPublicOnly,
        TransportPolicy::HttpsOrLoopbackHttp => AddressPolicy::HttpsOrLoopbackHttp,
    }
}

/// A DuckDB cap within its shared range, or `default` when unset (pure, total).
fn db_cap(
    name: &'static str,
    value: Option<&str>,
    cap: DuckDbCap,
    default: u64,
) -> Result<u64, ConfigError> {
    value.map_or(Ok(default), |value| {
        cap.parse(value).map_err(|refused| ConfigError::OutOfRange {
            name,
            value: value.to_string(),
            range: refused.range,
        })
    })
}

/// The scan concurrency: a whole number in 1..=4, or the budget's default
/// when unset (pure, total). Zero is refused: it would refuse every scan.
fn scan_concurrency(value: Option<&str>) -> Result<usize, ConfigError> {
    value.map_or(Ok(DEFAULT_CONCURRENT_SCANS), |value| {
        value
            .parse::<u64>()
            .ok()
            .filter(|number| SCAN_CONCURRENCY_RANGE.contains(number))
            .and_then(|number| usize::try_from(number).ok())
            .ok_or_else(|| ConfigError::OutOfRange {
                name: SCAN_CONCURRENCY_VAR,
                value: value.to_string(),
                range: SCAN_CONCURRENCY_RANGE,
            })
    })
}

/// Whole seconds a test seam names, from one second to a day.
fn whole_seconds(name: &'static str, value: &str) -> Result<u64, ConfigError> {
    const RANGE: RangeInclusive<u64> = 1..=86_400;
    value
        .parse::<u64>()
        .ok()
        .filter(|secs| RANGE.contains(secs))
        .ok_or_else(|| ConfigError::OutOfRange {
            name,
            value: value.to_string(),
            range: RANGE,
        })
}

/// The clock seam's offset: whole seconds up to 60 days (pure, total).
fn clock_skew(value: &str) -> Result<u64, ConfigError> {
    value
        .parse::<u64>()
        .ok()
        .filter(|secs| CLOCK_SKEW_RANGE.contains(secs))
        .ok_or_else(|| ConfigError::OutOfRange {
            name: CLOCK_SKEW_VAR,
            value: value.to_string(),
            range: CLOCK_SKEW_RANGE,
        })
}

/// The named fault (pure, total). Only a development binary compiles the
/// names in; a release binary knows none (check-arch
/// `review_app_test_fault_seam`).
#[cfg(debug_assertions)]
fn test_fault(value: &str) -> Result<TestFault, ConfigError> {
    match value {
        "migrate_before_commit" => Ok(TestFault::MigrateBeforeCommit),
        "refuse_mark_repo_read" => Ok(TestFault::RefuseMarkRepoRead),
        "refuse_mark_repo_read_after_first" => Ok(TestFault::RefuseMarkRepoReadAfterFirst),
        "refuse_record_account_checks" => Ok(TestFault::RefuseRecordAccountChecks),
        "gate_holds_nothing" => Ok(TestFault::GateHoldsNothing),
        _ => Err(ConfigError::Invalid {
            name: TEST_FAULT_VAR,
            reason: "not a known test fault",
        }),
    }
}

/// A release binary honours no test fault.
#[cfg(not(debug_assertions))]
fn test_fault(_value: &str) -> Result<TestFault, ConfigError> {
    Err(ConfigError::TestFaultInRelease)
}

fn socket_addr(name: &'static str, value: &str) -> Result<SocketAddr, ConfigError> {
    value.parse().map_err(|_| ConfigError::Invalid {
        name,
        reason: "not a host:port socket address",
    })
}

/// A base URL the policy admits, without a trailing slash.
fn checked_base_url(
    name: &'static str,
    value: &str,
    policy: TransportPolicy,
) -> Result<String, ConfigError> {
    let invalid = |reason| ConfigError::Invalid { name, reason };
    let parsed = url::Url::parse(value).map_err(|_| invalid("not a URL"))?;
    let loopback = matches!(
        parsed.host(),
        Some(url::Host::Ipv4(ip)) if ip.is_loopback()
    ) || matches!(parsed.host(), Some(url::Host::Ipv6(ip)) if ip.is_loopback())
        || parsed.host_str() == Some("localhost");
    match (parsed.scheme(), policy, loopback) {
        ("https", _, _) if parsed.host().is_some() => {}
        ("http", TransportPolicy::HttpsOrLoopbackHttp, true) => {}
        ("http", _, _) => return Err(invalid("must be https")),
        _ => return Err(invalid("must be an https URL")),
    }
    Ok(value.trim_end_matches('/').to_string())
}

/// The public origin: a base URL with no path, query or fragment.
fn checked_origin(value: &str, policy: TransportPolicy) -> Result<String, ConfigError> {
    let origin = checked_base_url("APP_ORIGIN", value, policy)?;
    let parsed = url::Url::parse(&origin).map_err(|_| ConfigError::Invalid {
        name: "APP_ORIGIN",
        reason: "not a URL",
    })?;
    if parsed.path() != "/" || parsed.query().is_some() || parsed.fragment().is_some() {
        return Err(ConfigError::Invalid {
            name: "APP_ORIGIN",
            reason: "must be an origin (scheme://host[:port]) with no path",
        });
    }
    Ok(origin)
}

/// The server GitHub token. Its bytes leave only as a request header.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct GithubToken(String);

impl GithubToken {
    pub(crate) fn expose(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for GithubToken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("GithubToken(<redacted>)")
    }
}

/// The secrets files as read from `SECRETS_DIR` (absent = `None`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct RawSecrets {
    pub(crate) client_jwk: Option<String>,
    pub(crate) data_key: Option<String>,
    pub(crate) github_token: Option<String>,
    /// The GitHub application's client secret (ADR-003 §1). Optional here:
    /// whether it is REQUIRED depends on the configured client id, which
    /// this pure parser does not see — `wiring::wire` pairs the two.
    pub(crate) github_oauth_client_secret: Option<String>,
    pub(crate) log_salt: Option<String>,
}

/// The validated secrets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Secrets {
    pub(crate) client_jwk: String,
    pub(crate) data_key: DataKeyMaterial,
    pub(crate) github_token: GithubToken,
    /// The GitHub application's client secret, when the file holds one.
    pub(crate) github_oauth_client_secret: Option<GithubToken>,
}

/// Validate the secrets (pure, total). Every secret is required.
pub(crate) fn parse_secrets(raw: RawSecrets) -> Result<Secrets, ConfigError> {
    let required = |value: Option<String>, name: &'static str| {
        value
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
            .ok_or(ConfigError::Missing(name))
    };
    let client_jwk = required(raw.client_jwk, "client-jwk")?;
    let data_key = required(raw.data_key, "data-key")?;
    let github_token = required(raw.github_token, "github-token")?;
    required(raw.log_salt, "log-salt")?;
    Ok(Secrets {
        client_jwk,
        data_key: parse_data_key("data-key", &data_key)?,
        github_token: GithubToken(github_token),
        github_oauth_client_secret: raw
            .github_oauth_client_secret
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
            .map(GithubToken),
    })
}

/// A data key as configured: its key id and its 32 bytes (never printed).
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct DataKeyMaterial {
    pub(crate) kid: String,
    pub(crate) key: [u8; 32],
}

impl std::fmt::Debug for DataKeyMaterial {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "DataKeyMaterial({:?}, <redacted>)", self.kid)
    }
}

const DATA_KEY_SHAPE: &str = "must be JSON {\"kid\":\"<id>\",\"key\":\"<base64 of 32 bytes>\"}";

/// Parse the `data-key` / `data-key-previous` secret (pure): the documented
/// `{"kid","key"}` JSON (infrastructure-integration §5). Anything else,
/// including the retired bare 64-hex form, refuses startup.
pub(crate) fn parse_data_key(
    name: &'static str,
    text: &str,
) -> Result<DataKeyMaterial, ConfigError> {
    let invalid = ConfigError::Invalid {
        name,
        reason: DATA_KEY_SHAPE,
    };
    let value: serde_json::Value =
        serde_json::from_str(text.trim()).map_err(|_| invalid.clone())?;
    let kid = value["kid"].as_str().filter(|kid| {
        !kid.is_empty() && kid.len() <= 32 && kid.bytes().all(|b| b.is_ascii_graphic())
    });
    let key = value["key"].as_str().and_then(|b64| {
        use base64::Engine as _;
        base64::engine::general_purpose::STANDARD
            .decode(b64.trim())
            .ok()
            .and_then(|bytes| <[u8; 32]>::try_from(bytes).ok())
    });
    match (kid, key) {
        (Some(kid), Some(key)) => Ok(DataKeyMaterial {
            kid: kid.to_string(),
            key,
        }),
        _ => Err(invalid),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    /// A debug build is a development build (loopback HTTP may be allowed).
    #[cfg(debug_assertions)]
    #[test]
    fn a_debug_build_is_a_development_build() {
        assert_eq!(BuildProfile::of_this_build(), BuildProfile::Development);
    }

    /// A release build is never a development build: loopback HTTP stays off.
    #[cfg(not(debug_assertions))]
    #[test]
    fn a_release_build_is_a_release_build() {
        assert_eq!(BuildProfile::of_this_build(), BuildProfile::Release);
    }

    const NAMES: [&str; 12] = [
        "APP_ORIGIN",
        "LISTEN_ADDR",
        "ADMIN_LISTEN_ADDR",
        "REVIEW_DB",
        "SECRETS_DIR",
        "LOG_FORMAT",
        "OAUTH_SCOPES",
        "OPENLORE_GITHUB_API_BASE",
        "REVIEW_APP_PLC_URL",
        "REVIEW_APP_HANDLE_RESOLVER_URL",
        "REVIEW_APP_ALLOW_LOOPBACK_HTTP",
        "UNRELATED",
    ];

    fn value() -> impl Strategy<Value = String> {
        prop_oneof![
            Just("1".to_string()),
            Just("json".to_string()),
            Just("https://app.example".to_string()),
            Just("http://127.0.0.1:8080".to_string()),
            Just("http://evil.example".to_string()),
            Just("127.0.0.1:9000".to_string()),
            Just("0.0.0.0:9000".to_string()),
            ".{0,24}",
        ]
    }

    fn env() -> impl Strategy<Value = BTreeMap<String, String>> {
        proptest::collection::btree_map(
            proptest::sample::select(NAMES.to_vec()).prop_map(str::to_string),
            value(),
            0..NAMES.len(),
        )
    }

    fn profile() -> impl Strategy<Value = BuildProfile> {
        prop_oneof![Just(BuildProfile::Release), Just(BuildProfile::Development)]
    }

    proptest! {
        /// Universe: every DB-cap variable x {unset, any number near or far
        /// from its range, noise}. Unset yields the production default; a set
        /// value is accepted iff it is a whole number in range (and yields
        /// that number); anything else is refused naming the variable and
        /// echoing the value.
        #[test]
        fn a_db_cap_is_accepted_exactly_within_its_range(
            cap in prop_oneof![
                Just((DB_MEMORY_LIMIT_MB_VAR, DB_MEMORY_LIMIT_MB_RANGE, DEFAULT_DB_MEMORY_LIMIT_MB)),
                Just((DB_THREADS_VAR, DB_THREADS_RANGE, DEFAULT_DB_THREADS)),
            ],
            value in proptest::option::of(prop_oneof![
                (0u64..1100).prop_map(|n| n.to_string()),
                any::<u64>().prop_map(|n| n.to_string()),
                "[a-z -]{0,8}",
            ]),
        ) {
            let (name, range, default) = cap;
            let mut env = BTreeMap::from([("APP_ORIGIN".to_string(), "https://app.example".to_string())]);
            if let Some(value) = &value {
                env.insert(name.to_string(), value.clone());
            }
            let parsed = parse_config(&env, BuildProfile::Release)
                .map(|c| if name == DB_THREADS_VAR { c.db_threads } else { c.db_memory_limit_mb });
            let trimmed = value.as_deref().map(str::trim).filter(|v| !v.is_empty());
            match trimmed {
                None => prop_assert_eq!(parsed, Ok(default)),
                Some(v) => match v.parse::<u64>().ok().filter(|n| range.contains(n)) {
                    Some(number) => prop_assert_eq!(parsed, Ok(number)),
                    None => prop_assert_eq!(
                        parsed,
                        Err(ConfigError::OutOfRange { name, value: v.to_string(), range: range.clone() })
                    ),
                },
            }
        }

        /// Universe: OPENLORE_REVIEW_SCAN_CONCURRENCY unset, blank, or any
        /// u64 written in decimal. Unset/blank yields 2; n is accepted as n
        /// exactly when 1 <= n <= 4; anything else is refused naming the
        /// variable, echoing the value and the range 1..=4.
        #[test]
        fn a_scan_concurrency_is_accepted_exactly_within_its_range(
            setting in proptest::option::of(prop_oneof![
                (0u64..10).prop_map(Some),
                any::<u64>().prop_map(Some),
                Just(None),
            ]),
        ) {
            let mut env = BTreeMap::from([("APP_ORIGIN".to_string(), "https://app.example".to_string())]);
            let text = setting.map(|number| number.map_or_else(|| "  ".to_string(), |n| n.to_string()));
            if let Some(text) = &text {
                env.insert("OPENLORE_REVIEW_SCAN_CONCURRENCY".to_string(), text.clone());
            }
            let parsed = parse_config(&env, BuildProfile::Release).map(|c| c.scan_concurrency);
            match setting.flatten() {
                None => prop_assert_eq!(parsed, Ok(2)),
                Some(n) if (1..=4).contains(&n) => prop_assert_eq!(parsed, Ok(n as usize)),
                Some(n) => prop_assert_eq!(
                    parsed,
                    Err(ConfigError::OutOfRange {
                        name: "OPENLORE_REVIEW_SCAN_CONCURRENCY",
                        value: n.to_string(),
                        range: 1..=4,
                    })
                ),
            }
        }

        /// Universe: texts holding a character that is neither a digit, a
        /// `+` nor whitespace (which the shared trim may strip at the ends).
        /// Always refused, naming the variable.
        #[test]
        fn text_with_a_non_digit_is_never_a_scan_concurrency(
            prefix in "[0-9]{0,3}",
            junk in "[^0-9+\\s]",
            suffix in "[0-9]{0,3}",
        ) {
            let text = format!("{prefix}{junk}{suffix}");
            let env = BTreeMap::from([
                ("APP_ORIGIN".to_string(), "https://app.example".to_string()),
                ("OPENLORE_REVIEW_SCAN_CONCURRENCY".to_string(), text.clone()),
            ]);
            prop_assert_eq!(
                parse_config(&env, BuildProfile::Release).map(|c| c.scan_concurrency),
                Err(ConfigError::OutOfRange {
                    name: "OPENLORE_REVIEW_SCAN_CONCURRENCY",
                    value: text,
                    range: 1..=4,
                })
            );
        }

        /// Universe: data-key texts — the documented JSON with any kid and
        /// key length, the retired 64-hex form, and noise. Exactly a printable
        /// kid with a 32-byte base64 key is accepted, with its kid.
        #[test]
        fn a_data_key_parses_only_in_its_documented_shape(
            kid in "[ -~]{0,40}", len in 0usize..48, byte in any::<u8>(), noise in ".{0,40}"
        ) {
            use base64::Engine as _;
            let key = base64::engine::general_purpose::STANDARD.encode(vec![byte; len]);
            let json = serde_json::json!({"kid": kid, "key": key}).to_string();
            let good_kid = !kid.is_empty() && kid.len() <= 32 && kid.bytes().all(|b| b.is_ascii_graphic());
            let parsed = parse_data_key("data-key", &json);
            prop_assert_eq!(parsed.is_ok(), good_kid && len == 32);
            if let Ok(material) = parsed {
                prop_assert_eq!(material.kid, kid);
                prop_assert_eq!(material.key, [byte; 32]);
            }
            let hex: String = std::iter::repeat_n(format!("{byte:02x}"), 32).collect();
            prop_assert!(parse_data_key("data-key", &hex).is_err(), "the 64-hex form is retired");
            prop_assume!(!noise.trim().starts_with('{'));
            prop_assert!(parse_data_key("data-key", &noise).is_err());
        }

        /// Totality + transport invariant over the declared universe of
        /// environments: parsing never panics, and every accepted config
        /// speaks HTTPS unless a development build opted into loopback HTTP,
        /// in which case any plain-HTTP URL is loopback.
        #[test]
        fn every_accepted_config_is_https_or_opted_in_loopback(env in env(), profile in profile()) {
            let opted_in = env.get("REVIEW_APP_ALLOW_LOOPBACK_HTTP").map(|v| v.trim()) == Some("1");
            if let Ok(config) = parse_config(&env, profile) {
                prop_assert!(config.admin_listen.ip().is_loopback());
                for url in [&config.origin, &config.github_api_base, &config.plc_url, &config.handle_resolver_url] {
                    let https = url.starts_with("https://");
                    let loopback_http = url.starts_with("http://127.") || url.starts_with("http://localhost");
                    prop_assert!(https || (opted_in && profile == BuildProfile::Development && loopback_http), "{url}");
                }
            }
        }

        /// A release build refuses the clock seam whatever else is set; a
        /// development build runs ahead by exactly the seconds given, up to
        /// 60 days.
        #[test]
        fn only_a_development_build_takes_the_clock_seam(mut env in env(), secs in 0u64..=61 * 24 * 3600) {
            prop_assume!(env.get("REVIEW_APP_ALLOW_LOOPBACK_HTTP").map(|v| v.trim()) != Some("1"));
            let unset = parse_config(&env, BuildProfile::Development).map(|c| c.clock_skew_secs);
            prop_assert!(matches!(unset, Ok(0) | Err(_)));
            env.insert(CLOCK_SKEW_VAR.into(), secs.to_string());
            prop_assert_eq!(parse_config(&env, BuildProfile::Release), Err(ConfigError::ClockSkewInRelease));
            if let Ok(dev) = parse_config(&env, BuildProfile::Development) {
                prop_assert!(CLOCK_SKEW_RANGE.contains(&secs));
                prop_assert_eq!(dev.clock_skew_secs, secs);
            } else if unset.is_ok() {
                prop_assert!(!CLOCK_SKEW_RANGE.contains(&secs));
            }
        }

        /// ADR-016 D8: the app sweeps every 15 minutes. Only a development
        /// build may be told another interval, from one second to a day, and
        /// a release build says which variable it refuses.
        #[test]
        fn only_a_development_build_takes_the_sweep_seam(
            mut env in env(),
            secs in prop_oneof![Just(0u64), Just(1), Just(86_400), Just(86_401), 0u64..=2 * 86_400],
        ) {
            env.remove(TEST_SWEEP_SECS_VAR);
            for profile in [BuildProfile::Release, BuildProfile::Development] {
                if let Ok(config) = parse_config(&env, profile) {
                    prop_assert_eq!(config.sweep_every_secs, 900);
                }
            }
            let accepted_without = parse_config(&env, BuildProfile::Development).is_ok();
            let release_accepted_without = parse_config(&env, BuildProfile::Release).is_ok();
            env.insert(TEST_SWEEP_SECS_VAR.into(), secs.to_string());
            if release_accepted_without {
                let refused = parse_config(&env, BuildProfile::Release);
                prop_assert_eq!(&refused, &Err(ConfigError::SweepSecsInRelease));
                prop_assert!(ConfigError::SweepSecsInRelease.to_string().contains(TEST_SWEEP_SECS_VAR));
            }
            if accepted_without {
                match parse_config(&env, BuildProfile::Development) {
                    Ok(config) => {
                        prop_assert!((1..=86_400).contains(&secs));
                        prop_assert_eq!(config.sweep_every_secs, secs);
                    }
                    Err(refused) => {
                        prop_assert!(!(1..=86_400).contains(&secs));
                        prop_assert!(matches!(refused, ConfigError::OutOfRange { name: TEST_SWEEP_SECS_VAR, .. }), "{:?}", refused);
                    }
                }
            }
        }

        /// A release build refuses the test-fault seam whatever its value
        /// (DWD-RRA-16); a development build stops only at a fault it
        /// names, and an unset seam stops nowhere.
        #[test]
        fn only_a_development_build_takes_the_test_fault_seam(mut env in env(), value in "[a-z_]{1,24}") {
            prop_assume!(env.get("REVIEW_APP_ALLOW_LOOPBACK_HTTP").map(|v| v.trim()) != Some("1"));
            let unset = parse_config(&env, BuildProfile::Development).map(|c| c.test_fault);
            prop_assert!(matches!(unset, Ok(None) | Err(_)));
            let known = [
                ("migrate_before_commit", TestFault::MigrateBeforeCommit),
                ("refuse_mark_repo_read", TestFault::RefuseMarkRepoRead),
                ("refuse_mark_repo_read_after_first", TestFault::RefuseMarkRepoReadAfterFirst),
                ("refuse_record_account_checks", TestFault::RefuseRecordAccountChecks),
                ("gate_holds_nothing", TestFault::GateHoldsNothing),
            ];
            let names = std::iter::once(value.as_str()).chain(known.iter().map(|(name, _)| *name));
            for named in names {
                env.insert(TEST_FAULT_VAR.into(), named.to_string());
                prop_assert_eq!(parse_config(&env, BuildProfile::Release), Err(ConfigError::TestFaultInRelease));
                if unset.is_ok() {
                    let dev = parse_config(&env, BuildProfile::Development).map(|c| c.test_fault);
                    let expected = match known.iter().find(|(name, _)| *name == named) {
                        Some((_, fault)) => Ok(Some(*fault)),
                        None => Err(ConfigError::Invalid { name: TEST_FAULT_VAR, reason: "not a known test fault" }),
                    };
                    prop_assert_eq!(dev, expected);
                }
            }
        }

        /// Every accepted config guards AT Protocol reads against private
        /// addresses; only a development build that opted into loopback HTTP
        /// admits loopback (F-6, U-49).
        #[test]
        fn every_accepted_config_guards_atproto_reads(env in env(), profile in profile()) {
            let opted_in = env.get("REVIEW_APP_ALLOW_LOOPBACK_HTTP").map(|v| v.trim()) == Some("1");
            if let Ok(config) = parse_config(&env, profile) {
                let expected = if opted_in && profile == BuildProfile::Development {
                    AddressPolicy::HttpsOrLoopbackHttp
                } else {
                    AddressPolicy::HttpsPublicOnly
                };
                prop_assert_eq!(config.atproto_address_policy, expected);
            }
        }

        /// A release build refuses the loopback test seam whatever else is set.
        #[test]
        fn a_release_build_refuses_the_loopback_seam(mut env in env()) {
            env.insert("REVIEW_APP_ALLOW_LOOPBACK_HTTP".into(), "1".into());
            prop_assert_eq!(parse_config(&env, BuildProfile::Release), Err(ConfigError::LoopbackHttpInRelease));
        }

        /// Universe: each secret present or absent. Secrets parse iff every
        /// secret is present (with a well-formed data key); otherwise the
        /// first missing one is named.
        #[test]
        fn secrets_parse_iff_all_are_present(
            jwk in any::<bool>(), key in any::<bool>(), token in any::<bool>(), salt in any::<bool>()
        ) {
            let raw = RawSecrets {
                client_jwk: jwk.then(|| "{}".to_string()),
                data_key: key.then(|| r#"{"kid":"d1","key":"AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8="}"#.to_string()),
                github_token: token.then(|| "ghp_x".to_string()),
                // Optional by itself: `wiring::github_sign_in_side` pairs
                // it with the configured client id, which this parser does
                // not see, so its absence never refuses the secrets.
                github_oauth_client_secret: None,
                log_salt: salt.then(|| "salt".to_string()),
            };
            let expected = [(jwk, "client-jwk"), (key, "data-key"), (token, "github-token"), (salt, "log-salt")]
                .into_iter()
                .find(|(present, _)| !present)
                .map(|(_, name)| ConfigError::Missing(name));
            prop_assert_eq!(parse_secrets(raw).err(), expected);
        }
    }
}
