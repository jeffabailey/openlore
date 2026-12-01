//! `adapter-duckdb` — embedded DuckDB-backed `StoragePort` implementation.
//!
//! Writes signed-claim JSON files alongside the DB so the on-disk layout
//! matches `data-models.md`. Manages schema migrations. Probe verifies
//! schema-version match + sentinel round-trip + fsync honored
//! per ADR-001 / `component-boundaries.md §"crates/adapter-duckdb"`.
//!
//! ## Architecture (nw-fp-hexagonal-architecture)
//!
//! This crate is the EFFECT shell for the `StoragePort` trait defined
//! in `crates/ports`. The pure core never imports this; the
//! composition root (`crates/cli`) wires a `DuckDbStorageAdapter`
//! behind the `StoragePort` interface.
//!
//! ## On-disk layout (data-models.md)
//!
//! ```text
//! <root>/openlore.duckdb              # the DB file
//! <root>/claims/<cid>.json            # signed-claim artifact files
//! ```
//!
//! ## Write strategy (data-models.md §"Write strategy")
//!
//! `write_signed_claim` is the only multi-slot mutation. The contract
//! is "DB row + artifact file in one transaction-equivalent":
//!
//! 1. Begin DuckDB transaction.
//! 2. Write `<cid>.json.tmp`, `sync_all`, rename to `<cid>.json`
//!    (atomic per POSIX `rename(2)`).
//! 3. INSERT into `claims` + `claim_evidence` + `claim_references`.
//! 4. Commit the transaction.
//!
//! If step 4 fails, the artifact file is left in place — it is
//! reconcilable on restart (DuckDB row absent = artifact orphan,
//! observable). The reverse failure (artifact write fails, DB row
//! never inserted) is the dominant safe-failure direction.

#![allow(dead_code)]
#![forbid(unsafe_code)]

use conn::SharedConn;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use chrono::{DateTime, NaiveDateTime, Utc};
use claim_domain::{Cid, Did, ReferenceType, SignedClaim};
use ports::{
    AttributedClaim, AuthorRelationship, FederatedRow, GraphNode, ProbeOutcome, ScoringFilter,
    SignedPhilosophy, SourceTable, StorageError, StoragePort, TraversalBound, TraversalResult,
};

mod artifact_paths;
mod conn;
mod contribution_links;
mod graph_query;
mod identity_link_checks;
mod identity_link_purge;
mod imported_candidates;
mod link_lineage;
mod peer_storage;
mod probe;
mod repo_authority_checks;
mod schema;
mod schema_v10;
mod schema_v3;
mod schema_v4;
mod schema_v5;
mod schema_v6;
mod schema_v7;
mod schema_v8;
mod schema_v9;
mod store_read;

pub use contribution_links::DuckDbContributionLinkAdapter;
pub use identity_link_checks::{linked_account_evidence, DuckDbIdentityLinkCheckAdapter};
pub use identity_link_purge::DuckDbIdentityLinkPurgeAdapter;
pub use imported_candidates::DuckDbImportedCandidateAdapter;
pub use link_lineage::DuckDbLinkLineageAdapter;
pub use peer_storage::DuckDbPeerStorageAdapter;
pub use repo_authority_checks::{
    latest_repo_observations, served_repo_observation, DuckDbRepoAuthorityCheckAdapter,
};
pub use store_read::DuckDbStoreReadAdapter;

/// Embedded-DuckDB `StoragePort` adapter.
///
/// Holds the store handle (a `SharedConn`, which opens the file only while
/// in use so other openlore processes can share it — ADR-065; the slice-03
/// `DuckDbPeerStorageAdapter` SHARES this exact handle to honor DuckDB's
/// single-writer constraint — Q-DELIVER-3) plus the path to the colocated `claims/` directory and
/// the `peer_claims/` root.
pub struct DuckDbStorageAdapter {
    conn: SharedConn,
    claims_dir: PathBuf,
    peer_claims_root: PathBuf,
    /// Slice-24: `<root>/philosophies/` — where signed `<cid>.json`
    /// minted-philosophy artifacts land (ADR-059 §4.5), colocated with the
    /// other on-disk artifact directories under the storage root.
    philosophies_dir: PathBuf,
}

