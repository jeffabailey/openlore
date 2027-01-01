//! `adapter-index-store` — embedded-DuckDB `IndexStorePort` over `index.duckdb`.
//!
//! EFFECT shell for the `IndexStorePort` trait (`crates/ports`). SYNC (local DB)
//! like `adapter-duckdb`'s `StoragePort`. Operates over a SEPARATE
//! `index.duckdb` file (ADR-023/025) — the indexer NEVER touches the user's
//! `openlore.duckdb`. The index is a re-buildable cache of signature-verified,
//! per-author-attributed PUBLIC claims.
//!
//! ## The load-bearing anti-merging contract (WD-103 / I-AV-2)
//!
//! Every query method returns PER-CLAIM [`IndexedClaim`] rows whose
//! `author_did` is NON-`Option` — two identical-content claims by different
//! authors stay TWO rows. There is NO method that aggregates across authors and
//! NO `consensus` / `merged` table: `distinct_author_count` is composed in the
//! PURE `appview-domain` core, NEVER in SQL. The extended
//! `no_cross_table_join_elides_author` `xtask check-arch` rule scans THIS
//! crate's SQL literals and fails CI on any `indexed_claims` aggregate that
//! drops `author_did`. De-dup at `upsert` is by CID only (ADR-025).
//! [`IndexStoreAdapter::fingerprint`] reads counts and a CID hash in SQL, but
//! it returns three numbers and no claim data (D-STZ-46).
//!
//! ## Architecture (nw-fp-hexagonal-architecture)
//!
//! Pure core (claim-domain, appview-domain) never imports this crate; the
//! indexer composition root wires an [`IndexStoreAdapter`] behind the
//! `IndexStorePort` interface. `appview_domain::compose_results` consumes the
//! attributed rows this adapter returns (the dependency on `appview-domain` is
//! the shared boundary-value home, not a behavioral coupling).

#![allow(dead_code)]
#![forbid(unsafe_code)]

use ports::{RepoName, RepoRow};
use std::collections::HashMap;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use chrono::{DateTime, Utc};
use claim_domain::{distinct_references, Cid, ClaimReference, Did, KeyId, ReferenceType};
use duckdb::Connection;
use ports::{
    AuthorRelationship, FeedIndexReadPort, FeedPostRow, FeedPostStorePort, FeedSnapshot,
    IndexReadPort, IndexStoreError, IndexStorePort, IndexedClaim, LabelClaimReadPort,
    PeerClaimProvenance, ProbeOutcome, ProbeRefusalReason, NEAR_OBJECTS_CAP,
};

mod purge;
mod schema;

/// Embedded-DuckDB `IndexStorePort` adapter over the SEPARATE `index.duckdb`
/// (ADR-023/025).
///
/// Holds the open DB handle (behind an `Arc<Mutex<_>>` because DuckDB's
/// `Connection` is `!Sync`) + the path to the colocated `indexed_claims/`
/// artifact directory (`<index dir>/indexed_claims/<author_did>/<cid>.json`).
///
/// ONE instance per process (ADR-080, B1): the composition root opens the file
/// once and shares that handle (`Arc`) between the probe, the search reads and
/// the writes; it never opens the same `index.duckdb` a second time.
pub struct IndexStoreAdapter {
    conn: Arc<Mutex<Connection>>,
    /// `<index dir>/indexed_claims/` — per-author artifact partition root.
    artifacts_root: PathBuf,
    /// The DuckDB caps applied at open; the probe reads them back (B9).
    caps: DuckDbCaps,
}

/// DuckDB's resource caps for the index (B9): each `None` keeps DuckDB's
/// default. Applied at open and read back by the probe (Earned Trust).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DuckDbCaps {
    /// `memory_limit`, in MiB.
    pub memory_limit_mb: Option<u64>,
    /// `threads`.
    pub threads: Option<u64>,
}

/// The caps DuckDB reports back: `memory_limit` as it prints it (e.g.
/// `48.0 MiB`) and `threads`.
#[derive(Debug, Clone, PartialEq)]
pub struct DuckDbSettings {
    pub memory_limit: String,
    pub threads: u64,
}

/// A cap DuckDB did not honour: the setting, what was asked, what it reports.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CapNotHonoured {
    pub setting: &'static str,
    pub requested: String,
    pub reported: String,
}

/// PURE: does `reported` honour every cap `requested` sets? The first cap that
/// differs is named; an unset cap is never checked.
pub fn caps_honoured(
    requested: DuckDbCaps,
    reported: &DuckDbSettings,
) -> Result<(), CapNotHonoured> {
    if let Some(mb) = requested.memory_limit_mb {
        if mebibytes_of(&reported.memory_limit) != Some(mb) {
            return Err(CapNotHonoured {
                setting: "memory_limit",
                requested: format!("{mb} MiB"),
                reported: reported.memory_limit.clone(),
            });
        }
    }
    match requested.threads {
        Some(threads) if threads != reported.threads => Err(CapNotHonoured {
            setting: "threads",
            requested: threads.to_string(),
            reported: reported.threads.to_string(),
        }),
        _ => Ok(()),
    }
}

/// Bytes in one binary unit of a DuckDB size.
const KIB: f64 = 1024.0;
const MIB: f64 = KIB * KIB;
const GIB: f64 = MIB * KIB;

/// A DuckDB size (`<number> <unit>`, binary or decimal units) in whole MiB,
/// rounded; `None` when it is not a size.
fn mebibytes_of(size: &str) -> Option<u64> {
    let (number, unit) = size.trim().split_once(' ')?;
    let number: f64 = number.parse().ok()?;
    let bytes_per_unit: f64 = match unit.trim() {
        "bytes" | "B" => 1.0,
        "KiB" => KIB,
        "MiB" => MIB,
        "GiB" => GIB,
        "KB" => 1e3,
        "MB" => 1e6,
        "GB" => 1e9,
        _ => return None,
    };
    let mebibytes = (number * bytes_per_unit / MIB).round();
    (mebibytes.is_finite() && mebibytes >= 0.0).then_some(mebibytes as u64)
}

/// Where DuckDB keeps a database's write-ahead log: beside it, as `<database>.wal`.
/// An open replays whatever log it finds there, even one written for another
/// file, and consumes it, so a new copy of the index must not meet an old log.
#[must_use]
pub fn write_ahead_log_path(db_path: &Path) -> PathBuf {
    let mut log = db_path.as_os_str().to_owned();
    log.push(".wal");
    log.into()
}

/// Why the store can no longer be used (`indexer.store.unusable.reason`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnusableReason {
    /// A thread panicked while holding the connection: its state is unknown.
    MutexPoisoned,
}

impl UnusableReason {
    /// The event's `reason` token.
    pub const fn token(self) -> &'static str {
        match self {
            Self::MutexPoisoned => "mutex_poisoned",
        }
    }
}

impl IndexStoreAdapter {
    /// Open the index store at `db_path` under DuckDB's default caps.
    pub fn open(db_path: &Path) -> Result<Self, IndexStoreError> {
        Self::open_capped(db_path, DuckDbCaps::default())
    }

    /// Open an existing `index.duckdb` strictly read-only (D4 / `openlore-labeler`).
    ///
    /// Runs NO migrations, creates NO directories, and opens DuckDB with
    /// `AccessMode::ReadOnly` so the handle is incapable of mutating `db_path`.
    pub fn open_read_only(db_path: &Path) -> Result<Self, IndexStoreError> {
        let config = duckdb::Config::default()
            .access_mode(duckdb::AccessMode::ReadOnly)
            .map_err(|err| IndexStoreError::QueryFailed {
                message: format!(
                    "configure read-only DuckDB for {}: {err}",
                    db_path.display()
                ),
            })?;
        let conn = Connection::open_with_flags(db_path, config).map_err(|err| {
            IndexStoreError::QueryFailed {
                message: format!(
                    "open index.duckdb read-only at {}: {err}",
                    db_path.display()
                ),
            }
        })?;
        let artifacts_root = db_path
            .parent()
            .map(|p| p.join("indexed_claims"))
            .unwrap_or_else(|| PathBuf::from("indexed_claims"));
        Ok(Self {
            conn: Arc::new(Mutex::new(conn)),
            artifacts_root,
            caps: DuckDbCaps::default(),
        })
    }

    /// Why the store can no longer be used, if it cannot (ADR-080 §7): a
    /// poisoned connection mutex. `None` = usable.
    #[must_use]
    pub fn unusable_reason(&self) -> Option<UnusableReason> {
        self.conn
            .is_poisoned()
            .then_some(UnusableReason::MutexPoisoned)
    }

    /// TEST-FAULT seam (`OPENLORE_INDEXER_TEST_FAULT=store_poisoned`, debug
    /// builds only): poison the connection mutex the way a panic under the
    /// lock would.
    pub fn poison_for_test_fault(&self) {
        let conn = Arc::clone(&self.conn);
        let _ = std::thread::spawn(move || {
            let _held = conn.lock();
            panic!("test fault: the index store's connection mutex is poisoned");
        })
        .join();
    }

    /// The store's fingerprint (scale-to-zero-hosting D-STZ-8): claim count,
    /// distinct author count, XOR of a 64-bit hash of every CID. One read-only
    /// query; it returns no claim data.
    pub fn fingerprint(&self) -> Result<ports::IndexFingerprint, IndexStoreError> {
        self.lock()?
            .query_row(FINGERPRINT_SQL, [], |row| {
                Ok(ports::IndexFingerprint {
                    claims: row.get(0)?,
                    authors: row.get(1)?,
                    cid_hash_xor: row.get(2)?,
                })
            })
            .map_err(|err| IndexStoreError::QueryFailed {
                message: format!("fingerprint: {err}"),
            })
    }

    /// Read every row of every column a search reads. DuckDB checks a block's
    /// checksum only when it reads the block, so an open proves nothing about the
    /// data, and neither does a `count(*)`, which the row groups answer. This is
    /// the read that makes a damaged file say so. An index block is out of its
    /// reach: only a lookup that lands on one reads it. Read-only.
    pub fn read_through(&self) -> Result<(), IndexStoreError> {
        let conn = self.lock()?;
        READ_THROUGH_SQL.into_iter().try_for_each(|sql| {
            conn.query_row(sql, [], |_row| Ok(()))
                .map_err(|err| IndexStoreError::QueryFailed {
                    message: format!("read through: {err}"),
                })
        })
    }

    /// When a pass last deleted a claim from this index, if ever (ADR-016 D9).
    /// Read-only.
    pub fn last_claim_deletion_at(&self) -> Result<Option<i64>, IndexStoreError> {
        purge::last_claim_deletion_at(self)
    }

    /// What DuckDB reports for the capped settings now.
    fn reported_settings(conn: &Connection) -> Result<DuckDbSettings, duckdb::Error> {
        conn.query_row(
            "SELECT current_setting('memory_limit'), CAST(current_setting('threads') AS BIGINT)",
            [],
            |row| {
                Ok(DuckDbSettings {
                    memory_limit: row.get::<_, String>(0)?,
                    threads: u64::try_from(row.get::<_, i64>(1)?).unwrap_or_default(),
                })
            },
        )
    }

