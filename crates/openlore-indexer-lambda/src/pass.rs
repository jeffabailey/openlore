//! Pass mode (ADR-090 §4): `decide::pass_mode` reads the event first, and refuses
//! all but two before any work or call (D-STZ-44). Then, in the D-STZ-40 order,
//! render the DID list from the parameter store, fetch the starting index, run
//! the reused ADR-077/078 pass off the async runtime (D-STZ-42, UI-11) and take
//! its exit, publish on change under a version condition (D-STZ-6, D-STZ-7),
//! write `last-pass.json`, then write the ONE `pass_summary`, with the exit
//! `decide::final_exit` settles.
//!
//! A pass with no usable starting index does no work: it ends as a failed pass and
//! goes through the same record and summary (D-STZ-41). A fetched object is read
//! through first, because its length says nothing about its blocks and an open reads
//! few of them. Working on a damaged file can publish it back over the old object.
//!
//! A no-publish run takes the same steps up to the pass work, and reads the same
//! plan value. That arm is `no_publish::run_no_publish`, which takes the read port
//! only, so it has no path to a write (D-STZ-44).

use std::collections::BTreeMap;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use adapter_index_store::{write_ahead_log_path, IndexStoreAdapter};
use appview_domain::ingest_pass::{PassExit, PassFailure};
use appview_domain::pass_runner::PassId;
use chrono::{DateTime, SecondsFormat, Utc};
use openlore_indexer::config::{IndexerConfig, REPO_DIDS_FILE_VAR};
use openlore_indexer::events::Events;
use openlore_indexer::ingest_pass::{write_pass_summary, EndedPass};
use openlore_indexer::run::{store_unusable_event, ProbedWiring};
use openlore_indexer::runner_contract::{BootNonce, PassLabel};
use ports::{
    IndexFingerprint, IndexObjectError, IndexObjectReadPort, IndexStoreError, LastPass,
    ObjectVersion, ProbeOutcome, ProbeRefused, PublishMetadata, PublishOutcome, RepoName, RepoRow,
    SecretToken, WriteCondition, DELETE_OLDER_VERSIONS_TIMEOUT, PUBLISH_OPERATION_TIMEOUT,
};
use serde_json::json;
use tokio::task::JoinError;

use crate::config::ConfigRefused;
use crate::decide::{
    current_object, dids_copy_usable, final_exit, memory_change, older_versions_cleanup, pass_mode,
    publish_decision, publish_time_limit, Cleanup, EventRefused, MemoryChange, PassMode, Publish,
    PublishStep, RecordStep, CONFIRMATION_MAX_LAG, DIDS_COPY_MAX_AGE,
};
use crate::no_publish::run_no_publish;
use crate::{
    events_through, pass_wiring, refuse_config, refuse_start, Environment, EventSink,
    FunctionError, InitRefused, PassDriven,
};

/// How a pass whose work panicked ended (D-STZ-43).
const PANICKED: PassExit = PassExit::Failed(PassFailure::PassPanicked);

/// The function's timeout (D-STZ-40a). The deadline clock starts at handler entry,
/// so what a publish may take is measured from there.
const FUNCTION_TIMEOUT: Duration = Duration::from_secs(840);

/// The plan value both arms read: the object the pass saw at its start, the
/// reused pass's work, and whether its store is to be published.
pub(crate) struct WorkedPass {
    pub(crate) seen: Option<ObjectVersion>,
    pub(crate) ended: EndedPass,
    pub(crate) publish: Publish,
    /// What the index records about the last claim a pass deleted from it
    /// (ADR-016 D9). `None` when no pass ever deleted one, or when the store
    /// could not say — and then `ended` already carries the failure.
    pub(crate) last_claim_deletion: Option<i64>,
}

impl WorkedPass {
    /// D-STZ-41: no work was done, so nothing is published. `seen` names an object
    /// that downloaded but will not open or read through; a failed download saw
    /// none (D-STZ-48).
    fn no_usable_start(seen: Option<ObjectVersion>) -> Self {
        Self {
            seen,
            ended: EndedPass::before_work(PassFailure::StartingIndexUnusable),
            publish: Publish::Skip,
            last_claim_deletion: None,
        }
    }
}

/// The index a pass published.
struct PublishedIndex {
    bytes: u64,
    published_at: String,
}

/// How a pass's publish ended: what landed, and what it means for the exit.
struct PublishEnd {
    published: Option<PublishedIndex>,
    step: PublishStep,
}

impl PublishEnd {
    const fn nothing_attempted() -> Self {
        Self {
            published: None,
            step: PublishStep::NoFailure,
        }
    }

    const fn not_landed(step: PublishStep) -> Self {
        Self {
            published: None,
            step,
        }
    }

    /// What the store's answer means, stamped as the publish asked.
    fn of(outcome: Result<PublishOutcome, IndexObjectError>, published_at: String) -> Self {
        match outcome {
            Ok(PublishOutcome::Published(version)) => Self {
                published: Some(PublishedIndex {
                    bytes: version.size_bytes,
                    published_at,
                }),
                step: PublishStep::NoFailure,
            },
            Ok(PublishOutcome::Conflict) => Self::not_landed(PublishStep::Conflict),
            Err(_) => Self::not_landed(PublishStep::Failed),
        }
    }
}

/// One pass instance (warm across scheduled events).
pub struct PassFunction {
    driven: PassDriven,
    config: IndexerConfig,
    did_list_file: PathBuf,
    /// When this instance last rendered a good list: the age of its copy.
    list_rendered_at: Mutex<Option<DateTime<Utc>>>,
    boot: BootNonce,
    passes_started: AtomicU64,
}

impl PassFunction {
    /// Lambda init: refuse a key naming the write probe's marker before any PUT,
    /// read the configuration, then run the write probe, whose marker the bucket
    /// keeps and whose two accepted writes refuse the pass (D-STZ-39). The pass
    /// reads its list only from the file it renders, so a
    /// configuration with no such file is refused.
    pub async fn init(env: &Environment, driven: PassDriven) -> Result<Self, InitRefused> {
        env.refuse_a_key_naming_the_marker(&driven.events)?;
        let config = env.indexer_config(&driven.events)?;
        let did_list_file = config.repo_dids_file.clone().ok_or_else(|| {
            refuse_config(&driven.events, ConfigRefused::missing(REPO_DIDS_FILE_VAR))
        })?;
        run_write_probe(&driven).await?;
        Ok(Self {
            driven,
            config,
            did_list_file,
            list_rendered_at: Mutex::new(None),
            boot: BootNonce::now(),
            passes_started: AtomicU64::new(0),
        })
    }

    /// Run one pass for one event. `Ok` carries `{pass_id, exit_code, published,
    /// index_bytes}`; `index_bytes` is `null` when nothing was published. A
    /// no-publish run adds `mode` and `would_publish`. An event `decide::pass_mode`
    /// refuses is a function error, before any work and any call (D-STZ-44).
    pub async fn handle(
        &self,
        event: serde_json::Value,
    ) -> Result<serde_json::Value, FunctionError> {
        let mode = pass_mode(&event).map_err(refused_event)?;
        let started = Instant::now();
        let pass = self.next_pass();
        self.render_did_list().await;
        let config = self.config_with(self.gate_token().await);
        match mode {
            PassMode::Normal => self.publishing_run(&config, pass, started).await,
            PassMode::NoPublish => self.no_publish_run(&config, pass, started).await,
        }
    }

