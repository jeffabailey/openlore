//! ADR-088 Earned Trust: the v1 → v2 store update against a real DuckDB file
//! seeded with the v1 schema by SQL (U-RRA-4: a DID with suggestions and no
//! `github_links` row cannot be produced through the v1 app's pages).
//!
//! Universe: every table of the file, dumped whole, plus the backups beside
//! it. The update keeps every v1 row, copies each link to `github_accounts`,
//! backfills each suggestion's source (NULL account for a DID without a
//! link), records this build's version and leaves one dated v1 copy; a
//! second start is
//! a no-op; a start cut off before COMMIT leaves v1 and the next start
//! migrates cleanly without touching the first copy.

use std::path::{Path, PathBuf};

use adapter_review_store::{DataKey, ReviewStore};
use duckdb::Connection;
use proptest::prelude::*;
use review_domain::session::pds_write_witness;
use review_ports::{GithubLink, GithubLinkPort, SessionPort};

const PRIYA: &str = "did:plc:priyaraman7777777777777777";
const SAM: &str = "did:plc:samnolink88888888888888888";
const PRIYA_GITHUB_ID: i64 = 4_210_001;

/// The v1 schema as the v1 app wrote it (frozen: never follow the code).
const V1_SCHEMA: &str = "
CREATE TABLE schema_version (version BIGINT NOT NULL);
CREATE TABLE accounts (owner_did VARCHAR PRIMARY KEY, handle_last_seen VARCHAR NOT NULL,
    pds_endpoint_last_seen VARCHAR NOT NULL, created_at TIMESTAMPTZ NOT NULL,
    last_seen_at TIMESTAMPTZ NOT NULL);
CREATE TABLE github_links (owner_did VARCHAR PRIMARY KEY, github_user_id BIGINT NOT NULL,
    github_login VARCHAR NOT NULL,
    status VARCHAR NOT NULL CHECK (status IN ('verified', 'unverified')),
    verified_at TIMESTAMPTZ, last_checked_at TIMESTAMPTZ NOT NULL, last_verdict VARCHAR NOT NULL);
CREATE TABLE suggestions (owner_did VARCHAR NOT NULL, subject VARCHAR NOT NULL,
    predicate VARCHAR NOT NULL, object VARCHAR NOT NULL, confidence_bp INTEGER NOT NULL,
    evidence VARCHAR NOT NULL, signals VARCHAR NOT NULL, source_repo VARCHAR NOT NULL,
    state VARCHAR NOT NULL CHECK (state IN ('pending', 'declined', 'published', 'retracted')),
    first_suggested_at TIMESTAMPTZ NOT NULL, state_changed_at TIMESTAMPTZ NOT NULL,
    published_uri VARCHAR, published_cid VARCHAR, published_object VARCHAR,
    published_confidence_bp INTEGER, edited BOOLEAN NOT NULL DEFAULT false,
    retraction_cid VARCHAR, PRIMARY KEY (owner_did, subject, predicate, object));
CREATE TABLE scan_runs (owner_did VARCHAR NOT NULL, run_id VARCHAR NOT NULL,
    status VARCHAR NOT NULL CHECK (status IN
        ('running', 'completed', 'rate_limited', 'interrupted', 'ownership_failed')),
    repos_total INTEGER NOT NULL DEFAULT 0, repos_done INTEGER NOT NULL DEFAULT 0,
    new_count INTEGER NOT NULL DEFAULT 0, published_count INTEGER NOT NULL DEFAULT 0,
    declined_count INTEGER NOT NULL DEFAULT 0, resume_after TIMESTAMPTZ,
    started_at TIMESTAMPTZ NOT NULL, finished_at TIMESTAMPTZ, PRIMARY KEY (owner_did, run_id));
CREATE TABLE plans (owner_did VARCHAR NOT NULL, plan_id VARCHAR NOT NULL,
    kind VARCHAR NOT NULL CHECK (kind IN ('publish', 'retract', 'share')),
    suggestion_key VARCHAR, plan VARCHAR NOT NULL, created_at TIMESTAMPTZ NOT NULL,
    expires_at TIMESTAMPTZ NOT NULL, PRIMARY KEY (owner_did, plan_id));
