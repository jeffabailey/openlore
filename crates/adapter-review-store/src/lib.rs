//! `adapter-review-store` — the review app's private, owner-scoped store
//! (ADR-074): one DuckDB file, `review-app.duckdb`, separate from the user's
//! claim store and the indexer's index.
//!
//! Secret blobs (OAuth tokens, DPoP keys, session state) are sealed with
//! XChaCha20-Poly1305 under the operator's data key; the associated data
//! binds a blob to its owner and slot, so a blob copied to another owner's
//! row does not open. Linked ONLY by `openlore-review-app` (check-arch).

#![forbid(unsafe_code)]

mod expiry;
mod github_accounts;
mod github_auth;
mod github_links;
mod imports;
mod kpi;
mod plans;
mod probe;
mod purge;
mod removal;
mod repo_choices;
mod repo_sweep;
mod scan_runs;
pub mod schema;
mod secrets;
mod sessions;
mod suggestions;

/// Only the development build's fault seam keeps a set (of the runs that
/// have saved a mark); a release build compiles no seam.
#[cfg(debug_assertions)]
use std::collections::BTreeSet;
use std::fs::{File, OpenOptions};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use chacha20poly1305::aead::{Aead, AeadCore, KeyInit, OsRng, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use duckdb::Connection;
use ports::ProbeOutcome;
use review_ports::ReviewStorePort;

use schema::{schema_verdict, SchemaVerdict, SCHEMA_VERSION, V1};

/// Length of the XChaCha20 nonce prefixed to every sealed blob.
const NONCE_LEN: usize = 24;

/// The operator's 32-byte data key and its key id (SSM `data-key`,
/// `{"kid":"d1","key":"<base64>"}`). Every sealed blob is tagged with the
/// kid that sealed it, so a rotation can find the rows still on an old key.
pub struct DataKey {
    kid: String,
    key: [u8; 32],
}

/// Key ids are short printable labels (they prefix every sealed blob).
const MAX_KID_LEN: usize = 32;

impl DataKey {
    /// A key named `kid`; `None` when the kid is empty, too long or not
    /// printable ASCII.
    pub fn new(kid: &str, key: [u8; 32]) -> Option<Self> {
        let printable = kid.bytes().all(|b| b.is_ascii_graphic());
        (!kid.is_empty() && kid.len() <= MAX_KID_LEN && printable).then(|| Self {
            kid: kid.to_string(),
            key,
        })
    }

    /// A throwaway key (the image self-test).
    pub fn generate() -> Self {
        Self {
            kid: "ephemeral".to_string(),
            key: XChaCha20Poly1305::generate_key(&mut OsRng).into(),
        }
    }

    pub fn kid(&self) -> &str {
        &self.kid
    }

    fn cipher(&self) -> XChaCha20Poly1305 {
        XChaCha20Poly1305::new(&self.key.into())
    }
}

/// `kid_len ‖ kid ‖ nonce ‖ ciphertext` — split into the kid and the rest.
pub(crate) fn split_kid(blob: &[u8]) -> Option<(&[u8], &[u8])> {
    let (&len, rest) = blob.split_first()?;
    let len = usize::from(len);
    (rest.len() >= len).then(|| rest.split_at(len))
}

/// Seal under `key`, bound to `aad`, tagged with the key's kid.
pub(crate) fn seal_with(
    key: &DataKey,
    aad: &[u8],
    plaintext: &[u8],
) -> Result<Vec<u8>, StoreError> {
    let nonce = XChaCha20Poly1305::generate_nonce(&mut OsRng);
    let sealed = key
        .cipher()
        .encrypt(
            &nonce,
            Payload {
                msg: plaintext,
                aad,
            },
        )
        .map_err(|_| StoreError::Seal)?;
    let kid_len = u8::try_from(key.kid.len()).map_err(|_| StoreError::Seal)?;
    Ok([
        &[kid_len][..],
        key.kid.as_bytes(),
        nonce.as_slice(),
        sealed.as_slice(),
    ]
    .concat())
}

/// Open a blob sealed by [`seal_with`] under the same key and `aad`.
pub(crate) fn unseal_with(key: &DataKey, aad: &[u8], blob: &[u8]) -> Result<Vec<u8>, StoreError> {
    let (kid, rest) = split_kid(blob).ok_or(StoreError::Seal)?;
    if kid != key.kid.as_bytes() || rest.len() < NONCE_LEN {
        return Err(StoreError::Seal);
    }
    let (nonce, sealed) = rest.split_at(NONCE_LEN);
    key.cipher()
        .decrypt(XNonce::from_slice(nonce), Payload { msg: sealed, aad })
        .map_err(|_| StoreError::Seal)
}

/// Why the store could not be opened or used.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StoreError {
    /// DuckDB refused to open or run a statement.
    Database(String),
    /// The file was written by a newer build.
    SchemaTooNew { found: i64, supported: i64 },
    /// The file records a version this build never wrote.
    SchemaUnknown { found: i64 },
    /// Sealing or opening a secret blob failed.
    Seal,
    /// The copy of the v1 file could not be made: nothing was migrated.
    Backup(String),
    /// A v1 copy left beside the upgraded store could not be deleted. The
    /// store is already v2: removing the named file by hand is the fix.
    BackupNotRemoved { path: String, reason: String },
    /// The v1 → v2 step stopped before COMMIT ([`MigrationFault`]): the file
    /// is still v1 and the next start migrates it.
    MigrationStopped,
    /// This development build was asked to refuse that scan write
    /// ([`ScanWriteFault`]): nothing of it was stored.
    ScanWriteRefused,
}

