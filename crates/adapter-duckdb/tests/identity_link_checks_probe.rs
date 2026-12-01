//! Real-infrastructure tests of the insert-only identity-link check store
//! (ADR-085 §7 + Earned Trust): a REAL DuckDB file per test, driven through
//! the check ports (never mocked).

use adapter_duckdb::DuckDbStorageAdapter;
use chrono::{DateTime, TimeZone, Utc};
use claim_domain::identity_link::{CheckVerdict, ProofSource};
use duckdb::Connection;
use ports::{
    CheckFilter, IdentityLinkCheckReadPort, IdentityLinkCheckWritePort, LinkCheck, ProbeOutcome,
    ProbeRefusalReason, StoragePort,
};
use std::path::Path;

const JEFF: &str = "did:plc:test-jeff";

fn at(day: u32) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 10, day, 9, 0, 0).unwrap()
}

fn check(day: u32, verdict: CheckVerdict) -> LinkCheck {
    sourced(day, verdict, None)
}

/// One check that recorded `source` (a passing check does; a pre-v10 row
/// and every refusal carry none).
fn sourced(day: u32, verdict: CheckVerdict, source: Option<ProofSource>) -> LinkCheck {
    LinkCheck {
        subject_did: JEFF.to_string(),
        github_user_id: 1_001,
        login_seen: "jeffbailey".to_string(),
        verdict,
        proof_source: source,
        checked_at: at(day),
    }
}

fn raw_sql(db: &Path, sql: &str) {
    Connection::open(db).unwrap().execute_batch(sql).unwrap();
}

fn stored_checks(db: &Path) -> i64 {
    Connection::open(db)
        .unwrap()
        .query_row("SELECT COUNT(*) FROM identity_link_checks", [], |r| {
            r.get(0)
        })
        .unwrap()
}

#[test]
fn a_fresh_store_passes_the_probe_and_the_sentinel_leaves_no_check_behind() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("openlore.duckdb");
    let storage = DuckDbStorageAdapter::open(&db).unwrap();

    assert!(matches!(
        storage.identity_link_check_adapter().probe(),
        ProbeOutcome::Ok
    ));
    drop(storage);
    assert_eq!(stored_checks(&db), 0, "the probe sentinel is rolled back");
}

#[test]
fn two_checks_of_one_link_are_both_kept_and_the_later_one_reads_as_latest() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("openlore.duckdb");
    let storage = DuckDbStorageAdapter::open(&db).unwrap();
    let checks = storage.identity_link_check_adapter();

    checks
        .record_check(&check(1, CheckVerdict::Verified))
        .unwrap();
    checks.record_check(&check(5, CheckVerdict::NoBio)).unwrap();
    // Same instant as the second: insertion order breaks the tie.
    checks
        .record_check(&check(5, CheckVerdict::DidMissing))
        .unwrap();

    assert_eq!(
        checks.latest_checks(&CheckFilter::All, at(9)).unwrap(),
        vec![check(5, CheckVerdict::DidMissing)]
    );
    assert_eq!(
        checks
            .latest_checks(&CheckFilter::Subject(JEFF.to_string()), at(3))
            .unwrap(),
        vec![check(1, CheckVerdict::Verified)],
        "a check dated after `now` is skipped"
    );
    assert!(checks
        .latest_checks(&CheckFilter::Subject("did:plc:other".to_string()), at(9))
        .unwrap()
        .is_empty());
    drop(checks);
    drop(storage);
    assert_eq!(stored_checks(&db), 3, "every check is kept");
}

