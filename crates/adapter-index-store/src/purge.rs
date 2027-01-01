//! `purge` — the index store's ONLY delete path (ADR-082): `IndexPurgePort`
//! over the same single DuckDB connection and artifact directory.
//!
//! check-arch `index_store_delete_only_in_purge` confines every parent-table
//! DELETE of this crate to this file; `index_purge_only_in_pass_runner`
//! confines its caller to the indexer's pass runner.
//!
//! ## One author's purge — resumable, not atomic (ADR-082 §6)
//!
//! 1. Read the author's rows: their CIDs and stored `signed_record_path`s.
//! 2. Delete each row's artifact file BY ITS STORED PATH ("already gone" is
//!    success). Never by a recomputed partition: `did_to_fs_segment` is not
//!    injective (`did:web:a:b` and `did:web:a_b` share one). A partition
//!    directory is removed only when the purge left it empty.
//! 3. Delete the child rows (evidence; OUTGOING references), committed.
//! 4. Delete the parent rows, committed.
//!
//! The author stays in `indexed_authors()` until step 4, so a crash at any
//! point leaves a state the next pass's plan finishes.
//!
//! The connection is NOT held while the files are deleted (review M2): step 1
//! reads the rows and releases it, step 2 touches only the filesystem, and
//! steps 3–4 take it again. A search waiting on the connection is never kept
//! waiting by file I/O. The pass runner is the index's only writer, so no
//! claim of the author is added between steps 1 and 4. Steps 3 and 4 are two
//! transactions: DuckDB's foreign-key check still sees child rows deleted
//! earlier in the SAME transaction, so a parent delete there is refused.

use std::collections::{BTreeMap, BTreeSet};

use ports::claim_domain::repo_names::{repos_in_text, ClaimRepos};
use std::fs;
use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf};

use duckdb::Connection;
use ports::{
    IndexPurgePort, IndexStoreError, ProbeOutcome, ProbeRefusalReason, PurgeReport, RepoName,
    RepoRow,
};

use crate::{bare_did, schema, IndexStoreAdapter};

/// The author match (ADR-079 contributor predicate): the bare DID itself or
/// any `bare#fragment` key — `starts_with`, never `LIKE`, so `%`/`_` in a DID
/// are never wildcards.
const AUTHOR_MATCH: &str = "author_did = $1 OR starts_with(author_did, $1 || '#')";

/// One claim row being purged.
struct PurgedRow {
    signed_record_path: String,
}

impl IndexPurgePort for IndexStoreAdapter {
    fn probe(&self) -> ProbeOutcome {
        let version = self.lock().and_then(|conn| schema::read_version(&conn));
        match version {
            Ok(v) if v == schema::LATEST_VERSION => {}
            Ok(v) => {
                return purge_probe_refused(
                    ProbeRefusalReason::StorageSchemaMismatch,
                    format!(
                        "index.duckdb schema version {v} != expected {} for purging",
                        schema::LATEST_VERSION
                    ),
                )
            }
            Err(err) => {
                return purge_probe_refused(
                    ProbeRefusalReason::StorageSchemaMismatch,
                    format!("could not read index schema version: {err}"),
                )
            }
        }
        match self.indexed_authors() {
            Ok(_) => ProbeOutcome::Ok,
            Err(err) => purge_probe_refused(
                ProbeRefusalReason::StorageSchemaMismatch,
                format!("could not list indexed authors: {err}"),
            ),
        }
    }

    fn indexed_authors(&self) -> Result<BTreeSet<String>, IndexStoreError> {
        let conn = self.lock()?;
        let mut stmt = conn
            .prepare("SELECT DISTINCT author_did FROM indexed_claims")
            .map_err(query_failed("prepare indexed authors"))?;
        let rows = stmt
            .query_map([], |row| row.get::<_, String>(0))
            .map_err(query_failed("list indexed authors"))?;
        rows.map(|row| {
            row.map(|author_did| bare_did(&author_did).to_string())
                .map_err(query_failed("decode indexed author"))
        })
        .collect()
    }

    fn purge_author(&self, bare: &str) -> Result<PurgeReport, IndexStoreError> {
        self.purge_author_removing(bare, |rows| {
            rows.iter()
                .try_for_each(|row| remove_artifact(&self.artifacts_root, &row.signed_record_path))
        })
    }

    fn purge_repos_claims(
        &self,
        names: &BTreeSet<RepoName>,
    ) -> Result<PurgeReport, IndexStoreError> {
        // The deletion's own time is the store's write time: the index file
        // records WHEN a pass last deleted a claim in the same write as the
        // deletion (ADR-016 D9, settled 2026-12-31).
        purge_repos_claims(self, names, chrono::Utc::now().timestamp())
    }

    fn forget_repo_row(&self, name: &RepoName) -> Result<(), IndexStoreError> {
        forget_repo_row(self, name)
    }

