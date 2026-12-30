//! The `review-app.duckdb` schema (ADR-074, data-models §3; v2: ADR-088;
//! v3: ADR-004) and the schema-version gate. Expand-only: an older file this
//! build knows is migrated forward once, through every step it still owes,
//! and a file written by a NEWER app is refused rather than read with a
//! stale understanding.
//!
//! Every owner table is keyed by owner_did. kpi_counters carries no owner.
//! Each DDL statement is its own literal so `xtask check-arch` can classify
//! them one by one.

/// The schema version this build reads and writes.
pub const SCHEMA_VERSION: i64 = 4;

/// The oldest version this build migrates forward (ADR-088 §1); every
/// version from here to [`SCHEMA_VERSION`] takes the steps it still owes.
pub const V1: i64 = 1;

pub(crate) const CREATE_SCHEMA_VERSION: &str =
    "CREATE TABLE IF NOT EXISTS schema_version (version BIGINT NOT NULL)";
pub(crate) const READ_SCHEMA_VERSION: &str = "SELECT max(version) FROM schema_version";
pub(crate) const RECORD_SCHEMA_VERSION: &str = "INSERT INTO schema_version (version) VALUES (?)";

const CREATE_ACCOUNTS: &str = "CREATE TABLE IF NOT EXISTS accounts (
    owner_did VARCHAR PRIMARY KEY,
    handle_last_seen VARCHAR NOT NULL,
    pds_endpoint_last_seen VARCHAR NOT NULL,
    created_at TIMESTAMPTZ NOT NULL,
    last_seen_at TIMESTAMPTZ NOT NULL)";

const CREATE_GITHUB_LINKS: &str = "CREATE TABLE IF NOT EXISTS github_links (
    owner_did VARCHAR PRIMARY KEY,
    github_user_id BIGINT NOT NULL,
    github_login VARCHAR NOT NULL,
    status VARCHAR NOT NULL CHECK (status IN ('verified', 'unverified')),
    verified_at TIMESTAMPTZ,
    last_checked_at TIMESTAMPTZ NOT NULL,
    last_verdict VARCHAR NOT NULL)";

const CREATE_SUGGESTIONS: &str = "CREATE TABLE IF NOT EXISTS suggestions (
    owner_did VARCHAR NOT NULL,
    subject VARCHAR NOT NULL,
    predicate VARCHAR NOT NULL,
    object VARCHAR NOT NULL,
    confidence_bp INTEGER NOT NULL,
    evidence VARCHAR NOT NULL,
    signals VARCHAR NOT NULL,
    source_repo VARCHAR NOT NULL,
    state VARCHAR NOT NULL CHECK (state IN ('pending', 'declined', 'published', 'retracted')),
    first_suggested_at TIMESTAMPTZ NOT NULL,
    state_changed_at TIMESTAMPTZ NOT NULL,
    published_uri VARCHAR,
    published_cid VARCHAR,
    published_object VARCHAR,
    published_confidence_bp INTEGER,
    edited BOOLEAN NOT NULL DEFAULT false,
    retraction_cid VARCHAR,
    PRIMARY KEY (owner_did, subject, predicate, object))";

const CREATE_SCAN_RUNS: &str = "CREATE TABLE IF NOT EXISTS scan_runs (
    owner_did VARCHAR NOT NULL,
    run_id VARCHAR NOT NULL,
    status VARCHAR NOT NULL CHECK (status IN
        ('running', 'completed', 'rate_limited', 'interrupted', 'ownership_failed')),
    repos_total INTEGER NOT NULL DEFAULT 0,
    repos_done INTEGER NOT NULL DEFAULT 0,
    new_count INTEGER NOT NULL DEFAULT 0,
    published_count INTEGER NOT NULL DEFAULT 0,
    declined_count INTEGER NOT NULL DEFAULT 0,
    resume_after TIMESTAMPTZ,
    started_at TIMESTAMPTZ NOT NULL,
    finished_at TIMESTAMPTZ,
    PRIMARY KEY (owner_did, run_id))";

const CREATE_PLANS: &str = "CREATE TABLE IF NOT EXISTS plans (
    owner_did VARCHAR NOT NULL,
    plan_id VARCHAR NOT NULL,
    kind VARCHAR NOT NULL CHECK (kind IN ('publish', 'retract', 'share', 'counter')),
    suggestion_key VARCHAR,
    plan VARCHAR NOT NULL,
    created_at TIMESTAMPTZ NOT NULL,
    expires_at TIMESTAMPTZ NOT NULL,
    PRIMARY KEY (owner_did, plan_id))";