CREATE TABLE oauth_auth_requests (state VARCHAR PRIMARY KEY, owner_did_expected VARCHAR,
    issuer VARCHAR NOT NULL, enc_blob BLOB NOT NULL, created_at TIMESTAMPTZ NOT NULL,
    expires_at TIMESTAMPTZ NOT NULL);
CREATE TABLE oauth_sessions (owner_did VARCHAR PRIMARY KEY, issuer VARCHAR NOT NULL,
    granted_scopes VARCHAR NOT NULL, enc_blob BLOB NOT NULL, updated_at TIMESTAMPTZ NOT NULL);
CREATE TABLE web_sessions (session_hash VARCHAR PRIMARY KEY, owner_did VARCHAR NOT NULL,
    csrf_token_hash VARCHAR NOT NULL, created_at TIMESTAMPTZ NOT NULL,
    last_used_at TIMESTAMPTZ NOT NULL, expires_at TIMESTAMPTZ NOT NULL);
CREATE TABLE kpi_counters (day DATE NOT NULL, event VARCHAR NOT NULL,
    count BIGINT NOT NULL DEFAULT 0, PRIMARY KEY (day, event));
INSERT INTO schema_version VALUES (1);
";

/// Priya: a link, three suggestions (pending, declined, published), a scan.
/// Sam: two suggestions and no link.
const V1_ROWS: &str = "
INSERT INTO accounts VALUES
    ('did:plc:priyaraman7777777777777777', 'priya.test', 'https://pds.test', now(), now()),
    ('did:plc:samnolink88888888888888888', 'sam.test', 'https://pds.test', now(), now());
INSERT INTO github_links VALUES ('did:plc:priyaraman7777777777777777', 4210001, 'priyaraman',
    'verified', TIMESTAMPTZ '2026-10-01 10:00:00+00', TIMESTAMPTZ '2026-10-02 10:00:00+00',
    'verified');
INSERT INTO suggestions (owner_did, subject, predicate, object, confidence_bp, evidence, signals,
    source_repo, state, first_suggested_at, state_changed_at) VALUES
    ('did:plc:priyaraman7777777777777777', 'github:priyaraman/tidepool', 'embodies', 'test-driven',
        7000, '[]', '[]', 'priyaraman/tidepool', 'pending', now(), now()),
    ('did:plc:priyaraman7777777777777777', 'github:priyaraman/driftwood', 'embodies',
        'dependency-pinning', 6000, '[]', '[]', 'priyaraman/driftwood', 'declined', now(), now()),
    ('did:plc:priyaraman7777777777777777', 'github:priyaraman/kelp', 'embodies',
        'dependency-pinning', 6500, '[]', '[]', 'priyaraman/kelp', 'published', now(), now()),
    ('did:plc:samnolink88888888888888888', 'github:sam/one', 'embodies', 'test-driven',
        5000, '[]', '[]', 'sam/one', 'pending', now(), now()),
    ('did:plc:samnolink88888888888888888', 'github:sam/two', 'embodies', 'memory-safety',
        5000, '[]', '[]', 'sam/two', 'declined', now(), now());
INSERT INTO scan_runs (owner_did, run_id, status, started_at) VALUES
    ('did:plc:priyaraman7777777777777777', 'run-1', 'completed', now());
INSERT INTO kpi_counters VALUES (DATE '2026-10-02', 'signin.completed', 2);
";

/// Every v1 table, dumped by the universe.
const V1_TABLES: [&str; 10] = [
    "schema_version",
    "accounts",
    "github_links",
    "suggestions",
    "scan_runs",
    "plans",
    "oauth_auth_requests",
    "oauth_sessions",
    "web_sessions",
    "kpi_counters",
];