impl std::fmt::Display for StoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Database(e) => write!(f, "review store database error: {e}"),
            Self::SchemaTooNew { found, supported } => write!(
                f,
                "review store schema version {found} is newer than this build supports ({supported})"
            ),
            Self::SchemaUnknown { found } => {
                write!(f, "review store schema version {found} is unknown")
            }
            Self::Seal => write!(f, "review store could not seal or open a secret blob"),
            Self::Backup(e) => write!(f, "review store could not copy the v1 file: {e}"),
            Self::BackupNotRemoved { path, reason } => write!(
                f,
                "review store could not remove the leftover v1 copy {path} ({reason}); \
                 the store is already upgraded: remove {path}"
            ),
            Self::MigrationStopped => write!(
                f,
                "review store v1 -> v2 update stopped before it committed (test fault)"
            ),
            Self::ScanWriteRefused => {
                write!(f, "review store refused a scan write (test fault)")
            }
        }
    }
}

impl std::error::Error for StoreError {}

fn db_error(e: duckdb::Error) -> StoreError {
    StoreError::Database(e.to_string())
}

/// DuckDB's resource caps for the private store (B11): each `None` keeps
/// DuckDB's default. Applied at open and read back by the probe.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DuckDbCaps {
    /// `memory_limit`, in MiB.
    pub memory_limit_mb: Option<u64>,
    /// `threads`.
    pub threads: Option<u64>,
}

/// The caps DuckDB reports back: `memory_limit` as it prints it (e.g.
/// `48.0 MiB`) and `threads`.
#[derive(Debug, Clone, PartialEq, Eq)]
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

/// The `SET` statements that apply `caps` (pure); an unset cap emits none.
fn cap_statements(caps: DuckDbCaps) -> impl Iterator<Item = String> {
    let memory = caps
        .memory_limit_mb
        .map(|mb| format!("SET memory_limit = '{mb}MiB';"));
    let threads = caps
        .threads
        .map(|threads| format!("SET threads = {threads};"));
    memory.into_iter().chain(threads)
}

/// Apply each set cap to a freshly opened connection (B11).
fn apply_caps(conn: &Connection, caps: DuckDbCaps) -> Result<(), StoreError> {
    cap_statements(caps).try_for_each(|statement| {
        conn.execute_batch(&statement)
            .map_err(|e| StoreError::Database(format!("apply DuckDB cap `{statement}`: {e}")))
    })
}

/// What DuckDB reports for the capped settings now.
pub(crate) fn reported_settings(conn: &Connection) -> Result<DuckDbSettings, StoreError> {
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
    .map_err(db_error)
}