    /// ADR-016 D9, settled 2026-12-31: *on Lambda the token is read from SSM
    /// when the pass starts, never from the function's configuration*. It is
    /// read at the start of EVERY pass, so a token the operator replaces works
    /// at the next pass with no deploy, and no pass keeps one.
    ///
    /// Every way of having none — no parameter configured, no such parameter,
    /// access denied, a blank value — is "GitHub does not answer": this logs
    /// the reason, which carries no part of a token, and the pass runs on. The
    /// gate itself writes the named event
    /// `indexer.ingest.github_token_missing` (ADR-016 D9).
    async fn gate_token(&self) -> Option<SecretToken> {
        read_gate_token(self.driven.github_token.as_deref()).await
    }

    /// This pass's configuration: the function's, with the token this pass
    /// read. The function's own environment carries none (`config` refuses
    /// `OPENLORE_INDEXER_GITHUB_TOKEN`), so this is the only way one gets in.
    fn config_with(&self, token: Option<SecretToken>) -> IndexerConfig {
        IndexerConfig {
            github_token: token,
            ..self.config.clone()
        }
    }

    /// The arm that may write: publish on change, then the record, then the summary.
    async fn publishing_run(
        &self,
        config: &IndexerConfig,
        pass: PassLabel,
        started: Instant,
    ) -> Result<serde_json::Value, FunctionError> {
        let WorkedPass {
            seen,
            ended,
            publish,
            last_claim_deletion,
        } = work_from_the_starting_index(
            self.driven.index_read.as_ref(),
            config,
            self.driven.events.clone(),
            pass,
            started,
        )
        .await?;
        // A record that is missing OR unreadable shows no cleanup, so the rule
        // treats both as none: losing it costs one more deletion, never a kept
        // copy (ADR-016 D9, settled 2026-12-31).
        let cleaned_before = self
            .driven
            .index_read
            .get_last_pass()
            .await
            .ok()
            .flatten()
            .and_then(|record| record.older_versions_deleted_for);
        let events = events_through(self.driven.events.clone());
        let PublishEnd { published, step } = match publish {
            Publish::Publish => {
                let limit = publish_limit(started.elapsed());
                self.publish(pass, seen.as_ref(), limit, &events).await
            }
            Publish::Skip => PublishEnd::nothing_attempted(),
        };
        let current = current_object(published.is_some(), publish, step, ended.exit());
        let (step, cleaned_for) =
            match older_versions_cleanup(current, last_claim_deletion, cleaned_before) {
                Cleanup::Delete => match self.delete_older_versions(pass, started, &events).await {
                    Ok(()) => (step, last_claim_deletion),
                    // The cleanup is still due: the record keeps the value it
                    // had, so the next pass runs it again (ADR-016 D9).
                    Err(()) => (PublishStep::OlderVersionsDeleteFailed, cleaned_before),
                },
                // Every pass writes the record, so one with nothing to delete
                // carries the known value forward instead of forgetting it.
                Cleanup::Skip => (step, cleaned_before),
            };
        let exit_so_far = final_exit(ended.exit(), step, RecordStep::NoFailure);
        let recorded = self
            .record(
                pass,
                exit_so_far,
                published.as_ref(),
                seen.as_ref(),
                cleaned_for,
            )
            .await;
        let exit = final_exit(ended.exit(), step, recorded);
        let exit_code = write_pass_summary(&events, pass, &ended, exit, started);
        Ok(json!({
            "pass_id": pass.to_string(),
            "exit_code": exit_code,
            "published": published.is_some(),
            "index_bytes": published.map(|index| index.bytes),
        }))
    }

    /// The arm that cannot: it is handed the read port and none of the rest.
    async fn no_publish_run(
        &self,
        config: &IndexerConfig,
        pass: PassLabel,
        started: Instant,
    ) -> Result<serde_json::Value, FunctionError> {
        let read = self.driven.index_read.as_ref();
        let report =
            run_no_publish(read, config, self.driven.events.clone(), pass, started).await?;
        Ok(report.reply())
    }

    fn next_pass(&self) -> PassLabel {
        let sequence = self.passes_started.fetch_add(1, Ordering::SeqCst) + 1;
        PassLabel::new(self.boot, PassId(sequence))
    }

    /// Render the operator's list where the reused pass reads it, once a pass
    /// (D-STZ-16). When that fails, `settle_did_list` says whether the last good
    /// copy stays, and the pass's own list refusal decides from there (ADR-081).
    async fn render_did_list(&self) {
        let now = self.driven.clock.now_utc();
        let rendered = match self.driven.repo_dids.current().await {
            Ok(list) => render_by_rename(&self.did_list_file, &list).map_err(|e| e.to_string()),
            Err(unavailable) => Err(unavailable.to_string()),
        };
        let mut rendered_at = self
            .list_rendered_at
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        *rendered_at = settle_did_list(rendered, &self.did_list_file, *rendered_at, now);
    }

    /// Publish the closed index file over the version this pass saw, stamped
    /// with this function's clock (D-STZ-6, D-STZ-12), and log how it ended.
    async fn publish(
        &self,
        pass: PassLabel,
        seen: Option<&ObjectVersion>,
        limit: Duration,
        events: &Events,
    ) -> PublishEnd {
        let published_at = self.now_stamp();
        let metadata = PublishMetadata {
            published_at: published_at.clone(),
            pass_id: pass.to_string(),
        };
        let outcome = self
            .driven
            .index_write
            .publish_if_match(
                &self.config.index_path,
                publish_condition(seen),
                metadata,
                limit,
            )
            .await
            .inspect_err(|failed| eprintln!("openlore-indexer-lambda: not published: {failed}"));
        let end = PublishEnd::of(outcome, published_at);
        log_publish_end(events, pass, &end);
        end
    }

    /// Delete every older version of the index object, bounded by what this
    /// function has left (D-STZ-40a): the record and the summary keep their
    /// reserve, so a slow store cannot cost the pass its own account of
    /// itself. `Err(())` is reported through the exit, and the next pass runs
    /// the cleanup again (ADR-016 D9).
    async fn delete_older_versions(
        &self,
        pass: PassLabel,
        started: Instant,
        events: &Events,
    ) -> Result<(), ()> {
        let limit = cleanup_limit(started.elapsed());
        let deleted = tokio::time::timeout(limit, self.driven.index_write.delete_older_versions())
            .await
            .unwrap_or_else(|_| {
                Err(IndexObjectError::Unavailable {
                    detail: format!("the deletion did not end within {limit:?}"),
                })
            });
        match deleted {
            Ok(versions) => {
                events.emit_in(
                    Some(pass),
                    json!({
                        "event": "indexer.lambda.older_versions_deleted",
                        "versions_deleted": versions,
                    }),
                );
                Ok(())
            }
            Err(failed) => {
                eprintln!("openlore-indexer-lambda: older versions not deleted: {failed}");
                events.emit_in(
                    Some(pass),
                    json!({
                        "event": "indexer.lambda.older_versions_not_deleted",
                        "effect": "the pass fails; the next pass deletes them",
                    }),
                );
                Err(())
            }
        }
    }