/// Every v2 table (ADR-088 §2-§6).
const V2_TABLES: [&str; 4] = [
    "github_accounts",
    "repo_choices",
    "imported_repos",
    "scan_run_repos",
];

fn key() -> DataKey {
    DataKey::new("d1", [7; 32]).expect("key")
}

/// A v1 store file written by SQL, as the v1 app left it.
fn v1_store() -> (tempfile::TempDir, PathBuf) {
    v1_store_with("")
}

/// The same file plus `extra` SQL the v1 app could have written.
fn v1_store_with(extra: &str) -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().expect("dir");
    let path = dir.path().join("review-app.duckdb");
    let conn = Connection::open(&path).expect("open v1");
    conn.execute_batch(V1_SCHEMA).expect("v1 schema");
    conn.execute_batch(V1_ROWS).expect("v1 rows");
    if !extra.is_empty() {
        conn.execute_batch(extra).expect("extra v1 rows");
    }
    drop(conn);
    (dir, path)
}

/// Her browsers before the upgrade: the v1 app knew one kind of session and
/// wrote no authority at all, so each row is one of those. `null_authority`
/// says which of them the upgrade is to leave with no authority of its own
/// rather than the one it fills in, because the read must answer for both.
fn sessions_before_the_upgrade(null_authority: &[bool]) -> String {
    let rows: Vec<String> = (0..null_authority.len())
        .map(|i| {
            format!(
                "('before-{i}', '{PRIYA}', 'csrf-{i}', now(), now(), \
                 TIMESTAMPTZ '2099-01-01 00:00:00+00')"
            )
        })
        .collect();
    if rows.is_empty() {
        return String::new();
    }
    format!("INSERT INTO web_sessions VALUES {};", rows.join(", "))
}

/// Unix seconds now: the app's clock, as the session read takes it.
fn now_secs() -> i64 {
    i64::try_from(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("after 1970")
            .as_secs(),
    )
    .expect("fits")
}

fn query_strings(conn: &Connection, sql: &str) -> Vec<String> {
    let mut statement = conn.prepare(sql).expect(sql);
    let mut rows: Vec<String> = statement
        .query_map([], |row| {
            let columns = row.as_ref().column_count();
            (0..columns)
                .map(|i| Ok(format!("{:?}", row.get::<_, duckdb::types::Value>(i)?)))
                .collect::<Result<Vec<_>, _>>()
                .map(|values| values.join("|"))
        })
        .expect(sql)
        .collect::<Result<_, _>>()
        .expect(sql);
    rows.sort();
    rows
}

/// The whole file: each named table's rows, sorted.
fn dump(path: &Path, tables: &[&str]) -> Vec<(String, Vec<String>)> {
    let conn = Connection::open(path).expect("open for dump");
    tables
        .iter()
        .map(|t| {
            (
                t.to_string(),
                query_strings(&conn, &format!("SELECT * FROM {t}")),
            )
        })
        .collect()
}

fn single(path: &Path, sql: &str) -> Vec<String> {
    query_strings(&Connection::open(path).expect("open"), sql)
}

fn backups(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .expect("dir")
        .filter_map(Result::ok)
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| {
            n.strip_prefix("review-app.v1.")
                .and_then(|rest| rest.strip_suffix(".bak"))
                .is_some_and(|secs| !secs.is_empty() && secs.chars().all(|c| c.is_ascii_digit()))
        })
        .collect();
    names.sort();
    names
}

/// The v1 rows of the v1 tables, with every column added since v1 dropped:
/// expand-only means a later build adds columns, and the v1 values stand.
fn v1_rows(path: &Path) -> Vec<(String, Vec<String>)> {
    let conn = Connection::open(path).expect("open");
    V1_TABLES
        .iter()
        .filter(|t| **t != "schema_version")
        .map(|t| {
            let sql = match *t {
                "suggestions" => "SELECT * EXCLUDE (source_kind, source_account_id, \
                                  source_repo_id, outside_default) FROM suggestions"
                    .to_string(),
                "scan_runs" => {
                    "SELECT * EXCLUDE (summary, withdrawn_count) FROM scan_runs".to_string()
                }
                other => format!("SELECT * FROM {other}"),
            };
            (t.to_string(), query_strings(&conn, &sql))
        })
        .collect()
}