    fn purge_unnameable_claims(&self) -> Result<PurgeReport, IndexStoreError> {
        purge_unnameable_claims(self, chrono::Utc::now().timestamp())
    }

    fn last_claim_deletion_at(&self) -> Result<Option<i64>, IndexStoreError> {
        last_claim_deletion_at(self)
    }
}

impl IndexStoreAdapter {
    /// One author's purge (steps 1–4), running `remove_artifacts` over the
    /// read rows while the connection is released.
    fn purge_author_removing(
        &self,
        bare: &str,
        remove_artifacts: impl FnOnce(&[PurgedRow]) -> Result<(), IndexStoreError>,
    ) -> Result<PurgeReport, IndexStoreError> {
        let bare = bare_did(bare);
        let rows = author_rows(&*self.lock()?, bare)?;
        remove_artifacts(&rows)?;
        let mut conn = self.lock()?;
        // The children and, when this purge really deletes a claim, the
        // record of that deletion, in ONE commit (ADR-016 D9, settled
        // 2026-12-31): EVERY claim deletion is recorded, this one included,
        // because the older versions of the index object are deleted after
        // any pass that deleted a claim. The claim rows and their repo-name
        // rows stand until the second commit, so an interrupted purge is
        // still visible to the next pass (ADR-082 §6).
        let deleted_a_claim = !rows.is_empty();
        delete_in_transaction(
            &mut conn,
            bare,
            &[
                &format!(
                    "DELETE FROM indexed_claim_evidence WHERE cid IN \
                     (SELECT cid FROM indexed_claims WHERE {AUTHOR_MATCH})"
                ),
                &format!(
                    "DELETE FROM indexed_claim_references WHERE referencing_cid IN \
                     (SELECT cid FROM indexed_claims WHERE {AUTHOR_MATCH})"
                ),
            ],
            deleted_a_claim.then(|| chrono::Utc::now().timestamp()),
        )?;
        delete_in_transaction(
            &mut conn,
            bare,
            &[
                &format!(
                    "DELETE FROM indexed_claim_repos WHERE cid IN \
                     (SELECT cid FROM indexed_claims WHERE {AUTHOR_MATCH})"
                ),
                &format!("DELETE FROM indexed_claims WHERE {AUTHOR_MATCH}"),
                &format!("DELETE FROM indexed_bsky_posts WHERE {AUTHOR_MATCH}"),
            ],
            None,
        )?;
        Ok(PurgeReport {
            claims_removed: rows.len() as u64,
        })
    }
}

/// The author's claim rows, by the bare-DID match.
fn author_rows(conn: &Connection, bare: &str) -> Result<Vec<PurgedRow>, IndexStoreError> {
    let mut stmt = conn
        .prepare(&format!(
            "SELECT signed_record_path FROM indexed_claims WHERE {AUTHOR_MATCH}"
        ))
        .map_err(query_failed("prepare author rows"))?;
    let rows = stmt
        .query_map(duckdb::params![bare], |row| {
            Ok(PurgedRow {
                signed_record_path: row.get(0)?,
            })
        })
        .map_err(query_failed("read author rows"))?;
    rows.map(|row| row.map_err(query_failed("decode author row")))
        .collect()
}

/// Run `statements` (each bound to `bare`) in ONE committed transaction.
fn delete_in_transaction(
    conn: &mut Connection,
    bare: &str,
    statements: &[&String],
    recording_a_deletion_at: Option<i64>,
) -> Result<(), IndexStoreError> {
    let transaction = conn
        .transaction()
        .map_err(query_failed("begin purge transaction"))?;
    for sql in statements {
        transaction
            .execute(sql, duckdb::params![bare])
            .map_err(query_failed("purge rows"))?;
    }
    if let Some(at_secs) = recording_a_deletion_at {
        record_claim_deletion(&transaction, at_secs)?;
    }
    transaction
        .commit()
        .map_err(query_failed("commit purge transaction"))
}

/// Delete one artifact file at its stored path (relative to the index
/// directory, under `indexed_claims/`); a missing file is already purged. Its
/// partition directory goes too when that left it empty.
pub(crate) fn remove_artifact(
    artifacts_root: &Path,
    signed_record_path: &str,
) -> Result<(), IndexStoreError> {
    let Some(file) = artifact_file(artifacts_root, signed_record_path) else {
        return Ok(());
    };
    match fs::remove_file(&file) {
        Ok(()) => {}
        Err(err) if err.kind() == ErrorKind::NotFound => {}
        Err(err) => {
            return Err(IndexStoreError::QueryFailed {
                message: format!("remove artifact {}: {err}", file.display()),
            })
        }
    }
    if let Some(partition) = file.parent().filter(|dir| *dir != artifacts_root) {
        // Fails (and is ignored) unless the partition is now empty.
        let _ = fs::remove_dir(partition);
    }
    Ok(())
}