    /// Write `last-pass.json`, every pass (U-STZ-3), carrying the exit decided
    /// before this write. A failed write changes only the summary (D-STZ-40).
    async fn record(
        &self,
        pass: PassLabel,
        exit: PassExit,
        published: Option<&PublishedIndex>,
        seen: Option<&ObjectVersion>,
        cleaned_for: Option<i64>,
    ) -> RecordStep {
        let record = LastPass {
            pass_id: pass.to_string(),
            exit_code: exit.code(),
            finished_at: self.now_stamp(),
            published: published.is_some(),
            index_published_at: index_published_at(published, seen),
            older_versions_deleted_for: cleaned_for,
        };
        match self.driven.index_write.put_last_pass(&record).await {
            Ok(()) => RecordStep::NoFailure,
            Err(failed) => {
                eprintln!("openlore-indexer-lambda: pass not recorded: {failed}");
                RecordStep::Failed
            }
        }
    }

    fn now_stamp(&self) -> String {
        self.driven
            .clock
            .now_utc()
            .to_rfc3339_opts(SecondsFormat::Secs, true)
    }
}

/// A published size feeds the size alarm (D-STZ-33). A conflict is logged here,
/// and its page comes from the one summary's cause (D-STZ-6).
fn log_publish_end(events: &Events, pass: PassLabel, end: &PublishEnd) {
    if let Some(index) = &end.published {
        events.emit_in(
            Some(pass),
            json!({"event": "indexer.lambda.published", "index_bytes": index.bytes}),
        );
    }
    if end.step == PublishStep::Conflict {
        events.emit_in(
            Some(pass),
            json!({"event": "indexer.lambda.publish_conflict"}),
        );
    }
}

/// D-STZ-44: the function error of an event `decide::pass_mode` refused.
fn refused_event(_: EventRefused) -> FunctionError {
    FunctionError {
        message: r#"pass event refused: only {} or {"mode":"no-publish"} is accepted"#.to_string(),
    }
}

/// Fetch the starting index, then work on it. A pass with no starting index it
/// can use does no work (D-STZ-41).
pub(crate) async fn work_from_the_starting_index(
    read: &dyn IndexObjectReadPort,
    config: &IndexerConfig,
    sink: Arc<dyn EventSink>,
    pass: PassLabel,
    started: Instant,
) -> Result<WorkedPass, FunctionError> {
    match fetch_starting_index(read, &config.index_path).await {
        Ok(seen) => work_the_pass(config, sink, seen, pass, started).await,
        Err(_) => Ok(WorkedPass::no_usable_start(None)),
    }
}

/// Replace the local copy with the current object. `fetch_to` wants a new file,
/// and a warm instance's last copy must not outlive a reset of the bucket. Its
/// log must not either: opening the new copy would replay a failed pass's rows
/// into it and consume the log, so P-7's check after the pass could not see them.
/// A log that will not go is no starting index.
async fn fetch_starting_index(
    read: &dyn IndexObjectReadPort,
    index_path: &Path,
) -> Result<Option<ObjectVersion>, IndexObjectError> {
    if let Err(stuck) = remove_if_present(index_path) {
        eprintln!("openlore-indexer-lambda: last index copy not removed: {stuck}");
    }
    let fetched = match remove_if_present(&write_ahead_log_path(index_path)) {
        Ok(()) => read.fetch_to(index_path).await,
        Err(stuck) => Err(IndexObjectError::LocalWrite {
            detail: format!("last index log not removed: {stuck}"),
        }),
    };
    fetched.inspect_err(|failed| eprintln!("openlore-indexer-lambda: not fetched: {failed}"))
}

/// The reused pass, off the async runtime: it blocks on a runtime of its own
/// (UI-11). Its store is closed when this returns. The wiring can fail at its
/// store's open or at its probes, which ask mostly about that store, so a refused
/// wiring is a starting index the pass cannot use: damaged, or no room for what
/// opening writes, or a store that fails its probe (D-STZ-41). The pass does no
/// work, and still ends with its record and its summary.
async fn work_the_pass(
    config: &IndexerConfig,
    sink: Arc<dyn EventSink>,
    seen: Option<ObjectVersion>,
    pass: PassLabel,
    started: Instant,
) -> Result<WorkedPass, FunctionError> {
    let config = config.clone();
    let index_path = config.index_path.clone();
    tokio::task::spawn_blocking(move || match pass_wiring(config, &sink) {
        Ok(wired) => work_on(wired, seen, pass, started, &index_path),
        Err(refused) => {
            let cause = refused.message;
            eprintln!("openlore-indexer-lambda: starting index not usable: {cause}");
            WorkedPass::no_usable_start(seen)
        }
    })
    .await
    .map_err(|crashed| FunctionError {
        message: format!("pass task: {crashed}"),
    })
}

/// The write probe, off the async runtime: it is sync and blocks (D-STZ-39,
/// UI-11). A store that ignored the condition refuses the pass, and says so.
async fn run_write_probe(driven: &PassDriven) -> Result<(), InitRefused> {
    let index_write = Arc::clone(&driven.index_write);
    let answer = tokio::task::spawn_blocking(move || index_write.probe()).await;
    write_probe_verdict(answer)
        .map_err(|refused| refuse_start(&driven.events, "index_object_write", refused))
}

/// D-STZ-39, UI-17: the probe's own refusal is the only one. A probe that never
/// answered says nothing about conditions, so that pass runs and reports through
/// D-STZ-41.
fn write_probe_verdict(answer: Result<ProbeOutcome, JoinError>) -> Result<(), ProbeRefused> {
    match answer {
        Ok(outcome) => outcome.into_result(),
        Err(crashed) => {
            eprintln!("openlore-indexer-lambda: write probe gave no answer: {crashed}");
            Ok(())
        }
    }
}