/// The private store: one DuckDB connection plus the AEAD cipher.
pub struct ReviewStore {
    conn: Mutex<Connection>,
    key: DataKey,
    /// The DuckDB caps applied at open; the probe reads them back (B11).
    caps: DuckDbCaps,
    /// A development build's fault seam: the scan write it was asked to
    /// refuse, with the bookkeeping the after-first fault needs, under its
    /// own lock (DWD-RRA-16).
    #[cfg(debug_assertions)]
    scan_write: Mutex<ScanWriteSeam>,
    /// A release build carries the fault alone — and [`ScanWriteFault`] has
    /// no values there, so it is always `None`: no seam state, no lock and
    /// no lock failure on the path of a saved read.
    #[cfg(not(debug_assertions))]
    scan_write: Option<ScanWriteFault>,
}

impl ReviewStore {
    /// Open (or create) the store file and bring it to the v1 schema,
    /// refusing a file written by a newer build.
    pub fn open(path: &Path, key: DataKey) -> Result<Self, StoreError> {
        Self::open_capped(path, key, DuckDbCaps::default())
    }

    /// [`ReviewStore::open`] with DuckDB's `caps` applied before migrating
    /// (B11); the probe reads them back.
    pub fn open_capped(path: &Path, key: DataKey, caps: DuckDbCaps) -> Result<Self, StoreError> {
        Self::open_capped_with(path, key, caps, None)
    }

    /// [`ReviewStore::open_capped`], with the v1 → v2 step asked to stop at
    /// `fault` (a development build's test seam, DWD-RRA-16). A v1 file is
    /// first checkpointed, closed and copied to `review-app.v1.<secs>.bak`
    /// (a copy an earlier, unfinished start left is kept and reused, never
    /// overwritten or joined by a second), then migrated in one
    /// transaction. Once the store has passed its probe the root calls
    /// [`ReviewStore::discard_v1_backups`].
    pub fn open_capped_with(
        path: &Path,
        key: DataKey,
        caps: DuckDbCaps,
        fault: Option<MigrationFault>,
    ) -> Result<Self, StoreError> {
        Self::open_capped_with_faults(
            path,
            key,
            caps,
            StoreFaults {
                migration: fault,
                scan_write: None,
            },
        )
    }

    /// [`ReviewStore::open_capped_with`] holding every fault a development
    /// build named (DWD-RRA-16): the migration point the v1 → v2 step stops
    /// at, and the scan write every call of it refuses.
    pub fn open_capped_with_faults(
        path: &Path,
        key: DataKey,
        caps: DuckDbCaps,
        faults: StoreFaults,
    ) -> Result<Self, StoreError> {
        let conn = open_file(path, caps)?;
        let conn = match schema_verdict(recorded_version(&conn)?) {
            SchemaVerdict::Migrate { .. } => {
                keep_v1_copy(conn, path)?;
                open_file(path, caps)?
            }
            _ => conn,
        };
        Self::from_connection(conn, key, caps, faults)
    }

    /// An in-memory store (the image self-test: no disk, no network).
    pub fn open_in_memory(key: DataKey) -> Result<Self, StoreError> {
        Self::in_memory_with(key, StoreFaults::none())
    }

    /// An in-memory store holding `faults` — [`ReviewStore::open_in_memory`]
    /// for a scenario that needs the fault seam (the in-crate tests of it).
    pub(crate) fn in_memory_with(key: DataKey, faults: StoreFaults) -> Result<Self, StoreError> {
        let conn = Connection::open_in_memory().map_err(db_error)?;
        apply_caps(&conn, DuckDbCaps::default())?;
        Self::from_connection(conn, key, DuckDbCaps::default(), faults)
    }

    fn from_connection(
        conn: Connection,
        key: DataKey,
        caps: DuckDbCaps,
        faults: StoreFaults,
    ) -> Result<Self, StoreError> {
        migrate(&conn, faults.migration)?;
        Ok(Self {
            conn: Mutex::new(conn),
            key,
            caps,
            #[cfg(debug_assertions)]
            scan_write: Mutex::new(ScanWriteSeam::holding(faults.scan_write)),
            #[cfg(not(debug_assertions))]
            scan_write: faults.scan_write,
        })
    }