impl DuckDbStorageAdapter {
    /// Open the DB at the given path; run pending migrations; prepare
    /// the colocated `claims/` directory. Idempotent across reopens.
    pub fn open(db_path: &Path) -> Result<Self, StorageError> {
        // Ensure the parent directory exists (DuckDB will create the
        // DB file but not its parent).
        if let Some(parent) = db_path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent).map_err(|err| StorageError::SchemaMigrationFailed {
                    message: format!("create db parent dir: {err}"),
                })?;
            }
        }

        // The file is opened per operation (see `conn`), so a running
        // `openlore ui` and a CLI verb can share the store.
        let shared = SharedConn::new(db_path);
        let mut conn = shared
            .lock()
            .map_err(|err| StorageError::SchemaMigrationFailed {
                message: err.to_string(),
            })?;

        schema::run_migrations(&mut conn)?;
        // Slice-03 migration v3: idempotent forward-only follow-on. On a
        // slice-01 DB (version=1) this jumps to version=3 (version=2 is
        // reserved for slice-02 if installed separately; safe to skip).
        // See `schema_v3` + data-models.md §"Migration policy".
        schema_v3::run_migration(&mut conn)?;
        // Slice-24 migration v4: minted-philosophy storage (`philosophies`
        // table). Idempotent forward-only follow-on after v3 (ADR-059 §4.5).
        schema_v4::run_migration(&mut conn)?;
        // contributor-philosophy-inference migration v5: the append-only
        // `contribution_links` table (DDD-5). Idempotent forward-only.
        schema_v5::run_migration(&mut conn)?;
        // bluesky-claim-review-app migration v6 (ADR-071): the additive
        // `peer_claims.provenance` column. Idempotent forward-only.
        schema_v6::run_migration(&mut conn)?;
        // github-did-identity-link migration v7 (ADR-085 §7): the insert-only
        // `identity_link_checks` table. Idempotent forward-only.
        schema_v7::run_migration(&mut conn)?;
        // owner-only-signing migration v8 (ADR-087 §5): the insert-only
        // `repo_authority_checks` table. Idempotent forward-only.
        schema_v8::run_migration(&mut conn)?;
        // owner-only-signing migration v9 (OOS-D12 B, C-OOS-7): the
        // insert-only `imported_candidates` table. Idempotent forward-only.
        schema_v9::run_migration(&mut conn)?;
        // github-proof-social-accounts migration v10 (ADR-ADR-002): the
        // additive nullable `identity_link_checks.proof_source` column.
        // Idempotent forward-only.
        schema_v10::run_migration(&mut conn)?;
        drop(conn);

        // Colocate `claims/` next to the DB file. data-models.md
        // §"DuckDB schema" defines the canonical layout
        // `~/.local/share/openlore/openlore.duckdb` +
        // `~/.local/share/openlore/claims/<cid>.json`.
        let claims_dir = db_path
            .parent()
            .map(|p| p.join("claims"))
            .unwrap_or_else(|| PathBuf::from("claims"));
        fs::create_dir_all(&claims_dir).map_err(|err| StorageError::SchemaMigrationFailed {
            message: format!("create claims dir {}: {err}", claims_dir.display()),
        })?;

        // Colocate `peer_claims/` next to the DB file (data-models.md
        // §"On-disk artifact format — slice-03 additions"). Per-peer
        // subtrees `<peer_did>/<cid>.json` land at write time; we only
        // ensure the root exists here.
        let peer_claims_root = db_path
            .parent()
            .map(|p| p.join("peer_claims"))
            .unwrap_or_else(|| PathBuf::from("peer_claims"));
        fs::create_dir_all(&peer_claims_root).map_err(|err| {
            StorageError::SchemaMigrationFailed {
                message: format!(
                    "create peer_claims root {}: {err}",
                    peer_claims_root.display()
                ),
            }
        })?;

        // Colocate `philosophies/` next to the DB file (ADR-059 §4.5). Signed
        // `<cid>.json` minted-philosophy artifacts land here at write time; we
        // only ensure the root exists at open.
        let philosophies_dir = db_path
            .parent()
            .map(|p| p.join("philosophies"))
            .unwrap_or_else(|| PathBuf::from("philosophies"));
        fs::create_dir_all(&philosophies_dir).map_err(|err| {
            StorageError::SchemaMigrationFailed {
                message: format!(
                    "create philosophies dir {}: {err}",
                    philosophies_dir.display()
                ),
            }
        })?;

        Ok(Self {
            conn: shared,
            claims_dir,
            peer_claims_root,
            philosophies_dir,
        })
    }

    /// Construct a `DuckDbPeerStorageAdapter` SHARING this adapter's
    /// connection handle (Q-DELIVER-3 single-writer constraint). Both
    /// adapters then serialize all writes through one mutex; no second
    /// DuckDB handle to the file is ever opened.
    ///
    /// `local_did` is the composition root's `IdentityPort::author_did()` —
    /// the peer adapter holds it so `write_peer_claim` can reject a record
    /// self-attributed to the local user (WD-40 layer-2 storage guard).
    pub fn peer_adapter(&self, local_did: &claim_domain::Did) -> DuckDbPeerStorageAdapter {
        DuckDbPeerStorageAdapter::from_shared(
            self.conn.clone(),
            self.peer_claims_root.clone(),
            local_did,
        )
    }

    /// Construct a `DuckDbStoreReadAdapter` SHARING this adapter's connection
    /// handle (BR-VIEW-4 — the SAME store the CLI writes through; NO second
    /// handle to the file is opened). The returned adapter exposes ONLY the
    /// read-only `StoreReadPort` surface (no write/sign method), so the
    /// `openlore ui` viewer that holds it is structurally read-only (I-VIEW-1).
    pub fn read_adapter(&self) -> DuckDbStoreReadAdapter {
        DuckDbStoreReadAdapter::from_shared(
            self.conn.clone(),
            self.claims_dir.clone(),
            self.peer_claims_root.clone(),
        )
    }

    /// Construct a `DuckDbContributionLinkAdapter` SHARING this adapter's
    /// connection handle (DDD-4; the `peer_adapter` single-writer precedent).
    pub fn contribution_link_adapter(&self) -> DuckDbContributionLinkAdapter {
        DuckDbContributionLinkAdapter::from_shared(self.conn.clone())
    }

    /// Construct a `DuckDbIdentityLinkCheckAdapter` SHARING this adapter's
    /// connection handle (ADR-085 §7; the `peer_adapter` single-writer
    /// precedent). The composition root hands each verb only the port traits
    /// it may hold.
    pub fn identity_link_check_adapter(&self) -> DuckDbIdentityLinkCheckAdapter {
        DuckDbIdentityLinkCheckAdapter::from_shared(self.conn.clone())
    }

    /// The insert-only repo authority observation history (ADR-087 §5) over
    /// the SAME connection handle. Opens no second handle; v8 ran at `open`.
    pub fn repo_authority_check_adapter(&self) -> DuckDbRepoAuthorityCheckAdapter {
        DuckDbRepoAuthorityCheckAdapter::from_shared(self.conn.clone())
    }

    /// The insert-only record of what imports derived (OOS-D12 B, C-OOS-7)
    /// over the SAME connection handle. Opens no second handle; v9 ran at
    /// `open`.
    pub fn imported_candidate_adapter(&self) -> DuckDbImportedCandidateAdapter {
        DuckDbImportedCandidateAdapter::from_shared(self.conn.clone())
    }

    /// The `identity forget` purge of one DID's checks, over the SAME
    /// connection handle. Only the composition root hands it out, to the
    /// forget verb alone (C-GDL-5, ADR-085 §7).
    pub fn identity_link_purge_adapter(&self) -> DuckDbIdentityLinkPurgeAdapter {
        DuckDbIdentityLinkPurgeAdapter::from_shared(self.conn.clone())
    }

    /// The read-only lineage of stored claims (the own and peer claims
    /// referencing one), over the SAME connection handle. Exposes no write (ADR-085 §7).
    pub fn link_lineage_adapter(&self) -> DuckDbLinkLineageAdapter {
        DuckDbLinkLineageAdapter::from_shared(self.conn.clone())
    }

    /// The artifact path for a CID, `<claims_dir>/<cid>.json`, or `None`
    /// when `cid` is not a plain CID token (D17).
    fn artifact_path(&self, cid: &Cid) -> Option<PathBuf> {
        artifact_paths::own_artifact(&self.claims_dir, &cid.0)
    }

    /// Construct the minted-philosophy artifact path for a CID:
    /// `<philosophies_dir>/<cid>.json` (ADR-059 §4.5).
    fn philosophy_artifact_path(&self, cid: &Cid) -> PathBuf {
        self.philosophies_dir.join(format!("{}.json", cid.0))
    }

    /// The set of DIDs with a currently-ACTIVE subscription
    /// (`removed_at IS NULL`). Used by `query_federated_by_subject` to
    /// classify each `Peer`-sourced row as `SubscribedPeer` (DID present)
    /// vs `UnsubscribedCache` (soft-removed residue, DID absent). Reads the
    /// shared connection once per federated query.
    fn active_subscription_dids(&self) -> Result<std::collections::HashSet<String>, StorageError> {
        let conn = self
            .conn
            .lock()
            .map_err(|lock_err| StorageError::QueryFailed {
                message: lock_err.to_string(),
            })?;
        let mut stmt = conn
            .prepare("SELECT peer_did FROM peer_subscriptions WHERE removed_at IS NULL")
            .map_err(|err| StorageError::QueryFailed {
                message: format!("prepare active_subscription_dids: {err}"),
            })?;
        let rows = stmt
            .query_map([], |row| row.get::<_, String>(0))
            .map_err(|err| StorageError::QueryFailed {
                message: format!("query active_subscription_dids: {err}"),
            })?;
        let mut dids = std::collections::HashSet::new();
        for row in rows {
            dids.insert(row.map_err(|err| StorageError::QueryFailed {
                message: format!("row decode active_subscription_dids: {err}"),
            })?);
        }
        Ok(dids)
    }

    /// Read a federated row's authoritative `SignedClaim` from its artifact.
    fn read_artifact_at(
        &self,
        projection: &FederatedProjection,
    ) -> Result<SignedClaim, StorageError> {
        let (resolved, bytes) = self.read_artifact_bytes(projection)?;
        serde_json::from_slice(&bytes).map_err(|err| StorageError::QueryFailed {
            message: format!(
                "deserialize federated artifact {}: {err}",
                resolved.display()
            ),
        })
    }

    /// Read a federated row's claim in its stored ADR-071 mode: an
    /// app-signed artifact is the `SignedClaim` serde shape; a self-attested
    /// artifact is the `UnsignedClaim` shape, re-paired with its CID.
    fn read_claim_record_at(
        &self,
        projection: &FederatedProjection,
    ) -> Result<claim_domain::ClaimRecord, StorageError> {
        if projection.provenance != SELF_ATTESTED {
            return self
                .read_artifact_at(projection)
                .map(claim_domain::ClaimRecord::AppSigned);
        }
        let (resolved, bytes) = self.read_artifact_bytes(projection)?;
        let failed = |detail: String| StorageError::QueryFailed {
            message: format!("self-attested artifact {}: {detail}", resolved.display()),
        };
        let unsigned: claim_domain::UnsignedClaim =
            serde_json::from_slice(&bytes).map_err(|err| failed(err.to_string()))?;
        claim_domain::SelfAttestedClaim::new(unsigned)
            .map(claim_domain::ClaimRecord::SelfAttested)
            .map_err(|err| failed(err.to_string()))
    }

    /// The bytes of a federated row's artifact, read where this store keeps
    /// it ([`artifact_paths::stored_artifact`]): an own claim by its CID
    /// under `claims/` (never the absolute path recorded at write time, so a
    /// moved store still reads), a pulled claim under `peer_claims/`. A CID
    /// or recorded path that is not plain is refused, never joined (D17).
    fn read_artifact_bytes(
        &self,
        projection: &FederatedProjection,
    ) -> Result<(PathBuf, Vec<u8>), StorageError> {
        let resolved = artifact_paths::stored_artifact(
            &self.claims_dir,
            &self.peer_claims_root,
            &projection.source_table,
            &projection.cid,
            &projection.artifact_path,
        )
        .ok_or_else(|| StorageError::QueryFailed {
            message: format!(
                "refusing to read the artifact of {} claim {:?}: not a plain CID or path",
                projection.source_table, projection.cid
            ),
        })?;
        let bytes = fs::read(&resolved).map_err(|err| StorageError::QueryFailed {
            message: format!("read federated artifact {}: {err}", resolved.display()),
        })?;
        Ok((resolved, bytes))
    }
}