/// One pass's work between two fingerprints, ending with the store closed. The
/// work carries the purge the wiring lends it (ADR-082), so a purge shows as a
/// changed fingerprint and reaches the bucket only through this publish. The
/// store's condition is read once, after the work, for the log and the publish
/// (D-STZ-9). It is checked closed, because a close is what could still fail to
/// fold the log into the file (P-7). A store that cannot say what it holds before
/// the work gets no work, and one that cannot after it fails the pass, because a
/// skipped publish on its own says nothing.
fn work_on(
    wired: ProbedWiring,
    seen: Option<ObjectVersion>,
    pass: PassLabel,
    started: Instant,
    index_path: &Path,
) -> WorkedPass {
    let store = Arc::clone(&wired.wiring.store_condition);
    let events = wired.wiring.events.clone();
    let before = match starting_fingerprint(&store, seen.as_ref()) {
        Ok(before) => before,
        Err(unreadable) => {
            eprintln!("openlore-indexer-lambda: starting index not usable: {unreadable}");
            return WorkedPass::no_usable_start(seen);
        }
    };
    // The per-name memory of ADR-016 D9, read on both sides of the work: the
    // rows the fetched object holds, and the rows the pass leaves. The store
    // handle outlives the work, which consumes the wiring.
    let rows = Arc::clone(&wired.wiring.index_store);
    let memory_before = rows.repo_rows().ok();
    let pass_at_secs = wired.wiring.gate_now_secs();
    let ended = wired.pass_work(pass, started);
    let (ended, after) = closing_fingerprint(&store, ended);
    let (ended, last_claim_deletion) = recorded_claim_deletion(&store, ended);
    let memory = memory_to_store(memory_before, rows.repo_rows().ok(), pass_at_secs);
    let unusable = store.unusable_reason();
    drop(store);
    if let Some(reason) = unusable {
        events.emit_in_unchecked(Some(pass), store_unusable_event(reason));
    }
    let publish = publish_on_change(
        ended.exit(),
        Some(before),
        after,
        memory,
        ready_to_upload(unusable.is_none(), index_path),
    );
    WorkedPass {
        seen,
        ended,
        publish,
        last_claim_deletion,
    }
}

/// What a starting store holds, once it is known to read (D-STZ-41). Only a fetched
/// object is read through: a new store has no blocks to check.
fn starting_fingerprint(
    store: &IndexStoreAdapter,
    seen: Option<&ObjectVersion>,
) -> Result<IndexFingerprint, IndexStoreError> {
    if seen.is_some() {
        store.read_through()?;
    }
    store.fingerprint()
}

/// What the store holds after the work. One that cannot say cannot be published, so
/// the pass ends as a failed publish does (D-STZ-40), and a failure it already had
/// keeps its cause.
fn closing_fingerprint(
    store: &IndexStoreAdapter,
    ended: EndedPass,
) -> (EndedPass, Option<IndexFingerprint>) {
    match store.fingerprint() {
        Ok(after) => (ended, Some(after)),
        Err(unreadable) => {
            eprintln!("openlore-indexer-lambda: not published: {unreadable}");
            let exit = final_exit(ended.exit(), PublishStep::Failed, RecordStep::NoFailure);
            (ended.ending_as(exit), None)
        }
    }
}

/// `decide::publish_decision`, when both fingerprints could be read and the work
/// did not panic. A store that cannot say what it holds is never published, and a
/// panic counts as a store not usable, whatever it left behind (D-STZ-43).
fn publish_on_change(
    exit: PassExit,
    before: Option<IndexFingerprint>,
    after: Option<IndexFingerprint>,
    memory: MemoryChange,
    store_usable: bool,
) -> Publish {
    let usable = store_usable && exit != PANICKED;
    before.zip(after).map_or(Publish::Skip, |(before, after)| {
        publish_decision(exit, before, after, memory, usable)
    })
}

/// `decide::memory_change`, when the per-name memory could be read on BOTH
/// sides of the work. A store that cannot say has nothing to compare, so the
/// claim fingerprint decides alone — the gate itself already fails a pass that
/// cannot read those rows (ADR-016 D9).
fn memory_to_store(
    before: Option<BTreeMap<RepoName, RepoRow>>,
    after: Option<BTreeMap<RepoName, RepoRow>>,
    pass_at_secs: i64,
) -> MemoryChange {
    match before.zip(after) {
        Some((before, after)) => memory_change(&before, &after, pass_at_secs, CONFIRMATION_MAX_LAG),
        None => {
            // The gate of ADR-016 D9 reads the same rows at the start of its
            // work and fails the pass when it cannot, so this pass is failing
            // already; it must still not pass for "nothing to store" in
            // silence.
            eprintln!(
                "openlore-indexer-lambda: the index's per-name memory could not be read; this \
                 pass stores nothing for it"
            );
            MemoryChange::Nothing
        }
    }
}

/// What the index records about the last claim a pass deleted from it
/// (ADR-016 D9). A store that cannot say cannot show the cleanup is done, so
/// the pass ends as a failed cleanup does: nothing older is deleted, the
/// record keeps the value it had, and the next pass tries again.
fn recorded_claim_deletion(
    store: &IndexStoreAdapter,
    ended: EndedPass,
) -> (EndedPass, Option<i64>) {
    match store.last_claim_deletion_at() {
        Ok(recorded) => (ended, recorded),
        Err(unreadable) => {
            eprintln!(
                "openlore-indexer-lambda: the index cannot say when it last deleted a claim: \
                 {unreadable}"
            );
            let exit = final_exit(
                ended.exit(),
                PublishStep::OlderVersionsDeleteFailed,
                RecordStep::NoFailure,
            );
            (ended.ending_as(exit), None)
        }
    }
}

/// D-STZ-6: on the version the pass fetched, or on no object existing when it
/// fetched none.
fn publish_condition(seen: Option<&ObjectVersion>) -> WriteCondition {
    seen.map_or(WriteCondition::IfNoneMatch, |version| {
        WriteCondition::IfMatch(version.etag.clone())
    })
}

/// The token for one pass, or `None` for every way of not having one: no
/// parameter configured (no source at all), no such parameter, access denied,
/// a blank value. The reason is logged and carries no part of a token; the
/// gate then writes its own named event and the pass runs on (ADR-016 D9).
async fn read_gate_token(source: Option<&dyn ports::GithubTokenSourcePort>) -> Option<SecretToken> {
    match source?.current().await {
        Ok(token) => Some(token),
        Err(no_token) => {
            eprintln!("openlore-indexer-lambda: no GitHub token this pass: {no_token}");
            None
        }
    }
}

/// `decide::publish_time_limit`, `elapsed` after handler entry.
fn publish_limit(elapsed: Duration) -> Duration {
    publish_time_limit(
        FUNCTION_TIMEOUT.saturating_sub(elapsed),
        PUBLISH_OPERATION_TIMEOUT,
    )
}

/// The same budget for the cleanup, which follows the publish and leaves the
/// record and the summary their reserve (ADR-016 D9, D-STZ-40a).
fn cleanup_limit(elapsed: Duration) -> Duration {
    publish_time_limit(
        FUNCTION_TIMEOUT.saturating_sub(elapsed),
        DELETE_OLDER_VERSIONS_TIMEOUT,
    )
}

/// D-STZ-48: this pass's publish, otherwise the object seen at the start.
fn index_published_at(
    published: Option<&PublishedIndex>,
    seen: Option<&ObjectVersion>,
) -> Option<String> {
    published.map_or_else(
        || seen.and_then(|version| version.published_at.clone()),
        |index| Some(index.published_at.clone()),
    )
}

/// P-7: a file uploaded with rows still in its log would lose them.
fn ready_to_upload(store_usable: bool, index_path: &Path) -> bool {
    store_usable && write_ahead_log_is_empty(index_path)
}