    /// Open the index store at `db_path` with DuckDB's `caps` applied; run
    /// pending migrations; prepare the colocated `indexed_claims/` artifact
    /// directory. Idempotent across reopens.
    pub fn open_capped(db_path: &Path, caps: DuckDbCaps) -> Result<Self, IndexStoreError> {
        if let Some(parent) = db_path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent).map_err(|err| {
                    IndexStoreError::SchemaMigrationFailed {
                        message: format!("create index db parent dir: {err}"),
                    }
                })?;
            }
        }

        let mut conn =
            Connection::open(db_path).map_err(|err| IndexStoreError::SchemaMigrationFailed {
                message: format!("open index.duckdb at {}: {err}", db_path.display()),
            })?;
        apply_caps(&conn, caps)?;

        schema::run_migrations(&mut conn)?;

        // Colocate `indexed_claims/` next to the DB file (data-models.md
        // §"On-disk artifact format"): `<index dir>/indexed_claims/<did>/<cid>.json`.
        let artifacts_root = db_path
            .parent()
            .map(|p| p.join("indexed_claims"))
            .unwrap_or_else(|| PathBuf::from("indexed_claims"));
        fs::create_dir_all(&artifacts_root).map_err(|err| {
            IndexStoreError::SchemaMigrationFailed {
                message: format!(
                    "create indexed_claims dir {}: {err}",
                    artifacts_root.display()
                ),
            }
        })?;

        Ok(Self {
            conn: Arc::new(Mutex::new(conn)),
            artifacts_root,
            caps,
        })
    }

    /// The colocated artifact path for one indexed claim:
    /// `indexed_claims/<did_to_fs_segment>/<cid>.json` (RELATIVE to the index
    /// dir; stored verbatim in `signed_record_path`). Mirrors the slice-03
    /// `peer_claims/<did>/<cid>.json` partition.
    fn artifact_rel_path(claim: &IndexedClaim) -> String {
        format!(
            "indexed_claims/{}/{}.json",
            did_to_fs_segment(&claim.author_did.0),
            claim.cid.0
        )
    }

    /// Write the verified claim's JSON artifact under the per-author partition
    /// (`<cid>.json.tmp` → fsync → rename; the slice-01 POSIX-atomic pattern).
    fn write_artifact(&self, claim: &IndexedClaim) -> Result<(), IndexStoreError> {
        let dir = self
            .artifacts_root
            .join(did_to_fs_segment(&claim.author_did.0));
        fs::create_dir_all(&dir).map_err(|err| IndexStoreError::WriteFailed {
            cid: claim.cid.clone(),
            message: format!("create artifact dir {}: {err}", dir.display()),
        })?;

        let payload = serde_json::to_vec_pretty(&artifact_json(claim)).map_err(|err| {
            IndexStoreError::WriteFailed {
                cid: claim.cid.clone(),
                message: format!("serialize artifact: {err}"),
            }
        })?;

        let final_path = dir.join(format!("{}.json", claim.cid.0));
        let tmp_path = dir.join(format!("{}.json.tmp", claim.cid.0));
        write_atomic(&tmp_path, &final_path, &payload).map_err(|err| IndexStoreError::WriteFailed {
            cid: claim.cid.clone(),
            message: err,
        })
    }

    /// Lock the shared connection, mapping a poisoned mutex to a query error.
    fn lock(&self) -> Result<std::sync::MutexGuard<'_, Connection>, IndexStoreError> {
        self.conn.lock().map_err(|_| IndexStoreError::QueryFailed {
            message: "index connection mutex poisoned".to_string(),
        })
    }

    /// Run a per-claim attributed SELECT with an EXPLICIT `author_did` projection
    /// (anti-merging; NEVER an author-eliding aggregate) bound by one parameter.
    ///
    /// Each returned row carries its typed `references` from the
    /// `indexed_claim_references` child table (a SAME-store read keyed by the row's
    /// own `referencing_cid`) so the PURE `appview_domain::compose_results`
    /// counter/retract annotation (OD-AV-7 / AVC-6) can fire. The references of
    /// the whole row set are read in ONE query over the SAME bounded row set
    /// ([`bounded_row_set`]), never one query per row, then attached by the pure
    /// [`attach_references`]. It NEVER elides `author_did`: each row keeps its own
    /// attribution; the reference rows only carry `(referenced_cid, ref_type)`.
    fn select_rows(
        &self,
        where_clause: &str,
        bind: &str,
    ) -> Result<Vec<IndexedClaim>, IndexStoreError> {
        let conn = self.lock()?;
        let row_set = bounded_row_set(where_clause);
        let claims = query_all(
            &conn,
            &format!(
                "SELECT author_did, cid, subject, predicate, object, confidence, \
                        composed_at, verified_against, COALESCE(provenance, 'app-signed') \
                 {row_set}"
            ),
            bind,
            "index",
            row_to_indexed_claim,
        )?;
        let references = query_all(
            &conn,
            &format!(
                "SELECT r.referencing_cid, r.referenced_cid, r.ref_type \
                 FROM indexed_claim_references AS r \
                 JOIN (SELECT cid {row_set}) AS matched ON r.referencing_cid = matched.cid"
            ),
            bind,
            "references",
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                ))
            },
        )?;
        let decoded = references
            .into_iter()
            .filter_map(|(referencing, referenced, token)| {
                reference_type_from_wire(&token).map(|ref_type| {
                    (
                        Cid(referencing),
                        ClaimReference {
                            ref_type,
                            cid: Cid(referenced),
                        },
                    )
                })
            });
        Ok(attach_references(claims, decoded))
    }
}

/// The bounded row set one search reads: its predicate, its order and its cap.
/// The ONE source both the row query and the references query select from, so
/// the two can never read different rows.
fn bounded_row_set(where_clause: &str) -> String {
    format!("FROM indexed_claims WHERE {where_clause} ORDER BY cid LIMIT {SEARCH_ROWS_READ}")
}