/// The file a stored `signed_record_path` names, only when it stays inside
/// the artifact root (`indexed_claims/<partition>/<file>`, plain components).
fn artifact_file(artifacts_root: &Path, signed_record_path: &str) -> Option<PathBuf> {
    let relative = Path::new(signed_record_path)
        .strip_prefix("indexed_claims")
        .ok()?;
    let plain = relative
        .components()
        .all(|component| matches!(component, Component::Normal(_)));
    (plain && relative.components().count() > 0).then(|| artifacts_root.join(relative))
}

fn query_failed(what: &'static str) -> impl Fn(duckdb::Error) -> IndexStoreError {
    move |err| IndexStoreError::QueryFailed {
        message: format!("{what}: {err}"),
    }
}

fn purge_probe_refused(reason: ProbeRefusalReason, detail: String) -> ProbeOutcome {
    ProbeOutcome::Refused {
        reason,
        detail,
        structured: serde_json::json!({"adapter": "index_purge"}),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Review M2: while one author's artifact files are deleted the
    /// connection is free, so a search is never kept waiting by file I/O.
    #[test]
    fn the_connection_is_free_while_artifact_files_are_deleted() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = IndexStoreAdapter::open(&dir.path().join("index.duckdb")).expect("open");
        let mut connection_free = None;
        let report = store
            .purge_author_removing("did:plc:gone", |_rows| {
                connection_free = Some(store.conn.try_lock().is_ok());
                Ok(())
            })
            .expect("purge");
        assert_eq!(report.claims_removed, 0);
        assert_eq!(connection_free, Some(true), "the connection was held");
    }
}

// =============================================================================
// ADR-016 D9 — the index's memory of which repo names GitHub confirmed public,
// and the deletion of the claims that name a repo it did not.
//
// It lives in this file because it DELETES: `check-arch`
// `index_store_delete_only_in_purge` confines every destructive statement of
// this crate to one `purge*` file, and the claims of a repo that must not show
// are deleted exactly like an unlisted author's (ADR-082 §6, the same steps).
//
// Which names a claim carries is NOT decided here. It is read by the one pure
// rule of ADR-016 D2 (`claim_domain::repo_names`), over every text the index
// holds of the claim: its subject, its object and each evidence link. A second
// reader here could leave out the one text that carries a private repo's name.
// =============================================================================

/// The fact `index_pass_facts` holds: when a pass last deleted a claim
/// (ADR-016 D9, settled 2026-12-31). The name of the row, not of a repo.
pub(crate) const LAST_CLAIM_DELETION: &str = "last_claim_deletion";

/// One claim of the index, as the name reading needs it.
struct ClaimTexts {
    cid: String,
    signed_record_path: String,
    subject: String,
    object: String,
    evidence: Vec<String>,
}

impl ClaimTexts {
    /// Every repo this claim names and whether it names something nobody can
    /// check, read from the texts the index stores (ADR-016 D2).
    ///
    /// This is the FALLBACK, for a claim indexed before the gate shipped: it
    /// cannot see the counter's `reason`, which no column carries. A claim
    /// written by a pass that knows the gate has its names in
    /// `indexed_claim_repos`, read from the WHOLE record.
    fn named_from_texts(&self) -> NamedRepos {
        let read = ClaimRepos::of(&self.subject, &[&self.object]);
        let mut named: BTreeSet<RepoName> = read.names().cloned().collect();
        let mut uncheckable = !read.all_public(|_| true);
        for evidence in &self.evidence {
            let found = repos_in_text(evidence);
            named.extend(found.repos);
            uncheckable = uncheckable || found.unreadable;
        }
        NamedRepos { named, uncheckable }
    }
}

/// What one claim names (ADR-016 D2).
#[derive(Debug, Default, Clone, PartialEq, Eq)]
struct NamedRepos {
    named: BTreeSet<RepoName>,
    /// One of its texts names something nobody can check, so it may never be
    /// served (fail closed).
    uncheckable: bool,
}

/// The one name no repo can have (`RepoName::parse_path` refuses it), used
/// in `indexed_claim_repos` to mark a claim that names something nobody can
/// check (ADR-016 D2).
pub(crate) const UNCHECKABLE: &str = "*";

/// What each claim names, by its CID: the rows written with the claim where
/// there are any, the stored texts where there are none (an old row).
fn named_by_claim(
    conn: &Connection,
    claims: &[ClaimTexts],
) -> Result<BTreeMap<String, NamedRepos>, IndexStoreError> {
    let mut stmt = conn
        .prepare("SELECT cid, full_name FROM indexed_claim_repos")
        .map_err(query_failed("prepare claim repo rows"))?;
    let rows = stmt
        .query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })
        .map_err(query_failed("read claim repo rows"))?;
    let mut written: BTreeMap<String, NamedRepos> = BTreeMap::new();
    for row in rows {
        let (cid, full_name) = row.map_err(query_failed("decode a claim repo row"))?;
        let entry = written.entry(cid).or_default();
        if full_name == UNCHECKABLE {
            entry.uncheckable = true;
        } else if let Some(name) = RepoName::parse_path(&full_name) {
            entry.named.insert(name);
        } else {
            // A stored name nobody can read is read as uncheckable, never as
            // "it names nothing": fail closed.
            entry.uncheckable = true;
        }
    }
    Ok(claims
        .iter()
        .map(|claim| {
            let named = written
                .get(&claim.cid)
                .cloned()
                .unwrap_or_else(|| claim.named_from_texts());
            (claim.cid.clone(), named)
        })
        .collect())
}