/// A log that cannot be read counts as holding rows.
fn write_ahead_log_is_empty(index_path: &Path) -> bool {
    match std::fs::metadata(write_ahead_log_path(index_path)) {
        Ok(found) => found.len() == 0,
        Err(unread) => unread.kind() == ErrorKind::NotFound,
    }
}

fn remove_if_present(file: &Path) -> std::io::Result<()> {
    match std::fs::remove_file(file) {
        Err(failed) if failed.kind() != ErrorKind::NotFound => Err(failed),
        _ => Ok(()),
    }
}

/// What a render attempt leaves behind, returning when the copy on disk was last
/// read good. Only a good read moves that time, so an outage never makes a copy
/// younger. A copy past its age is removed, so the ADR-081 path refuses.
fn settle_did_list(
    rendered: Result<(), String>,
    file: &Path,
    rendered_at: Option<DateTime<Utc>>,
    now: DateTime<Utc>,
) -> Option<DateTime<Utc>> {
    let Err(cause) = rendered else {
        return Some(now);
    };
    eprintln!("openlore-indexer-lambda: DID list not rendered: {cause}");
    if !copy_usable(rendered_at, now) {
        if let Err(stuck) = remove_if_present(file) {
            eprintln!("openlore-indexer-lambda: old DID list copy not removed: {stuck}");
        }
    }
    rendered_at
}

/// `decide::dids_copy_usable`, when the copy's age is known. A copy this instance
/// never rendered, or a clock that went back, gives no age to trust.
fn copy_usable(rendered_at: Option<DateTime<Utc>>, now: DateTime<Utc>) -> bool {
    rendered_at
        .and_then(|read| (now - read).to_std().ok())
        .is_some_and(|age| dids_copy_usable(age, DIDS_COPY_MAX_AGE))
}

/// Write `list` to `file` by rename, so a reader never sees half of it.
fn render_by_rename(file: &Path, list: &str) -> std::io::Result<()> {
    if let Some(directory) = file.parent() {
        std::fs::create_dir_all(directory)?;
    }
    let staged = file.with_extension("rendering");
    std::fs::write(&staged, list)?;
    std::fs::rename(&staged, file)
}

#[cfg(test)]
#[path = "../../../tests/common/state_delta.rs"]
mod state_delta;

#[cfg(test)]
mod tests {
    use std::collections::{HashMap, HashSet};

    use async_trait::async_trait;
    use chrono::TimeDelta;
    use claim_domain::Cid;
    use openlore_indexer::config::{
        parse_config, BuildProfile, PURGE_UNLISTED_VAR, TEST_FAULT_VAR,
    };
    use openlore_test_support::{BlueskyAccount, FakeAtprotoNetwork};
    use ports::{HeadOutcome, IndexReadPort, IndexStorePort, ProbeRefusalReason};
    use proptest::prelude::*;
    use serde_json::Value;

    use super::state_delta::{assert_state_delta, set_to, Delta};
    use super::*;
    use crate::test_index::{a_claim, a_published_index, blocks_a_read_through_catches};

    /// D-STZ-16's limit, stated here so a changed constant shows.
    const TWO_HOURS_IN_SECONDS: i64 = 2 * 60 * 60;

    fn fourteen_hundred() -> DateTime<Utc> {
        "2026-10-27T14:00:00Z".parse().expect("a fixed instant")
    }

    /// ADR-016 D9: a cleanup with no time deletes nothing, so a deleted claim
    /// would stay readable in an older version. Only the record's and the
    /// summary's reserve may take its time away.
    #[test]
    fn a_cleanup_has_its_whole_time_until_the_reserve_needs_it() {
        assert!(DELETE_OLDER_VERSIONS_TIMEOUT > Duration::ZERO);
        assert_eq!(cleanup_limit(Duration::ZERO), DELETE_OLDER_VERSIONS_TIMEOUT);

        let reserve_starts = FUNCTION_TIMEOUT - crate::decide::AFTER_PUBLISH_RESERVE;
        let a_second_before = reserve_starts - Duration::from_secs(1);
        assert_eq!(cleanup_limit(a_second_before), Duration::from_secs(1));
        assert_eq!(cleanup_limit(reserve_starts), Duration::ZERO);
    }

    /// What a reader can see of the copy: the file, and the age it is held to.
    fn copy_slots(file: &Path, rendered_at: Option<DateTime<Utc>>) -> HashMap<String, Value> {
        let text = std::fs::read_to_string(file).map_or(Value::Null, Value::String);
        HashMap::from([
            ("copy.text".to_string(), text),
            (
                "copy.rendered_at".to_string(),
                json!(rendered_at.map(|at| at.to_rfc3339())),
            ),
        ])
    }

    fn copy_universe() -> HashSet<String> {
        ["copy.text", "copy.rendered_at"]
            .into_iter()
            .map(String::from)
            .collect()
    }

    /// A bucket holding one published object, which counts its downloads.
    struct PublishedObject {
        bytes: Vec<u8>,
        downloads: AtomicU64,
    }

    impl PublishedObject {
        fn holding(bytes: Vec<u8>) -> Self {
            Self {
                bytes,
                downloads: AtomicU64::new(0),
            }
        }
    }

    #[async_trait]
    impl IndexObjectReadPort for PublishedObject {
        fn probe(&self) -> ProbeOutcome {
            ProbeOutcome::Ok
        }

        async fn head(&self) -> Result<HeadOutcome, IndexObjectError> {
            Ok(HeadOutcome::Absent)
        }

        async fn fetch_to(&self, dest: &Path) -> Result<Option<ObjectVersion>, IndexObjectError> {
            self.downloads.fetch_add(1, Ordering::Relaxed);
            std::fs::write(dest, &self.bytes).expect("a local copy");
            Ok(Some(ObjectVersion {
                etag: "etag".to_string(),
                published_at: None,
                pass_id: None,
                size_bytes: self.bytes.len() as u64,
            }))
        }

        async fn get_last_pass(&self) -> Result<Option<LastPass>, IndexObjectError> {
            Ok(None)
        }
    }

    /// The author of every claim in `test_index`.
    const INDEXED_AUTHOR: &str = "did:plc:priya";
    /// An author with nothing on their PDS, so a pass over them adds nothing.
    const QUIET_AUTHOR: &str = "did:plc:noor";

    /// A sink a pass writes into and nobody reads: these tests read what it returns.
    struct NoSink;

    impl EventSink for NoSink {
        fn line(&self, _line: &str) {}
    }

    /// The real wiring around one pass: its own scratch directory and DID list,
    /// and a fake network holding both authors, with nothing published on it.
    struct PassBench {
        net: FakeAtprotoNetwork,
        config: IndexerConfig,
        _scratch: tempfile::TempDir,
    }