const CREATE_OAUTH_AUTH_REQUESTS: &str = "CREATE TABLE IF NOT EXISTS oauth_auth_requests (
    state VARCHAR PRIMARY KEY,
    owner_did_expected VARCHAR,
    issuer VARCHAR NOT NULL,
    enc_blob BLOB NOT NULL,
    created_at TIMESTAMPTZ NOT NULL,
    expires_at TIMESTAMPTZ NOT NULL)";

const CREATE_OAUTH_SESSIONS: &str = "CREATE TABLE IF NOT EXISTS oauth_sessions (
    owner_did VARCHAR PRIMARY KEY,
    issuer VARCHAR NOT NULL,
    granted_scopes VARCHAR NOT NULL,
    enc_blob BLOB NOT NULL,
    updated_at TIMESTAMPTZ NOT NULL)";

const CREATE_WEB_SESSIONS: &str = "CREATE TABLE IF NOT EXISTS web_sessions (
    session_hash VARCHAR PRIMARY KEY,
    owner_did VARCHAR NOT NULL,
    csrf_token_hash VARCHAR NOT NULL,
    created_at TIMESTAMPTZ NOT NULL,
    last_used_at TIMESTAMPTZ NOT NULL,
    expires_at TIMESTAMPTZ NOT NULL)";

const CREATE_KPI_COUNTERS: &str = "CREATE TABLE IF NOT EXISTS kpi_counters (
    day DATE NOT NULL,
    event VARCHAR NOT NULL,
    count BIGINT NOT NULL DEFAULT 0,
    PRIMARY KEY (day, event))";

/// Every v1 table, in creation order.
pub(crate) const V1_TABLES: [&str; 9] = [
    CREATE_ACCOUNTS,
    CREATE_GITHUB_LINKS,
    CREATE_SUGGESTIONS,
    CREATE_SCAN_RUNS,
    CREATE_PLANS,
    CREATE_OAUTH_AUTH_REQUESTS,
    CREATE_OAUTH_SESSIONS,
    CREATE_WEB_SESSIONS,
    CREATE_KPI_COUNTERS,
];

/// ADR-088 §2: accounts keyed by GitHub's numeric id, several per DID.
const CREATE_GITHUB_ACCOUNTS: &str = "CREATE TABLE IF NOT EXISTS github_accounts (
    owner_did VARCHAR NOT NULL,
    github_user_id BIGINT NOT NULL,
    github_login_seen VARCHAR NOT NULL,
    status VARCHAR NOT NULL CHECK (status IN ('verified', 'unverified')),
    verified_at TIMESTAMPTZ,
    last_checked_at TIMESTAMPTZ NOT NULL,
    last_verdict VARCHAR NOT NULL,
    added_at TIMESTAMPTZ NOT NULL,
    eligible_count_seen INTEGER,
    PRIMARY KEY (owner_did, github_user_id))";

/// ADR-088 §3: a saved choice holds every repo shown at Save, ticked or not.
const CREATE_REPO_CHOICES: &str = "CREATE TABLE IF NOT EXISTS repo_choices (
    owner_did VARCHAR NOT NULL,
    github_user_id BIGINT NOT NULL,
    repo_id BIGINT NOT NULL,
    full_name_seen VARCHAR NOT NULL,
    ticked BOOLEAN NOT NULL,
    saved_at TIMESTAMPTZ NOT NULL,
    PRIMARY KEY (owner_did, github_user_id, repo_id))";

/// ADR-088 §4.
const CREATE_IMPORTED_REPOS: &str = "CREATE TABLE IF NOT EXISTS imported_repos (
    owner_did VARCHAR NOT NULL,
    repo_id BIGINT NOT NULL,
    full_name_seen VARCHAR NOT NULL,
    added_at TIMESTAMPTZ NOT NULL,
    PRIMARY KEY (owner_did, repo_id))";

/// ADR-088 §6: a scan's frozen plan.
const CREATE_SCAN_RUN_REPOS: &str = "CREATE TABLE IF NOT EXISTS scan_run_repos (
    owner_did VARCHAR NOT NULL,
    run_id VARCHAR NOT NULL,
    position INTEGER NOT NULL,
    repo_id BIGINT NOT NULL,
    full_name VARCHAR NOT NULL,
    source_kind VARCHAR NOT NULL CHECK (source_kind IN ('account', 'imported')),
    source_account_id BIGINT,
    status VARCHAR NOT NULL CHECK (status IN ('planned', 'read', 'skipped')),
    skip_reason VARCHAR,
    outside_default VARCHAR,
    PRIMARY KEY (owner_did, run_id, position))";