/// Write what one claim names, inside the transaction that writes the claim
/// (ADR-016 D9): one row per name, and one `*` row when a text names
/// something nobody can check.
pub(crate) fn replace_claim_repos(
    conn: &Connection,
    cid: &str,
    repos: &ClaimRepos,
) -> Result<(), IndexStoreError> {
    conn.execute(
        "DELETE FROM indexed_claim_repos WHERE cid = ?",
        duckdb::params![cid],
    )
    .map_err(query_failed("clear the claim's repo names"))?;
    let mut rows: Vec<String> = repos.names().map(RepoName::full_name).collect();
    if !repos.all_public(|_| true) {
        rows.push(UNCHECKABLE.to_string());
    }
    for full_name in rows {
        conn.execute(
            "INSERT OR REPLACE INTO indexed_claim_repos (cid, full_name) VALUES (?, ?)",
            duckdb::params![cid, full_name],
        )
        .map_err(query_failed("write a claim repo name"))?;
    }
    Ok(())
}

/// Every claim the index holds, with the texts a repo name can hide in.
fn claim_texts(conn: &Connection) -> Result<Vec<ClaimTexts>, IndexStoreError> {
    let mut stmt = conn
        .prepare(
            // `author_did` is projected and grouped by, never elided: an
            // aggregate over `indexed_claims` that drops it would merge two
            // authors' claims into one row (I-AV-2, check-arch
            // `no_cross_table_join_elides_author`). This reads one claim per
            // row; the author rides along and is not read.
            "SELECT c.cid, c.author_did, c.signed_record_path, c.subject, c.object, \
             COALESCE(string_agg(e.evidence, '\u{1f}'), '') \
             FROM indexed_claims c \
             LEFT JOIN indexed_claim_evidence e ON e.cid = c.cid \
             GROUP BY c.cid, c.author_did, c.signed_record_path, c.subject, c.object",
        )
        .map_err(query_failed("prepare claim texts"))?;
    let rows = stmt
        .query_map([], |row| {
            let joined: String = row.get(5)?;
            Ok(ClaimTexts {
                cid: row.get(0)?,
                signed_record_path: row.get(2)?,
                subject: row.get(3)?,
                object: row.get(4)?,
                evidence: joined
                    .split('\u{1f}')
                    .filter(|text| !text.is_empty())
                    .map(str::to_string)
                    .collect(),
            })
        })
        .map_err(query_failed("read claim texts"))?;
    rows.map(|row| row.map_err(query_failed("decode claim texts")))
        .collect()
}

/// Every repo name the index's own claims name (ADR-016 D9, "Out").
pub(crate) fn indexed_repos(
    store: &IndexStoreAdapter,
) -> Result<BTreeSet<RepoName>, IndexStoreError> {
    let conn = store.lock()?;
    let claims = claim_texts(&conn)?;
    let named = named_by_claim(&conn, &claims)?;
    Ok(named
        .into_values()
        .flat_map(|named| named.named.into_iter())
        .collect())
}

/// How many times the claims, their evidence and their name rows have been
/// read for a deletion. TEST-ONLY, so a test can count what a deletion of K
/// names costs (review 2027-01-01).
#[cfg(test)]
pub(crate) static CLAIM_READS: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(0);

/// The claims that name `wanted`, or — when `wanted` is `None` — the claims
/// that name something nobody can check. ONE read for the whole set.
fn claims_naming(
    store: &IndexStoreAdapter,
    wanted: Option<&BTreeSet<RepoName>>,
) -> Result<Vec<ClaimTexts>, IndexStoreError> {
    #[cfg(test)]
    CLAIM_READS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let conn = store.lock()?;
    let claims = claim_texts(&conn)?;
    let named = named_by_claim(&conn, &claims)?;
    drop(conn);
    Ok(claims
        .into_iter()
        .filter(|claim| {
            named.get(&claim.cid).is_some_and(|named| match wanted {
                // ONE read for the whole set (ADR-016 D9, review 2027-01-01):
                // K names cost one read of the claims, their evidence and
                // their name rows, not K reads of all three.
                Some(names) => named.named.iter().any(|name| names.contains(name)),
                None => named.uncheckable,
            })
        })
        .collect())
}