    impl PassBench {
        fn listing(author: &str, settings: &[(&str, &str)]) -> Self {
            const HOST: &str = "morel-us-east-host-bsky-network";
            let net = FakeAtprotoNetwork::start(
                [
                    ("priya.example", INDEXED_AUTHOR),
                    ("noor.example", QUIET_AUTHOR),
                ]
                .map(|(handle, did)| BlueskyAccount::new(handle, did, HOST))
                .to_vec(),
            );
            let scratch = tempfile::tempdir().expect("scratch");
            let did_list = scratch.path().join("repo-dids");
            std::fs::write(&did_list, format!("{author}\n")).expect("a DID list");
            let directory = net.directory_url().to_string();
            let index = scratch.path().join("index.duckdb");
            let environment: HashMap<&str, String> = [
                ("OPENLORE_INDEXER_INDEX_PATH", index.display().to_string()),
                (REPO_DIDS_FILE_VAR, did_list.display().to_string()),
                ("OPENLORE_INDEXER_PLC_ENDPOINT", directory),
                ("OPENLORE_INDEXER_ALLOW_LOOPBACK_HTTP", "1".to_string()),
            ]
            .into_iter()
            .chain(
                settings
                    .iter()
                    .map(|&(name, value)| (name, value.to_string())),
            )
            .collect();
            let config = parse_config(
                |name| environment.get(name).cloned(),
                BuildProfile::of_this_build(),
            )
            .expect("a configuration");
            Self {
                net,
                config,
                _scratch: scratch,
            }
        }

        /// A pass that lists only the quiet author, so its purge removes the indexed
        /// one: the fingerprint changes with nothing to fetch.
        fn whose_purge_changes_the_index() -> Self {
            Self::listing(QUIET_AUTHOR, &[(PURGE_UNLISTED_VAR, "1")])
        }

        /// On a runtime of its own, as the fake network cannot start inside one.
        fn pass_from(&self, object: &[u8]) -> WorkedPass {
            std::fs::write(&self.config.index_path, object).expect("the fetched object");
            let worked = work_the_pass(
                &self.config,
                Arc::new(NoSink),
                Some(the_fetched_version()),
                a_pass_label(),
                Instant::now(),
            );
            a_runtime().block_on(worked).expect("the pass ends")
        }

        /// A no-publish run, as the deploy gate invokes it, over `bucket`'s object.
        fn no_publish_run_over(
            &self,
            bucket: &PublishedObject,
        ) -> crate::no_publish::NoPublishReport {
            let report = run_no_publish(
                bucket,
                &self.config,
                Arc::new(NoSink),
                a_pass_label(),
                Instant::now(),
            );
            a_runtime().block_on(report).expect("the run ends")
        }

        fn wired_over(&self, object: &[u8]) -> ProbedWiring {
            std::fs::write(&self.config.index_path, object).expect("the fetched object");
            let sink: Arc<dyn EventSink> = Arc::new(NoSink);
            pass_wiring(self.config.clone(), &sink).expect("a wiring")
        }
    }

    fn a_runtime() -> tokio::runtime::Runtime {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("a runtime")
    }

    fn a_pass_label() -> PassLabel {
        PassLabel::new(BootNonce::now(), PassId(1))
    }

    fn the_fetched_version() -> ObjectVersion {
        ObjectVersion {
            etag: "the-fetched-etag".to_string(),
            published_at: None,
            pass_id: None,
            size_bytes: 1,
        }
    }

    fn seen_etag(worked: &WorkedPass) -> Option<&str> {
        worked.seen.as_ref().map(|version| version.etag.as_str())
    }

    fn any_exit() -> impl Strategy<Value = PassExit> {
        prop_oneof![
            Just(PassExit::Completed),
            Just(PassExit::TotalOutage),
            Just(PassExit::Failed(PassFailure::PassPanicked)),
            Just(PassExit::Failed(PassFailure::PurgeFailed)),
            Just(PassExit::Failed(PassFailure::UpsertFailed)),
            Just(PassExit::Failed(PassFailure::PassDeadlineExceeded)),
        ]
    }

    /// A few claim counts, so equal fingerprints come up as often as changed ones.
    fn any_fingerprint() -> impl Strategy<Value = Option<IndexFingerprint>> {
        prop::option::of((0..3u64).prop_map(|claims| IndexFingerprint {
            claims,
            ..IndexFingerprint::default()
        }))
    }

    proptest! {
        // D-STZ-7, D-STZ-9, D-STZ-43: only a changed store that is usable and
        // came through a pass that did not panic goes out, whatever else the
        // exit says. PA-E6's fault panics before any work, so its fingerprints
        // match and only this property reaches a panic over a changed store.
        #[test]
        fn only_a_changed_usable_store_that_no_panic_touched_is_published(
            exit in any_exit(),
            before in any_fingerprint(),
            after in any_fingerprint(),
            memory in prop_oneof![Just(MemoryChange::Nothing), Just(MemoryChange::Storable)],
            store_usable in any::<bool>(),
        ) {
            let readable = before.is_some() && after.is_some();
            // ADR-016 D9: a changed per-name memory is a change too, so a pass
            // that confirmed a name with no claim of its own still stores it.
            let changed = readable && (before != after || memory == MemoryChange::Storable);
            let panicked = exit == PassExit::Failed(PassFailure::PassPanicked);

            let publish = publish_on_change(exit, before, after, memory, store_usable);

            prop_assert_eq!(
                publish == Publish::Publish,
                changed && store_usable && !panicked,
            );
        }

        // Any order of good and failed reads: the file is the last good list for
        // exactly two hours after that read, and only a good read restarts them.
        #[test]
        fn a_copy_lasts_two_hours_from_its_last_good_read_through_any_outage(
            passes in prop::collection::vec(
                (
                    prop_oneof![
                        Just(TWO_HOURS_IN_SECONDS),
                        Just(1),
                        0..=TWO_HOURS_IN_SECONDS + 60,
                    ],
                    any::<bool>(),
                ),
                1..8,
            ),
        ) {
            let scratch = tempfile::tempdir().expect("scratch");
            let file = scratch.path().join("config").join("repo-dids");
            let (mut now, mut rendered_at, mut last_good) = (fourteen_hundred(), None, None);

            for (pass, (seconds_later, read_is_good)) in passes.into_iter().enumerate() {
                now += TimeDelta::seconds(seconds_later);
                let before = copy_slots(&file, rendered_at);

                let expected = if read_is_good {
                    let list = format!("did:plc:list{pass}\n");
                    render_by_rename(&file, &list).expect("a render");
                    rendered_at = settle_did_list(Ok(()), &file, rendered_at, now);
                    last_good = Some(now);
                    Delta::new()
                        .with_slot("copy.text", set_to(json!(list)))
                        .with_slot("copy.rendered_at", set_to(json!(now.to_rfc3339())))
                } else {
                    rendered_at =
                        settle_did_list(Err("outage".to_string()), &file, rendered_at, now);
                    let within_the_limit = last_good.is_some_and(|read: DateTime<Utc>| {
                        (now - read).num_seconds() <= TWO_HOURS_IN_SECONDS
                    });
                    if within_the_limit {
                        Delta::new()
                    } else {
                        Delta::new().with_slot("copy.text", set_to(Value::Null))
                    }
                };

                assert_state_delta(
                    &before,
                    &copy_slots(&file, rendered_at),
                    &copy_universe(),
                    &expected,
                );
            }
        }
    }