#[test]
fn the_update_keeps_every_row_copies_links_and_backfills_sources() {
    let (dir, path) = v1_store();
    let before = dump(&path, &V1_TABLES[1..]);

    let store = ReviewStore::open(&path, key()).expect("v1 migrates");
    assert_eq!(
        store.github_link(PRIYA).expect("read"),
        Some(GithubLink {
            github_login: "priyaraman".into(),
            github_user_id: 4_210_001,
            verified: true,
            oauth: ports::claim_domain::authority::OauthProof::Absent
        })
    );
    assert_eq!(store.github_link(SAM).expect("read"), None);
    drop(store);

    assert_eq!(v1_rows(&path), before, "every v1 row kept as it was");
    assert_eq!(
        single(&path, "SELECT max(version) FROM schema_version"),
        ["BigInt(4)"]
    );
    for table in V2_TABLES {
        single(&path, &format!("SELECT count(*) FROM {table}"));
    }
    assert_eq!(
        single(
            &path,
            "SELECT owner_did, github_user_id, github_login_seen, status, verified_at, \
             last_checked_at, last_verdict, added_at, eligible_count_seen FROM github_accounts"
        ),
        single(
            &path,
            "SELECT owner_did, github_user_id, github_login, status, verified_at, \
             last_checked_at, last_verdict, verified_at, NULL::INTEGER FROM github_links"
        ),
        "github_links copied 1:1"
    );
    assert_eq!(
        single(
            &path,
            "SELECT owner_did, source_kind, source_account_id, source_repo_id, outside_default \
             FROM suggestions"
        ),
        [
            format!("Text(\"{PRIYA}\")|Text(\"account\")|BigInt({PRIYA_GITHUB_ID})|Null|Null"),
            format!("Text(\"{PRIYA}\")|Text(\"account\")|BigInt({PRIYA_GITHUB_ID})|Null|Null"),
            format!("Text(\"{PRIYA}\")|Text(\"account\")|BigInt({PRIYA_GITHUB_ID})|Null|Null"),
            format!("Text(\"{SAM}\")|Text(\"account\")|Null|Null|Null"),
            format!("Text(\"{SAM}\")|Text(\"account\")|Null|Null|Null"),
        ],
        "each suggestion names its DID's account; no link, no account"
    );
    assert_eq!(single(&path, "SELECT summary FROM scan_runs"), ["Null"]);

    let copies = backups(dir.path());
    assert_eq!(copies.len(), 1, "one dated v1 copy: {copies:?}");
    let copy = dir.path().join(&copies[0]);
    assert_eq!(
        single(&copy, "SELECT max(version) FROM schema_version"),
        ["BigInt(1)"]
    );
    assert_eq!(
        dump(&copy, &V1_TABLES[1..]),
        before,
        "the copy is the v1 data"
    );
}

#[test]
fn a_second_start_changes_nothing() {
    let (dir, path) = v1_store();
    drop(ReviewStore::open(&path, key()).expect("first start migrates"));
    let all: Vec<&str> = V1_TABLES.iter().chain(V2_TABLES.iter()).copied().collect();
    let before = dump(&path, &all);
    let copies = backups(dir.path());
    let copy_bytes = std::fs::read(dir.path().join(&copies[0])).expect("copy");

    drop(ReviewStore::open(&path, key()).expect("second start"));

    assert_eq!(dump(&path, &all), before);
    assert_eq!(backups(dir.path()), copies, "no second copy");
    assert_eq!(
        std::fs::read(dir.path().join(&copies[0])).expect("copy"),
        copy_bytes,
        "the copy is never overwritten"
    );
}