    /// Remove every v1 copy file beside `path` (ADR-088, the user's
    /// 2026-10-19 decision: no copy outlives the upgrade). Holding `self`
    /// proves the store opened at v2, its migration committed; the root
    /// calls this only after the store passed its probe. Returns how many
    /// files went.
    /// Every copy is tried; the first that would not go is the error (a
    /// later start tries again).
    pub fn discard_v1_backups(&self, path: &Path) -> Result<usize, StoreError> {
        let copies = v1_backups_beside(path).map_err(|e| backup_not_removed(path, &e))?;
        let failures: Vec<StoreError> = copies
            .iter()
            .filter_map(|copy| {
                std::fs::remove_file(copy)
                    .err()
                    .map(|e| backup_not_removed(copy, &e))
            })
            .collect();
        match failures.into_iter().next() {
            Some(first) => Err(first),
            None => Ok(copies.len()),
        }
    }

    /// The caps applied at open.
    pub(crate) fn caps(&self) -> DuckDbCaps {
        self.caps
    }

    /// `write` as the fault this development build was opened holding
    /// answers it: the write it was asked to refuse is refused — every time
    /// it is called, or every time after the run's first mark — and every
    /// other write is admitted (DWD-RRA-16). The seam's own bookkeeping
    /// (which runs have saved a mark) is read and updated here, under its
    /// lock; the decision itself is [`admits`], pure.
    #[cfg(debug_assertions)]
    pub(crate) fn admits_scan_write(&self, write: ScanWrite<'_>) -> Result<(), StoreError> {
        self.scan_write
            .lock()
            .map_err(|_| StoreError::Database("scan write seam lock poisoned".into()))?
            .answer(write)
    }

    /// A release build admits every scan write: it holds no fault (the type
    /// has no values) and keeps no bookkeeping, so the pure decision is read
    /// straight off the field — no lock, and no way to fail here.
    #[cfg(not(debug_assertions))]
    pub(crate) fn admits_scan_write(&self, write: ScanWrite<'_>) -> Result<(), StoreError> {
        admits(self.scan_write, write, false)
    }

    /// Seal `plaintext` bound to `aad` under the active key.
    pub(crate) fn seal(&self, aad: &[u8], plaintext: &[u8]) -> Result<Vec<u8>, StoreError> {
        seal_with(&self.key, aad, plaintext)
    }

    /// Open a blob sealed under the active key with the same `aad`.
    pub(crate) fn unseal(&self, aad: &[u8], blob: &[u8]) -> Result<Vec<u8>, StoreError> {
        unseal_with(&self.key, aad, blob)
    }

    pub(crate) fn active_key(&self) -> &DataKey {
        &self.key
    }

    pub(crate) fn with_connection<T>(
        &self,
        work: impl FnOnce(&Connection) -> Result<T, StoreError>,
    ) -> Result<T, StoreError> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| StoreError::Database("connection lock poisoned".into()))?;
        work(&conn)
    }

    /// Run `work` and, when `counts` says its result took effect, add
    /// `tally`, all in ONE transaction (OD-BRA-11: a state change and its
    /// counters land together or not at all).
    pub(crate) fn with_tally<T>(
        &self,
        tally: review_ports::KpiTally<'_>,
        counts: impl FnOnce(&T) -> bool,
        work: impl FnOnce(&Connection) -> Result<T, StoreError>,
    ) -> Result<T, StoreError> {
        self.with_connection(|conn| {
            in_transaction(conn, |conn| {
                let done = work(conn)?;
                if counts(&done) {
                    kpi::add_tally(conn, tally)?;
                }
                Ok(done)
            })
        })
    }
}

/// A GitHub numeric id (account or repo) as its `BIGINT` column holds it.
pub(crate) fn db_id(github_id: u64) -> Result<i64, StoreError> {
    i64::try_from(github_id).map_err(|_| StoreError::Database("GitHub id out of range".into()))
}

