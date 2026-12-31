//! `schema` — the `index.duckdb` migration v1 DDL + forward-only runner (ADR-025).
//!
//! The schema is copied verbatim from ADR-025 / data-models.md §"Network index
//! schema". That doc IS the spec; any divergence here is a bug.
//!
//! ## The single load-bearing schema decision (WD-103)
//!
//! ONE `indexed_claims` table with a NON-`Option` (`NOT NULL` + `CHECK <> ''`)
//! `author_did`, plus two child tables (`indexed_claim_evidence`,
//! `indexed_claim_references`). There is NO `consensus` / `merged` / `aggregate`
//! table of ANY kind — the absence is the design. Aggregates
//! (`distinct_author_count`) are composed at QUERY time in the PURE
//! `appview-domain` core, NEVER stored as a merged row nor produced by an
//! author-eliding SQL aggregate.
//!
//! ## Migration policy (mirrors `adapter-duckdb::schema`)
//!
//! - Forward-only. Idempotent: `CREATE TABLE IF NOT EXISTS` + an
//!   `index_schema_version` guard so reopening the DB twice is a no-op.
//! - The migration runner takes a `&mut duckdb::Connection` (the only effect)
//!   and applies all pending migrations within a single transaction or rolls
//!   them back. No mid-migration partial state.

use duckdb::Connection;
use ports::IndexStoreError;

/// The index-store schema version this binary knows how to read.
pub const LATEST_VERSION: i32 = 4;

/// One migration step. Forward-only by construction.
struct Migration {
    version: i32,
    description: &'static str,
    sql: &'static str,
}

/// The full migration list. To add a new schema version, append a `Migration`
/// here; never edit an existing entry.
const MIGRATIONS: &[Migration] = &[
    Migration {
        version: 1,
        description: "slice-05 network index: indexed_claims + evidence + references",
        sql: r"
        -- The SEPARATE index store (ADR-023): the indexer NEVER touches the
        -- user's openlore.duckdb. ONE indexed_claims table, non-Option
        -- author_did, NO merged/consensus/aggregate table (WD-103).
        CREATE TABLE IF NOT EXISTS indexed_claims (
            cid                 VARCHAR PRIMARY KEY,
            author_did          VARCHAR NOT NULL,
            subject             VARCHAR NOT NULL,
            predicate           VARCHAR NOT NULL,
            object              VARCHAR NOT NULL,
            confidence          DOUBLE  NOT NULL CHECK (confidence >= 0.0 AND confidence <= 1.0),
            composed_at         TIMESTAMP NOT NULL,
            indexed_at          TIMESTAMP NOT NULL,
            source_pds          VARCHAR NOT NULL,
            signed_record_path  VARCHAR NOT NULL,
            verified_against    VARCHAR NOT NULL,
            CHECK (author_did <> ''),
            CHECK (cid <> ''),
            CHECK (verified_against <> '')
        );
        CREATE INDEX IF NOT EXISTS idx_indexed_object       ON indexed_claims (object);
        CREATE INDEX IF NOT EXISTS idx_indexed_author       ON indexed_claims (author_did);
        CREATE INDEX IF NOT EXISTS idx_indexed_subject      ON indexed_claims (subject);
        CREATE INDEX IF NOT EXISTS idx_indexed_composed_at  ON indexed_claims (composed_at);

        CREATE TABLE IF NOT EXISTS indexed_claim_evidence (
            cid VARCHAR NOT NULL, evidence VARCHAR NOT NULL, ordinal INTEGER NOT NULL,
            PRIMARY KEY (cid, ordinal), FOREIGN KEY (cid) REFERENCES indexed_claims (cid)
        );

        CREATE TABLE IF NOT EXISTS indexed_claim_references (
            referencing_cid VARCHAR NOT NULL, referenced_cid VARCHAR NOT NULL,
            ref_type VARCHAR NOT NULL CHECK (ref_type IN ('retracts','corrects','counters','supersedes')),
            PRIMARY KEY (referencing_cid, referenced_cid, ref_type),
            FOREIGN KEY (referencing_cid) REFERENCES indexed_claims (cid)
        );
        CREATE INDEX IF NOT EXISTS idx_indexed_refs_referenced ON indexed_claim_references (referenced_cid);
    ",
    },
    Migration {
        version: 2,
        description: "ADR-071: indexed_claims.provenance (app-signed | self-attested)",
        // Additive + idempotent: existing rows take the app-signed default.
        sql: r"
        ALTER TABLE indexed_claims
            ADD COLUMN IF NOT EXISTS provenance VARCHAR DEFAULT 'app-signed';
    ",
    },
    Migration {
        version: 3,
        description:
            "bluesky-philosophy-feed: indexed_bsky_posts table for recent public Bluesky posts",
        sql: r"
        CREATE TABLE IF NOT EXISTS indexed_bsky_posts (
            post_uri    VARCHAR PRIMARY KEY,
            author_did  VARCHAR NOT NULL,
            indexed_at  BIGINT  NOT NULL,
            CHECK (post_uri <> ''),
            CHECK (author_did <> '')
        );
        CREATE INDEX IF NOT EXISTS idx_indexed_bsky_posts_order
            ON indexed_bsky_posts (indexed_at DESC, post_uri DESC);
        CREATE INDEX IF NOT EXISTS idx_indexed_bsky_posts_author
            ON indexed_bsky_posts (author_did);
    ",
    },
    Migration {
        version: 4,
        description: "ADR-016 D9: indexed_repo_names (the gate's memory) + index_pass_facts",
        // What the index remembers per repo name (ADR-016 D9, settled
        // 2026-12-31): GitHub's repo_id, when the name was last confirmed
        // public — what the 24 hours are counted from — and when a pass saw
        // another repo take the name. It holds no person and no claim. A name
        // GitHub says is not public keeps NO row (the pass deletes it), so
        // this table never names a repo that must not show.
        //
        // `index_pass_facts` records when a pass last deleted a claim, in the
        // same write as the deletion: `last-pass.json` is then compared with
        // it to decide whether the older versions of the index object are
        // still to be deleted.
        sql: r"
        CREATE TABLE IF NOT EXISTS indexed_repo_names (
            full_name     VARCHAR PRIMARY KEY,
            repo_id       BIGINT,
            confirmed_at  BIGINT  NOT NULL,
            taken_over_at BIGINT,
            CHECK (full_name <> '')
        );

        -- Which repo names each claim's texts carry (ADR-016 D2), written
        -- with the claim and deleted with it. The pass reads the Out sweep
        -- from here, so it needs no record file: a Lambda pass has none, and
        -- the counter's `reason` is in no stored column. `full_name = '*'`
        -- is the one name no repo can have (`RepoName::parse_path` refuses
        -- it): it marks a claim naming something nobody can check.
        CREATE TABLE IF NOT EXISTS indexed_claim_repos (
            cid       VARCHAR NOT NULL,
            full_name VARCHAR NOT NULL,
            PRIMARY KEY (cid, full_name),
            CHECK (full_name <> '')
        );
        CREATE INDEX IF NOT EXISTS idx_indexed_claim_repos_name
            ON indexed_claim_repos (full_name);

        CREATE TABLE IF NOT EXISTS index_pass_facts (
            fact    VARCHAR PRIMARY KEY,
            at_secs BIGINT NOT NULL,
            CHECK (fact <> '')
        );
    ",
    },
];