/// Prepare `sql`, run it bound by `bind`, and decode every row; `what` names
/// the query in the error.
fn query_all<T>(
    conn: &Connection,
    sql: &str,
    bind: &str,
    what: &str,
    decode: impl FnMut(&duckdb::Row<'_>) -> duckdb::Result<T>,
) -> Result<Vec<T>, IndexStoreError> {
    let failed = |step: &str, err: duckdb::Error| IndexStoreError::QueryFailed {
        message: format!("{step} {what} query: {err}"),
    };
    let mut stmt = conn.prepare(sql).map_err(|err| failed("prepare", err))?;
    let rows = stmt
        .query_map(duckdb::params![bind], decode)
        .map_err(|err| failed("run", err))?;
    rows.collect::<duckdb::Result<Vec<T>>>()
        .map_err(|err| failed("decode", err))
}

/// PURE: give each claim the references whose `referencing_cid` is its own CID,
/// ordered by `referenced_cid` then `ref_type` (the wire token, as the column
/// sorts); a claim nothing references from gets an empty list. Claims keep
/// their order; a reference whose claim is not among them is dropped.
fn attach_references(
    claims: Vec<IndexedClaim>,
    references: impl IntoIterator<Item = (Cid, ClaimReference)>,
) -> Vec<IndexedClaim> {
    let mut by_claim: HashMap<Cid, Vec<ClaimReference>> = HashMap::new();
    for (referencing, reference) in references {
        by_claim.entry(referencing).or_default().push(reference);
    }
    claims
        .into_iter()
        .map(|claim| {
            let mut references = by_claim.remove(&claim.cid).unwrap_or_default();
            references.sort_by(|a, b| reference_order(a).cmp(&reference_order(b)));
            IndexedClaim {
                references,
                ..claim
            }
        })
        .collect()
}

/// The order references take within one claim: `referenced_cid`, then `ref_type`.
fn reference_order(reference: &ClaimReference) -> (&str, &'static str) {
    (&reference.cid.0, reference_type_wire(reference.ref_type))
}

/// Apply each set cap to the freshly opened connection (B9).
fn apply_caps(conn: &Connection, caps: DuckDbCaps) -> Result<(), IndexStoreError> {
    let statements = caps
        .memory_limit_mb
        .map(|mb| format!("SET memory_limit = '{mb}MiB';"))
        .into_iter()
        .chain(
            caps.threads
                .map(|threads| format!("SET threads = {threads};")),
        );
    for statement in statements {
        conn.execute_batch(&statement)
            .map_err(|err| IndexStoreError::SchemaMigrationFailed {
                message: format!("apply DuckDB cap `{statement}`: {err}"),
            })?;
    }
    Ok(())
}

/// Parse a `ref_type` wire token (the `indexed_claim_references` CHECK domain) back
/// into a [`ReferenceType`]. The inverse of [`reference_type_wire`]; an unknown
/// token (impossible under the CHECK constraint) is skipped, not panicked.
fn reference_type_from_wire(token: &str) -> Option<ReferenceType> {
    match token {
        "retracts" => Some(ReferenceType::Retracts),
        "corrects" => Some(ReferenceType::Corrects),
        "counters" => Some(ReferenceType::Counters),
        "supersedes" => Some(ReferenceType::Supersedes),
        _ => None,
    }
}

impl IndexStorePort for IndexStoreAdapter {
    fn probe(&self) -> ProbeOutcome {
        // Earned-Trust probe (ADR-009 / ADR-025): two arms run BEFORE the gauntlet
        // trusts this store. (1) the schema version must match what this binary
        // knows how to read; (2) the substrate must HONOR fsync — a tmpfs/
        // overlayfs/DrvFs durability no-op is a substrate LIE the indexer must
        // refuse (DESIGN §6.3, AV-6). Mirrors the slice-01 `adapter-duckdb` probe.
        let conn = match self.conn.lock() {
            Ok(c) => c,
            Err(_) => {
                return ProbeOutcome::Refused {
                    reason: ProbeRefusalReason::StorageFsyncUnreliable,
                    detail: "index connection mutex poisoned".to_string(),
                    structured: serde_json::json!({"adapter": "index_store"}),
                };
            }
        };
        // Arm 0: the DuckDB caps are honoured (B9: read back what was set).
        let honoured = Self::reported_settings(&conn)
            .map_err(|err| CapNotHonoured {
                setting: "memory_limit/threads",
                requested: format!("{:?}", self.caps),
                reported: format!("unreadable: {err}"),
            })
            .and_then(|reported| caps_honoured(self.caps, &reported));
        if let Err(cap) = honoured {
            return ProbeOutcome::Refused {
                reason: ProbeRefusalReason::IndexerConfigInvalid,
                detail: format!(
                    "DuckDB {} is {} but {} was set",
                    cap.setting, cap.reported, cap.requested
                ),
                structured: serde_json::json!({
                    "adapter": "index_store",
                    "setting": cap.setting,
                    "requested": cap.requested,
                    "reported": cap.reported,
                }),
            };
        }
        // Arm 1: schema version.
        match schema::read_version(&conn) {
            Ok(v) if v == schema::LATEST_VERSION => {}
            Ok(v) => {
                return ProbeOutcome::Refused {
                    reason: ProbeRefusalReason::StorageSchemaMismatch,
                    detail: format!(
                        "index.duckdb schema version {v} != expected {}",
                        schema::LATEST_VERSION
                    ),
                    structured: serde_json::json!({
                        "adapter": "index_store",
                        "found": v,
                        "expected": schema::LATEST_VERSION,
                    }),
                };
            }
            Err(err) => {
                return ProbeOutcome::Refused {
                    reason: ProbeRefusalReason::StorageSchemaMismatch,
                    detail: format!("could not read index schema version: {err}"),
                    structured: serde_json::json!({"adapter": "index_store"}),
                };
            }
        }
        drop(conn);

        // Arm 2: fsync honored on the durability medium (the substrate-lie check).
        // The indexer writes its `<cid>.json` artifacts under `artifacts_root`, so
        // that is the medium whose durability the probe must trust.
        probe_fsync_honored(
            &self.artifacts_root,
            detect_fsync_honesty(&self.artifacts_root),
        )
    }

    fn upsert(&self, claim: &IndexedClaim) -> Result<(), IndexStoreError> {
        // Write the JSON artifact first (the authoritative on-disk record), then
        // index the row. De-dup by CID only (ADR-025): an INSERT OR REPLACE on
        // the CID PK leaves exactly one row per CID.
        self.write_artifact(claim)?;
        let signed_record_path = Self::artifact_rel_path(claim);

        // One claim's rows are replaced in ONE transaction (fix-indexer-follow-ups
        // D3): any failing statement rolls back the whole upsert, so the prior
        // version stays whole. No cross-claim transaction: earlier claims of the
        // pass stay committed (ADR-078 §2). The artifact above cannot join it; a
        // stray artifact for a rolled-back CID is overwritten on retry.
        let mut conn = self.lock()?;
        let transaction = conn
            .transaction()
            .map_err(|err| write_failed(claim, format!("begin transaction: {err}")))?;
        replace_claim_rows(&transaction, claim, &signed_record_path)?;
        transaction
            .commit()
            .map_err(|err| write_failed(claim, format!("commit: {err}")))
    }

    /// The claim and the repo names its texts carry, in the SAME transaction
    /// (ADR-016 D9): a claim is never in the index for even one commit
    /// without the names the "Out" sweep reads it by.
    fn upsert_naming(
        &self,
        claim: &IndexedClaim,
        repos: &ports::claim_domain::repo_names::ClaimRepos,
    ) -> Result<(), IndexStoreError> {
        self.write_artifact(claim)?;
        let signed_record_path = Self::artifact_rel_path(claim);
        let mut conn = self.lock()?;
        let transaction = conn
            .transaction()
            .map_err(|err| write_failed(claim, format!("begin transaction: {err}")))?;
        replace_claim_rows(&transaction, claim, &signed_record_path)?;
        crate::purge::replace_claim_repos(&transaction, &claim.cid.0, repos)?;
        transaction
            .commit()
            .map_err(|err| write_failed(claim, format!("commit: {err}")))
    }

    fn indexed_repos(&self) -> Result<BTreeSet<RepoName>, IndexStoreError> {
        crate::purge::indexed_repos(self)
    }
    fn repo_rows(&self) -> Result<BTreeMap<RepoName, RepoRow>, IndexStoreError> {
        crate::purge::repo_rows(self)
    }
    fn write_repo_row(&self, name: &RepoName, row: RepoRow) -> Result<(), IndexStoreError> {
        crate::purge::write_repo_row(self, name, row)
    }

    fn checkpoint(&self) -> Result<(), IndexStoreError> {
        self.lock()?
            .execute_batch("CHECKPOINT")
            .map_err(|err| IndexStoreError::QueryFailed {
                message: format!("checkpoint: {err}"),
            })
    }
}

/// The fingerprint's one read (D-STZ-46). It must stay one literal: a separate
/// `count(*)` would name no `author_did`, and the anti-merging scan would flag it.
///
/// The hash is the low half of the CID's MD5, because MD5 fixes the value;
/// DuckDB's own `hash()` is free to change between releases. `bit_xor` over no
/// rows is NULL, so `COALESCE` gives an empty index the zero fingerprint.
const FINGERPRINT_SQL: &str = "SELECT count(*), count(DISTINCT author_did), \
     COALESCE(bit_xor(md5_number_lower(cid)), 0) FROM indexed_claims";

/// [`IndexStoreAdapter::read_through`]'s two reads, one per table a search reads.
/// A sum, so every value is decoded and no row comes back.
const READ_THROUGH_SQL: [&str; 2] = [
    "SELECT sum(length(author_did) + length(cid) + length(subject) + length(predicate) \
         + length(object) + length(verified_against) + length(COALESCE(provenance, '')) \
         + CAST(confidence AS BIGINT) + CAST(epoch(composed_at) AS BIGINT)) FROM indexed_claims",
    "SELECT sum(length(referencing_cid) + length(referenced_cid) + length(ref_type)) \
         FROM indexed_claim_references",
];

/// The most rows one search answers with (ADR-083 §3).
pub const SEARCH_ROW_CAP: usize = 1000;

/// The most rows one read returns: the cap plus one, so a reader can tell a
/// search that was cut from one that matched exactly [`SEARCH_ROW_CAP`]. The
/// bound is the SQL `LIMIT`, never a filter over an unbounded read.
const SEARCH_ROWS_READ: usize = SEARCH_ROW_CAP + 1;

/// The read side (B7): every method only SELECTs, so the whole store is left
/// exactly as it was found (unbounded-preservation).
impl IndexReadPort for IndexStoreAdapter {
    fn query_by_object(&self, object: &str) -> Result<Vec<IndexedClaim>, IndexStoreError> {
        self.select_rows("object = ?", object)
    }

    /// A contributor is matched on the BARE DID (ADR-079 / AC-005.3): rows stored
    /// under the bare DID (self-attested) and under any `bare#fragment` key
    /// (app-signed) both belong to them. `starts_with`, not `LIKE`, so `%` / `_`
    /// in a DID are never wildcards.
    fn query_by_contributor(&self, did: &Did) -> Result<Vec<IndexedClaim>, IndexStoreError> {
        self.select_rows(
            "author_did = $1 OR starts_with(author_did, $1 || '#')",
            bare_did(&did.0),
        )
    }

    fn query_by_subject(&self, subject: &str) -> Result<Vec<IndexedClaim>, IndexStoreError> {
        self.select_rows("subject = ?", subject)
    }

    fn get_by_cid(&self, cid: &Cid) -> Result<Option<IndexedClaim>, IndexStoreError> {
        Ok(self.select_rows("cid = ?", &cid.0)?.into_iter().next())
    }

    /// One bounded read (the `LIMIT` is the cap): a length pre-filter, then
    /// DuckDB's `levenshtein` within `max_distance`, closest first.
    fn objects_near(
        &self,
        object: &str,
        max_distance: usize,
    ) -> Result<Vec<String>, IndexStoreError> {
        let conn = self.lock()?;
        let near = |err: duckdb::Error| IndexStoreError::QueryFailed {
            message: format!("near objects: {err}"),
        };
        let mut stmt = conn
            .prepare(&format!(
                "SELECT object FROM (SELECT DISTINCT object FROM indexed_claims \
                   WHERE abs(length(object) - length($1)) <= $2) \
                 WHERE levenshtein(object, $1) <= $2 \
                 ORDER BY levenshtein(object, $1), object LIMIT {NEAR_OBJECTS_CAP}"
            ))
            .map_err(near)?;
        let distance = i64::try_from(max_distance).unwrap_or(i64::MAX);
        let rows = stmt
            .query_map(duckdb::params![object, distance], |row| {
                row.get::<_, String>(0)
            })
            .map_err(near)?;
        rows.map(|row| row.map_err(near)).collect()
    }
}

/// Read feed/labeler-relevant `indexed_claims` joined with `retracts` rows from
/// `indexed_claim_references` on an already-locked DuckDB connection (atomic
/// snapshot shared by feed and labeler read ports).
///
/// Pushes the eligibility filter into SQL: only `self-attested` claims and
/// retraction-marker claims (which may carry any provenance) can affect feed
/// eligibility or label state, and only `ref_type = 'retracts'` references
/// participate in author-self-retraction.
fn read_claims_with_references(conn: &Connection) -> Result<Vec<IndexedClaim>, IndexStoreError> {
    let failed = |what: &'static str| {
        move |err: duckdb::Error| IndexStoreError::QueryFailed {
            message: format!("{what}: {err}"),
        }
    };

    let mut claim_stmt = conn
        .prepare(
            "SELECT author_did, cid, subject, predicate, object, confidence, \
                    composed_at, verified_against, COALESCE(provenance, 'app-signed') \
             FROM indexed_claims \
             WHERE COALESCE(provenance, 'app-signed') = 'self-attested' \
                OR cid IN ( \
                    SELECT referencing_cid \
                    FROM indexed_claim_references \
                    WHERE ref_type = 'retracts' \
                ) \
             ORDER BY cid",
        )
        .map_err(failed("prepare claims snapshot"))?;
    let claims: Vec<IndexedClaim> = claim_stmt
        .query_map([], row_to_indexed_claim)
        .map_err(failed("run claims snapshot"))?
        .collect::<duckdb::Result<Vec<_>>>()
        .map_err(failed("decode claims snapshot"))?;

    let mut ref_stmt = conn
        .prepare(
            "SELECT referencing_cid, referenced_cid, ref_type \
             FROM indexed_claim_references \
             WHERE ref_type = 'retracts'",
        )
        .map_err(failed("prepare references snapshot"))?;
    let raw_refs: Vec<(String, String, String)> = ref_stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
            ))
        })
        .map_err(failed("run references snapshot"))?
        .collect::<duckdb::Result<Vec<_>>>()
        .map_err(failed("decode references snapshot"))?;
    let decoded_refs = raw_refs
        .into_iter()
        .filter_map(|(referencing, referenced, token)| {
            reference_type_from_wire(&token).map(|ref_type| {
                (
                    Cid(referencing),
                    ClaimReference {
                        ref_type,
                        cid: Cid(referenced),
                    },
                )
            })
        });
    Ok(attach_references(claims, decoded_refs))
}

/// Strictly read-only atomic claims snapshot port for `openlore-labeler` (D4):
/// reads `indexed_claims` and `indexed_claim_references` under a SINGLE
/// `self.lock()?` acquisition without mutating the store.
impl LabelClaimReadPort for IndexStoreAdapter {
    fn read_claims_snapshot(&self) -> Result<Vec<IndexedClaim>, IndexStoreError> {
        let conn = self.lock()?;
        read_claims_with_references(&conn)
    }
}

/// Strictly read-only atomic feed snapshot port (D8): reads both claims (with
/// full provenance, `verified_against`, and `references`) and recent public
/// Bluesky posts under a SINGLE `self.lock()?` acquisition so an ingest pass
/// cannot interleave between the two tables.
impl FeedIndexReadPort for IndexStoreAdapter {
    fn read_feed_snapshot(&self, max_posts: usize) -> Result<FeedSnapshot, IndexStoreError> {
        let conn = self.lock()?;
        let failed = |what: &'static str| {
            move |err: duckdb::Error| IndexStoreError::QueryFailed {
                message: format!("{what}: {err}"),
            }
        };

        let claims = read_claims_with_references(&conn)?;

        let limit = i64::try_from(max_posts).unwrap_or(i64::MAX);
        let mut post_stmt = conn
            .prepare(
                "SELECT post_uri, author_did, indexed_at \
                 FROM indexed_bsky_posts \
                 ORDER BY indexed_at DESC, post_uri DESC \
                 LIMIT ?",
            )
            .map_err(failed("prepare feed posts snapshot"))?;
        let posts: Vec<FeedPostRow> = post_stmt
            .query_map(duckdb::params![limit], |row| {
                Ok(FeedPostRow {
                    post_uri: row.get(0)?,
                    author_did: row.get(1)?,
                    indexed_at_ms: row.get(2)?,
                })
            })
            .map_err(failed("run feed posts snapshot"))?
            .collect::<duckdb::Result<Vec<_>>>()
            .map_err(failed("decode feed posts snapshot"))?;

        Ok(FeedSnapshot { claims, posts })
    }
}

/// Write-side port for ingesting recent public Bluesky posts into
/// `indexed_bsky_posts` (D6). Idempotent upsert keyed on `post_uri`.
impl FeedPostStorePort for IndexStoreAdapter {
    fn upsert_bsky_posts(&self, posts: &[FeedPostRow]) -> Result<(), IndexStoreError> {
        if posts.is_empty() {
            return Ok(());
        }
        let mut conn = self.lock()?;
        let failed = |what: &'static str| {
            move |err: duckdb::Error| IndexStoreError::QueryFailed {
                message: format!("{what}: {err}"),
            }
        };
        let tx = conn
            .transaction()
            .map_err(failed("begin bsky posts upsert tx"))?;
        for post in posts {
            if post.post_uri.trim().is_empty() || post.author_did.trim().is_empty() {
                return Err(IndexStoreError::QueryFailed {
                    message: format!(
                        "refusing empty post_uri or author_did in indexed_bsky_posts upsert: {post:?}"
                    ),
                });
            }
            tx.execute(
                "INSERT INTO indexed_bsky_posts (post_uri, author_did, indexed_at) \
                 VALUES (?, ?, ?) \
                 ON CONFLICT (post_uri) DO UPDATE SET \
                    author_did = excluded.author_did, \
                    indexed_at = excluded.indexed_at",
                duckdb::params![post.post_uri, post.author_did, post.indexed_at_ms],
            )
            .map_err(failed("upsert indexed_bsky_posts"))?;
        }
        tx.commit().map_err(failed("commit bsky posts upsert tx"))
    }
}