/// `work` in one transaction: committed when it succeeds, rolled back when
/// it fails.
pub(crate) fn in_transaction<T>(
    conn: &Connection,
    work: impl FnOnce(&Connection) -> Result<T, StoreError>,
) -> Result<T, StoreError> {
    conn.execute_batch("BEGIN TRANSACTION").map_err(db_error)?;
    match work(conn) {
        Ok(done) => conn
            .execute_batch("COMMIT")
            .map_err(db_error)
            .map(|()| done),
        Err(e) => {
            let _ = conn.execute_batch("ROLLBACK");
            Err(e)
        }
    }
}

impl ReviewStorePort for ReviewStore {
    fn probe(&self) -> ProbeOutcome {
        probe::run(self)
    }
}

/// The recorded schema version, if any.
pub(crate) fn recorded_version(conn: &Connection) -> Result<Option<i64>, StoreError> {
    conn.execute_batch(schema::CREATE_SCHEMA_VERSION)
        .map_err(db_error)?;
    conn.query_row(schema::READ_SCHEMA_VERSION, [], |row| row.get(0))
        .map_err(db_error)
}

/// A point the v1 → v2 step can be asked to stop at (DWD-RRA-16). Only a
/// development build knows any (review R7).
#[cfg(debug_assertions)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MigrationFault {
    /// Run every statement of the step, then roll back instead of COMMIT.
    StopBeforeCommit,
}

/// A release build knows no migration fault: the type has no values.
#[cfg(not(debug_assertions))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MigrationFault {}

/// Whether `fault` stops the step just before COMMIT.
#[cfg(debug_assertions)]
fn stop_at(fault: Option<MigrationFault>) -> Result<(), StoreError> {
    match fault {
        Some(MigrationFault::StopBeforeCommit) => Err(StoreError::MigrationStopped),
        None => Ok(()),
    }
}

/// A release build never stops the step.
#[cfg(not(debug_assertions))]
fn stop_at(fault: Option<MigrationFault>) -> Result<(), StoreError> {
    match fault {
        Some(never) => match never {},
        None => Ok(()),
    }
}

/// A scan write a development build can be asked to refuse (DWD-RRA-16):
/// every call of that one write returns [`StoreError::ScanWriteRefused`],
/// while every other read and write behaves normally. Only a development
/// build knows any (review R7).
#[cfg(debug_assertions)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScanWriteFault {
    /// Marking a planned repo read.
    RefuseMarkRepoRead,
    /// Marking a planned repo read, once the run has already saved one: the
    /// first mark of each run is admitted and every later mark of that run
    /// is refused, so the run saves one read and then ends interrupted
    /// (fix-repos-read-across-resume S1).
    RefuseMarkRepoReadAfterFirst,
    /// Recording how a run's account checks ended.
    RefuseRecordAccountChecks,
}

/// A release build knows no scan-write fault: the type has no values.
#[cfg(not(debug_assertions))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScanWriteFault {}

/// The faults a store is opened holding (DWD-RRA-16). A release build can
/// name neither: both fault types have no values there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StoreFaults {
    /// Where the v1 → v2 step stops instead of committing.
    pub migration: Option<MigrationFault>,
    /// The one scan write every call of which is refused.
    pub scan_write: Option<ScanWriteFault>,
}

impl StoreFaults {
    /// A store that holds no fault (production, and every release build).
    pub const fn none() -> Self {
        Self {
            migration: None,
            scan_write: None,
        }
    }
}

/// One scan write the store makes, as the fault seam names it. Unlike a
/// fault, a write exists in every build: it is what the store is doing. A
/// mark carries the run it is for — the store holds the run id at that call
/// site already, so naming it tells no caller anything new.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ScanWrite<'a> {
    MarkRepoRead { run_id: &'a str },
    RecordAccountChecks,
}

/// The fault seam of the scan writes: the fault a development build named,
/// and the runs that have already saved a mark under it (DWD-RRA-16). The
/// two belong together — the after-first fault is the fault AND that
/// bookkeeping — and a seam holding no fault keeps no run. A release build
/// has no seam at all: it carries the (uninhabited) fault alone.
#[cfg(debug_assertions)]
#[derive(Debug)]
pub(crate) struct ScanWriteSeam {
    fault: Option<ScanWriteFault>,
    runs_with_a_saved_mark: BTreeSet<String>,
}