const ADD_SUGGESTION_SOURCE_KIND: &str = "ALTER TABLE suggestions ADD COLUMN source_kind VARCHAR";
const ADD_SUGGESTION_SOURCE_ACCOUNT: &str =
    "ALTER TABLE suggestions ADD COLUMN source_account_id BIGINT";
const ADD_SUGGESTION_SOURCE_REPO: &str = "ALTER TABLE suggestions ADD COLUMN source_repo_id BIGINT";
const ADD_SUGGESTION_OUTSIDE_DEFAULT: &str =
    "ALTER TABLE suggestions ADD COLUMN outside_default VARCHAR";
const ADD_SCAN_RUN_SUMMARY: &str = "ALTER TABLE scan_runs ADD COLUMN summary VARCHAR";

/// The v1 → v2 step (ADR-088 §1-§6), in order; the caller runs the chain it
/// belongs to in ONE transaction and records [`SCHEMA_VERSION`] last. The
/// kept `github_links` is read by the copy and the backfill, never written.
const V1_TO_V2: [&str; 11] = [
    CREATE_GITHUB_ACCOUNTS,
    CREATE_REPO_CHOICES,
    CREATE_IMPORTED_REPOS,
    CREATE_SCAN_RUN_REPOS,
    ADD_SUGGESTION_SOURCE_KIND,
    ADD_SUGGESTION_SOURCE_ACCOUNT,
    ADD_SUGGESTION_SOURCE_REPO,
    ADD_SUGGESTION_OUTSIDE_DEFAULT,
    ADD_SCAN_RUN_SUMMARY,
    crate::github_links::COPY_LINKS_TO_ACCOUNTS,
    crate::github_links::BACKFILL_SUGGESTION_SOURCE,
];

/// ADR-003 §2: the GitHub authorizations in flight, keyed by the hash of
/// their state secret, so a reader of the file cannot replay one. Shaped
/// like the ATProto `oauth_auth_requests` beside it: `owner_did_expected`
/// names the DID a connect was started for and is NULL for a sign-in.
const CREATE_GITHUB_AUTH_REQUESTS: &str = "CREATE TABLE IF NOT EXISTS github_auth_requests (
    state_hash VARCHAR PRIMARY KEY,
    purpose VARCHAR NOT NULL CHECK (purpose IN ('signin', 'connect')),
    owner_did_expected VARCHAR,
    created_at TIMESTAMPTZ NOT NULL,
    expires_at TIMESTAMPTZ NOT NULL)";

/// ADR-003 §1: the authority a session was opened with. Every row that
/// existed before this step was opened with an ATProto account, which is
/// what the default records, for the rows already there and for any v2
/// writer; no row ever changes the value it was written with. Slice S2 is
/// the first reader.
///
/// DuckDB adds a column with a DEFAULT but not with a NOT NULL (`Parser
/// Error: Adding columns with constraints not yet supported`), so the
/// column is nullable in the file and the reader is total over the absent
/// value, as it is over an unknown one.
const ADD_SESSION_AUTHORITY: &str =
    "ALTER TABLE web_sessions ADD COLUMN authority VARCHAR DEFAULT 'atproto'";

/// ADR-003 §4: which GitHub account opened the session, so removing that
/// account can end the sessions it opened. NULL for an ATProto session.
const ADD_SESSION_OPENED_BY: &str =
    "ALTER TABLE web_sessions ADD COLUMN opened_github_user_id BIGINT";

/// ADR-002 §1: when this DID connected this GitHub account at GitHub. A
/// recorded authentication, not a cached verdict about a mutable field.
const ADD_ACCOUNT_OAUTH_PROVEN_AT: &str =
    "ALTER TABLE github_accounts ADD COLUMN oauth_proven_at TIMESTAMPTZ";

/// The v2 → v3 step (ADR-004 §1), in order: expand-only, so every row a v2
/// build wrote is read whole by this build.
const V2_TO_V3: [&str; 4] = [
    CREATE_GITHUB_AUTH_REQUESTS,
    ADD_SESSION_AUTHORITY,
    ADD_SESSION_OPENED_BY,
    ADD_ACCOUNT_OAUTH_PROVEN_AT,
];

/// ADR-015 D4: how many waiting suggestions a scan took out of the queue.
/// Added by the chain, as every added column is — a fresh file runs the
/// whole chain after the create statements. The default of 0 backfills every
/// run a v3 build wrote, so an older row reads as the scan it was: one that
/// withdrew nothing.
const ADD_SCAN_RUN_WITHDRAWN: &str =
    "ALTER TABLE scan_runs ADD COLUMN withdrawn_count INTEGER DEFAULT 0";

