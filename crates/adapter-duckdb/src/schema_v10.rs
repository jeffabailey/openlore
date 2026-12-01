//! Migration v10 (github-proof-social-accounts, ADR-ADR-002): the additive
//! nullable `identity_link_checks.proof_source` column — which of the two
//! public sources proved a link on one check (`bio` or `social_accounts`),
//! a LOCAL observation that is never federated. A row written before this
//! migration keeps a NULL source and reads as "not recorded", so the whole
//! insert-only history stays valid and nothing is rewritten. The
//! `identity_link_checks` table itself stays the v7 table (ADR-085 §7): v10
//! only adds a column to it. Additive, idempotent, forward-only, gated on
//! its own `schema_version` row (same shape as v6, which also only added a
//! column).
//!
//! v9 is NOT free: `schema_v9` is `imported_candidates`, so v10 is the next
//! free head. No downgrade path is designed — an older binary refuses a v10
//! store at open, in `probe::supported_version`, before any identity read.

use duckdb::Connection;
use ports::StorageError;

pub const PROOF_SOURCE_VERSION: i32 = 10;

pub const PROOF_SOURCE_DESCRIPTION: &str =
    "github-proof-social-accounts identity_link_checks.proof_source (ADR-ADR-002)";

/// Why this migration rebuilds the table instead of adding one column: the
/// v7 DDL pins the verdict vocabulary in a `CHECK` constraint, and the
/// two-source proof adds three verdicts to it (`link_absent`,
/// `link_different_did`, `handle_unresolved`). DuckDB cannot drop or alter a
/// `CHECK`, so the constraint can only be widened by writing the table
/// again. Every row is carried over with its own `check_id`, so the
/// insert-only history is unchanged — same rows, same ids, same order, one
/// NULL source column added — and `latest_checks`, which breaks ties on
/// `check_id`, still decides exactly as before. The new rows the proof
/// source needs and the new verdicts it records are the only difference.
pub const PROOF_SOURCE_SQL: &str = r"
    CREATE SEQUENCE IF NOT EXISTS identity_link_check_ids START 1;
    CREATE TABLE identity_link_checks_v10 (
        check_id       BIGINT PRIMARY KEY DEFAULT nextval('identity_link_check_ids'),
        subject_did    VARCHAR NOT NULL,
        github_user_id BIGINT  NOT NULL,
        login_seen     VARCHAR NOT NULL,
        verdict        VARCHAR NOT NULL CHECK (verdict IN (
            'verified', 'did_missing', 'different_did', 'no_bio', 'account_not_found',
            'link_absent', 'link_different_did', 'handle_unresolved'
        )),
        proof_source   VARCHAR CHECK (proof_source IS NULL OR proof_source IN (
            'bio', 'social_accounts'
        )),
        checked_at     TIMESTAMP NOT NULL
    );
    INSERT INTO identity_link_checks_v10
        (check_id, subject_did, github_user_id, login_seen, verdict, proof_source, checked_at)
        SELECT check_id, subject_did, github_user_id, login_seen, verdict, NULL, checked_at
        FROM identity_link_checks;
    DROP TABLE identity_link_checks;
    ALTER TABLE identity_link_checks_v10 RENAME TO identity_link_checks;
    CREATE INDEX IF NOT EXISTS idx_identity_link_checks_link
        ON identity_link_checks (subject_did, github_user_id);
";

fn already_applied(conn: &Connection) -> Result<bool, StorageError> {
    let count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM schema_version WHERE version = ?",
            duckdb::params![PROOF_SOURCE_VERSION],
            |row| row.get(0),
        )
        .map_err(|err| StorageError::SchemaMigrationFailed {
            message: format!("read schema_version v10 presence: {err}"),
        })?;
    Ok(count > 0)
}

pub fn run_migration(conn: &mut Connection) -> Result<(), StorageError> {
    if already_applied(conn)? {
        return Ok(());
    }
    let migration_failed = |step: &str, err: duckdb::Error| StorageError::SchemaMigrationFailed {
        message: format!("{step} v10 migration: {err}"),
    };
    let tx = conn
        .transaction()
        .map_err(|err| migration_failed("begin", err))?;
    tx.execute_batch(PROOF_SOURCE_SQL)
        .map_err(|err| migration_failed("apply", err))?;
    tx.execute(
        "INSERT INTO schema_version (version, applied_at, description) VALUES (?, now(), ?)",
        duckdb::params![PROOF_SOURCE_VERSION, PROOF_SOURCE_DESCRIPTION],
    )
    .map_err(|err| migration_failed("record", err))?;
    tx.commit().map_err(|err| migration_failed("commit", err))
}