#[cfg(debug_assertions)]
impl ScanWriteSeam {
    /// The seam of a store opened holding `fault` (`None` in production, and
    /// in every release build).
    fn holding(fault: Option<ScanWriteFault>) -> Self {
        Self {
            fault,
            runs_with_a_saved_mark: BTreeSet::new(),
        }
    }

    /// How the seam answers `write`: the pure verdict of [`admits`] over the
    /// held fault, the write and whether that run already saved a mark; an
    /// admitted mark is then remembered for the marks after it.
    fn answer(&mut self, write: ScanWrite<'_>) -> Result<(), StoreError> {
        let verdict = admits(self.fault, write, self.saved_a_mark(write));
        if verdict.is_ok() {
            self.remember(write);
        }
        verdict
    }

    /// Whether the run of `write` already saved a mark (never, for a write
    /// that is not a mark).
    fn saved_a_mark(&self, write: ScanWrite<'_>) -> bool {
        match write {
            ScanWrite::MarkRepoRead { run_id } => self.runs_with_a_saved_mark.contains(run_id),
            ScanWrite::RecordAccountChecks => false,
        }
    }

    /// Keep an admitted mark's run, so the next mark of that run knows the
    /// run has saved one. Only a seam holding a fault keeps anything: a
    /// production store grows no set of runs.
    fn remember(&mut self, write: ScanWrite<'_>) {
        if let (Some(_), ScanWrite::MarkRepoRead { run_id }) = (self.fault, write) {
            self.runs_with_a_saved_mark.insert(run_id.to_owned());
        }
    }
}

/// Whether `fault` refuses `write`, given whether the run of `write` has
/// already saved a mark (pure, total).
#[cfg(debug_assertions)]
fn admits(
    fault: Option<ScanWriteFault>,
    write: ScanWrite<'_>,
    saved_a_mark: bool,
) -> Result<(), StoreError> {
    match (fault, write) {
        (Some(ScanWriteFault::RefuseMarkRepoRead), ScanWrite::MarkRepoRead { .. })
        | (Some(ScanWriteFault::RefuseRecordAccountChecks), ScanWrite::RecordAccountChecks) => {
            Err(StoreError::ScanWriteRefused)
        }
        (Some(ScanWriteFault::RefuseMarkRepoReadAfterFirst), ScanWrite::MarkRepoRead { .. }) => {
            if saved_a_mark {
                Err(StoreError::ScanWriteRefused)
            } else {
                Ok(())
            }
        }
        _ => Ok(()),
    }
}

/// A release build refuses no scan write.
#[cfg(not(debug_assertions))]
fn admits(
    fault: Option<ScanWriteFault>,
    _write: ScanWrite<'_>,
    _saved_a_mark: bool,
) -> Result<(), StoreError> {
    match fault {
        Some(never) => match never {},
        None => Ok(()),
    }
}

/// Open the store file with DuckDB's `caps` applied (B11).
fn open_file(path: &Path, caps: DuckDbCaps) -> Result<Connection, StoreError> {
    let conn = Connection::open(path).map_err(db_error)?;
    apply_caps(&conn, caps)?;
    Ok(conn)
}

/// Bring a connection to this build's schema, or refuse it. A fresh file is
/// created as v1 and takes the same chain a migrated file takes.
fn migrate(conn: &Connection, fault: Option<MigrationFault>) -> Result<(), StoreError> {
    match schema_verdict(recorded_version(conn)?) {
        SchemaVerdict::Current => Ok(()),
        SchemaVerdict::Fresh => {
            for ddl in schema::V1_TABLES {
                conn.execute_batch(ddl).map_err(db_error)?;
            }
            conn.execute(schema::RECORD_SCHEMA_VERSION, [V1])
                .map_err(db_error)?;
            run_migration(conn, &schema::CHAIN, fault)
        }
        SchemaVerdict::Migrate { steps } => run_migration(conn, steps, fault),
        SchemaVerdict::TooNew { found } => Err(StoreError::SchemaTooNew {
            found,
            supported: SCHEMA_VERSION,
        }),
        SchemaVerdict::Unknown { found } => Err(StoreError::SchemaUnknown { found }),
    }
}