#[test]
#[cfg(debug_assertions)]
fn a_start_cut_off_before_commit_leaves_v1_and_the_next_start_migrates() {
    let (dir, path) = v1_store();
    let before = dump(&path, &V1_TABLES);

    let cut_off = ReviewStore::open_capped_with(
        &path,
        key(),
        Default::default(),
        Some(adapter_review_store::MigrationFault::StopBeforeCommit),
    )
    .err();

    assert_eq!(
        cut_off,
        Some(adapter_review_store::StoreError::MigrationStopped)
    );
    assert_eq!(dump(&path, &V1_TABLES), before, "still v1, every row");
    assert!(
        single(
            &path,
            "SELECT table_name FROM information_schema.tables WHERE table_name = 'github_accounts'"
        )
        .is_empty(),
        "no v2 table survived the cut-off"
    );
    let first = backups(dir.path());
    assert_eq!(first.len(), 1, "the cut-off start copied the v1 data first");
    let first_bytes = std::fs::read(dir.path().join(&first[0])).expect("copy");

    let store = ReviewStore::open(&path, key()).expect("the next start migrates");
    assert_eq!(
        store
            .github_link(PRIYA)
            .expect("read")
            .map(|l| l.github_user_id),
        Some(4_210_001)
    );
    drop(store);
    assert_eq!(
        single(&path, "SELECT max(version) FROM schema_version"),
        ["BigInt(4)"]
    );
    assert_eq!(
        backups(dir.path()),
        first,
        "R5: the cut-off start's copy is reused, no second copy"
    );
    assert_eq!(
        std::fs::read(dir.path().join(&first[0])).expect("copy"),
        first_bytes,
        "the first copy is never overwritten"
    );
}

/// R5: a crash-looping start (every one cut off before COMMIT) keeps
/// exactly one copy, the v1 data, and the store stays v1.
#[test]
#[cfg(debug_assertions)]
fn crash_looping_starts_keep_exactly_one_copy() {
    let (dir, path) = v1_store();
    let before = dump(&path, &V1_TABLES);
    for _ in 0..3 {
        let cut_off = ReviewStore::open_capped_with(
            &path,
            key(),
            Default::default(),
            Some(adapter_review_store::MigrationFault::StopBeforeCommit),
        );
        assert!(cut_off.is_err());
    }
    let copies = backups(dir.path());
    assert_eq!(copies.len(), 1, "{copies:?}");
    let copy = dir.path().join(&copies[0]);
    assert_eq!(
        single(&copy, "SELECT max(version) FROM schema_version"),
        ["BigInt(1)"]
    );
    assert_eq!(dump(&copy, &V1_TABLES), before, "the copy is the v1 data");
    assert_eq!(dump(&path, &V1_TABLES), before, "the store is still v1");
}

/// R5 (user decision 2026-10-19): once the upgraded store is open, its v1
/// copies are deleted, and another file beside it is left alone; a second
/// start of the v2 store makes no copy and deletes nothing.
#[test]
fn the_v1_copy_is_deleted_after_the_upgrade() {
    let (dir, path) = v1_store();
    let neighbour = dir.path().join("review-app.v1.notes.bak");
    std::fs::write(&neighbour, b"not a copy").expect("write");
    let store = ReviewStore::open(&path, key()).expect("the start migrates");
    assert_eq!(backups(dir.path()).len(), 1, "copied before migrating");

    assert_eq!(store.discard_v1_backups(&path).expect("discard"), 1);
    drop(store);

    assert!(backups(dir.path()).is_empty());
    assert!(neighbour.exists(), "only the store's dated copies go");
    let again = ReviewStore::open(&path, key()).expect("second start");
    assert_eq!(again.discard_v1_backups(&path).expect("discard"), 0);
    assert!(backups(dir.path()).is_empty());
}