/// Lightweight projection from the federated UNION-ALL query — just the
/// attribution + the artifact pointer. The full `SignedClaim` is read from
/// the artifact afterward so the returned row is byte-faithful.
struct FederatedProjection {
    author_did: String,
    cid: String,
    source_table: String,
    artifact_path: String,
    provenance: String,
}

/// The `peer_claims.provenance` value of a self-attested row (ADR-071, v6).
pub(crate) const SELF_ATTESTED: &str = "self-attested";

// -----------------------------------------------------------------------------
// `StoragePort` impl — port-shaped, railway-oriented (nw-fp-domain-modeling §8)
// -----------------------------------------------------------------------------

impl StoragePort for DuckDbStorageAdapter {
    fn probe(&self) -> ProbeOutcome {
        let conn = match self.conn.lock() {
            Ok(c) => c,
            Err(lock_err) => {
                return ProbeOutcome::Refused {
                    reason: ports::ProbeRefusalReason::StorageFsyncUnreliable,
                    detail: lock_err.to_string(),
                    structured: serde_json::json!({}),
                };
            }
        };
        probe::run_probe(&conn, &self.claims_dir)
    }

    fn write_signed_claim(&self, signed: &SignedClaim) -> Result<(), StorageError> {
        let cid = &signed.signature.signed_cid;
        let artifact = self
            .artifact_path(cid)
            .ok_or_else(|| StorageError::WriteFailed {
                cid: cid.clone(),
                message: "not a plain CID token".to_string(),
            })?;
        let artifact_tmp = artifact.with_extension("json.tmp");

        // Step 1: serialize the SignedClaim once. Both the file write
        // and the eventual at_uri reconstruction use the same bytes.
        let json_bytes =
            serde_json::to_vec_pretty(signed).map_err(|err| StorageError::WriteFailed {
                cid: cid.clone(),
                message: format!("serialize signed claim: {err}"),
            })?;

        // Step 2: atomic file write — tmp + fsync + rename. POSIX
        // guarantees rename(2) is atomic on the same filesystem.
        {
            let mut f =
                fs::File::create(&artifact_tmp).map_err(|err| StorageError::WriteFailed {
                    cid: cid.clone(),
                    message: format!("create {}: {err}", artifact_tmp.display()),
                })?;
            f.write_all(&json_bytes)
                .map_err(|err| StorageError::WriteFailed {
                    cid: cid.clone(),
                    message: format!("write {}: {err}", artifact_tmp.display()),
                })?;
            f.sync_all().map_err(|err| StorageError::WriteFailed {
                cid: cid.clone(),
                message: format!("sync_all {}: {err}", artifact_tmp.display()),
            })?;
        }
        fs::rename(&artifact_tmp, &artifact).map_err(|err| StorageError::WriteFailed {
            cid: cid.clone(),
            message: format!(
                "rename {} -> {}: {err}",
                artifact_tmp.display(),
                artifact.display()
            ),
        })?;

        // Step 3: DB transaction — insert claim + evidence + references.
        let mut conn = self
            .conn
            .lock()
            .map_err(|lock_err| StorageError::WriteFailed {
                cid: cid.clone(),
                message: lock_err.to_string(),
            })?;

        let tx = conn
            .transaction()
            .map_err(|err| StorageError::WriteFailed {
                cid: cid.clone(),
                message: format!("begin tx: {err}"),
            })?;

        let composed_at_naive = parse_composed_at(&signed.unsigned.composed_at).map_err(|err| {
            StorageError::WriteFailed {
                cid: cid.clone(),
                message: err,
            }
        })?;
        let confidence_f64 = signed.unsigned.confidence.value();

        tx.execute(
            "INSERT INTO claims (cid, subject, predicate, object, confidence, \
             author_did, composed_at, artifact_path) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
            duckdb::params![
                cid.0,
                signed.unsigned.subject,
                signed.unsigned.predicate,
                signed.unsigned.object,
                confidence_f64,
                signed.unsigned.author_did.0,
                composed_at_naive,
                artifact.display().to_string(),
            ],
        )
        .map_err(|err| StorageError::WriteFailed {
            cid: cid.clone(),
            message: format!("insert into claims: {err}"),
        })?;

        for (ordinal, evidence) in signed.unsigned.evidence.iter().enumerate() {
            tx.execute(
                "INSERT INTO claim_evidence (cid, evidence, ordinal) VALUES (?, ?, ?)",
                duckdb::params![cid.0, evidence, ordinal as i32],
            )
            .map_err(|err| StorageError::WriteFailed {
                cid: cid.clone(),
                message: format!("insert into claim_evidence: {err}"),
            })?;
        }

        for r in &signed.unsigned.references {
            tx.execute(
                "INSERT INTO claim_references (referencing_cid, referenced_cid, ref_type) \
                 VALUES (?, ?, ?)",
                duckdb::params![cid.0, r.cid.0, reference_type_to_sql(r.ref_type)],
            )
            .map_err(|err| StorageError::WriteFailed {
                cid: cid.clone(),
                message: format!("insert into claim_references: {err}"),
            })?;
        }

        tx.commit().map_err(|err| StorageError::WriteFailed {
            cid: cid.clone(),
            message: format!("commit tx: {err}"),
        })?;

        Ok(())
    }

    fn write_signed_philosophy(&self, signed: &SignedPhilosophy) -> Result<(), StorageError> {
        // Mirrors `write_signed_claim`'s atomic contract (ADR-059 §4.5):
        // artifact file first (tmp + fsync + rename), then the DB row inside a
        // transaction. The artifact embeds `author_did` (self-describing, PA-5);
        // the `object_id UNIQUE` slot is enforced by the DB — a duplicate
        // surfaces `StorageError::WriteFailed` (typed, never a panic) so the
        // CLI collision path can render a refusal (03-02 defense-in-depth).
        let cid = &signed.signature.signed_cid;
        let artifact = self.philosophy_artifact_path(cid);
        let artifact_tmp = artifact.with_extension("json.tmp");

        // Step 1: serialize the SignedPhilosophy once (embeds author_did).
        let json_bytes =
            serde_json::to_vec_pretty(signed).map_err(|err| StorageError::WriteFailed {
                cid: cid.clone(),
                message: format!("serialize signed philosophy: {err}"),
            })?;

        // Step 2: atomic file write — tmp + fsync + rename (POSIX atomic).
        {
            let mut f =
                fs::File::create(&artifact_tmp).map_err(|err| StorageError::WriteFailed {
                    cid: cid.clone(),
                    message: format!("create {}: {err}", artifact_tmp.display()),
                })?;
            f.write_all(&json_bytes)
                .map_err(|err| StorageError::WriteFailed {
                    cid: cid.clone(),
                    message: format!("write {}: {err}", artifact_tmp.display()),
                })?;
            f.sync_all().map_err(|err| StorageError::WriteFailed {
                cid: cid.clone(),
                message: format!("sync_all {}: {err}", artifact_tmp.display()),
            })?;
        }
        fs::rename(&artifact_tmp, &artifact).map_err(|err| StorageError::WriteFailed {
            cid: cid.clone(),
            message: format!(
                "rename {} -> {}: {err}",
                artifact_tmp.display(),
                artifact.display()
            ),
        })?;

        // Step 3: DB transaction — insert the philosophies row.
        let composed_at_naive =
            parse_composed_at(&signed.composed_at).map_err(|err| StorageError::WriteFailed {
                cid: cid.clone(),
                message: err,
            })?;

        let mut conn = self
            .conn
            .lock()
            .map_err(|lock_err| StorageError::WriteFailed {
                cid: cid.clone(),
                message: lock_err.to_string(),
            })?;

        let tx = conn
            .transaction()
            .map_err(|err| StorageError::WriteFailed {
                cid: cid.clone(),
                message: format!("begin tx: {err}"),
            })?;

        tx.execute(
            "INSERT INTO philosophies (cid, object_id, name, description, \
             author_did, composed_at, artifact_path) \
             VALUES (?, ?, ?, ?, ?, ?, ?)",
            duckdb::params![
                cid.0,
                signed.object_id,
                signed.philosophy.name,
                signed.philosophy.description,
                signed.author_did.0,
                composed_at_naive,
                artifact.display().to_string(),
            ],
        )
        .map_err(|err| StorageError::WriteFailed {
            cid: cid.clone(),
            message: format!(
                "insert into philosophies (object_id {:?}): {err}",
                signed.object_id
            ),
        })?;

        tx.commit().map_err(|err| StorageError::WriteFailed {
            cid: cid.clone(),
            message: format!("commit tx: {err}"),
        })?;

        Ok(())
    }