/// Delete every claim that names `name`, with its evidence, its outgoing
/// references and its record file (ADR-016 D8/D9), and record in the SAME
/// write that a pass deleted a claim (settled 2026-12-31).
///
/// The connection is released while the files are deleted, exactly as the
/// author purge does (ADR-082 review M2), and the parent rows go last, so a
/// crash leaves a state the next pass finishes.
pub(crate) fn purge_repos_claims(
    store: &IndexStoreAdapter,
    names: &BTreeSet<RepoName>,
    at_secs: i64,
) -> Result<PurgeReport, IndexStoreError> {
    if names.is_empty() {
        return Ok(PurgeReport { claims_removed: 0 });
    }
    purge_claims_naming(store, Some(names), at_secs)
}

/// Delete every claim that names something nobody can check (ADR-016 D2).
pub(crate) fn purge_unnameable_claims(
    store: &IndexStoreAdapter,
    at_secs: i64,
) -> Result<PurgeReport, IndexStoreError> {
    purge_claims_naming(store, None, at_secs)
}

/// The one body both deletions share: read which claims are doomed, delete
/// their record files with the connection released, then their rows.
fn purge_claims_naming(
    store: &IndexStoreAdapter,
    names: Option<&BTreeSet<RepoName>>,
    at_secs: i64,
) -> Result<PurgeReport, IndexStoreError> {
    let doomed = claims_naming(store, names)?;
    if doomed.is_empty() {
        return Ok(PurgeReport { claims_removed: 0 });
    }
    for claim in &doomed {
        remove_artifact(&store.artifacts_root, &claim.signed_record_path)?;
    }
    let cids: Vec<String> = doomed.iter().map(|claim| claim.cid.clone()).collect();
    let mut conn = store.lock()?;
    delete_claims(&mut conn, &cids, at_secs)?;
    Ok(PurgeReport {
        claims_removed: doomed.len() as u64,
    })
}

/// Delete these claims so that an interrupted deletion can be finished.
///
/// Two commits, because DuckDB refuses a parent delete in the same
/// transaction as its children's. What goes in WHICH one is the recovery
/// rule (ADR-016 D9): the FIRST carries the children AND the deletion's own
/// record, and leaves both the claim row and its `indexed_claim_repos` rows
/// standing. A process that stops between the two leaves a claim the next
/// pass still sees naming the repo, so it is deleted again; the evidence
/// being gone cannot hide it, because the names are not read from the
/// evidence any more.
fn delete_claims(
    conn: &mut Connection,
    cids: &[String],
    at_secs: i64,
) -> Result<(), IndexStoreError> {
    let children = conn
        .transaction()
        .map_err(query_failed("begin repo purge transaction"))?;
    for cid in cids {
        children
            .execute(
                "DELETE FROM indexed_claim_evidence WHERE cid = ?",
                duckdb::params![cid],
            )
            .map_err(query_failed("purge claim evidence"))?;
        children
            .execute(
                "DELETE FROM indexed_claim_references WHERE referencing_cid = ?",
                duckdb::params![cid],
            )
            .map_err(query_failed("purge claim references"))?;
    }
    record_claim_deletion(&children, at_secs)?;
    children
        .commit()
        .map_err(query_failed("commit repo purge children"))?;

    let parents = conn
        .transaction()
        .map_err(query_failed("begin repo purge parents"))?;
    for cid in cids {
        parents
            .execute(
                "DELETE FROM indexed_claims WHERE cid = ?",
                duckdb::params![cid],
            )
            .map_err(query_failed("purge claim rows"))?;
        // Last of all: while these rows stand, an interrupted deletion is
        // still visible to the next pass.
        parents
            .execute(
                "DELETE FROM indexed_claim_repos WHERE cid = ?",
                duckdb::params![cid],
            )
            .map_err(query_failed("purge claim repo names"))?;
    }
    parents
        .commit()
        .map_err(query_failed("commit repo purge parents"))
}

/// Record, in the caller's own transaction, that a pass deleted a claim
/// (ADR-016 D9, settled 2026-12-31). EVERY deletion of a claim records it,
/// the unlisted-author purge of ADR-082 included: the older versions of the
/// index object are deleted after any pass that deleted a claim, whichever
/// rule deleted it.
pub(crate) fn record_claim_deletion(
    tx: &duckdb::Transaction<'_>,
    at_secs: i64,
) -> Result<(), IndexStoreError> {
    tx.execute(
        "INSERT OR REPLACE INTO index_pass_facts (fact, at_secs) VALUES (?, ?)",
        duckdb::params![LAST_CLAIM_DELETION, at_secs],
    )
    .map(drop)
    .map_err(query_failed("record the claim deletion"))
}