/// A v1 copy the folder refuses fails the start with the folder's own
/// reason, not as if every backup name were taken; nothing is migrated.
#[test]
#[cfg(unix)]
fn a_copy_the_folder_refuses_fails_with_the_folders_reason() {
    use std::os::unix::fs::PermissionsExt;
    let (dir, path) = v1_store();
    let before = dump(&path, &V1_TABLES);
    let mode = |m| std::fs::Permissions::from_mode(m);
    std::fs::set_permissions(dir.path(), mode(0o555)).expect("read-only folder");
    let folder_refuses = std::fs::write(dir.path().join("probe"), b"").is_err();
    let opened = ReviewStore::open(&path, key()).err();
    std::fs::set_permissions(dir.path(), mode(0o755)).expect("writable again");
    if !folder_refuses {
        return; // root ignores folder permissions: nothing to observe
    }
    match opened {
        Some(adapter_review_store::StoreError::Backup(reason)) => {
            assert_ne!(reason, "every backup name is taken")
        }
        other => panic!("expected the folder's refusal, got {other:?}"),
    }
    assert!(backups(dir.path()).is_empty());
    assert_eq!(dump(&path, &V1_TABLES), before, "the store is still v1");
}

// =============================================================================
// L7 / T7: her browsers from before the upgrade are still hers to write with
// =============================================================================

proptest! {
    // A real file is built, upgraded and read per case, so the run is counted
    // in seconds: a handful of cases over 0 to 3 of her browsers, which is
    // every shape this law has (none, one, several).
    #![proptest_config(ProptestConfig::with_cases(8))]

    /// Before the upgrade there was one way in, her own ATProto sign-in, and
    /// the rows said nothing about it. After the upgrade every one of those
    /// browsers is read back as hers through that door — whether the upgrade
    /// left the row with the authority it fills in or with none at all — and
    /// each may still write to her repo, which only her own sign-in may do.
    #[test]
    fn her_browsers_from_before_the_upgrade_are_atproto_sessions_that_may_still_write(
        null_authority in prop::collection::vec(any::<bool>(), 0..=3)
    ) {
        let (_dir, path) = v1_store_with(&sessions_before_the_upgrade(&null_authority));

        let store = ReviewStore::open(&path, key()).expect("v1 migrates");
        drop(store);
        // Some rows are left with no authority of their own, as a column the
        // upgrade added can leave them: the read answers for those too.
        let conn = Connection::open(&path).expect("open after the upgrade");
        for (i, is_null) in null_authority.iter().enumerate() {
            if *is_null {
                conn.execute_batch(&format!(
                    "UPDATE web_sessions SET authority = NULL WHERE session_hash = 'before-{i}';"
                ))
                .expect("left with no authority");
            }
        }
        drop(conn);

        let store = ReviewStore::open(&path, key()).expect("already upgraded");
        let now = now_secs();
        for i in 0..null_authority.len() {
            let session = store
                .resolve_session(&format!("before-{i}"), now)
                .expect("the read answers")
                .unwrap_or_else(|| panic!(
                    "WHAT: the browser she had before the upgrade opens nothing.\n\
                     WHY: an upgrade may not sign her out; every session it \
                     kept must still open her account.\n\
                     HOW: keep her sessions through the upgrade and read them \
                     back."
                ));
            prop_assert_eq!(
                session.authority.as_str(),
                "atproto",
                "WHAT: her session from before the upgrade reads as {:?}.\n\
                 WHY: her own sign-in was the only way in then, so that is \
                 what those rows are; a session never changes the door it \
                 came through.\n\
                 HOW: read a row with no authority of its own as her own \
                 ATProto sign-in.",
                session.authority
            );
            prop_assert!(
                pds_write_witness(&session).is_ok(),
                "WHAT: her session from before the upgrade may not write to \
                 her own repo.\n\
                 WHY: she signed in with her own account, and that is the \
                 session that may publish her claims; an upgrade may not take \
                 that away.\n\
                 HOW: let a migrated session carry the write permit its \
                 authority earns."
            );
        }
        drop(store);
        prop_assert_eq!(
            single(&path, "SELECT count(*) FROM web_sessions"),
            [format!("BigInt({})", null_authority.len())],
            "every browser she had is still there"
        );
    }
}