    fn read_signed_claim(&self, cid: &Cid) -> Result<Option<SignedClaim>, StorageError> {
        // The on-disk JSON file is the authoritative artifact
        // (data-models.md). Read from it, not from the derived DB
        // index, so byte-equality is guaranteed.
        let conn = self
            .conn
            .lock()
            .map_err(|lock_err| StorageError::ReadFailed {
                cid: cid.clone(),
                message: lock_err.to_string(),
            })?;

        let stored: Option<String> = conn
            .query_row(
                "SELECT cid FROM claims WHERE cid = ?",
                duckdb::params![cid.0],
                |row| row.get::<_, String>(0),
            )
            .optional()
            .map_err(|err| StorageError::ReadFailed {
                cid: cid.clone(),
                message: format!("query claims: {err}"),
            })?;

        drop(conn);

        if stored.is_none() {
            return Ok(None);
        }

        // The artifact is read where this store keeps it (`<claims_dir>/<cid>.json`,
        // where `write_signed_claim` put it), not at the absolute path recorded
        // then: a store restored or moved to another home still reads its claims.
        let artifact_path = self
            .artifact_path(cid)
            .ok_or_else(|| StorageError::ReadFailed {
                cid: cid.clone(),
                message: "refusing to read the artifact: not a plain CID token".to_string(),
            })?;
        let bytes = fs::read(&artifact_path).map_err(|err| StorageError::ReadFailed {
            cid: cid.clone(),
            message: format!("read artifact {}: {err}", artifact_path.display()),
        })?;

        let claim: SignedClaim =
            serde_json::from_slice(&bytes).map_err(|err| StorageError::ReadFailed {
                cid: cid.clone(),
                message: format!("deserialize artifact: {err}"),
            })?;

        Ok(Some(claim))
    }

    fn query_by_subject(&self, subject: &str) -> Result<Vec<SignedClaim>, StorageError> {
        let conn = self
            .conn
            .lock()
            .map_err(|lock_err| StorageError::QueryFailed {
                message: lock_err.to_string(),
            })?;

        let mut stmt = conn
            .prepare("SELECT cid FROM claims WHERE subject = ? ORDER BY cid")
            .map_err(|err| StorageError::QueryFailed {
                message: format!("prepare query_by_subject: {err}"),
            })?;

        let cid_iter = stmt
            .query_map(duckdb::params![subject], |row| {
                row.get::<_, String>(0).map(Cid)
            })
            .map_err(|err| StorageError::QueryFailed {
                message: format!("query_map: {err}"),
            })?;

        let mut cids: Vec<Cid> = Vec::new();
        for cid in cid_iter {
            cids.push(cid.map_err(|err| StorageError::QueryFailed {
                message: format!("row decode: {err}"),
            })?);
        }
        drop(stmt);
        drop(conn);

        let mut results = Vec::with_capacity(cids.len());
        for cid in cids {
            if let Some(claim) = self.read_signed_claim(&cid)? {
                results.push(claim);
            }
        }
        Ok(results)
    }

    fn query_referencing(
        &self,
        target_cid: &Cid,
    ) -> Result<Vec<(Cid, ReferenceType)>, StorageError> {
        let conn = self
            .conn
            .lock()
            .map_err(|lock_err| StorageError::QueryFailed {
                message: lock_err.to_string(),
            })?;

        let mut stmt = conn
            .prepare(
                "SELECT referencing_cid, ref_type FROM claim_references \
                 WHERE referenced_cid = ?",
            )
            .map_err(|err| StorageError::QueryFailed {
                message: format!("prepare query_referencing: {err}"),
            })?;

        let rows = stmt
            .query_map(duckdb::params![target_cid.0], |row| {
                let cid_str: String = row.get(0)?;
                let ref_type_str: String = row.get(1)?;
                Ok((cid_str, ref_type_str))
            })
            .map_err(|err| StorageError::QueryFailed {
                message: format!("query_map: {err}"),
            })?;

        let mut results = Vec::new();
        for row in rows {
            let (cid_str, ref_type_str) = row.map_err(|err| StorageError::QueryFailed {
                message: format!("row decode: {err}"),
            })?;
            let ref_type = reference_type_from_sql(&ref_type_str)
                .map_err(|err| StorageError::QueryFailed { message: err })?;
            results.push((Cid(cid_str), ref_type));
        }

        Ok(results)
    }

    fn record_publication(
        &self,
        cid: &Cid,
        at_uri: &str,
        published_at: DateTime<Utc>,
    ) -> Result<(), StorageError> {
        let conn = self
            .conn
            .lock()
            .map_err(|lock_err| StorageError::WriteFailed {
                cid: cid.clone(),
                message: lock_err.to_string(),
            })?;

        let published_naive = published_at.naive_utc();

        conn.execute(
            "UPDATE claims SET at_uri = ?, published_at = ? WHERE cid = ?",
            duckdb::params![at_uri, published_naive, cid.0],
        )
        .map_err(|err| StorageError::WriteFailed {
            cid: cid.clone(),
            message: format!("update record_publication: {err}"),
        })?;

        Ok(())
    }

    fn published_at(&self, cid: &Cid) -> Result<Option<DateTime<Utc>>, StorageError> {
        let read_failed = |message: String| StorageError::ReadFailed {
            cid: cid.clone(),
            message,
        };
        let conn = self
            .conn
            .lock()
            .map_err(|lock_err| read_failed(lock_err.to_string()))?;
        let published: Option<Option<chrono::NaiveDateTime>> = conn
            .query_row(
                "SELECT published_at FROM claims WHERE cid = ?",
                duckdb::params![cid.0],
                |row| row.get(0),
            )
            .optional()
            .map_err(|err| read_failed(format!("query claims.published_at: {err}")))?;
        Ok(published.flatten().map(|naive| naive.and_utc()))
    }