/// Replace `claim`'s row and its evidence/reference children idempotently
/// (de-dup by CID PK). The row is updated in place, never deleted: DuckDB's
/// foreign-key check still sees children deleted earlier in the same
/// transaction, and it rewrites an update of an INDEXED column as delete +
/// insert. The indexed columns (author, subject, object, composed_at) are part
/// of the content the CID addresses, so for one CID they never change. Each distinct reference is inserted once: a remote
/// record may list one twice, and the references PK forbids a repeat.
fn replace_claim_rows(
    conn: &Connection,
    claim: &IndexedClaim,
    signed_record_path: &str,
) -> Result<(), IndexStoreError> {
    let execute = |sql: &str, params: &[&dyn duckdb::ToSql], what: &str| {
        conn.execute(sql, params)
            .map(drop)
            .map_err(|err| write_failed(claim, format!("{what}: {err}")))
    };
    execute(
        "DELETE FROM indexed_claim_evidence WHERE cid = ?",
        duckdb::params![claim.cid.0],
        "clear evidence",
    )?;
    execute(
        "DELETE FROM indexed_claim_references WHERE referencing_cid = ?",
        duckdb::params![claim.cid.0],
        "clear references",
    )?;
    execute(
        "INSERT INTO indexed_claims (\
            cid, author_did, subject, predicate, object, confidence, \
            composed_at, indexed_at, source_pds, signed_record_path, verified_against, \
            provenance\
         ) VALUES (?, ?, ?, ?, ?, ?, ?, now(), ?, ?, ?, ?) \
         ON CONFLICT (cid) DO UPDATE SET \
            predicate = excluded.predicate, confidence = excluded.confidence, \
            indexed_at = excluded.indexed_at, source_pds = excluded.source_pds, \
            signed_record_path = excluded.signed_record_path, \
            verified_against = excluded.verified_against, provenance = excluded.provenance",
        duckdb::params![
            claim.cid.0,
            claim.author_did.0,
            claim.subject,
            claim.predicate,
            claim.object,
            claim.confidence,
            claim.composed_at,
            // source_pds is pull provenance; the IndexedClaim does not carry
            // it (it is on RawRecord). The verified marker stands as proof;
            // record an empty-safe provenance sentinel here for the NOT NULL.
            "network",
            signed_record_path,
            claim.verified_against.0,
            provenance_column(claim.provenance),
        ],
        "upsert row",
    )?;
    for (ordinal, evidence) in claim.evidence.iter().enumerate() {
        execute(
            "INSERT INTO indexed_claim_evidence (cid, evidence, ordinal) VALUES (?, ?, ?)",
            duckdb::params![claim.cid.0, evidence, ordinal as i32],
            "insert evidence",
        )?;
    }
    for reference in distinct_references(&claim.references) {
        execute(
            "INSERT INTO indexed_claim_references \
                (referencing_cid, referenced_cid, ref_type) VALUES (?, ?, ?)",
            duckdb::params![
                claim.cid.0,
                reference.cid.0,
                reference_type_wire(reference.ref_type)
            ],
            "insert reference",
        )?;
    }
    Ok(())
}

// -----------------------------------------------------------------------------
// Pure helpers (free functions; no I/O except where wired through the adapter)
// -----------------------------------------------------------------------------

/// The bare DID of an author key id: the text before the first `#`
/// (`did:plc:x#org.openlore.application` ⇒ `did:plc:x`; a bare DID is itself).
fn bare_did(author_did: &str) -> &str {
    author_did.split('#').next().unwrap_or(author_did)
}

/// Map one `indexed_claims` row (the SAFE attributed projection) into an
/// `IndexedClaim`. `author_did` is NON-`Option` (the column is `NOT NULL`).
/// `evidence`/`references` are not rehydrated for the walking-skeleton search
/// path (the artifact carries them); they are empty here and filled by the
/// broader query surface in later steps.
fn row_to_indexed_claim(row: &duckdb::Row<'_>) -> duckdb::Result<IndexedClaim> {
    Ok(IndexedClaim {
        author_did: Did(row.get::<_, String>(0)?),
        cid: Cid(row.get::<_, String>(1)?),
        subject: row.get::<_, String>(2)?,
        predicate: row.get::<_, String>(3)?,
        object: row.get::<_, String>(4)?,
        confidence: row.get::<_, f64>(5)?,
        composed_at: row.get::<_, DateTime<Utc>>(6)?,
        verified_against: KeyId(row.get::<_, String>(7)?),
        evidence: Vec::new(),
        references: Vec::new(),
        relationship: AuthorRelationship::NetworkUnfollowed,
        provenance: PeerClaimProvenance::from_column(&row.get::<_, String>(8)?),
    })
}

/// The `provenance` column value (the same domain as `peer_claims.provenance`).
fn provenance_column(provenance: PeerClaimProvenance) -> &'static str {
    match provenance {
        PeerClaimProvenance::AppSigned => "app-signed",
        PeerClaimProvenance::SelfAttested => "self-attested",
    }
}

/// The JSON artifact body for an indexed claim (the verified network record, as
/// stored at `indexed_claims/<did>/<cid>.json`).
fn artifact_json(claim: &IndexedClaim) -> serde_json::Value {
    let mut artifact = serde_json::json!({
        "cid": claim.cid.0,
        "author_did": claim.author_did.0,
        "subject": claim.subject,
        "predicate": claim.predicate,
        "object": claim.object,
        "confidence": claim.confidence,
        "composedAt": claim.composed_at.to_rfc3339(),
        "verified_against": claim.verified_against.0,
        "evidence": claim.evidence,
        "references": claim
            .references
            .iter()
            .map(reference_json)
            .collect::<Vec<_>>(),
    });
    // App-signed artifacts stay byte-identical; only a self-attested one says so.
    if claim.provenance == PeerClaimProvenance::SelfAttested {
        artifact["provenance"] = serde_json::json!(provenance_column(claim.provenance));
    }
    artifact
}

fn reference_json(reference: &ClaimReference) -> serde_json::Value {
    serde_json::json!({
        "type": reference_type_wire(reference.ref_type),
        "cid": reference.cid.0,
    })
}

/// The lexicon wire token for a reference type (the `ref_type` CHECK domain).
fn reference_type_wire(ref_type: ReferenceType) -> &'static str {
    match ref_type {
        ReferenceType::Retracts => "retracts",
        ReferenceType::Corrects => "corrects",
        ReferenceType::Counters => "counters",
        ReferenceType::Supersedes => "supersedes",
    }
}

/// DID → filesystem-safe partition segment (colons → underscores). The single
/// source of truth the acceptance harness + this adapter agree on (mirrors the
/// slice-03 `peer_claims/<encoded_did>/` encoding).
fn did_to_fs_segment(did: &str) -> String {
    did.replace(':', "_")
}

/// Build a `WriteFailed` error for `claim` with `message`.
fn write_failed(claim: &IndexedClaim, message: String) -> IndexStoreError {
    IndexStoreError::WriteFailed {
        cid: claim.cid.clone(),
        message,
    }
}

/// The substrate-durability verdict the fsync-honesty probe acts on: does the
/// medium HONOR fsync, or is it a silent no-op (tmpfs/overlayfs/DrvFs)?
///
/// Extracted as an explicit ADT so the load-bearing refusal decision is a PURE
/// function of the verdict — unit-testable without process-global env state
/// (mirrors the slice-01 probe's railway shape, made data-explicit).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FsyncHonesty {
    /// The medium persists fsynced writes durably (a real, durable filesystem).
    Honored,
    /// The medium SILENTLY no-ops fsync (the container substrate lie, DESIGN §6.3)
    /// — a tmpfs/overlayfs/WSL2-DrvFs durability no-op. The indexer must refuse.
    SilentNoop,
}

/// Detect whether `dir`'s substrate honors fsync.
///
/// ## Limitation (mirrors the slice-01 `adapter-duckdb` probe inline note)
///
/// Detecting that the kernel SILENTLY no-ops fsync on tmpfs/overlayfs/WSL2-DrvFs
/// requires platform-specific kernel cooperation we don't have at the userspace
/// boundary. The pragmatic check is the fsync round-trip in [`probe_fsync_honored`]
/// (the file persists across an explicit `sync_all`); BEYOND that, the
/// `OPENLORE_INDEXER_FORCE_FSYNC_NOOP` seam lets an operator (and the AV-6
/// acceptance harness) assert the no-op verdict the probe would reach on a known
/// lying substrate, so the refusal path is exercised deterministically across CI
/// + macOS + Linux where a real tmpfs mount is not portable.
fn detect_fsync_honesty(_dir: &Path) -> FsyncHonesty {
    if std::env::var_os("OPENLORE_INDEXER_FORCE_FSYNC_NOOP").is_some() {
        return FsyncHonesty::SilentNoop;
    }
    FsyncHonesty::Honored
}

/// The fsync-honesty probe arm: do a REAL fsync round-trip on `dir` (write a
/// sentinel, `sync_all`, sync the dir handle, re-read) AND act on the substrate
/// `honesty` verdict. Refuses with `StorageFsyncUnreliable` + the
/// `storage.fsync_unhonored` structured event on a `SilentNoop` lie or any
/// round-trip failure; returns `Ok` only when the medium is durable.
///
/// The decision is a pure function of (the round-trip result, `honesty`) so AV-6's
/// load-bearing refusal is unit-testable by passing `FsyncHonesty::SilentNoop`.
fn probe_fsync_honored(dir: &Path, honesty: FsyncHonesty) -> ProbeOutcome {
    use std::io::{Read, Write};

    let refuse = |detail: String| ProbeOutcome::Refused {
        reason: ProbeRefusalReason::StorageFsyncUnreliable,
        detail,
        structured: serde_json::json!({
            "event": "storage.fsync_unhonored",
            "adapter": "index_store",
            "path": dir.display().to_string(),
        }),
    };

    // The substrate-lie verdict short-circuits: a fsync no-op medium is unsafe to
    // index into regardless of whether THIS round-trip happened to persist.
    if honesty == FsyncHonesty::SilentNoop {
        return refuse(format!(
            "index store substrate at {} silently no-ops fsync (tmpfs/overlayfs/DrvFs \
             durability lie) — refusing to index into a store that cannot persist \
             (DESIGN §6.3)",
            dir.display()
        ));
    }

    // The REAL round-trip: write → sync_all → re-read → byte-equal. Catches gross
    // medium failures the verdict cannot (permissions, wrong mount, corruption).
    if let Err(err) = fs::create_dir_all(dir) {
        return refuse(format!("could not create index artifacts dir: {err}"));
    }
    let path = dir.join(".index-probe-fsync");
    let payload = b"openlore-index-fsync-probe-v1";
    {
        let mut file = match fs::File::create(&path) {
            Ok(f) => f,
            Err(err) => return refuse(format!("could not create fsync sentinel: {err}")),
        };
        if let Err(err) = file.write_all(payload) {
            return refuse(format!("could not write fsync sentinel: {err}"));
        }
        if let Err(err) = file.sync_all() {
            return refuse(format!("sync_all on index fsync sentinel failed: {err}"));
        }
    }
    if let Ok(dir_handle) = fs::File::open(dir) {
        let _ = dir_handle.sync_all();
    }
    let mut observed = Vec::new();
    let reread = fs::File::open(&path).and_then(|mut f| f.read_to_end(&mut observed));
    if let Err(err) = reread {
        return refuse(format!("could not re-read fsync sentinel: {err}"));
    }
    if observed != payload {
        return refuse("index fsync sentinel round-trip mismatch".to_string());
    }
    let _ = fs::remove_file(&path);
    ProbeOutcome::Ok
}