/// The v3 → v4 step (ADR-015 D4), in order: expand-only, so every row a v3
/// build wrote is read whole by this build.
const V3_TO_V4: [&str; 1] = [ADD_SCAN_RUN_WITHDRAWN];

/// One step of the migration chain: the DDL that takes a file from the
/// version it is recorded at to the next one this build knows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MigrationStep {
    /// ADR-088 §1-§6.
    V1ToV2,
    /// ADR-004 §1: the session's authority and the GitHub connection.
    V2ToV3,
    /// ADR-015 D4: what a complete scan withdrew.
    V3ToV4,
}

impl MigrationStep {
    /// The statements this step runs, in order.
    pub(crate) fn statements(self) -> &'static [&'static str] {
        match self {
            Self::V1ToV2 => &V1_TO_V2,
            Self::V2ToV3 => &V2_TO_V3,
            Self::V3ToV4 => &V3_TO_V4,
        }
    }
}

/// Every step this build knows, oldest first: `CHAIN[i]` takes a file
/// recorded at version `V1 + i` to `V1 + i + 1`. Adding a version is one
/// entry here, never a new verdict case.
pub(crate) const CHAIN: [MigrationStep; (SCHEMA_VERSION - V1) as usize] = [
    MigrationStep::V1ToV2,
    MigrationStep::V2ToV3,
    MigrationStep::V3ToV4,
];

/// What the recorded schema version means for this build.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SchemaVerdict {
    /// No version recorded: a fresh file, create the schema.
    Fresh,
    /// Exactly this build's version.
    Current,
    /// Written by an older app this build knows: back it up, then run these
    /// steps, in this order, to bring it to [`SCHEMA_VERSION`].
    Migrate { steps: &'static [MigrationStep] },
    /// Written by a newer build: refuse, never downgrade-read.
    TooNew { found: i64 },
    /// A version this build never wrote: refuse.
    Unknown { found: i64 },
}

/// Classify the recorded schema version (pure): a version between [`V1`] and
/// this build's answers the steps still owed, from that version on.
pub fn schema_verdict(recorded: Option<i64>) -> SchemaVerdict {
    match recorded {
        None => SchemaVerdict::Fresh,
        Some(v) if v == SCHEMA_VERSION => SchemaVerdict::Current,
        Some(v) if (V1..SCHEMA_VERSION).contains(&v) => SchemaVerdict::Migrate {
            steps: &CHAIN[(v - V1) as usize..],
        },
        Some(v) if v > SCHEMA_VERSION => SchemaVerdict::TooNew { found: v },
        Some(v) => SchemaVerdict::Unknown { found: v },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        /// Universe: every possible recorded version. Exactly one verdict
        /// admits the file for use, and only for this build's version.
        #[test]
        fn only_the_current_version_or_a_fresh_file_is_admitted(v in any::<Option<i64>>()) {
            let admitted = matches!(
                schema_verdict(v),
                SchemaVerdict::Fresh | SchemaVerdict::Current
            );
            prop_assert_eq!(admitted, v.is_none() || v == Some(SCHEMA_VERSION));
        }
    }

    /// bypass: literal versions around the current one (3). v1 takes both
    /// steps and v2 the last one (ADR-088, ADR-004); any other older
    /// version is one this build never wrote (unknown), not "too new".
    #[test]
    fn v1_migrates_an_older_version_is_unknown_and_a_newer_one_too_new() {
        assert_eq!(schema_verdict(Some(0)), SchemaVerdict::Unknown { found: 0 });
        assert_eq!(
            schema_verdict(Some(-3)),
            SchemaVerdict::Unknown { found: -3 }
        );
        assert_eq!(
            schema_verdict(Some(1)),
            SchemaVerdict::Migrate {
                steps: &[
                    MigrationStep::V1ToV2,
                    MigrationStep::V2ToV3,
                    MigrationStep::V3ToV4
                ]
            }
        );
        assert_eq!(
            schema_verdict(Some(2)),
            SchemaVerdict::Migrate {
                steps: &[MigrationStep::V2ToV3, MigrationStep::V3ToV4]
            }
        );
        assert_eq!(
            schema_verdict(Some(3)),
            SchemaVerdict::Migrate {
                steps: &[MigrationStep::V3ToV4]
            }
        );
        assert_eq!(schema_verdict(Some(4)), SchemaVerdict::Current);
        assert_eq!(schema_verdict(Some(5)), SchemaVerdict::TooNew { found: 5 });
        assert_eq!(schema_verdict(None), SchemaVerdict::Fresh);
    }
}