/// When a pass last deleted a claim from this index, if ever (ADR-016 D9,
/// settled 2026-12-31). The deletion of the index object's older versions
/// follows this fact, so an index with no recorded deletion asks for none.
pub(crate) fn last_claim_deletion_at(
    store: &IndexStoreAdapter,
) -> Result<Option<i64>, IndexStoreError> {
    let conn = store.lock()?;
    let mut stmt = conn
        .prepare("SELECT at_secs FROM index_pass_facts WHERE fact = ?")
        .map_err(query_failed("prepare the last claim deletion"))?;
    let mut rows = stmt
        .query(duckdb::params![LAST_CLAIM_DELETION])
        .map_err(query_failed("read the last claim deletion"))?;
    match rows
        .next()
        .map_err(query_failed("decode the last claim deletion"))?
    {
        Some(row) => Ok(Some(
            row.get(0)
                .map_err(query_failed("decode the last claim deletion"))?,
        )),
        None => Ok(None),
    }
}

/// What the index remembers per repo name.
pub(crate) fn repo_rows(
    store: &IndexStoreAdapter,
) -> Result<BTreeMap<RepoName, RepoRow>, IndexStoreError> {
    let conn = store.lock()?;
    let mut stmt = conn
        .prepare("SELECT full_name, repo_id, confirmed_at, taken_over_at FROM indexed_repo_names")
        .map_err(query_failed("prepare repo rows"))?;
    let rows = stmt
        .query_map([], |row| {
            let full_name: String = row.get(0)?;
            let repo_id: Option<i64> = row.get(1)?;
            let confirmed_at: i64 = row.get(2)?;
            let taken_over_at: Option<i64> = row.get(3)?;
            Ok((
                full_name,
                RepoRow {
                    repo_id: repo_id.map(i64::unsigned_abs),
                    confirmed_at_secs: confirmed_at,
                    taken_over_at_secs: taken_over_at,
                },
            ))
        })
        .map_err(query_failed("read repo rows"))?;
    let mut held = BTreeMap::new();
    for row in rows {
        let (full_name, remembered) = row.map_err(query_failed("decode a repo row"))?;
        // A stored name that no longer reads as a repo name is no name: it is
        // left out rather than guessed at, and the next pass writes it afresh.
        if let Some(name) = RepoName::parse_path(&full_name) {
            held.insert(name, remembered);
        }
    }
    Ok(held)
}

/// Write one name's row (an insert or a replace).
pub(crate) fn write_repo_row(
    store: &IndexStoreAdapter,
    name: &RepoName,
    row: RepoRow,
) -> Result<(), IndexStoreError> {
    let conn = store.lock()?;
    conn.execute(
        "INSERT OR REPLACE INTO indexed_repo_names \
         (full_name, repo_id, confirmed_at, taken_over_at) VALUES (?, ?, ?, ?)",
        duckdb::params![
            name.full_name(),
            row.repo_id.map(|id| i64::try_from(id).unwrap_or(i64::MAX)),
            row.confirmed_at_secs,
            row.taken_over_at_secs,
        ],
    )
    .map(|_| ())
    .map_err(query_failed("write a repo row"))
}

/// Hold no row for `name` (ADR-016 D9: no table keeps a name that is not
/// public).
pub(crate) fn forget_repo_row(
    store: &IndexStoreAdapter,
    name: &RepoName,
) -> Result<(), IndexStoreError> {
    let conn = store.lock()?;
    conn.execute(
        "DELETE FROM indexed_repo_names WHERE full_name = ?",
        duckdb::params![name.full_name()],
    )
    .map(|_| ())
    .map_err(query_failed("forget a repo row"))
}

#[cfg(test)]
mod repo_name_tests {
    use super::*;

    fn name(full: &str) -> RepoName {
        RepoName::parse_path(full).expect("a repo name")
    }

    fn store() -> (tempfile::TempDir, IndexStoreAdapter) {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = IndexStoreAdapter::open(&dir.path().join("index.duckdb")).expect("open");
        (dir, store)
    }

    /// Review 2027-01-01: deleting K names costs ONE read of the claims,
    /// their evidence and their name rows — not K reads of all three. With a
    /// read per name a Lambda pass could be killed before it published any
    /// deletion, and the next pass would start from the same object and
    /// repeat the same work for ever.
    #[test]
    fn deleting_a_set_of_names_reads_the_claims_once() {
        use std::sync::atomic::Ordering;
        let (_dir, store) = store();
        let names: Vec<RepoName> = (0..5)
            .map(|i| name(&format!("orchardlabs/held-{i}")))
            .collect();
        for (i, held) in names.iter().enumerate() {
            let mut claim = crate::tests::sample_claim();
            claim.cid = ports::claim_domain::Cid(format!("bafyreadcount{i}"));
            claim.subject = format!("github:{}", held.full_name());
            let repos = ClaimRepos::of(&claim.subject, &[&claim.object]);
            ports::IndexStorePort::upsert_naming(&store, &claim, &repos).expect("upsert");
        }
        let doomed: BTreeSet<RepoName> = names.iter().cloned().collect();

        CLAIM_READS.store(0, Ordering::Relaxed);
        let report = purge_repos_claims(&store, &doomed, 1_800_000_000).expect("purge");

        assert_eq!(report.claims_removed, 5, "every claim of the set goes");
        assert_eq!(
            CLAIM_READS.load(Ordering::Relaxed),
            1,
            "five names cost ONE read of the claims, not five"
        );
        assert!(
            indexed_repos(&store).expect("names").is_empty(),
            "and the index holds none of those names afterwards"
        );
    }