/// Write `payload` to `final_path` atomically: write to `tmp_path`, fsync, then
/// rename over the destination (the slice-01 POSIX-atomic artifact pattern).
fn write_atomic(tmp_path: &Path, final_path: &Path, payload: &[u8]) -> Result<(), String> {
    use std::io::Write;
    let mut file = fs::File::create(tmp_path)
        .map_err(|err| format!("create {}: {err}", tmp_path.display()))?;
    file.write_all(payload)
        .map_err(|err| format!("write {}: {err}", tmp_path.display()))?;
    file.sync_all()
        .map_err(|err| format!("fsync {}: {err}", tmp_path.display()))?;
    fs::rename(tmp_path, final_path).map_err(|err| {
        format!(
            "rename {} -> {}: {err}",
            tmp_path.display(),
            final_path.display()
        )
    })
}

#[cfg(test)]
mod tests {
    //! DELIVER inner loop (step 03-01): the load-bearing index-store round-trip —
    //! `upsert` then `query_by_object`/`get_by_cid` returns the verified attributed
    //! row with its NON-`Option` `author_did` + non-empty `verified_against`
    //! preserved (the walking-skeleton beat-1 store contract). The adapter IS the
    //! I/O boundary, so this exercises a REAL `index.duckdb` on `tmp_path` (Mandate
    //! 6: adapter integration tests are real I/O — no mock substitutes for DuckDB).

    use super::*;
    use chrono::{DateTime, Utc};
    use claim_domain::{Cid, Did, KeyId};
    use ports::AuthorRelationship;

    /// Build a verified, attributed `IndexedClaim` for the round-trip test.
    pub(super) fn sample_claim() -> IndexedClaim {
        IndexedClaim {
            author_did: Did("did:plc:priya-test#org.openlore.application".to_string()),
            cid: Cid("bafytestpriyaclaim001".to_string()),
            subject: "github:bazelbuild/bazel".to_string(),
            predicate: "embodiesPhilosophy".to_string(),
            object: "org.openlore.philosophy.reproducible-builds".to_string(),
            confidence: 0.82,
            composed_at: "2026-05-26T12:00:00Z"
                .parse::<DateTime<Utc>>()
                .expect("fixed RFC3339 timestamp parses"),
            verified_against: KeyId("did:plc:priya-test#org.openlore.application".to_string()),
            evidence: vec!["https://example.test/evidence/bazel".to_string()],
            references: Vec::new(),
            relationship: AuthorRelationship::NetworkUnfollowed,
            provenance: PeerClaimProvenance::AppSigned,
        }
    }

    /// The load-bearing store contract: a row written via `upsert` reads back via
    /// `query_by_object` with its attribution (`author_did`) + verified marker
    /// (`verified_against`) byte-equal. This is the inner-loop decomposition of
    /// AV-1's "the index exists + is trustworthy + is searchable" proof.
    #[test]
    fn upsert_then_query_by_object_roundtrips_attributed_row() {
        let dir = tempfile::tempdir().expect("tempdir");
        let db_path = dir.path().join("index.duckdb");
        let store = IndexStoreAdapter::open(&db_path).expect("open index store");

        let claim = sample_claim();
        store.upsert(&claim).expect("upsert verified claim");

        let rows = store
            .query_by_object("org.openlore.philosophy.reproducible-builds")
            .expect("query by object");
        assert_eq!(rows.len(), 1, "exactly one indexed row for the object");
        let read = &rows[0];
        assert_eq!(
            read.author_did, claim.author_did,
            "author_did must round-trip byte-equal (anti-merging attribution, WD-103)"
        );
        assert_eq!(read.cid, claim.cid, "cid PK must round-trip");
        assert_eq!(read.subject, claim.subject);
        assert_eq!(read.object, claim.object);
        assert!(
            !read.verified_against.0.is_empty(),
            "verified_against must never be empty (WD-104)"
        );
        assert_eq!(read.verified_against, claim.verified_against);
    }

    /// The log path is DuckDB's own: a row not yet folded into the file is there.
    // bypass: real-DuckDB integration; the name is one fixed fact about DuckDB.
    #[test]
    fn rows_not_yet_folded_into_the_file_are_in_the_log_at_its_path() {
        let dir = tempfile::tempdir().expect("tempdir");
        let db_path = dir.path().join("index.duckdb");
        let store = IndexStoreAdapter::open(&db_path).expect("open index store");

        store.upsert(&sample_claim()).expect("upsert");

        let log = fs::metadata(write_ahead_log_path(&db_path)).expect("the log");
        assert!(log.len() > 0, "the row is in the log");
    }

    /// `get_by_cid` returns the single attributed row by its CID PK (the `--show`
    /// lookup), and `None` for an absent CID.
    #[test]
    fn get_by_cid_returns_attributed_row_or_none() {
        let dir = tempfile::tempdir().expect("tempdir");
        let db_path = dir.path().join("index.duckdb");
        let store = IndexStoreAdapter::open(&db_path).expect("open index store");

        let claim = sample_claim();
        store.upsert(&claim).expect("upsert");

        let found = store.get_by_cid(&claim.cid).expect("get_by_cid");
        assert_eq!(
            found.as_ref().map(|c| c.author_did.clone()),
            Some(claim.author_did.clone()),
            "get_by_cid returns the attributed row"
        );

        let absent = store
            .get_by_cid(&Cid("bafy-does-not-exist".to_string()))
            .expect("get_by_cid absent");
        assert!(absent.is_none(), "absent CID returns None");
    }

    /// Anti-merging at the store boundary (WD-103 / I-AV-2; the inner-loop
    /// decomposition of AV-2): two DISTINCT-author claims on the SAME
    /// (subject,object) but with distinct CIDs stay TWO individually-attributed
    /// rows — `query_by_object` returns both, attributed to {priya, sven}, and
    /// there is no cross-author collapse. De-dup is by CID only (ADR-025), so a
    /// merge would require collapsing on (subject,object) — which the store MUST
    /// NOT do.
    #[test]
    fn upsert_two_distinct_authors_same_subject_object_stays_two_attributed_rows() {
        let dir = tempfile::tempdir().expect("tempdir");
        let db_path = dir.path().join("index.duckdb");
        let store = IndexStoreAdapter::open(&db_path).expect("open index store");

        let object = "org.openlore.philosophy.dependency-pinning";
        let subject = "github:denoland/deno";
        let priya = IndexedClaim {
            author_did: Did("did:plc:priya-test#org.openlore.application".to_string()),
            cid: Cid("bafytestpriyadeno".to_string()),
            subject: subject.to_string(),
            object: object.to_string(),
            confidence: 0.70,
            verified_against: KeyId("did:plc:priya-test#org.openlore.application".to_string()),
            ..sample_claim()
        };
        let sven = IndexedClaim {
            author_did: Did("did:plc:sven-test#org.openlore.application".to_string()),
            cid: Cid("bafytestsvendeno".to_string()),
            subject: subject.to_string(),
            object: object.to_string(),
            confidence: 0.65,
            verified_against: KeyId("did:plc:sven-test#org.openlore.application".to_string()),
            ..sample_claim()
        };

        store.upsert(&priya).expect("upsert priya");
        store.upsert(&sven).expect("upsert sven");

        let rows = store.query_by_object(object).expect("query by object");
        assert_eq!(
            rows.len(),
            2,
            "two distinct-author claims on the same (subject,object) must stay TWO rows"
        );
        let mut authors: Vec<String> = rows.iter().map(|r| r.author_did.0.clone()).collect();
        authors.sort();
        assert_eq!(
            authors,
            vec![
                "did:plc:priya-test#org.openlore.application".to_string(),
                "did:plc:sven-test#org.openlore.application".to_string(),
            ],
            "both authors must be individually attributed — never merged onto one row"
        );
    }

    /// Earned-Trust fsync-honesty probe — the honored-substrate arm (the
    /// inner-loop decomposition of AV-6's "wire → probe → use" refusal gate). On
    /// a real, durable tmp filesystem the fsync round-trip succeeds, so the probe
    /// must return `Ok` (the gauntlet proceeds to ingest/serve).
    #[test]
    fn probe_returns_ok_on_a_durable_substrate() {
        let dir = tempfile::tempdir().expect("tempdir");
        let db_path = dir.path().join("index.duckdb");
        let store = IndexStoreAdapter::open(&db_path).expect("open index store");

        match store.probe() {
            ProbeOutcome::Ok => {}
            other => {
                panic!("a durable substrate with a current schema must probe Ok; got {other:?}")
            }
        }
    }

    /// Earned-Trust fsync-honesty probe — the substrate-LIE arm (the load-bearing
    /// AV-6 decomposition). A tmpfs/overlayfs/DrvFs fsync no-op (forced via the
    /// `OPENLORE_INDEXER_FORCE_FSYNC_NOOP` seam — the same pragmatic limitation
    /// the slice-01 duckdb probe documents) MUST refuse with
    /// `StorageFsyncUnreliable` and the `storage.fsync_unhonored` structured event
    /// the DevOps `health.startup.refused` layer routes on. The probe REFUSES so
    /// the indexer never indexes into a store it cannot trust to persist.
    #[test]
    fn probe_refuses_when_fsync_is_a_silent_noop() {
        let dir = tempfile::tempdir().expect("tempdir");

        // The load-bearing decision is a PURE function of the substrate verdict:
        // the fsync-honesty arm refuses when the medium's fsync is a no-op. Tested
        // at the pure-function boundary (no process-global env, parallel-safe). The
        // env-seam → adapter-`probe()` → gauntlet → exit-2 wiring is proven
        // end-to-end by AV-6 (`indexer_refuses_to_start_when_a_driven_adapter_probe_fails`).
        let outcome = probe_fsync_honored(dir.path(), FsyncHonesty::SilentNoop);
        match outcome {
            ProbeOutcome::Refused {
                reason, structured, ..
            } => {
                assert_eq!(
                    reason,
                    ProbeRefusalReason::StorageFsyncUnreliable,
                    "a fsync no-op must refuse with the storage-durability reason"
                );
                assert_eq!(
                    structured["event"], "storage.fsync_unhonored",
                    "the structured payload must carry the storage.fsync_unhonored event"
                );
            }
            ProbeOutcome::Ok => panic!("a fsync no-op substrate must REFUSE, not Ok"),
        }
    }

    /// OD-AV-7 (AV-25 decomposition): the query path POPULATES each row's typed
    /// `references` from the `indexed_claim_references` child table (the same-store
    /// lookup the pure counter annotation reads). A countering claim K upserted with
    /// a `Counters` reference to claim C's CID reads back via `query_by_object` with
    /// that reference INTACT — so `appview_domain::compose_results` can annotate C.
    /// The countered claim C carries NO references (it counters nothing). Anti-
    /// merging is preserved: each row keeps its own `author_did`.
    #[test]
    fn query_populates_typed_references_for_the_counter_annotation() {
        use claim_domain::{ClaimReference, ReferenceType};

        let dir = tempfile::tempdir().expect("tempdir");
        let db_path = dir.path().join("index.duckdb");
        let store = IndexStoreAdapter::open(&db_path).expect("open index store");

        // C — the countered claim (Priya), no references of its own.
        let c = IndexedClaim {
            author_did: Did("did:plc:priya-test#org.openlore.application".to_string()),
            cid: Cid("bafyclaimc".to_string()),
            ..sample_claim()
        };
        // K — the countering claim (Sven), same object so it co-appears, carrying a
        // typed Counters reference to C's CID.
        let k = IndexedClaim {
            author_did: Did("did:plc:sven-test#org.openlore.application".to_string()),
            cid: Cid("bafyclaimk".to_string()),
            verified_against: KeyId("did:plc:sven-test#org.openlore.application".to_string()),
            references: vec![ClaimReference {
                ref_type: ReferenceType::Counters,
                cid: Cid("bafyclaimc".to_string()),
            }],
            ..sample_claim()
        };

        store.upsert(&c).expect("upsert C");
        store.upsert(&k).expect("upsert K");

        let rows = store
            .query_by_object("org.openlore.philosophy.reproducible-builds")
            .expect("query by object");
        assert_eq!(
            rows.len(),
            2,
            "both C and K are returned (counter never drops a row)"
        );

        let k_row = rows
            .iter()
            .find(|r| r.cid.0 == "bafyclaimk")
            .expect("K is in the result");
        assert_eq!(
            k_row.references,
            vec![ClaimReference {
                ref_type: ReferenceType::Counters,
                cid: Cid("bafyclaimc".to_string()),
            }],
            "K's typed Counters reference to C must be populated from the same-store \
             child table (the OD-AV-7 annotation input)"
        );

        let c_row = rows
            .iter()
            .find(|r| r.cid.0 == "bafyclaimc")
            .expect("C is in the result");
        assert!(
            c_row.references.is_empty(),
            "C counters nothing — it carries no references of its own"
        );
        // Anti-merging: each row keeps its OWN author_did.
        assert_eq!(
            c_row.author_did.0,
            "did:plc:priya-test#org.openlore.application"
        );
        assert_eq!(
            k_row.author_did.0,
            "did:plc:sven-test#org.openlore.application"
        );
    }