/// The whole owed chain in ONE transaction, ending with the version
/// (ADR-088 §1): cut off anywhere before COMMIT, the file still records the
/// version it arrived with.
fn run_migration(
    conn: &Connection,
    steps: &[schema::MigrationStep],
    fault: Option<MigrationFault>,
) -> Result<(), StoreError> {
    in_transaction(conn, |conn| {
        for step in steps {
            for ddl in step.statements() {
                conn.execute_batch(ddl).map_err(db_error)?;
            }
        }
        conn.execute(schema::RECORD_SCHEMA_VERSION, [SCHEMA_VERSION])
            .map_err(db_error)?;
        stop_at(fault)
    })
}

/// How many later seconds a backup name may move to when one is taken.
const BACKUP_NAME_ATTEMPTS: u64 = 120;

/// `<stem>.v1.<unix-seconds>.bak` beside the store (pure).
pub fn v1_backup_name(store_stem: &str, unix_secs: u64) -> String {
    format!("{store_stem}.v1.{unix_secs}.bak")
}

/// The store file's stem, as its backups are named.
fn store_stem(path: &Path) -> &str {
    path.file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("review-app")
}

/// Whether `file_name` names a v1 copy of the store `stem` (pure).
pub fn is_v1_backup_name(store_stem: &str, file_name: &str) -> bool {
    file_name
        .strip_prefix(&format!("{store_stem}.v1."))
        .and_then(|rest| rest.strip_suffix(".bak"))
        .is_some_and(|secs| !secs.is_empty() && secs.bytes().all(|b| b.is_ascii_digit()))
}

/// `copy` could not be deleted (or its folder listed) for `error`.
fn backup_not_removed(copy: &Path, error: &std::io::Error) -> StoreError {
    StoreError::BackupNotRemoved {
        path: copy.display().to_string(),
        reason: error.to_string(),
    }
}