#[test]
fn a_store_whose_check_table_cannot_hold_two_checks_for_one_link_is_refused_by_the_probe() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("openlore.duckdb");
    drop(DuckDbStorageAdapter::open(&db).unwrap());
    // The lie: the table is keyed by the link, so a second check cannot be kept.
    raw_sql(
        &db,
        "DROP TABLE identity_link_checks;
         CREATE TABLE identity_link_checks (
            check_id BIGINT DEFAULT nextval('identity_link_check_ids'),
            subject_did VARCHAR NOT NULL, github_user_id BIGINT NOT NULL,
            login_seen VARCHAR NOT NULL, verdict VARCHAR NOT NULL,
            checked_at TIMESTAMP NOT NULL,
            PRIMARY KEY (subject_did, github_user_id));",
    );
    let storage = DuckDbStorageAdapter::open(&db).unwrap();
    match storage.identity_link_check_adapter().probe() {
        ProbeOutcome::Refused { reason, .. } => assert_eq!(
            reason,
            ProbeRefusalReason::StorageIdentityLinkCheckHistoryUnreliable
        ),
        ProbeOutcome::Ok => panic!("a check table that cannot keep history must be refused"),
    }
}

#[test]
fn migration_v7_upgrades_a_v6_store_once() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("openlore.duckdb");
    drop(DuckDbStorageAdapter::open(&db).unwrap());
    raw_sql(
        &db,
        "DROP TABLE identity_link_checks; DROP SEQUENCE identity_link_check_ids; \
         DELETE FROM schema_version WHERE version >= 7;",
    );

    drop(DuckDbStorageAdapter::open(&db).unwrap());
    drop(DuckDbStorageAdapter::open(&db).unwrap());

    let v7_rows: i64 = Connection::open(&db)
        .unwrap()
        .query_row(
            "SELECT COUNT(*) FROM schema_version WHERE version = 7",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(v7_rows, 1);
    assert_eq!(stored_checks(&db), 0);
}

// -----------------------------------------------------------------------------
// T5 (github-proof-social-accounts, ADR-ADR-002): the stored check row
// outlives the binary version that wrote it, so the REAL store is driven on
// both failure mechanisms — the schema refusal at open for a newer store,
// and the loud unknown-token refusal within one version — besides the
// round trip of every verdict and every source.
// -----------------------------------------------------------------------------

/// Every one of the eight verdicts round-trips through its stored token,
/// with the source the check recorded, and the three retired bio verdicts
/// still store and read, because the history holds rows that say them.
#[test]
fn every_verdict_and_source_round_trips_through_the_real_store() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("openlore.duckdb");
    let storage = DuckDbStorageAdapter::open(&db).unwrap();
    let checks = storage.identity_link_check_adapter();

    for (day, verdict) in (1u32..).zip(CheckVerdict::ALL) {
        let source = match verdict {
            CheckVerdict::Verified if day % 2 == 1 => Some(ProofSource::Bio),
            CheckVerdict::Verified => Some(ProofSource::SocialAccounts),
            _ => None,
        };
        let written = sourced(day, verdict, source);

        checks.record_check(&written).unwrap();

        assert_eq!(
            checks.latest_checks(&CheckFilter::All, at(day)).unwrap(),
            vec![written],
            "{} stores and reads back as itself",
            verdict.token()
        );
    }
    for source in ProofSource::ALL {
        let written = sourced(20, CheckVerdict::Verified, Some(source));

        checks.record_check(&written).unwrap();

        assert_eq!(
            checks.latest_checks(&CheckFilter::All, at(21)).unwrap(),
            vec![written],
            "the source {} stores and reads back as itself",
            source.token()
        );
    }
    drop(checks);
    drop(storage);
    assert_eq!(
        stored_checks(&db),
        (CheckVerdict::ALL.len() + ProofSource::ALL.len()) as i64,
        "every check is kept: the table is insert-only"
    );
}

/// A row written without a proof source — every row of a pre-v10 store —
/// reads with its verdict unchanged and no source at all (L11).
#[test]
fn a_row_written_before_the_source_column_reads_with_no_source() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("openlore.duckdb");
    drop(DuckDbStorageAdapter::open(&db).unwrap());
    raw_sql(
        &db,
        "INSERT INTO identity_link_checks \
         (subject_did, github_user_id, login_seen, verdict, checked_at) \
         VALUES ('did:plc:test-jeff', 1001, 'jeffbailey', 'verified', \
                 CAST('2026-10-01 09:00:00' AS TIMESTAMP));",
    );
    let storage = DuckDbStorageAdapter::open(&db).unwrap();

    let read = storage
        .identity_link_check_adapter()
        .latest_checks(&CheckFilter::All, at(2))
        .unwrap();

    assert_eq!(
        read,
        vec![sourced(1, CheckVerdict::Verified, None)],
        "a row whose source was never recorded reads as verified with none"
    );
}