    // bypass: D-STZ-40a's budget has three fixed regions, and the rule across all
    // of `time_left` is `publish_time_limit`'s own property.
    #[test]
    fn a_late_publish_gets_the_time_left_less_the_reserve_then_none() {
        let seconds = Duration::from_secs;

        assert_eq!(publish_limit(Duration::ZERO), seconds(35));
        assert_eq!(publish_limit(seconds(795)), seconds(35));
        assert_eq!(publish_limit(seconds(800)), seconds(30));
        assert_eq!(publish_limit(seconds(829)), seconds(1));
        assert_eq!(publish_limit(seconds(830)), Duration::ZERO);
        assert_eq!(publish_limit(seconds(900)), Duration::ZERO);
    }

    // bypass: the port's two answers and a crash are three fixed cases, not a
    // range of inputs.
    #[tokio::test]
    async fn only_the_write_probes_own_refusal_refuses_a_pass() {
        let refused = ProbeRefused {
            reason: ProbeRefusalReason::IndexObjectWriteConditionIgnored,
            detail: "both writes landed".to_string(),
            structured: json!({}),
        };
        let crashed = tokio::spawn(async { panic!("the probe crashed") })
            .await
            .expect_err("a crashed task");

        assert!(write_probe_verdict(Ok(ProbeOutcome::Ok)).is_ok());
        assert!(write_probe_verdict(Err(crashed)).is_ok());
        let verdict = write_probe_verdict(Ok(refused.into())).expect_err("a refusal");
        assert_eq!(verdict.detail, "both writes landed");
    }

    // bypass: a file this instance never rendered and a clock that went back are
    // two fixed facts that no order of reads produces.
    #[test]
    fn a_copy_of_unknown_age_is_not_used() {
        let now = fourteen_hundred();
        let unknown_ages = [
            ("never rendered here", None),
            ("the clock went back", Some(now + TimeDelta::seconds(1))),
        ];
        for (case, rendered_at) in unknown_ages {
            let scratch = tempfile::tempdir().expect("scratch");
            let file = scratch.path().join("repo-dids");
            std::fs::write(&file, "did:plc:priya\n").expect("a copy");

            let kept = settle_did_list(Err("outage".to_string()), &file, rendered_at, now);

            assert!(!file.exists(), "{case}");
            assert_eq!(kept, rendered_at, "{case}");
        }
    }

    // bypass: the two fixed outcomes of one file-system call; a pass cannot make
    // a removal in its own scratch directory fail.
    #[test]
    fn a_file_already_gone_is_removed_and_one_that_stays_is_a_failure() {
        let scratch = tempfile::tempdir().expect("scratch");

        assert!(remove_if_present(&scratch.path().join("gone")).is_ok());
        assert!(remove_if_present(scratch.path()).is_err(), "a directory");
    }

    // bypass: real DuckDB over one fixed file, because what it does with a log it
    // finds beside a new copy is the contract, and that copy's claims don't vary it.
    #[tokio::test]
    async fn a_log_a_failed_pass_left_behind_is_not_replayed_into_the_next_starting_index() {
        let scratch = tempfile::tempdir().expect("scratch");
        let index = scratch.path().join("index.duckdb");
        let log = scratch.path().join("index.duckdb.wal");
        let stale = Cid("bafystaleclaim".to_string());

        let store = IndexStoreAdapter::open(&index).expect("a store");
        store.upsert(&a_claim("bafypublished")).expect("a claim");
        let published_fingerprint = store.fingerprint().expect("a fingerprint");
        drop(store);
        let published = std::fs::read(&index).expect("the published index");

        let store = IndexStoreAdapter::open(&index).expect("the pass's store");
        store
            .upsert(&a_claim(&stale.0))
            .expect("a row in the failed pass's log");
        let rows_in_the_log = std::fs::read(&log).expect("the failed pass's log");
        drop(store);
        std::fs::write(&log, rows_in_the_log).expect("the log a failed pass left");

        let seen = fetch_starting_index(&PublishedObject::holding(published), &index)
            .await
            .expect("a fetch");

        assert!(seen.is_some(), "the object was fetched");
        let store = IndexStoreAdapter::open(&index).expect("the new copy opens");
        assert_eq!(store.get_by_cid(&stale).expect("a read"), None);
        assert_eq!(store.fingerprint().expect("a read"), published_fingerprint);
    }

    // bypass: one fixed failure; a log that will not go must not meet the new copy.
    #[tokio::test]
    async fn a_log_that_cannot_be_removed_stops_the_fetch_so_it_cannot_reach_the_new_copy() {
        let scratch = tempfile::tempdir().expect("scratch");
        let index = scratch.path().join("index.duckdb");
        let log = scratch.path().join("index.duckdb.wal");
        std::fs::create_dir(&log).expect("a log that cannot be removed as a file");
        let bucket = PublishedObject::holding(b"an object".to_vec());

        let fetched = fetch_starting_index(&bucket, &index).await;

        assert!(fetched.is_err(), "no starting index");
        assert_eq!(bucket.downloads.load(Ordering::Relaxed), 0);
    }

    // bypass: a sweep of every block of one real file, the input space of this
    // contract; each block fails at a different store step without the check.
    #[test]
    fn a_fetched_index_with_a_damaged_block_ends_the_pass_with_no_work_and_no_publish() {
        let damaged = blocks_a_read_through_catches(&a_published_index("bafypublished"));
        assert!(damaged.len() > 1, "the sweep reached the file's blocks");

        for (block, object) in damaged {
            let bench = PassBench::whose_purge_changes_the_index();

            let worked = bench.pass_from(&object);

            let exit = worked.ended.exit();
            assert_eq!(worked.publish, Publish::Skip, "block {block}");
            assert_eq!(
                exit,
                PassExit::Failed(PassFailure::StartingIndexUnusable),
                "block {block}"
            );
            assert_eq!(exit.code(), 2, "block {block}");
            assert_eq!(
                seen_etag(&worked),
                Some("the-fetched-etag"),
                "block {block}"
            );
            assert_eq!(bench.net.requests().len(), 0, "block {block}: no work");
        }
    }

    // bypass: the positive control of the sweep above, on the same bench.
    #[test]
    fn a_whole_fetched_index_is_worked_on_and_published() {
        let bench = PassBench::whose_purge_changes_the_index();

        let worked = bench.pass_from(&a_published_index("bafypublished"));

        assert_eq!(worked.publish, Publish::Publish);
        assert_eq!(worked.ended.exit(), PassExit::Completed);
        assert_eq!(seen_etag(&worked), Some("the-fetched-etag"));
    }