/// The v1 copies beside the store at `path`, oldest name first.
fn v1_backups_beside(path: &Path) -> std::io::Result<Vec<PathBuf>> {
    let stem = store_stem(path);
    let dir = path
        .parent()
        .filter(|d| !d.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut copies: Vec<PathBuf> = std::fs::read_dir(dir)?
        .filter_map(Result::ok)
        .filter(|entry| {
            entry
                .file_name()
                .to_str()
                .is_some_and(|name| is_v1_backup_name(stem, name))
        })
        .map(|entry| entry.path())
        .collect();
    copies.sort();
    Ok(copies)
}

/// CHECKPOINT (the WAL folds into the file), close, then copy the file
/// beside itself under a name no earlier copy holds. A copy an earlier
/// start left is still the v1 data (that start's migration never
/// committed): it is kept as it is, and no second copy is made.
fn keep_v1_copy(conn: Connection, path: &Path) -> Result<PathBuf, StoreError> {
    conn.execute_batch("CHECKPOINT").map_err(db_error)?;
    conn.close().map_err(|(_, e)| db_error(e))?;
    let backup = |e: std::io::Error| StoreError::Backup(e.to_string());
    if let Some(earlier) = v1_backups_beside(path).map_err(backup)?.into_iter().next() {
        return Ok(earlier);
    }
    let stem = store_stem(path);
    let dir = path.parent().unwrap_or(Path::new("."));
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs());
    for secs in now..now + BACKUP_NAME_ATTEMPTS {
        let target = dir.join(v1_backup_name(stem, secs));
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&target)
        {
            Ok(mut copy) => {
                std::io::copy(&mut File::open(path).map_err(backup)?, &mut copy)
                    .and_then(|_| copy.sync_all())
                    .map_err(backup)?;
                return Ok(target);
            }
            Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(backup(e)),
        }
    }
    Err(StoreError::Backup("every backup name is taken".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Re-review N4: a copy that would not go is named with its fix, not
    /// reported as a failed copy.
    #[test]
    fn a_leftover_v1_copy_names_the_file_and_its_fix() {
        let shown = StoreError::BackupNotRemoved {
            path: "/data/review-app.v1.7.bak".into(),
            reason: "permission denied".into(),
        }
        .to_string();
        assert!(
            shown.contains("remove /data/review-app.v1.7.bak"),
            "{shown}"
        );
        assert!(shown.contains("already upgraded"), "{shown}");
        assert!(!shown.contains("could not copy"), "{shown}");
    }
    use proptest::prelude::*;

    /// bypass: literal blobs around the nonce length. A blob too short to
    /// hold a nonce, or tagged with another key's id, is refused as `Seal`
    /// (never a panic); one that was really sealed opens.
    #[test]
    fn a_truncated_or_foreign_blob_is_refused_not_a_panic() {
        let key = DataKey::new("k1", [9; 32]).unwrap();
        let sealed = seal_with(&key, b"aad", b"secret").unwrap();
        assert_eq!(unseal_with(&key, b"aad", &sealed), Ok(b"secret".to_vec()));
        let header = 1 + key.kid().len();
        for cut in [0, 1, header, header + NONCE_LEN - 1] {
            assert_eq!(
                unseal_with(&key, b"aad", &sealed[..cut]),
                Err(StoreError::Seal),
                "{cut}"
            );
        }
        let other = DataKey::new("k2", [9; 32]).unwrap();
        assert_eq!(unseal_with(&other, b"aad", &sealed), Err(StoreError::Seal));
    }

    /// bypass: the operator-facing text of each error, as literals.
    #[test]
    fn each_store_error_says_what_went_wrong() {
        for (error, text) in [
            (
                StoreError::Database("disk full".into()),
                "review store database error: disk full",
            ),
            (
                StoreError::SchemaTooNew {
                    found: 3,
                    supported: 2,
                },
                "review store schema version 3 is newer than this build supports (2)",
            ),
            (
                StoreError::SchemaUnknown { found: 0 },
                "review store schema version 0 is unknown",
            ),
            (
                StoreError::Seal,
                "review store could not seal or open a secret blob",
            ),
        ] {
            assert_eq!(error.to_string(), text);
        }
    }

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
        /// when every SET cap equals what DuckDB reports (an unset cap is
        /// never checked); a mismatch names the first differing setting.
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

        /// Universe: every cap pair. One SET per set cap, none for an unset one.
        #[test]
        fn one_statement_per_set_cap(
            memory_limit_mb in proptest::option::of(16u64..=1024),
            threads in proptest::option::of(1u64..=4),
        ) {
            let statements: Vec<String> = cap_statements(DuckDbCaps { memory_limit_mb, threads }).collect();
            let expected: Vec<String> = memory_limit_mb
                .map(|mb| format!("SET memory_limit = '{mb}MiB';"))
                .into_iter()
                .chain(threads.map(|t| format!("SET threads = {t};")))
                .collect();
            prop_assert_eq!(statements, expected);
        }
    }

    // bypass: single wiring example — real DuckDB applies the caps at open
    // and the probe reads them back and admits the store.
    #[test]
    fn caps_applied_at_open_are_read_back_by_the_probe() {
        let dir = tempfile::tempdir().unwrap();
        let caps = DuckDbCaps {
            memory_limit_mb: Some(48),
            threads: Some(1),
        };
        let store = ReviewStore::open_capped(
            &dir.path().join("review-app.duckdb"),
            DataKey::generate(),
            caps,
        )
        .unwrap();
        let reported = store.with_connection(reported_settings).unwrap();
        assert_eq!(caps_honoured(caps, &reported), Ok(()));
        assert!(matches!(store.probe(), ProbeOutcome::Ok));
    }

    // bypass: one integration example per refusal — the wiring of the
    // version gate into `open` (the verdict itself is property-tested).
    #[test]
    fn a_file_written_by_a_newer_build_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("review-app.duckdb");
        drop(ReviewStore::open(&path, DataKey::generate()).unwrap());
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute(schema::RECORD_SCHEMA_VERSION, [SCHEMA_VERSION + 1])
                .unwrap();
        }
        let refused = ReviewStore::open(&path, DataKey::generate()).err();
        assert_eq!(
            refused,
            Some(StoreError::SchemaTooNew {
                found: SCHEMA_VERSION + 1,
                supported: SCHEMA_VERSION
            })
        );
    }
}