    /// De-dup at upsert is by CID only (ADR-025): upserting the same CID twice
    /// leaves exactly one row.
    #[test]
    fn upsert_is_idempotent_by_cid() {
        let dir = tempfile::tempdir().expect("tempdir");
        let db_path = dir.path().join("index.duckdb");
        let store = IndexStoreAdapter::open(&db_path).expect("open index store");

        let claim = sample_claim();
        store.upsert(&claim).expect("first upsert");
        store.upsert(&claim).expect("second upsert (same CID)");

        let rows = store
            .query_by_object("org.openlore.philosophy.reproducible-builds")
            .expect("query by object");
        assert_eq!(rows.len(), 1, "de-dup by CID: a re-upsert leaves one row");
    }

    /// Each provenance reads back as written; an app-signed row is unchanged.
    // bypass: real-DuckDB integration over the two-value provenance domain.
    #[test]
    fn provenance_reads_back_as_written() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = IndexStoreAdapter::open(&dir.path().join("index.duckdb")).expect("open");
        for (cid, provenance) in [
            ("bafyappsigned", PeerClaimProvenance::AppSigned),
            ("bafyselfattested", PeerClaimProvenance::SelfAttested),
        ] {
            let claim = IndexedClaim {
                cid: Cid(cid.to_string()),
                provenance,
                ..sample_claim()
            };
            store.upsert(&claim).expect("upsert");
            let read = store
                .get_by_cid(&claim.cid)
                .expect("read")
                .expect("row present");
            assert_eq!(read.provenance, provenance);
            assert_eq!(read.author_did, claim.author_did);
            assert_eq!(read.verified_against, claim.verified_against);
        }
    }

    /// A v1 index (no provenance column) migrates additively: its rows read as
    /// app-signed, and reopening is a no-op.
    // bypass: real-DuckDB migration over one pre-existing v1 file.
    #[test]
    fn a_v1_index_gains_provenance_additively_and_idempotently() {
        let dir = tempfile::tempdir().expect("tempdir");
        let db_path = dir.path().join("index.duckdb");
        {
            let conn = Connection::open(&db_path).expect("open raw v1");
            conn.execute_batch(
                "CREATE TABLE index_schema_version (version INTEGER PRIMARY KEY, \
                     applied_at TIMESTAMP NOT NULL, description VARCHAR NOT NULL);
                 INSERT INTO index_schema_version VALUES (1, now(), 'v1');
                 CREATE TABLE indexed_claims (cid VARCHAR PRIMARY KEY, author_did VARCHAR NOT NULL,
                     subject VARCHAR NOT NULL, predicate VARCHAR NOT NULL, object VARCHAR NOT NULL,
                     confidence DOUBLE NOT NULL, composed_at TIMESTAMP NOT NULL,
                     indexed_at TIMESTAMP NOT NULL, source_pds VARCHAR NOT NULL,
                     signed_record_path VARCHAR NOT NULL, verified_against VARCHAR NOT NULL);
                 CREATE TABLE indexed_claim_evidence (cid VARCHAR NOT NULL, evidence VARCHAR NOT NULL,
                     ordinal INTEGER NOT NULL);
                 CREATE TABLE indexed_claim_references (referencing_cid VARCHAR NOT NULL,
                     referenced_cid VARCHAR NOT NULL, ref_type VARCHAR NOT NULL);
                 INSERT INTO indexed_claims VALUES ('bafyv1', 'did:plc:priya-test', 's', 'p', 'o',
                     0.5, TIMESTAMP '2026-05-26 12:00:00', now(), 'network', 'x.json', 'did:plc:priya-test');",
            )
            .expect("seed v1 index");
        }
        for _reopen in 0..2 {
            let store = IndexStoreAdapter::open(&db_path).expect("open migrates");
            let row = store
                .get_by_cid(&Cid("bafyv1".to_string()))
                .expect("read")
                .expect("v1 row survives");
            assert_eq!(row.provenance, PeerClaimProvenance::AppSigned);
            assert_eq!(row.author_did, Did("did:plc:priya-test".to_string()));
        }
    }

    /// The fingerprint a store reports is the one MD5 defines, whichever handle
    /// reads it. The expected XOR is computed outside DuckDB: the XOR of each
    /// CID's MD5 bytes 8..16, read little-endian.
    // bypass: real-DuckDB integration; a fixed oracle is the point of the test.
    #[test]
    fn the_fingerprint_is_the_md5_xor_of_the_cids_and_survives_a_new_handle() {
        let dir = tempfile::tempdir().expect("tempdir");
        let db_path = dir.path().join("index.duckdb");
        let expected = ports::IndexFingerprint {
            claims: 3,
            authors: 2,
            cid_hash_xor: 17_856_892_998_359_746_953,
        };
        {
            let store = IndexStoreAdapter::open(&db_path).expect("open");
            for (author, cid) in [
                ("did:plc:priyaraman7x2k", "bafypriyacargopin0001"),
                ("did:plc:priyaraman7x2k", "bafypriyatidepool0002"),
                ("did:plc:dvolkov3m9q", "bafydmitriferrite0003"),
            ] {
                store
                    .upsert(&IndexedClaim {
                        author_did: Did(author.to_string()),
                        cid: Cid(cid.to_string()),
                        ..sample_claim()
                    })
                    .expect("upsert");
            }
            assert_eq!(store.fingerprint().expect("fingerprint"), expected);
        }

        let reopened = IndexStoreAdapter::open(&db_path).expect("reopen");

        assert_eq!(reopened.fingerprint().expect("fingerprint"), expected);
    }
}

#[cfg(test)]
mod contributor_match_properties {
    //! ADR-079 / AC-005.3: contributor search matches on the bare DID. State-delta
    //! over a declared row universe — authors drawn from a few bare DIDs (some
    //! carrying DuckDB `LIKE` metacharacters) each stored bare or with a key
    //! fragment: the match set is exactly the rows whose bare DID equals the
    //! query's bare DID, whichever form (bare or fragmented) is queried.

    use super::*;
    use proptest::prelude::*;

    const BARE_DIDS: [&str; 4] = [
        "did:plc:priya",
        "did:plc:priya_x",
        "did:plc:pri%a",
        "did:plc:priyaraman",
    ];
    const FRAGMENTS: [Option<&str>; 3] = [None, Some("org.openlore.application"), Some("k2")];

    fn author(bare: usize, fragment: usize) -> String {
        match FRAGMENTS[fragment] {
            None => BARE_DIDS[bare].to_string(),
            Some(f) => format!("{}#{f}", BARE_DIDS[bare]),
        }
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(24))]
        #[test]
        fn contributor_matches_exactly_the_rows_sharing_the_bare_did(
            rows in proptest::collection::vec((0..BARE_DIDS.len(), 0..FRAGMENTS.len()), 0..10),
            query in (0..BARE_DIDS.len(), 0..FRAGMENTS.len()),
        ) {
            let dir = tempfile::tempdir().expect("tempdir");
            let store = IndexStoreAdapter::open(&dir.path().join("index.duckdb")).expect("open");
            for (index, (bare, fragment)) in rows.iter().enumerate() {
                let did = author(*bare, *fragment);
                store
                    .upsert(&IndexedClaim {
                        author_did: Did(did.clone()),
                        verified_against: KeyId(did),
                        cid: Cid(format!("bafyrow{index}")),
                        ..super::tests::sample_claim()
                    })
                    .expect("upsert");
            }

            let found = store
                .query_by_contributor(&Did(author(query.0, query.1)))
                .expect("query");

            let mut found_cids: Vec<String> = found.into_iter().map(|c| c.cid.0).collect();
            found_cids.sort();
            let mut expected: Vec<String> = rows
                .iter()
                .enumerate()
                .filter(|(_, (bare, _))| *bare == query.0)
                .map(|(index, _)| format!("bafyrow{index}"))
                .collect();
            expected.sort();
            prop_assert_eq!(found_cids, expected);
        }
    }
}

#[cfg(test)]
mod atomic_upsert_properties {
    //! fix-indexer-follow-ups D3 @contract-shape:bounded-change. Universe = every
    //! row the store holds for the TARGET claim and for an unrelated NEIGHBOUR
    //! claim across `indexed_claims`, `indexed_claim_evidence` and
    //! `indexed_claim_references`. An upsert may change only the TARGET's rows,
    //! and it changes them all or none: a remote record listing one reference
    //! twice is indexed whole (each distinct reference once), and a statement
    //! failing inside an upsert leaves the prior version (or its absence) as it was.

    use std::collections::BTreeSet;

    use super::*;
    use proptest::prelude::*;

    const TARGET: &str = "bafytarget";
    const NEIGHBOUR: &str = "bafyneighbour";
    const REFERENCED: [&str; 3] = ["bafyref0", "bafyref1", "bafyref2"];
    const REF_TYPES: [ReferenceType; 4] = [
        ReferenceType::Retracts,
        ReferenceType::Corrects,
        ReferenceType::Counters,
        ReferenceType::Supersedes,
    ];

    /// Everything the store holds for one CID, in a comparable form.
    #[derive(Debug, Clone, PartialEq)]
    struct StoredClaim {
        row: Option<(String, String, String)>,
        evidence: Vec<(i32, String)>,
        references: Vec<(String, String)>,
    }