    /// Review 2027-01-01: a pass with a short deadline deletes what it can,
    /// keeps it, and the next pass finishes the rest. Each pass records the
    /// deletion in the same write, so a pass that is killed leaves a state
    /// the next one carries on from.
    #[test]
    fn several_short_passes_finish_what_one_could_not() {
        let (_dir, store) = store();
        let names: Vec<RepoName> = (0..6)
            .map(|i| name(&format!("orchardlabs/short-{i}")))
            .collect();
        for (i, held) in names.iter().enumerate() {
            let mut claim = crate::tests::sample_claim();
            claim.cid = ports::claim_domain::Cid(format!("bafyshortpass{i}"));
            claim.subject = format!("github:{}", held.full_name());
            let repos = ClaimRepos::of(&claim.subject, &[&claim.object]);
            ports::IndexStorePort::upsert_naming(&store, &claim, &repos).expect("upsert");
        }

        // Three passes, each with time for two names only.
        let mut removed = 0;
        let mut at = 1_800_000_000;
        for pass in names.chunks(2) {
            let chunk: BTreeSet<RepoName> = pass.iter().cloned().collect();
            removed += purge_repos_claims(&store, &chunk, at)
                .expect("purge")
                .claims_removed;
            at += 60;
            assert_eq!(
                last_claim_deletion_at(&store).expect("read"),
                Some(at - 60),
                "every pass records its own deletion, so the next one knows"
            );
            assert_eq!(
                indexed_repos(&store).expect("names").len(),
                names.len() - removed as usize,
                "and what it deleted stays deleted: the passes make progress"
            );
        }

        assert_eq!(removed, 6, "three short passes finish what one could not");
        assert!(indexed_repos(&store).expect("names").is_empty());
    }

    /// ADR-016 D9, settled: the row holds the id, the confirmation and the
    /// takeover, and a name GitHub says is not public keeps none.
    #[test]
    fn a_name_keeps_its_row_until_it_is_forgotten() {
        let (_dir, store) = store();
        let tidewell = name("orchardlabs/tidewell");
        let row = RepoRow {
            repo_id: Some(7),
            confirmed_at_secs: 1_800_000_000,
            taken_over_at_secs: Some(1_800_000_100),
        };

        write_repo_row(&store, &tidewell, row).expect("write");
        assert_eq!(repo_rows(&store).expect("rows").get(&tidewell), Some(&row));

        // A replace is one row, not two.
        let later = RepoRow {
            confirmed_at_secs: 1_800_000_200,
            ..row
        };
        write_repo_row(&store, &tidewell, later).expect("rewrite");
        let held = repo_rows(&store).expect("rows");
        assert_eq!(held.len(), 1);
        assert_eq!(held.get(&tidewell), Some(&later));

        forget_repo_row(&store, &tidewell).expect("forget");
        assert!(
            repo_rows(&store).expect("rows").is_empty(),
            "no table keeps a name that is not public"
        );
    }

    /// A claim whose REASON names the repo (ADR-016 D2) is deleted when that
    /// repo stops being public, even though no stored column carries the
    /// reason: the names are written with the claim (F3).
    #[test]
    fn a_claim_naming_a_repo_only_in_its_reason_is_found_and_deleted() {
        let (_dir, store) = store();
        let tidewell = name("orchardlabs/tidewell");
        let claim = crate::tests::sample_claim();
        let repos = ClaimRepos::of(
            &claim.subject,
            &[
                &claim.object,
                "it reuses https://github.com/orchardlabs/tidewell",
            ],
        );
        ports::IndexStorePort::upsert_naming(&store, &claim, &repos).expect("upsert");

        assert!(
            indexed_repos(&store).expect("names").contains(&tidewell),
            "the Out sweep asks about the repo the reason names"
        );
        let report = purge_repos_claims(&store, &BTreeSet::from([tidewell.clone()]), 1_800_000_000)
            .expect("purge");

        assert_eq!(report.claims_removed, 1);
        assert_eq!(
            last_claim_deletion_at(&store).expect("read"),
            Some(1_800_000_000),
            "the deletion records itself in the same write"
        );
        assert!(indexed_repos(&store).expect("names").is_empty());
    }