    // bypass: the deploy gate's road to the same check, on one damaged object and
    // its whole control; which block is damaged is the sweep's to vary.
    #[test]
    fn the_deploy_gate_fails_on_a_damaged_object_and_passes_on_a_whole_one() {
        let published = a_published_index("bafypublished");
        let (_, damaged) = blocks_a_read_through_catches(&published).remove(0);
        let bench = PassBench::whose_purge_changes_the_index();

        let refused = bench.no_publish_run_over(&PublishedObject::holding(damaged));
        let passed = bench.no_publish_run_over(&PublishedObject::holding(published));

        assert_eq!((refused.exit_code, refused.would_publish), (2, false));
        assert_eq!((passed.exit_code, passed.would_publish), (0, true));
    }

    // bypass: two fixed starts over one store that cannot answer; a real store
    // only gets here through a fault, and the empty start has no read-through.
    #[test]
    fn a_store_that_cannot_say_what_it_holds_at_the_start_does_no_work() {
        let object = a_published_index("bafypublished");
        for seen in [Some(the_fetched_version()), None] {
            let bench = PassBench::whose_purge_changes_the_index();
            let wired = bench.wired_over(&object);
            wired.wiring.store_condition.poison_for_test_fault();

            let worked = work_on(
                wired,
                seen,
                a_pass_label(),
                Instant::now(),
                &bench.config.index_path,
            );

            assert_eq!(worked.publish, Publish::Skip);
            assert_eq!(
                worked.ended.exit(),
                PassExit::Failed(PassFailure::StartingIndexUnusable)
            );
            assert_eq!(bench.net.requests().len(), 0, "no work");
        }
    }

    // bypass: one fixed fault at one fixed step. The gate of ADR-016 D9 reads
    // the index's own repo names and rows at the START of the work, so a store
    // that went away is noticed there, before any fingerprint: the cause is the
    // gate's `PurgeFailed`, and the pass still publishes nothing and exits 2.
    // The later path — the work runs and only the END fingerprint cannot be
    // read — is `closing_fingerprint`'s own contract, tested below.
    #[test]
    fn a_pass_that_cannot_say_what_it_ended_with_fails_instead_of_exiting_clean() {
        let bench = PassBench::listing(INDEXED_AUTHOR, &[(TEST_FAULT_VAR, "store_poisoned")]);

        let worked = bench.pass_from(&a_published_index("bafypublished"));

        assert_eq!(worked.publish, Publish::Skip);
        assert_eq!(
            worked.ended.exit(),
            PassExit::Failed(PassFailure::PurgeFailed)
        );
        assert_eq!(worked.ended.exit().code(), 2);
    }

    /// The parameter store's token, as a pass reads it, counting the reads.
    struct TokenParameter {
        held: Result<SecretToken, ports::GithubTokenError>,
        reads: AtomicU64,
    }

    impl TokenParameter {
        fn holding(held: Result<SecretToken, ports::GithubTokenError>) -> Self {
            Self {
                held,
                reads: AtomicU64::new(0),
            }
        }
    }

    #[async_trait]
    impl ports::GithubTokenSourcePort for TokenParameter {
        async fn current(&self) -> Result<SecretToken, ports::GithubTokenError> {
            self.reads.fetch_add(1, Ordering::SeqCst);
            self.held.clone()
        }
    }

    // bypass: the three answers a parameter read has, and the one case with no
    // parameter at all; what the token's text is does not vary the rule.
    #[tokio::test]
    async fn a_pass_takes_the_token_the_parameter_holds_and_nothing_else_stops_it() {
        let saved = SecretToken::of("github_pat_0").expect("a token");
        let gone = ports::GithubTokenError::Unavailable {
            detail: "no such parameter".to_string(),
        };
        let held = TokenParameter::holding(Ok(saved.clone()));
        let missing = TokenParameter::holding(Err(gone));

        let read = read_gate_token(Some(&held)).await;
        let none = read_gate_token(Some(&missing)).await;
        let unconfigured = read_gate_token(None).await;

        assert_eq!(read, Some(saved));
        assert_eq!(none, None, "a parameter that cannot be read is no token");
        assert_eq!(unconfigured, None, "no parameter configured is no token");
        // Read once per pass, so a replaced token lands at the next pass.
        assert_eq!(held.reads.load(Ordering::SeqCst), 1);
        assert_eq!(missing.reads.load(Ordering::SeqCst), 1);
    }

    // bypass: a real store that cannot be read after the work, which only a
    // fault reaches; the rows it would hold do not vary the rule.
    #[test]
    fn a_store_that_cannot_be_read_after_the_work_ends_the_pass_as_a_failed_publish() {
        let bench = PassBench::whose_purge_changes_the_index();
        let wired = bench.wired_over(&a_published_index("bafypublished"));
        let store = Arc::clone(&wired.wiring.store_condition);
        let completed = EndedPass::before_work(PassFailure::StartingIndexUnusable)
            .ending_as(PassExit::Completed);
        store.poison_for_test_fault();

        let (ended, after) = closing_fingerprint(&store, completed);

        assert_eq!(after, None, "a store that cannot say what it holds");
        assert_eq!(ended.exit(), PassExit::Failed(PassFailure::PublishFailed));
        assert_eq!(ended.exit().code(), 2);
    }

    // bypass: the index's own deletion fact has two readable shapes and one
    // unreadable one; a real store reaches the last only through a fault.
    #[test]
    fn an_index_that_cannot_say_when_it_last_deleted_a_claim_fails_the_pass() {
        let bench = PassBench::whose_purge_changes_the_index();
        let wired = bench.wired_over(&a_published_index("bafypublished"));
        let store = Arc::clone(&wired.wiring.store_condition);
        let completed = || {
            EndedPass::before_work(PassFailure::StartingIndexUnusable)
                .ending_as(PassExit::Completed)
        };

        let (read, none_yet) = recorded_claim_deletion(&store, completed());
        store.poison_for_test_fault();
        let (unreadable, nothing) = recorded_claim_deletion(&store, completed());

        assert_eq!((read.exit(), none_yet), (PassExit::Completed, None));
        assert_eq!(nothing, None, "nothing is taken for 'no deletion'");
        assert_eq!(
            unreadable.exit(),
            PassExit::Failed(PassFailure::OlderVersionsDeleteFailed),
            "the cleanup cannot be shown done, so the next pass tries again"
        );
    }

    // bypass: P-7 is one rule over a file's three states, and a real pass can
    // only ever reach the empty one, so these rows plant the others.
    #[test]
    fn a_store_is_ready_to_upload_only_when_usable_with_nothing_in_its_log() {
        let scratch = tempfile::tempdir().expect("scratch");
        let index = scratch.path().join("index.duckdb");
        let log = scratch.path().join("index.duckdb.wal");

        assert!(ready_to_upload(true, &index), "no log");
        assert!(!ready_to_upload(false, &index), "an unusable store");

        std::fs::write(&log, b"").expect("an empty log");
        assert!(ready_to_upload(true, &index), "an empty log");

        std::fs::write(&log, b"rows").expect("a log holding rows");
        assert!(!ready_to_upload(true, &index), "a log holding rows");

        let log_out_of_reach = log.join("index.duckdb");
        assert!(!ready_to_upload(true, &log_out_of_reach), "an unread log");
    }
}