    fn query_federated_by_subject(&self, subject: &str) -> Result<Vec<FederatedRow>, StorageError> {
        // SAFE cross-store read (data-models.md §"Cross-store query
        // examples"): a SQL `UNION ALL` that projects `author_did`
        // EXPLICITLY from BOTH `claims` and `peer_claims`. This is the
        // structural anti-merging defense (I-FED-1 layer 2): because the
        // literal names both tables AND projects `author_did`, it passes
        // `xtask check-arch::no_cross_table_join_elides_author`. It is
        // NEVER a JOIN (which would risk eliding attribution).
        //
        // The query yields only the lightweight projection
        // `(author_did, cid, source_table, signed_record_path)`; the
        // authoritative `SignedClaim` is then read from the on-disk
        // artifact per row so the returned claim is byte-faithful
        // (its CID + signature still round-trip), matching the slice-01
        // `query_by_subject` strategy.
        let projections: Vec<FederatedProjection> = {
            let conn = self
                .conn
                .lock()
                .map_err(|lock_err| StorageError::QueryFailed {
                    message: lock_err.to_string(),
                })?;

            let mut stmt = conn
                .prepare(
                    "SELECT author_did, cid, source_table, artifact_path, provenance FROM ( \
                       SELECT c.author_did AS author_did, \
                              c.cid AS cid, \
                              'Own' AS source_table, \
                              c.artifact_path AS artifact_path, \
                              'app-signed' AS provenance \
                       FROM claims c \
                       WHERE c.subject = ? \
                       UNION ALL \
                       SELECT pc.author_did AS author_did, \
                              pc.cid AS cid, \
                              'Peer' AS source_table, \
                              pc.signed_record_path AS artifact_path, \
                              pc.provenance AS provenance \
                       FROM peer_claims pc \
                       WHERE pc.subject = ? \
                     ) ORDER BY source_table, cid",
                )
                .map_err(|err| StorageError::QueryFailed {
                    message: format!("prepare query_federated_by_subject: {err}"),
                })?;

            let rows = stmt
                .query_map(duckdb::params![subject, subject], |row| {
                    Ok(FederatedProjection {
                        author_did: row.get::<_, String>(0)?,
                        cid: row.get::<_, String>(1)?,
                        source_table: row.get::<_, String>(2)?,
                        artifact_path: row.get::<_, String>(3)?,
                        provenance: row.get::<_, String>(4)?,
                    })
                })
                .map_err(|err| StorageError::QueryFailed {
                    message: format!("query_map federated: {err}"),
                })?;

            let mut collected = Vec::new();
            for row in rows {
                collected.push(row.map_err(|err| StorageError::QueryFailed {
                    message: format!("row decode federated: {err}"),
                })?);
            }
            collected
        };

        // The set of currently-ACTIVE peer subscriptions (removed_at IS
        // NULL). A `Peer`-sourced row whose author is in this set is a
        // `SubscribedPeer`; one whose subscription was soft-removed (or
        // never present) is an `UnsubscribedCache` (ADR-014 soft-remove
        // residue). Read once, up front, so the per-row classification is
        // an O(1) set membership test.
        let active_peers = self.active_subscription_dids()?;

        let mut results = Vec::with_capacity(projections.len());
        for projection in projections {
            let source_table = match projection.source_table.as_str() {
                "Own" => SourceTable::Own,
                "Peer" => SourceTable::Peer,
                other => {
                    return Err(StorageError::QueryFailed {
                        message: format!("unknown source_table {other:?} in federated read"),
                    })
                }
            };

            // Normalize attribution to the BARE DID (fragment stripped) so
            // own rows (`claims.author_did` carries the `#org.openlore.application`
            // signing-key fragment) and peer rows (already bare) group under
            // ONE header per author. The signing-key fragment is a locator,
            // not an attribution distinction.
            let author_did = bare_did(&projection.author_did);

            let author_relationship = match source_table {
                SourceTable::Own => AuthorRelationship::You,
                SourceTable::Peer => {
                    if active_peers.contains(&author_did) {
                        AuthorRelationship::SubscribedPeer
                    } else {
                        AuthorRelationship::UnsubscribedCache
                    }
                }
            };

            let claim = self.read_claim_record_at(&projection)?;

            results.push(FederatedRow {
                author_did: claim_domain::Did(author_did),
                author_relationship,
                claim,
                source_table,
            });
        }

        Ok(results)
    }

    // -------- slice-04 (scoring + graph) --------
    //
    // The four new read methods AUGMENT the SAME single-file DuckDB store
    // (WD-8 — NO new table, NO store swap). Each delegates to the
    // `graph_query` effect-shell helpers, which carry the recursive-CTE +
    // attributed `UNION ALL` SQL (cross-store reads project `author_did`
    // explicitly — `xtask check-arch`'s extended
    // `no_cross_table_join_elides_author` enforces it; aggregation is the pure
    // `scoring` core's job, NEVER SQL). Bodies are SCAFFOLD: true (slice-04) —
    // the live SQL lands per-scenario in Phase 03/04/05.

    fn query_by_object(&self, object: &str) -> Result<Vec<AttributedClaim>, StorageError> {
        graph_query::query_by_object(&self.conn, object)
    }

    fn query_by_contributor(&self, author_did: &Did) -> Result<Vec<AttributedClaim>, StorageError> {
        graph_query::query_by_contributor(&self.conn, author_did)
    }

    fn query_attributed_for_scoring(
        &self,
        filter: &ScoringFilter,
    ) -> Result<Vec<ports::ScoringFeedRow>, StorageError> {
        graph_query::query_attributed_for_scoring(&self.conn, filter)
    }

    fn traverse_graph(
        &self,
        start: &GraphNode,
        bound: &TraversalBound,
    ) -> Result<TraversalResult, StorageError> {
        graph_query::traverse_graph(&self.conn, start, bound)
    }
}

// -----------------------------------------------------------------------------
// Small named helpers (nw-fp-usable-design — never inline a one-liner that
// has a domain name)
// -----------------------------------------------------------------------------

/// Strip the `#fragment` from a DID, returning the bare DID. The author
/// `claims` table stores the full `did:...#org.openlore.application` signing
/// locator; the federated read normalizes to the bare form so own + peer
/// rows attribute under one author header (matches the peer adapter's
/// `bare_did`).
pub(crate) fn bare_did(did: &str) -> String {
    did.split('#').next().unwrap_or(did).to_string()
}

/// `ReferenceType` → wire string used in the SQL `CHECK` constraint.
pub(crate) fn reference_type_to_sql(rt: ReferenceType) -> &'static str {
    match rt {
        ReferenceType::Retracts => "retracts",
        ReferenceType::Corrects => "corrects",
        ReferenceType::Counters => "counters",
        ReferenceType::Supersedes => "supersedes",
    }
}

/// Inverse of `reference_type_to_sql`. Returns `Err(msg)` on unknown
/// strings — defends against direct DB tampering producing a string
/// outside the four known variants.
pub(crate) fn reference_type_from_sql(s: &str) -> Result<ReferenceType, String> {
    match s {
        "retracts" => Ok(ReferenceType::Retracts),
        "corrects" => Ok(ReferenceType::Corrects),
        "counters" => Ok(ReferenceType::Counters),
        "supersedes" => Ok(ReferenceType::Supersedes),
        other => Err(format!("unknown ref_type in DB: {other:?}")),
    }
}

/// Parse the RFC3339 `composedAt` string into a `NaiveDateTime` (UTC)
/// suitable for the `TIMESTAMP` column. The signed-claim wire format
/// uses RFC3339 with `Z` suffix; we accept the broader RFC3339 shape
/// and re-normalize to UTC.
fn parse_composed_at(s: &str) -> Result<NaiveDateTime, String> {
    DateTime::parse_from_rfc3339(s)
        .map(|dt| dt.with_timezone(&Utc).naive_utc())
        .map_err(|err| format!("parse composed_at {s:?}: {err}"))
}

// -----------------------------------------------------------------------------
// `OptionalExtension` shim — duckdb 1.x doesn't ship `Option<T>` ext for
// `query_row` so we mirror the rusqlite trick locally.
// -----------------------------------------------------------------------------

trait OptionalExtension<T> {
    fn optional(self) -> Result<Option<T>, duckdb::Error>;
}

impl<T> OptionalExtension<T> for Result<T, duckdb::Error> {
    fn optional(self) -> Result<Option<T>, duckdb::Error> {
        match self {
            Ok(v) => Ok(Some(v)),
            Err(duckdb::Error::QueryReturnedNoRows) => Ok(None),
            Err(e) => Err(e),
        }
    }
}