/// Within ONE schema version a token drift from a sibling build is refused
/// LOUDLY, naming the unknown token, so a verdict or a source is never
/// misread as something it is not.
#[test]
fn an_unrecognised_token_makes_the_read_fail_naming_it() {
    for (column, token, raw) in [
        (
            "verdict",
            "identity_changed",
            "INSERT INTO identity_link_checks \
             (subject_did, github_user_id, login_seen, verdict, checked_at) \
             VALUES ('did:plc:test-jeff', 1001, 'jeffbailey', 'identity_changed', \
                     CAST('2026-10-01 09:00:00' AS TIMESTAMP));",
        ),
        (
            "proof_source",
            "repo_authority",
            "INSERT INTO identity_link_checks \
             (subject_did, github_user_id, login_seen, verdict, proof_source, checked_at) \
             VALUES ('did:plc:test-jeff', 1001, 'jeffbailey', 'verified', 'repo_authority', \
                     CAST('2026-10-01 09:00:00' AS TIMESTAMP));",
        ),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("openlore.duckdb");
        drop(DuckDbStorageAdapter::open(&db).unwrap());
        // The sibling build's own token, past this version's CHECK: the
        // constraint is dropped for this row alone so the DECODE is what is
        // observed, not the DDL.
        raw_sql(
            &db,
            &format!(
                "DROP INDEX idx_identity_link_checks_link; \
                 ALTER TABLE identity_link_checks RENAME TO drifted; \
                 CREATE TABLE identity_link_checks AS SELECT * FROM drifted; \
                 DROP TABLE drifted; {raw}"
            ),
        );
        let storage = DuckDbStorageAdapter::open(&db).unwrap();

        let read = storage
            .identity_link_check_adapter()
            .latest_checks(&CheckFilter::All, at(2));

        let failure = read
            .expect_err("an unknown token is never decided")
            .to_string();
        assert!(
            failure.contains(token),
            "[{column}] the refusal must name the unknown token {token}: {failure}"
        );
    }
}

/// A store NEWER than this binary is refused AT OPEN, before any identity
/// read runs: the version is read first, so an older binary never reaches a
/// row it could misread.
#[test]
fn a_store_newer_than_this_binary_is_refused_at_open() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("openlore.duckdb");
    drop(DuckDbStorageAdapter::open(&db).unwrap());
    raw_sql(
        &db,
        "INSERT INTO schema_version (version, applied_at, description) \
         VALUES (99, now(), 'a version this binary does not know');",
    );
    let storage = DuckDbStorageAdapter::open(&db).unwrap();

    // The STORE's own probe reads the version first, before any identity
    // read: `openlore` walks this gauntlet at startup and serves no verb
    // when it refuses (`health.startup.refused`).
    match storage.probe() {
        ProbeOutcome::Refused { reason, detail, .. } => {
            assert_eq!(
                reason,
                ProbeRefusalReason::StorageSchemaMismatch,
                "a newer store is a schema mismatch, not a history failure: {detail}"
            );
            assert!(
                detail.contains("99") && detail.contains("10"),
                "the refusal names both versions, the store's and this binary's: {detail}"
            );
        }
        ProbeOutcome::Ok => panic!("a store newer than this binary must be refused at open"),
    }
    // And the same store at this binary's own head is accepted, so the
    // assertion above is about the version and nothing else.
    let dir = tempfile::tempdir().unwrap();
    let fresh = DuckDbStorageAdapter::open(&dir.path().join("openlore.duckdb")).unwrap();
    assert!(matches!(fresh.probe(), ProbeOutcome::Ok));
}