    fn stored(store: &IndexStoreAdapter, cid: &str) -> StoredClaim {
        let conn = store.lock().expect("lock");
        let row = conn
            .query_row(
                "SELECT subject, object, verified_against FROM indexed_claims WHERE cid = ?",
                duckdb::params![cid],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .ok();
        let evidence = collect_pairs(
            &conn,
            "SELECT ordinal, evidence FROM indexed_claim_evidence WHERE cid = ? ORDER BY ordinal",
            cid,
        );
        let references = collect_pairs(
            &conn,
            "SELECT referenced_cid, ref_type FROM indexed_claim_references \
             WHERE referencing_cid = ? ORDER BY referenced_cid, ref_type",
            cid,
        );
        StoredClaim {
            row,
            evidence,
            references,
        }
    }

    fn collect_pairs<A: duckdb::types::FromSql, B: duckdb::types::FromSql>(
        conn: &Connection,
        sql: &str,
        cid: &str,
    ) -> Vec<(A, B)> {
        let mut stmt = conn.prepare(sql).expect("prepare");
        stmt.query_map(duckdb::params![cid], |r| Ok((r.get(0)?, r.get(1)?)))
            .expect("query")
            .map(|row| row.expect("row"))
            .collect()
    }

    fn reference((cid, ref_type): (usize, usize)) -> ClaimReference {
        ClaimReference {
            ref_type: REF_TYPES[ref_type],
            cid: Cid(REFERENCED[cid].to_string()),
        }
    }

    /// One version of a claim. Versions of one CID share its content (the CID
    /// addresses it) and differ in what a later pass may legitimately change:
    /// the key it verified against, its evidence and references as listed.
    fn claim(cid: &str, version: &str, picks: &[(usize, usize)], evidence: usize) -> IndexedClaim {
        IndexedClaim {
            cid: Cid(cid.to_string()),
            verified_against: KeyId(format!("did:plc:priya-test#{version}")),
            evidence: (0..evidence)
                .map(|i| format!("https://example.test/{version}/{i}"))
                .collect(),
            references: picks.iter().copied().map(reference).collect(),
            ..super::tests::sample_claim()
        }
    }

    /// What the store must hold for `claim` once indexed: each distinct
    /// reference exactly once.
    fn whole(claim: &IndexedClaim) -> StoredClaim {
        let distinct: BTreeSet<(String, String)> = claim
            .references
            .iter()
            .map(|r| (r.cid.0.clone(), reference_type_wire(r.ref_type).to_string()))
            .collect();
        StoredClaim {
            row: Some((
                claim.subject.clone(),
                claim.object.clone(),
                claim.verified_against.0.clone(),
            )),
            evidence: claim
                .evidence
                .iter()
                .enumerate()
                .map(|(i, e)| (i32::try_from(i).expect("small"), e.clone()))
                .collect(),
            references: distinct.into_iter().collect(),
        }
    }

    fn arb_picks() -> impl Strategy<Value = Vec<(usize, usize)>> {
        proptest::collection::vec((0..REFERENCED.len(), 0..REF_TYPES.len()), 0..5)
    }

    /// References with at least one exact duplicate inserted at any position.
    fn arb_picks_with_a_duplicate() -> impl Strategy<Value = Vec<(usize, usize)>> {
        (
            proptest::collection::vec((0..REFERENCED.len(), 0..REF_TYPES.len()), 1..5),
            any::<proptest::sample::Index>(),
            any::<proptest::sample::Index>(),
        )
            .prop_map(|(mut picks, which, at)| {
                let duplicate = picks[which.index(picks.len())];
                picks.insert(at.index(picks.len() + 1), duplicate);
                picks
            })
    }

    /// A prior version of TARGET (distinct references) or none.
    fn arb_prior() -> impl Strategy<Value = Option<(Vec<(usize, usize)>, usize)>> {
        proptest::option::of((
            proptest::collection::btree_set((0..REFERENCED.len(), 0..REF_TYPES.len()), 0..4)
                .prop_map(|set| set.into_iter().collect()),
            0..3usize,
        ))
    }

    /// GIVEN a store holding NEIGHBOUR and, optionally, a prior TARGET.
    fn given_a_store(
        neighbour_picks: &[(usize, usize)],
        prior: Option<&(Vec<(usize, usize)>, usize)>,
    ) -> (tempfile::TempDir, IndexStoreAdapter) {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = IndexStoreAdapter::open(&dir.path().join("index.duckdb")).expect("open");
        let neighbour = claim(NEIGHBOUR, "neighbour", &dedupe(neighbour_picks), 1);
        store.upsert(&neighbour).expect("upsert neighbour");
        if let Some((picks, evidence)) = prior {
            store
                .upsert(&claim(TARGET, "prior", picks, *evidence))
                .expect("upsert prior");
        }
        (dir, store)
    }

    fn dedupe(picks: &[(usize, usize)]) -> Vec<(usize, usize)> {
        picks
            .iter()
            .copied()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect()
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(24))]

        /// A claim listing a reference twice is indexed whole — on a first
        /// upsert and on a re-upsert over a prior version — and nothing else changes.
        #[test]
        fn upsert_with_duplicate_references_keeps_the_claim_whole(
            neighbour_picks in arb_picks(),
            prior in arb_prior(),
            picks in arb_picks_with_a_duplicate(),
            evidence in 0..3usize,
        ) {
            let (_dir, store) = given_a_store(&neighbour_picks, prior.as_ref());
            let neighbour_before = stored(&store, NEIGHBOUR);
            let incoming = claim(TARGET, "current", &picks, evidence);

            let outcome = store.upsert(&incoming);

            prop_assert!(outcome.is_ok(), "{:?}", outcome);
            prop_assert_eq!(stored(&store, TARGET), whole(&incoming));
            prop_assert_eq!(stored(&store, NEIGHBOUR), neighbour_before);
        }

        /// When a statement inside one upsert fails (here the `verified_against`
        /// CHECK on the row insert, after the old rows were cleared), none of that
        /// upsert's changes are visible: the prior version (or its absence) and
        /// every other claim are exactly as they were.
        #[test]
        fn a_failing_upsert_leaves_the_prior_version_unchanged(
            neighbour_picks in arb_picks(),
            prior in arb_prior(),
            picks in arb_picks(),
            evidence in 0..3usize,
        ) {
            let (_dir, store) = given_a_store(&neighbour_picks, prior.as_ref());
            let target_before = stored(&store, TARGET);
            let neighbour_before = stored(&store, NEIGHBOUR);
            let unstorable = IndexedClaim {
                verified_against: KeyId(String::new()),
                ..claim(TARGET, "current", &dedupe(&picks), evidence)
            };

            let outcome = store.upsert(&unstorable);

            prop_assert!(outcome.is_err(), "an empty verified_against must not be stored");
            prop_assert_eq!(stored(&store, TARGET), target_before);
            prop_assert_eq!(stored(&store, NEIGHBOUR), neighbour_before);
        }
    }
}

#[cfg(test)]
mod read_port_preservation_properties {
    //! B7 / ADR-082 @contract-shape:unbounded-preservation. Universe = EVERY row
    //! the store holds across `indexed_claims`, `indexed_claim_evidence` and
    //! `indexed_claim_references`. Any sequence of `IndexReadPort` reads, issued
    //! through the read port alone, leaves that whole universe unchanged.

    use super::*;
    use proptest::prelude::*;

    const OBJECTS: [&str; 2] = ["org.openlore.philosophy.a", "org.openlore.philosophy.b"];
    const SUBJECTS: [&str; 2] = ["github:o/one", "github:o/two"];
    const AUTHORS: [&str; 3] = ["did:plc:priya", "did:plc:sven#k", "did:plc:ana"];

    #[derive(Debug, Clone)]
    enum Read {
        Object(usize),
        Subject(usize),
        Contributor(usize),
        Cid(usize),
    }

    fn read_strategy() -> impl Strategy<Value = Read> {
        prop_oneof![
            (0..OBJECTS.len()).prop_map(Read::Object),
            (0..SUBJECTS.len()).prop_map(Read::Subject),
            (0..AUTHORS.len()).prop_map(Read::Contributor),
            (0..8usize).prop_map(Read::Cid),
        ]
    }

    /// Perform one read through the READ port only (the search handler's view).
    fn perform(reads: &dyn IndexReadPort, read: &Read) {
        let _ = match read {
            Read::Object(i) => reads.query_by_object(OBJECTS[*i]).map(|_| ()),
            Read::Subject(i) => reads.query_by_subject(SUBJECTS[*i]).map(|_| ()),
            Read::Contributor(i) => reads
                .query_by_contributor(&Did(AUTHORS[*i].to_string()))
                .map(|_| ()),
            Read::Cid(i) => reads.get_by_cid(&Cid(format!("bafyrow{i}"))).map(|_| ()),
        };
    }

    /// The whole store, in a comparable form.
    fn snapshot(store: &IndexStoreAdapter) -> Vec<String> {
        let conn = store.lock().expect("lock");
        [
            "SELECT cid || '|' || author_did || '|' || subject || '|' || object FROM indexed_claims ORDER BY cid",
            "SELECT cid || '|' || CAST(ordinal AS VARCHAR) || '|' || evidence FROM indexed_claim_evidence ORDER BY cid, ordinal",
            "SELECT referencing_cid || '|' || referenced_cid || '|' || ref_type FROM indexed_claim_references ORDER BY 1",
        ]
        .iter()
        .flat_map(|sql| {
            let mut stmt = conn.prepare(sql).expect("prepare");
            stmt.query_map([], |r| r.get::<_, String>(0))
                .expect("query")
                .map(|row| row.expect("row"))
                .collect::<Vec<_>>()
        })
        .collect()
    }

    type Row = (usize, usize, usize, usize);

    /// Upsert one claim per generated row (each counters the one before it).
    fn fill(store: &IndexStoreAdapter, rows: &[Row]) {
        for (index, (author, subject, object, evidence)) in rows.iter().enumerate() {
            let did = AUTHORS[*author].to_string();
            store
                .upsert(&IndexedClaim {
                    author_did: Did(did.clone()),
                    verified_against: KeyId(did),
                    cid: Cid(format!("bafyrow{index}")),
                    subject: SUBJECTS[*subject].to_string(),
                    object: OBJECTS[*object].to_string(),
                    evidence: (0..*evidence)
                        .map(|e| format!("https://e.test/{e}"))
                        .collect(),
                    references: if index > 0 {
                        vec![ClaimReference {
                            ref_type: ReferenceType::Counters,
                            cid: Cid(format!("bafyrow{}", index - 1)),
                        }]
                    } else {
                        Vec::new()
                    },
                    ..super::tests::sample_claim()
                })
                .expect("upsert");
        }
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(16))]
        #[test]
        fn reads_through_the_read_port_leave_the_whole_store_unchanged(
            rows in proptest::collection::vec(
                (0..AUTHORS.len(), 0..SUBJECTS.len(), 0..OBJECTS.len(), 0..3usize),
                0..8,
            ),
            reads in proptest::collection::vec(read_strategy(), 0..12),
        ) {
            let dir = tempfile::tempdir().expect("tempdir");
            let store = IndexStoreAdapter::open(&dir.path().join("index.duckdb")).expect("open");
            fill(&store, &rows);

            let before = snapshot(&store);
            reads.iter().for_each(|read| perform(&store, read));
            prop_assert_eq!(snapshot(&store), before);
        }

        /// B14 @contract-shape:unbounded-preservation. Universe = every row of
        /// the store: the end-of-pass checkpoint changes none of them, and they
        /// all read back the same after the store is reopened.
        #[test]
        fn the_end_of_pass_checkpoint_leaves_the_whole_store_unchanged(
            rows in proptest::collection::vec(
                (0..AUTHORS.len(), 0..SUBJECTS.len(), 0..OBJECTS.len(), 0..3usize),
                0..8,
            ),
        ) {
            let dir = tempfile::tempdir().expect("tempdir");
            let path = dir.path().join("index.duckdb");
            let store = IndexStoreAdapter::open(&path).expect("open");
            fill(&store, &rows);
            let before = snapshot(&store);

            store.checkpoint().expect("checkpoint");

            prop_assert_eq!(snapshot(&store), before.clone());
            drop(store);
            let reopened = IndexStoreAdapter::open(&path).expect("reopen");
            prop_assert_eq!(snapshot(&reopened), before);
        }
    }
}

#[cfg(test)]
mod duckdb_caps_properties {
    //! B9 (DISTILL finding 5): the read-back is not externally observable, so
    //! the probe's refusal of caps DuckDB did not honour is pinned here.

    use super::*;
    use proptest::prelude::*;

    fn report(memory_mb: u64, threads: u64) -> DuckDbSettings {
        DuckDbSettings {
            memory_limit: if memory_mb >= 1024 && memory_mb.is_multiple_of(1024) {
                format!("{}.0 GiB", memory_mb / 1024)
            } else {
                format!("{memory_mb}.0 MiB")
            },
            threads,
        }
    }