// -----------------------------------------------------------------------------
// Migration-v3 integration tests (Mandate 6: adapter tests use REAL DuckDB).
//
// These enter through the public driving surface (`DuckDbStorageAdapter::open`,
// which runs migration v3) and assert at the DB boundary — the observable
// schema state. They are RED before `schema_v3` lands and the v3 runner is
// wired into `open`; GREEN after.
//
// Behavior budget: 3 distinct behaviors (table creation; version
// registration; CHECK enforcement) → 3 tests, within the 2×3=6 budget.
// -----------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::artifact_paths::is_plain_cid;
    use claim_domain::{Confidence, Did, SignatureBlock, UnsignedClaim};
    use ports::{AuthorRelationship, PeerStoragePort, SourceTable, StoreReadPort};
    use tempfile::tempdir;
    use url::Url;

    /// Open a fresh adapter on a tmp DB file; hand back the tempdir (to keep
    /// the file alive) and the adapter, whose handle tests lock directly for
    /// schema introspection.
    fn open_tmp() -> (tempfile::TempDir, DuckDbStorageAdapter) {
        let dir = tempdir().expect("tempdir");
        let db_path = dir.path().join("openlore.duckdb");
        let adapter = DuckDbStorageAdapter::open(&db_path).expect("open adapter");
        (dir, adapter)
    }

    /// Build a `SignedClaim` authored by `author_did` (bare DID; the
    /// `#fragment` is appended) about `subject`. `cid` is both the
    /// `signed_cid` and the row primary key. Confidence routes through
    /// serde (the wrapper is crate-private).
    fn signed_claim(author_did: &str, subject: &str, object: &str, cid: &str) -> SignedClaim {
        let confidence: Confidence = serde_json::from_value(serde_json::json!(0.5))
            .expect("0.5 is a well-formed confidence");
        SignedClaim {
            unsigned: UnsignedClaim {
                subject: subject.to_string(),
                predicate: "embodiesPhilosophy".to_string(),
                object: object.to_string(),
                evidence: vec!["https://github.com/rust-lang/cargo".to_string()],
                confidence,
                author_did: Did(format!("{author_did}#org.openlore.application")),
                composed_at: "2026-05-22T09:18:44Z".to_string(),
                references: Vec::new(),
                reason: None,
            },
            signature: SignatureBlock {
                signed_cid: Cid(cid.to_string()),
                signature_bytes: vec![0u8; 64],
                verification_method: format!("{author_did}#org.openlore.application"),
            },
        }
    }

    /// Build a minimal `SignedPhilosophy` for the slice-24 mint-storage tests.
    /// `cid` is both the artifact filename stem and the row PK; `object_id` is
    /// the derived join key carried onto the row (the `UNIQUE` slot).
    fn signed_philosophy(
        name: &str,
        description: &str,
        author_did: &str,
        cid: &str,
        object_id: &str,
    ) -> SignedPhilosophy {
        SignedPhilosophy {
            philosophy: ports::lexicon::Philosophy {
                name: name.to_string(),
                description: description.to_string(),
                aliases: Vec::new(),
                see_also: Vec::new(),
            },
            object_id: object_id.to_string(),
            author_did: Did(format!("{author_did}#org.openlore.application")),
            composed_at: "2026-07-08T12:00:00Z".to_string(),
            signature: SignatureBlock {
                signed_cid: Cid(cid.to_string()),
                signature_bytes: vec![0u8; 64],
                verification_method: format!("{author_did}#org.openlore.application"),
            },
        }
    }

    /// Behavior (slice-24, ADR-059 §4.5): `write_signed_philosophy` persists
    /// the signed `<cid>.json` artifact under `philosophies/` (embedding the
    /// author DID — PA-5) AND the `philosophies` row (object_id + author_did).
    #[test]
    fn write_signed_philosophy_persists_artifact_and_row() {
        let (dir, adapter) = open_tmp();
        let signed = signed_philosophy(
            "capability-security",
            "Grant each component only the minimum authority it needs.",
            "did:plc:test-jeff",
            "bafyphilaaaa",
            "org.openlore.philosophy.capability-security",
        );

        adapter
            .write_signed_philosophy(&signed)
            .expect("write signed philosophy");

        // Row present carrying the derived object_id + the author DID.
        {
            let conn = adapter.conn.lock().expect("lock conn");
            let (object_id, author_did): (String, String) = conn
                .query_row(
                    "SELECT object_id, author_did FROM philosophies WHERE cid = ?",
                    duckdb::params!["bafyphilaaaa"],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .expect("philosophies row must be present");
            assert_eq!(object_id, "org.openlore.philosophy.capability-security");
            assert!(
                author_did.contains("did:plc:test-jeff"),
                "row must record the author DID; got {author_did:?}"
            );
        }

        // Artifact on disk under `philosophies/`, self-describing (author DID).
        let artifact = dir.path().join("philosophies").join("bafyphilaaaa.json");
        assert!(
            artifact.exists(),
            "signed philosophy artifact must exist at {}",
            artifact.display()
        );
        let json = std::fs::read_to_string(&artifact).expect("read artifact");
        assert!(
            json.contains("did:plc:test-jeff"),
            "the signed artifact must embed the author DID (self-describing, PA-5); got:\n{json}"
        );
    }

    /// Behavior (slice-24, AC-003.3 defense-in-depth): a SECOND record with the
    /// same `object_id` (different content ⟹ different cid) violates the
    /// `object_id UNIQUE` slot and surfaces a TYPED `StorageError` (never a
    /// panic), leaving exactly one row for that object id.
    #[test]
    fn duplicate_object_id_is_a_typed_error_not_a_panic() {
        let (_dir, adapter) = open_tmp();
        let first = signed_philosophy(
            "capability-security",
            "First description.",
            "did:plc:test-jeff",
            "bafyphilbbbb",
            "org.openlore.philosophy.capability-security",
        );
        adapter
            .write_signed_philosophy(&first)
            .expect("first write succeeds");

        let duplicate = signed_philosophy(
            "capability-security",
            "A DIFFERENT description (distinct cid, same object_id).",
            "did:plc:test-jeff",
            "bafyphilcccc",
            "org.openlore.philosophy.capability-security",
        );
        let result = adapter.write_signed_philosophy(&duplicate);
        assert!(
            matches!(result, Err(StorageError::WriteFailed { .. })),
            "a duplicate object_id must return a typed WriteFailed error, got {result:?}"
        );

        let conn = adapter.conn.lock().expect("lock conn");
        let count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM philosophies WHERE object_id = ?",
                duckdb::params!["org.openlore.philosophy.capability-security"],
                |row| row.get(0),
            )
            .expect("count query");
        assert_eq!(
            count, 1,
            "object_id UNIQUE must keep exactly one row for the colliding id"
        );
    }

    /// Behavior (slice-24): `open` migrates to schema v4 and the `philosophies`
    /// table exists — the probe compares against v4, so its own schema is
    /// accepted (probe asserts v4).
    #[test]
    fn migration_v4_registers_schema_version_four() {
        let (_dir, adapter) = open_tmp();
        let conn = adapter.conn.lock().expect("lock conn");
        // The schema head moved on (v5, contribution links); v4 must still
        // have been applied and recorded on the way.
        let v4_rows: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM schema_version WHERE version = 4",
                [],
                |row| row.get(0),
            )
            .expect("read schema_version v4");
        assert_eq!(
            v4_rows, 1,
            "open must migrate through schema v4 (ADR-059 §4.5 minted storage)"
        );
        conn.execute_batch("SELECT * FROM philosophies LIMIT 0")
            .expect("philosophies table must exist after migration v4");
    }

    /// Behavior: migration v3 creates all four peer-storage tables.
    ///
    /// Observable check: `SELECT * FROM <table> LIMIT 0` succeeds for
    /// each table (it errors with "table does not exist" if the table is
    /// absent). LIMIT 0 returns no rows but still validates the table +
    /// every column reference resolves.
    #[test]
    fn migration_v3_creates_all_four_peer_tables() {
        let (_dir, adapter) = open_tmp();
        let conn = adapter.conn.lock().expect("lock conn");

        for table in [
            "peer_subscriptions",
            "peer_claims",
            "peer_claim_references",
            "peer_claim_evidence",
        ] {
            let sql = format!("SELECT * FROM {table} LIMIT 0");
            conn.execute_batch(&sql)
                .unwrap_or_else(|err| panic!("table {table} must exist after migration v3: {err}"));
        }
    }

    /// Behavior: migration v3 registers schema_version (version=3,
    /// description='slice-03 peer storage'), and re-opening is idempotent
    /// (still exactly one v3 row).
    #[test]
    fn migration_v3_registers_schema_version_three_idempotently() {
        let dir = tempdir().expect("tempdir");
        let db_path = dir.path().join("openlore.duckdb");

        // First open applies migration v3.
        {
            let adapter = DuckDbStorageAdapter::open(&db_path).expect("first open");
            let conn = adapter.conn.lock().expect("lock conn");
            let description: String = conn
                .query_row(
                    "SELECT description FROM schema_version WHERE version = 3",
                    [],
                    |row| row.get(0),
                )
                .expect("schema_version v3 row must exist");
            assert_eq!(
                description, "slice-03 peer storage",
                "schema_version v3 description must match the acceptance criterion"
            );
        }

        // Second open must be a no-op for v3 (idempotent forward-only).
        {
            let adapter = DuckDbStorageAdapter::open(&db_path).expect("re-open");
            let conn = adapter.conn.lock().expect("lock conn");
            let v3_count: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM schema_version WHERE version = 3",
                    [],
                    |row| row.get(0),
                )
                .expect("count v3 rows");
            assert_eq!(
                v3_count, 1,
                "re-opening must NOT insert a duplicate schema_version v3 row (idempotent migration)"
            );
        }
    }

    /// Behavior: the `CHECK (author_did <> '')` constraint on
    /// `peer_claims` rejects an empty-author_did insert (I-FED-2
    /// defense-in-depth). The insert MUST error; we assert the adapter's
    /// shared connection refuses it.
    #[test]
    fn peer_claims_check_rejects_empty_author_did() {
        let (_dir, adapter) = open_tmp();
        let conn = adapter.conn.lock().expect("lock conn");

        let result = conn.execute(
            "INSERT INTO peer_claims \
             (cid, author_did, subject, predicate, object, confidence, \
              composed_at, fetched_at, fetched_from_pds, signed_record_path) \
             VALUES (?, ?, ?, ?, ?, ?, now(), now(), ?, ?)",
            duckdb::params![
                "bafytestcid",
                "", // empty author_did — MUST be rejected by CHECK
                "github:rust-lang/cargo",
                "embodiesPhilosophy",
                "org.openlore.philosophy.x",
                0.5_f64,
                "https://pds.example.test",
                "/tmp/peer_claims/x/bafytestcid.json",
            ],
        );

        assert!(
            result.is_err(),
            "INSERT with empty author_did must be rejected by the CHECK (author_did <> '') constraint"
        );
    }

    /// FQ-1 (step 05-06): `query_federated_by_subject` returns rows from
    /// both the user's own author store AND the cached peer store for the
    /// subject — each row carrying its OWN author_did (anti-merging,
    /// I-FED-1), the correct `source_table`, and the correct
    /// `author_relationship` (You for own; SubscribedPeer for an active
    /// peer subscription). The UNION-ALL never merges: distinct authors
    /// stay distinct rows.
    #[test]
    fn query_federated_by_subject_returns_own_and_peer_rows_attributed_per_row() {
        let local_did = "did:plc:test-jeff";
        let peer_did = "did:plc:rachel-test";
        let subject = "github:rust-lang/cargo";

        let (_dir, storage) = open_tmp();
        let peer = storage.peer_adapter(&Did(local_did.to_string()));

        // Own claim → `claims` table via the slice-01 write path.
        let own = signed_claim(
            local_did,
            subject,
            "org.openlore.philosophy.local-first",
            "bafyowncid0000000000000000000000000000000000",
        );
        storage.write_signed_claim(&own).expect("write own claim");

        // An ACTIVE subscription to Rachel so the row is annotated
        // SubscribedPeer (not UnsubscribedCache).
        let endpoint = Url::parse("https://pds.example.test").expect("valid url");
        peer.add_subscription(ports::PeerSubscription {
            peer_did: Did(peer_did.to_string()),
            peer_handle: "rachel.test".to_string(),
            peer_pds_endpoint: endpoint.clone(),
            subscribed_at: Utc::now(),
            removed_at: None,
        })
        .expect("add subscription");

        // Two peer claims → `peer_claims` table via the pull write path.
        for (object, cid) in [
            (
                "org.openlore.philosophy.dependency-pinning",
                "bafypeercid001000000000000000000000000000000",
            ),
            (
                "org.openlore.philosophy.reproducible-builds",
                "bafypeercid002000000000000000000000000000000",
            ),
        ] {
            let peer_claim = signed_claim(peer_did, subject, object, cid);
            peer.write_peer_claim(
                &Did(peer_did.to_string()),
                &peer_claim,
                &endpoint,
                Utc::now(),
            )
            .expect("write peer claim");
        }

        let rows = storage
            .query_federated_by_subject(subject)
            .expect("query_federated_by_subject");

        assert_eq!(
            rows.len(),
            3,
            "expected 1 own + 2 peer rows from the UNION ALL; got {}",
            rows.len()
        );

        // Anti-merging: exactly two DISTINCT author DIDs, each row carrying
        // a non-empty author_did (the field is non-Option at the type level;
        // this asserts the adapter populated it from the right column).
        let own_rows: Vec<&FederatedRow> = rows
            .iter()
            .filter(|r| r.author_did.0 == local_did)
            .collect();
        let peer_rows: Vec<&FederatedRow> =
            rows.iter().filter(|r| r.author_did.0 == peer_did).collect();
        assert_eq!(own_rows.len(), 1, "exactly one own-authored row");
        assert_eq!(peer_rows.len(), 2, "exactly two peer-authored rows");

        // source_table + author_relationship are correct per provenance.
        assert_eq!(own_rows[0].source_table, SourceTable::Own);
        assert_eq!(own_rows[0].author_relationship, AuthorRelationship::You);
        for row in &peer_rows {
            assert_eq!(row.source_table, SourceTable::Peer);
            assert_eq!(row.author_relationship, AuthorRelationship::SubscribedPeer);
            assert!(
                !row.author_did.0.is_empty(),
                "every federated row carries a non-empty author_did (I-FED-1)"
            );
        }

        // The signed claims round-trip: the own row's CID matches, and each
        // peer row's CID is one of the two we wrote (no CID drift).
        assert_eq!(own_rows[0].claim.cid().0, own.signature.signed_cid.0);
        let peer_cids: std::collections::HashSet<String> =
            peer_rows.iter().map(|r| r.claim.cid().0.clone()).collect();
        assert_eq!(peer_cids.len(), 2, "two distinct peer CIDs preserved");
    }

    /// A subject with no matching rows in EITHER table returns an empty
    /// vec (not an error). Pins the empty-federation degenerate case the
    /// renderer's footer-only path relies on.
    #[test]
    fn query_federated_by_subject_empty_when_no_rows_match() {
        let (_dir, storage) = open_tmp();
        let rows = storage
            .query_federated_by_subject("github:does/not-exist")
            .expect("query_federated_by_subject");
        assert!(rows.is_empty(), "expected no rows; got {}", rows.len());
    }

    /// Behavior (slice-20 / US-FS-001/002 / ADR-057 D1 — the `You`-arm + the
    /// `UnsubscribedCache`-arm presence reads): over a fresh store seeded with TWO own
    /// claims (one author DID, two CIDs) and ONE soft-removed peer's TWO cached claims,
    /// `distinct_own_author_dids` returns EXACTLY the own author DID and
    /// `distinct_cached_peer_author_dids` returns EXACTLY the cached peer author DID
    /// (each a `SELECT DISTINCT author_did` over its single table) — VERBATIM, with the
    /// `#org.openlore.application` signing fragment retained (the effect shell bares both
    /// sides at membership time, R-FS-6). This pins the two new reads against the REAL
    /// DuckDB adapter so a mutant collapsing either to the empty set, to `{""}`, or to a
    /// wrong constant is caught. Each read projects `author_did` from its OWN single
    /// source table (no cross-source merge), so the own-author set and the cached-author
    /// set are DISJOINT and neither read leaks the other source's authors.
    #[test]
    fn distinct_own_and_cached_author_dids_project_each_single_table_verbatim() {
        let local_did = "did:plc:me-test";
        let peer_did = "did:plc:tobias-test";
        let subject = "github:rust-lang/cargo";

        let (_dir, storage) = open_tmp();
        let peer = storage.peer_adapter(&Did(local_did.to_string()));

        // TWO own claims (same author, two CIDs) → DISTINCT collapses to ONE own DID.
        for (object, cid) in [
            (
                "org.openlore.philosophy.local-first",
                "bafyowncid001000000000000000000000000000000",
            ),
            (
                "org.openlore.philosophy.dependency-pinning",
                "bafyowncid002000000000000000000000000000000",
            ),
        ] {
            let own = signed_claim(local_did, subject, object, cid);
            storage.write_signed_claim(&own).expect("write own claim");
        }

        // A SOFT-REMOVED peer (subscription removed) whose TWO cached claims are RETAINED
        // in `peer_claims` (the residue the `UnsubscribedCache` arm reads — slice-15 PS-4).
        let endpoint = Url::parse("https://pds.example.test").expect("valid url");
        peer.add_subscription(ports::PeerSubscription {
            peer_did: Did(peer_did.to_string()),
            peer_handle: "tobias.test".to_string(),
            peer_pds_endpoint: endpoint.clone(),
            subscribed_at: Utc::now(),
            removed_at: Some(Utc::now()),
        })
        .expect("add (soft-removed) subscription");
        for (object, cid) in [
            (
                "org.openlore.philosophy.reproducible-builds",
                "bafypeercid001000000000000000000000000000000",
            ),
            (
                "org.openlore.philosophy.local-first",
                "bafypeercid002000000000000000000000000000000",
            ),
        ] {
            let peer_claim = signed_claim(peer_did, subject, object, cid);
            peer.write_peer_claim(
                &Did(peer_did.to_string()),
                &peer_claim,
                &endpoint,
                Utc::now(),
            )
            .expect("write cached peer claim");
        }

        let read = storage.read_adapter();

        // `distinct_own_author_dids` → EXACTLY the own author DID (with the signing
        // fragment, projected verbatim), DISTINCT-collapsed from the two own claims.
        let own_authors = read
            .distinct_own_author_dids()
            .expect("distinct_own_author_dids read succeeds");
        let expected_own: std::collections::HashSet<String> =
            [format!("{local_did}#org.openlore.application")]
                .into_iter()
                .collect();
        assert_eq!(
            own_authors, expected_own,
            "distinct_own_author_dids must return EXACTLY the own author DID from `claims` \
             (single-table, DISTINCT-collapsed), never empty and never the cached peer"
        );

        // `distinct_cached_peer_author_dids` → EXACTLY the cached peer author DID (NO
        // `removed_at` filter — the soft-removed peer's residue is retained), DISTINCT.
        // NOTE: the `peer_claims` write path stores the BARE peer author DID (the pull
        // path normalizes the `#org.openlore.application` fragment off), whereas `claims`
        // retains the fragment — so the cached read returns the bare DID here. Either way
        // the effect shell bares BOTH sides via `bare_did` before membership (R-FS-6).
        let cached_authors = read
            .distinct_cached_peer_author_dids()
            .expect("distinct_cached_peer_author_dids read succeeds");
        let expected_cached: std::collections::HashSet<String> =
            [peer_did.to_string()].into_iter().collect();
        assert_eq!(
            cached_authors, expected_cached,
            "distinct_cached_peer_author_dids must return EXACTLY the cached peer author DID \
             from `peer_claims` (single-table, NO removed_at filter — residue retained), \
             never empty and never the own author"
        );
    }

    /// Behavior (slice-20 / ADR-057 D1 — the empty-store guards): on a fresh, unseeded
    /// store BOTH presence reads return `Ok(HashSet::new())` — an empty store yields no
    /// own author and no cached peer author (the `Ok(HashSet::new())` empty-store branch
    /// the effect shell's `unwrap_or_default` degrade also lands on). Distinguishes the
    /// honest-empty read from a wrong-constant mutant (`{""}` / `{"xyzzy"}`).
    #[test]
    fn distinct_own_and_cached_author_dids_are_empty_on_a_fresh_store() {
        let (_dir, storage) = open_tmp();
        let read = storage.read_adapter();

        assert!(
            read.distinct_own_author_dids()
                .expect("own read succeeds on empty store")
                .is_empty(),
            "an empty `claims` table must yield the EMPTY own author set"
        );
        assert!(
            read.distinct_cached_peer_author_dids()
                .expect("cached read succeeds on empty store")
                .is_empty(),
            "an empty `peer_claims` table must yield the EMPTY cached author set"
        );
    }

    /// D17: every read of an own claim's artifact (by CID, the federated read,
    /// a counter's reason) finds it under this store's `claims/`, not at the
    /// absolute path recorded when it was written — a moved store still reads.
    #[test]
    fn a_moved_store_still_reads_its_own_claims_and_counter_reasons() {
        let home = tempdir().expect("tempdir");
        let subject = "github:rust-lang/cargo";
        let author = "did:plc:test-jeff";
        let target_cid = "bafytargetcid000000000000000000000000000000000";
        let counter_cid = "bafycountercid00000000000000000000000000000000";
        {
            let storage = DuckDbStorageAdapter::open(&home.path().join("before/openlore.duckdb"))
                .expect("open");
            let target = signed_claim(author, subject, "org.openlore.philosophy.x", target_cid);
            storage.write_signed_claim(&target).expect("write target");
            let mut counter =
                signed_claim(author, subject, "org.openlore.philosophy.y", counter_cid);
            counter.unsigned.references = vec![claim_domain::ClaimReference {
                ref_type: claim_domain::ReferenceType::Counters,
                cid: Cid(target_cid.to_string()),
            }];
            counter.unsigned.reason = Some("no lockfile".to_string());
            storage.write_signed_claim(&counter).expect("write counter");
        }
        std::fs::rename(home.path().join("before"), home.path().join("after")).expect("move");

        let storage = DuckDbStorageAdapter::open(&home.path().join("after/openlore.duckdb"))
            .expect("reopen moved store");

        assert!(storage
            .read_signed_claim(&Cid(target_cid.to_string()))
            .expect("read by cid")
            .is_some());
        let federated = storage
            .query_federated_by_subject(subject)
            .expect("the federated read finds the moved artifacts");
        assert_eq!(federated.len(), 2);
        let counters = storage
            .read_adapter()
            .query_counter_claims(target_cid)
            .expect("counter read");
        assert_eq!(
            counters
                .iter()
                .map(|c| c.reason.as_deref())
                .collect::<Vec<_>>(),
            [Some("no lockfile")]
        );
    }

    /// D17: a stored CID that is not a plain CID token (here one climbing out
    /// of `claims/`) is never joined onto a path: the read is refused, the
    /// file outside the store is not read.
    #[test]
    fn a_path_traversal_cid_is_refused() {
        let (dir, storage) = open_tmp();
        let outside = signed_claim(
            "did:plc:x",
            "github:a/b",
            "org.openlore.philosophy.x",
            "../outside",
        );
        std::fs::write(
            dir.path().join("outside.json"),
            serde_json::to_vec(&outside).expect("serialize"),
        )
        .expect("plant a file outside claims/");
        {
            let conn = storage.conn.lock().expect("lock");
            conn.execute(
                "INSERT INTO claims (cid, subject, predicate, object, confidence, \
                 author_did, composed_at, artifact_path) \
                 VALUES ('../outside', 'github:a/b', 'embodiesPhilosophy', \
                 'org.openlore.philosophy.x', 0.5, 'did:plc:x', '2026-05-22 09:18:44', ?)",
                duckdb::params![dir.path().join("outside.json").display().to_string()],
            )
            .expect("insert a hostile row");
        }

        assert!(
            storage
                .read_signed_claim(&Cid("../outside".to_string()))
                .is_err(),
            "a traversal CID is refused, not read"
        );
        assert!(
            storage.query_federated_by_subject("github:a/b").is_err(),
            "the federated read refuses it too"
        );
    }

    #[test]
    fn a_plain_cid_token_is_letters_digits_hyphens_and_underscores() {
        for plain in [
            "bafyreigh2akiscaildc",
            "bafy-claim",
            "bafy_maria_001",
            "QmYwAPJzv5CZsnA",
        ] {
            assert!(is_plain_cid(plain), "{plain}");
        }
        for hostile in ["", "../x", "a/b", "a\\b", "a.json", "a\0b", ".."] {
            assert!(!is_plain_cid(hostile), "{hostile:?}");
        }
    }
}