    /// A claim indexed BEFORE this change has no name rows: its names are
    /// read from the texts the index stores, so an old row is covered too
    /// (F3). A claim naming something nobody can check goes as well.
    #[test]
    fn an_old_row_without_name_rows_is_read_from_its_stored_texts() {
        let (_dir, store) = store();
        let mut old = crate::tests::sample_claim();
        old.subject = "github:orchardlabs/tidewell".to_string();
        ports::IndexStorePort::upsert(&store, &old).expect("upsert the old way");

        assert!(indexed_repos(&store)
            .expect("names")
            .contains(&name("orchardlabs/tidewell")));

        let mut unreadable = crate::tests::sample_claim();
        unreadable.cid = ports::claim_domain::Cid("bafytestunreadable".to_string());
        unreadable.subject = "github:".to_string();
        ports::IndexStorePort::upsert(&store, &unreadable).expect("upsert the old way");

        let report = purge_unnameable_claims(&store, 1_800_000_000).expect("purge");

        assert_eq!(
            report.claims_removed, 1,
            "only the claim nobody can check goes"
        );
        assert!(indexed_repos(&store)
            .expect("names")
            .contains(&name("orchardlabs/tidewell")));
    }

    /// F4: a process that stops between the two commits leaves a claim the
    /// NEXT pass still sees naming the repo — its name rows and its own row
    /// stand, and only its evidence is gone.
    #[test]
    fn a_deletion_interrupted_after_the_first_commit_is_finished_by_the_next_pass() {
        let (_dir, store) = store();
        let tidewell = name("orchardlabs/tidewell");
        let mut claim = crate::tests::sample_claim();
        claim.subject = "github:orchardlabs/tidewell".to_string();
        let repos = ClaimRepos::of(&claim.subject, &[&claim.object]);
        ports::IndexStorePort::upsert_naming(&store, &claim, &repos).expect("upsert");

        // The first commit only: the children and the deletion's record.
        {
            let mut conn = store.lock().expect("the connection");
            let children = conn.transaction().expect("a transaction");
            children
                .execute(
                    "DELETE FROM indexed_claim_evidence WHERE cid = ?",
                    duckdb::params![claim.cid.0],
                )
                .expect("clear evidence");
            record_claim_deletion(&children, 1_800_000_000).expect("record");
            children.commit().expect("commit");
        }

        assert!(
            indexed_repos(&store).expect("names").contains(&tidewell),
            "the interrupted deletion is still visible to the next pass"
        );
        let finished =
            purge_repos_claims(&store, &BTreeSet::from([tidewell.clone()]), 1_800_000_100)
                .expect("purge");
        assert_eq!(finished.claims_removed, 1);
        assert!(indexed_repos(&store).expect("names").is_empty());
    }

    /// F5: the unlisted-author purge of ADR-082 records the deletion too —
    /// the approved Lambda scenario deletes a claim exactly that way.
    #[test]
    fn the_author_purge_records_the_claim_deletion() {
        let (_dir, store) = store();
        let claim = crate::tests::sample_claim();
        ports::IndexStorePort::upsert(&store, &claim).expect("upsert");
        assert_eq!(last_claim_deletion_at(&store).expect("read"), None);

        let report = ports::IndexPurgePort::purge_author(&store, "did:plc:priya-test")
            .expect("purge the author");

        assert_eq!(report.claims_removed, 1);
        assert!(
            last_claim_deletion_at(&store).expect("read").is_some(),
            "a pass that deleted a claim this way deletes the older versions too"
        );
    }

    /// GitHub reads `Orchardlabs/Relic` and `orchardlabs/relic` as ONE repo,
    /// so the table's key and `RepoName`'s equality must agree: one row.
    #[test]
    fn letter_case_is_one_name_in_the_table_and_in_the_key() {
        let (_dir, store) = store();
        let lower = name("orchardlabs/relic");
        let upper = RepoName::parse_path("Orchardlabs/Relic").expect("a repo name");
        assert_eq!(lower, upper, "RepoName folds letter case");

        write_repo_row(
            &store,
            &upper,
            RepoRow {
                repo_id: Some(7),
                confirmed_at_secs: 1_800_000_000,
                taken_over_at_secs: None,
            },
        )
        .expect("write");
        write_repo_row(
            &store,
            &lower,
            RepoRow {
                repo_id: Some(8),
                confirmed_at_secs: 1_800_000_100,
                taken_over_at_secs: None,
            },
        )
        .expect("rewrite");

        let held = repo_rows(&store).expect("rows");
        assert_eq!(held.len(), 1, "one repo, one row: {held:?}");
        assert_eq!(held.get(&lower).and_then(|row| row.repo_id), Some(8));
    }

    /// An index nobody deleted a claim from asks for no deletion of older
    /// versions; the deletion's own record is written with it.
    #[test]
    fn the_last_claim_deletion_is_recorded_only_by_a_deletion() {
        let (_dir, store) = store();

        assert_eq!(
            last_claim_deletion_at(&store).expect("read"),
            None,
            "an index with no recorded deletion asks for none"
        );

        // Nothing to delete is not a deletion.
        let report = purge_repos_claims(
            &store,
            &BTreeSet::from([name("orchardlabs/tidewell")]),
            1_800_000_000,
        )
        .expect("purge");
        assert_eq!(report.claims_removed, 0);
        assert_eq!(last_claim_deletion_at(&store).expect("read"), None);
    }
}