/// Ensure `index_schema_version` exists and return the current applied version,
/// or `0` if no migrations have been applied yet.
fn current_version(conn: &Connection) -> Result<i32, IndexStoreError> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS index_schema_version (
            version     INTEGER PRIMARY KEY,
            applied_at  TIMESTAMP NOT NULL,
            description VARCHAR  NOT NULL
        );",
    )
    .map_err(|err| IndexStoreError::SchemaMigrationFailed {
        message: format!("create index_schema_version: {err}"),
    })?;

    let version: i32 = conn
        .query_row(
            "SELECT COALESCE(MAX(version), 0) FROM index_schema_version",
            [],
            |row| row.get(0),
        )
        .map_err(|err| IndexStoreError::SchemaMigrationFailed {
            message: format!("read index_schema_version: {err}"),
        })?;

    Ok(version)
}

/// Apply every migration with `version > current` within a single transaction.
/// Idempotent: if `current >= LATEST_VERSION`, returns immediately.
pub fn run_migrations(conn: &mut Connection) -> Result<i32, IndexStoreError> {
    let current = current_version(conn)?;
    if current >= LATEST_VERSION {
        return Ok(current);
    }

    let tx = conn
        .transaction()
        .map_err(|err| IndexStoreError::SchemaMigrationFailed {
            message: format!("begin index migration tx: {err}"),
        })?;

    for migration in MIGRATIONS.iter().filter(|m| m.version > current) {
        tx.execute_batch(migration.sql)
            .map_err(|err| IndexStoreError::SchemaMigrationFailed {
                message: format!("apply index migration v{}: {err}", migration.version),
            })?;
        tx.execute(
            "INSERT INTO index_schema_version (version, applied_at, description) \
             VALUES (?, now(), ?)",
            duckdb::params![migration.version, migration.description],
        )
        .map_err(|err| IndexStoreError::SchemaMigrationFailed {
            message: format!("record index migration v{}: {err}", migration.version),
        })?;
    }

    tx.commit()
        .map_err(|err| IndexStoreError::SchemaMigrationFailed {
            message: format!("commit index migration tx: {err}"),
        })?;

    Ok(LATEST_VERSION)
}

/// Read the current `index_schema_version` for probe purposes. Does NOT run any
/// migrations.
pub fn read_version(conn: &Connection) -> Result<i32, IndexStoreError> {
    current_version(conn)
}