    proptest! {
        /// Universe {memory_limit, threads}: the caps are honoured exactly
        /// when every SET cap equals what DuckDB reports (an unset cap is never
        /// checked); a mismatch names the first differing setting.
        #[test]
        fn caps_are_honoured_iff_duckdb_reports_what_was_set(
            requested_mb in proptest::option::of(16u64..=1024),
            requested_threads in proptest::option::of(1u64..=4),
            reported_mb in 16u64..=1024,
            reported_threads in 1u64..=4,
        ) {
            let requested = DuckDbCaps { memory_limit_mb: requested_mb, threads: requested_threads };
            let verdict = caps_honoured(requested, &report(reported_mb, reported_threads));
            let memory_ok = requested_mb.is_none_or(|mb| mb == reported_mb);
            let threads_ok = requested_threads.is_none_or(|t| t == reported_threads);
            match verdict {
                Ok(()) => prop_assert!(memory_ok && threads_ok),
                Err(cap) if !memory_ok => prop_assert_eq!(cap.setting, "memory_limit"),
                Err(cap) => {
                    prop_assert!(!threads_ok);
                    prop_assert_eq!(cap.setting, "threads");
                }
            }
        }
    }

    // bypass: single-example wiring test — real DuckDB applies the caps at
    // open, the probe reads them back, and a poisoned mutex is reported.
    #[test]
    fn caps_applied_at_open_are_read_back_and_a_poisoned_store_is_unusable() {
        let dir = tempfile::tempdir().expect("tempdir");
        let caps = DuckDbCaps {
            memory_limit_mb: Some(48),
            threads: Some(1),
        };
        let store = IndexStoreAdapter::open_capped(&dir.path().join("index.duckdb"), caps)
            .expect("open capped");
        let reported =
            IndexStoreAdapter::reported_settings(&store.lock().expect("lock")).expect("read back");
        assert_eq!(caps_honoured(caps, &reported), Ok(()), "{reported:?}");
        assert!(matches!(store.probe(), ProbeOutcome::Ok));
        assert_eq!(store.unusable_reason(), None);

        store.poison_for_test_fault();

        assert_eq!(store.unusable_reason(), Some(UnusableReason::MutexPoisoned));
        assert!(store.query_by_object("x").is_err());
    }
}

#[cfg(test)]
mod near_object_properties {
    //! Review H3: the indexer suggests a near-match from ONE bounded read of
    //! the objects near the query, not from the whole index; the suggestion
    //! must be the one the pure ranker picks over every indexed object.

    use super::tests::sample_claim;
    use super::*;
    use appview_domain::{near_match_suggestion, SUGGESTION_MAX_DISTANCE};
    use claim_domain::Cid;
    use proptest::prelude::*;
    use std::collections::BTreeSet;

    fn store_holding(objects: &BTreeSet<String>) -> (tempfile::TempDir, IndexStoreAdapter) {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = IndexStoreAdapter::open(&dir.path().join("index.duckdb")).expect("open");
        for (n, object) in objects.iter().enumerate() {
            let claim = IndexedClaim {
                cid: Cid(format!("bafynear{n:04}")),
                object: object.clone(),
                ..sample_claim()
            };
            store.upsert(&claim).expect("upsert");
        }
        (dir, store)
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(24))]

        #[test]
        fn the_bounded_read_suggests_what_the_whole_index_would(
            objects in proptest::collection::btree_set("o\\.[abc]{1,5}", 1..24),
            query in "o\\.[abc]{0,6}",
        ) {
            let (_dir, store) = store_holding(&objects);
            let near = store.objects_near(&query, SUGGESTION_MAX_DISTANCE).expect("near");
            let every: Vec<String> = objects.iter().cloned().collect();

            prop_assert!(near.len() <= NEAR_OBJECTS_CAP);
            prop_assert!(near.iter().all(|object| objects.contains(object)));
            prop_assert_eq!(near.iter().collect::<BTreeSet<_>>().len(), near.len());
            prop_assert_eq!(
                near_match_suggestion(&query, &near),
                near_match_suggestion(&query, &every)
            );
        }
    }

    #[test]
    fn a_one_letter_typo_finds_the_indexed_object() {
        let objects = BTreeSet::from([
            "org.openlore.philosophy.reproducible-builds".to_string(),
            "org.openlore.philosophy.fail-fast".to_string(),
        ]);
        let (_dir, store) = store_holding(&objects);
        let typo = "org.openlore.philosophy.reproducable-builds";
        assert_eq!(
            store
                .objects_near(typo, SUGGESTION_MAX_DISTANCE)
                .expect("near"),
            vec!["org.openlore.philosophy.reproducible-builds".to_string()]
        );
        assert!(store
            .objects_near("com.example.unrelated", SUGGESTION_MAX_DISTANCE)
            .expect("near")
            .is_empty());
    }
}

#[cfg(test)]
mod batched_references {
    //! fix-search-references-n-plus-1: a search reads every row's references in
    //! ONE batched query over the same bounded row set, instead of one query per
    //! row. The answer must be exactly what the per-row lookup gave, and the cost
    //! of a 1001-row search must not grow with one statement per row.

    use super::tests::sample_claim;
    use super::*;
    use std::time::{Duration, Instant};

    const OBJECT: &str = "org.openlore.philosophy.reproducible-builds";

    fn reference(ref_type: ReferenceType, cid: &str) -> ClaimReference {
        ClaimReference {
            ref_type,
            cid: Cid(cid.to_string()),
        }
    }

    /// The per-row path this fix replaces, run as the oracle over a raw
    /// connection: one `referencing_cid = ?` lookup per claim.
    fn per_row_references(conn: &Connection, cid: &Cid) -> Vec<ClaimReference> {
        let mut stmt = conn
            .prepare(
                "SELECT referenced_cid, ref_type FROM indexed_claim_references \
                 WHERE referencing_cid = ? ORDER BY referenced_cid, ref_type",
            )
            .expect("prepare per-row lookup");
        stmt.query_map(duckdb::params![cid.0], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })
        .expect("run per-row lookup")
        .map(|row| row.expect("decode per-row lookup"))
        .filter_map(|(referenced, token)| {
            reference_type_from_wire(&token).map(|ref_type| reference(ref_type, &referenced))
        })
        .collect()
    }

    #[test]
    fn a_search_returns_each_claims_references_exactly_as_the_per_row_lookup_did() {
        let dir = tempfile::tempdir().expect("tempdir");
        let db_path = dir.path().join("index.duckdb");
        let store = IndexStoreAdapter::open(&db_path).expect("open index store");
        let claims = [
            ("bafyeq1", vec![]),
            (
                "bafyeq2",
                vec![
                    reference(ReferenceType::Supersedes, "bafytarget-b"),
                    reference(ReferenceType::Counters, "bafytarget-b"),
                    reference(ReferenceType::Retracts, "bafytarget-a"),
                ],
            ),
            ("bafyeq3", vec![]),
            (
                "bafyeq4",
                vec![
                    reference(ReferenceType::Corrects, "bafytarget-z"),
                    reference(ReferenceType::Counters, "bafyeq2"),
                ],
            ),
            (
                "bafyeq5",
                vec![reference(ReferenceType::Counters, "bafyeq1")],
            ),
        ];
        for (cid, references) in &claims {
            store
                .upsert(&IndexedClaim {
                    cid: Cid((*cid).to_string()),
                    references: references.clone(),
                    ..sample_claim()
                })
                .expect("upsert");
        }

        let found = store.query_by_object(OBJECT).expect("query by object");
        drop(store);

        let conn = Connection::open(&db_path).expect("open oracle connection");
        assert_eq!(found.len(), claims.len());
        for claim in &found {
            assert_eq!(
                claim.references,
                per_row_references(&conn, &claim.cid),
                "references of {} differ from the per-row lookup",
                claim.cid.0
            );
        }
        let without: Vec<&str> = found
            .iter()
            .filter(|claim| claim.references.is_empty())
            .map(|claim| claim.cid.0.as_str())
            .collect();
        assert_eq!(without, vec!["bafyeq1", "bafyeq3"]);
        assert_eq!(
            found
                .iter()
                .find(|claim| claim.cid.0 == "bafyeq2")
                .expect("bafyeq2 found")
                .references,
            vec![
                reference(ReferenceType::Retracts, "bafytarget-a"),
                reference(ReferenceType::Counters, "bafytarget-b"),
                reference(ReferenceType::Supersedes, "bafytarget-b"),
            ]
        );
    }

    const REF_TYPES: [ReferenceType; 4] = [
        ReferenceType::Retracts,
        ReferenceType::Corrects,
        ReferenceType::Counters,
        ReferenceType::Supersedes,
    ];

    proptest::proptest! {
        /// Universe: a claim list (distinct CIDs, in query order) and reference
        /// rows in any order, some naming a CID outside the list. Each claim gets
        /// exactly the rows naming its CID, in `(referenced_cid, ref_type)` order;
        /// the claim list itself (order, every other field) is unchanged.
        #[test]
        fn attaching_gives_each_claim_its_own_references_in_order(
            claim_count in 0usize..6,
            rows in proptest::collection::vec((0usize..8, 0usize..4, 0usize..REF_TYPES.len()), 0..24),
        ) {
            let claims: Vec<IndexedClaim> = (0..claim_count)
                .map(|n| IndexedClaim { cid: Cid(format!("bafyc{n}")), ..sample_claim() })
                .collect();
            let references: Vec<(Cid, ClaimReference)> = rows
                .iter()
                .map(|(referencing, referenced, ref_type)| {
                    (
                        Cid(format!("bafyc{referencing}")),
                        reference(REF_TYPES[*ref_type], &format!("bafyt{referenced}")),
                    )
                })
                .collect();

            let attached = attach_references(claims.clone(), references.clone());

            proptest::prop_assert_eq!(attached.len(), claims.len());
            for (claim, before) in attached.iter().zip(&claims) {
                let mut expected: Vec<ClaimReference> = references
                    .iter()
                    .filter(|(referencing, _)| *referencing == before.cid)
                    .map(|(_, reference)| reference.clone())
                    .collect();
                expected.sort_by_key(|r| (r.cid.0.clone(), reference_type_wire(r.ref_type)));
                proptest::prop_assert_eq!(&claim.references, &expected);
                proptest::prop_assert_eq!(
                    &IndexedClaim { references: Vec::new(), ..claim.clone() },
                    before
                );
            }
        }
    }

    /// Seed `count` claims on `object`, each carrying one reference.
    fn seed(store: &IndexStoreAdapter, object: &str, count: usize) {
        for n in 0..count {
            store
                .upsert(&IndexedClaim {
                    cid: Cid(format!("bafy{object}{n:05}")),
                    object: object.to_string(),
                    references: vec![reference(ReferenceType::Counters, "bafytarget")],
                    ..sample_claim()
                })
                .expect("upsert");
        }
    }

    fn best_of_three(store: &IndexStoreAdapter, object: &str, expected_rows: usize) -> Duration {
        (0..3)
            .map(|_| {
                let started = Instant::now();
                let rows = store.query_by_object(object).expect("query by object");
                let elapsed = started.elapsed();
                assert_eq!(rows.len(), expected_rows);
                elapsed
            })
            .min()
            .expect("three runs")
    }

    #[test]
    fn a_1001_row_search_costs_less_than_five_times_a_101_row_search() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = IndexStoreAdapter::open(&dir.path().join("index.duckdb")).expect("open");
        seed(&store, "small", 101);
        seed(&store, "large", SEARCH_ROWS_READ);

        let small = best_of_three(&store, "small", 101);
        let large = best_of_three(&store, "large", SEARCH_ROWS_READ);

        // One statement per row measured ~9.7x; the batched read ~2.6x in a debug build (the row
        // query itself still grows a little). 5 sits between them with room for a loaded host.
        let ratio = large.as_secs_f64() / small.as_secs_f64();
        assert!(
            ratio < 5.0,
            "a 1001-row search took {large:?}, {ratio:.1}x the 101-row search ({small:?}): \
             the references read grows with one statement per row"
        );
    }
}
