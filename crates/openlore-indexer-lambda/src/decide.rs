//! `decide` — the PURE decisions of the Lambda root (ADR-090, D-STZ-10/11,
//! D-STZ-7/9, D-STZ-16, D-STZ-23, D-STZ-40, D-STZ-40a, D-STZ-44, D-STZ-48). No I/O: `now`,
//! every age and every outcome are arguments. The handlers only read, call
//! these, and write.
//!
//! Contracts: `tests/acceptance/scale_to_zero_core.rs`.

use std::collections::BTreeMap;
use std::time::Duration;

use appview_domain::ingest_pass::{PassExit, PassFailure};
use chrono::{DateTime, FixedOffset, Utc};
use ports::{IndexFingerprint, RepoName, RepoRow};

/// DESIGN's figure for how often a warm search re-checks the index object
/// (D-STZ-10). The deployed value comes from the environment (`config`).
pub const FRESHNESS_TTL: Duration = Duration::from_secs(60);
/// A warm pass instance may reuse its last good DID list this long when the
/// parameter store fails (D-STZ-16).
pub const DIDS_COPY_MAX_AGE: Duration = Duration::from_secs(2 * 60 * 60);
/// DESIGN's figure for how long no pass may run before the probe calls the index
/// not live (D-STZ-23). The deployed value comes from the environment (`config`).
pub const LAST_PASS_STALE_AFTER: Duration = Duration::from_secs(45 * 60);
/// The probe compares the served index with the record only when the record is
/// older than this (D-STZ-48).
pub const SERVED_INDEX_MARGIN: Duration = Duration::from_secs(120);

/// What a publish leaves for the 5 s record and the 5 s summary (D-STZ-40a).
pub const AFTER_PUBLISH_RESERVE: Duration = Duration::from_secs(10);

/// Is a freshness check due? `last_checked` is `None` before the first check.
pub fn freshness_due(
    now: DateTime<Utc>,
    last_checked: Option<DateTime<Utc>>,
    ttl: Duration,
) -> bool {
    last_checked.is_none_or(|last| {
        // A clock that went backwards checks now, which also resets `last`.
        (now - last).to_std().map_or(true, |elapsed| elapsed >= ttl)
    })
}

/// What a `HEAD` of the index object told the search instance.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HeadSeen {
    /// The object exists with this ETag.
    Present(String),
    /// No object exists.
    Absent,
    /// The check itself failed.
    Failed,
}

/// What the search instance does with what it saw.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reload {
    /// Keep answering from the current copy.
    Keep,
    /// Download this version, open it, swap, delete the old file.
    Fetch(String),
    /// The object is gone: answer from an empty index (D-STZ-13).
    OpenEmpty,
    /// The check failed: keep the current copy and report the failure (D-STZ-11).
    KeepAndReport,
}

/// Decide from the ETag the instance serves (`None` = an empty index) and the
/// `HEAD` it just made.
pub fn reload_needed(current: Option<&str>, head: &HeadSeen) -> Reload {
    match (current, head) {
        (_, HeadSeen::Failed) => Reload::KeepAndReport,
        (Some(served), HeadSeen::Present(etag)) if served == etag => Reload::Keep,
        (_, HeadSeen::Present(etag)) => Reload::Fetch(etag.clone()),
        (Some(_), HeadSeen::Absent) => Reload::OpenEmpty,
        (None, HeadSeen::Absent) => Reload::Keep,
    }
}

/// Whether the pass publishes the store it worked on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Publish {
    Publish,
    Skip,
}

/// D-STZ-7 / D-STZ-9, and ADR-016 D9 (settled 2026-12-31: *the memory is
/// stored even when no claim changed*): publish iff the store is still usable
/// and either the claim fingerprint changed or the per-name memory has
/// something new to store, whatever the exit code.
pub fn publish_decision(
    _exit: PassExit,
    before: IndexFingerprint,
    after: IndexFingerprint,
    memory: MemoryChange,
    store_usable: bool,
) -> Publish {
    let changed = before != after || memory == MemoryChange::Storable;
    if changed && store_usable {
        Publish::Publish
    } else {
        Publish::Skip
    }
}

/// Whether the per-name memory of ADR-016 D9 has something a pass must store.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MemoryChange {
    /// Nothing new: every name, `repo_id` and takeover is as the stored file
    /// has it, and no confirmation it advanced was an hour or more behind.
    Nothing,
    /// A name came or went, a `repo_id` or a takeover changed, or a stored
    /// confirmation this pass moved on was an hour or more behind it.
    Storable,
}

/// How far a stored confirmation may lag this pass before the pass stores the
/// memory again (ADR-016 D9: *the 24 hours may then end up to one hour early,
/// never late. That is at most one extra version an hour*).
pub const CONFIRMATION_MAX_LAG: Duration = Duration::from_secs(60 * 60);

/// ADR-016 D9, settled 2026-12-31. `stored` is the memory of the object this
/// pass started from; `now` is the memory its store holds after the work;
/// `pass_at_secs` is the pass's own clock.
///
/// A confirmation that only MOVED ON is not by itself a reason to publish —
/// it happens every pass — and a confirmation nobody could refresh is not one
/// either, or an unanswered name would publish a version every pass for ever.
/// Both together are: this pass holds a fresher confirmation than the stored
/// file, and the stored one is at least `max_lag` behind.
pub fn memory_change(
    stored: &BTreeMap<RepoName, RepoRow>,
    now: &BTreeMap<RepoName, RepoRow>,
    pass_at_secs: i64,
    max_lag: Duration,
) -> MemoryChange {
    let a_name_went = stored.keys().any(|name| !now.contains_key(name));
    // A name that came has no stored row, so it is a changed one.
    let rows_changed = now.iter().any(|(name, fresh)| {
        stored.get(name).is_none_or(|held| {
            held.repo_id != fresh.repo_id || held.taken_over_at_secs != fresh.taken_over_at_secs
        })
    });
    let lagging = now.iter().any(|(name, fresh)| {
        stored.get(name).is_some_and(|held| {
            fresh.confirmed_at_secs > held.confirmed_at_secs
                && pass_at_secs.saturating_sub(held.confirmed_at_secs) >= max_lag.as_secs() as i64
        })
    });
    if a_name_went || rows_changed || lagging {
        MemoryChange::Storable
    } else {
        MemoryChange::Nothing
    }
}

/// D-STZ-40a: the longest a publish may take when `time_left` remains. The
/// record and the summary keep their reserve, even if the pass's local steps ran
/// long. With less than the reserve left, the limit is zero.
pub fn publish_time_limit(time_left: Duration, operation_timeout: Duration) -> Duration {
    operation_timeout.min(time_left.saturating_sub(AFTER_PUBLISH_RESERVE))
}

/// What one probe run observed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProbeFacts {
    pub healthz_ok: bool,
    pub search_ok: bool,
    /// Age of `last-pass.json`; `None` when there is none or it could not be read.
    pub last_pass_age: Option<Duration>,
}

/// Why the index is not live.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum NotLiveCause {
    HealthzFailed,
    SearchFailed,
    NoRecentPass,
}

/// The probe's verdict: live when there is no cause.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Liveness {
    pub causes: Vec<NotLiveCause>,
}

/// D-STZ-23 / U-STZ-3: not live when `/healthz` or the canned search failed,
/// or when no pass ran within `stale_after`.
pub fn not_live(facts: &ProbeFacts, stale_after: Duration) -> Liveness {
    let pass_is_recent = facts.last_pass_age.is_some_and(|age| age <= stale_after);
    let checks = [
        (facts.healthz_ok, NotLiveCause::HealthzFailed),
        (facts.search_ok, NotLiveCause::SearchFailed),
        (pass_is_recent, NotLiveCause::NoRecentPass),
    ];
    Liveness {
        causes: checks
            .into_iter()
            .filter_map(|(good, cause)| (!good).then_some(cause))
            .collect(),
    }
}

/// D-STZ-16: may a warm pass reuse its last good DID list of this age?
pub fn dids_copy_usable(age: Duration, max: Duration) -> bool {
    age <= max
}

/// How the publish step of a pass ended (D-STZ-40).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PublishStep {
    /// Nothing was attempted, or the object was published.
    NoFailure,
    /// The store answered 412.
    Conflict,
    /// Any other store error, including a timed-out publish (D-STZ-40a).
    Failed,
    /// Deleting older index versions failed after a claim deletion (ADR-016 D9).
    OlderVersionsDeleteFailed,
}

/// ADR-016 D9, settled 2026-12-31: *the index file records when a pass last
/// deleted a claim. `last-pass.json` records the last time the older versions
/// were deleted after that. If the second is missing, unreadable or older than
/// the first, the pass deletes the older versions, also when it deleted no
/// claim itself.*
///
/// `recorded_deletion` is the index's OWN fact, `None` when no pass ever
/// deleted a claim from it. `cleaned_for` is the value `last-pass.json`
/// carries, `None` when that record is missing or unreadable: either way the
/// cleanup is not shown to be done, so it runs again. The two are compared for
/// EQUALITY, never for order, so a claim deleted within the same second as the
/// last cleanup is not mistaken for cleaned up.
pub fn older_versions_cleanup(
    current: CurrentObject,
    recorded_deletion: Option<i64>,
    cleaned_for: Option<i64>,
) -> Cleanup {
    let holds_the_deletion = current != CurrentObject::Unknown;
    let due = recorded_deletion.is_some_and(|recorded| cleaned_for != Some(recorded));
    if holds_the_deletion && due {
        Cleanup::Delete
    } else {
        Cleanup::Skip
    }
}

/// What this pass knows about the object the bucket serves NOW (ADR-016 D9).
/// The older versions may go only when the current object is known to hold the
/// deletion the index recorded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CurrentObject {
    /// This pass stored its own file, which holds what its store holds.
    ThisPassPublished,
    /// A good pass had nothing to publish, so the bucket still serves the
    /// object this pass read its store from.
    UnchangedSinceThisPassReadIt,
    /// Nothing is known: a publish conflict, a failed publish, a pass that
    /// never got a usable starting index, or a run that may not publish.
    Unknown,
}

/// The facts behind [`CurrentObject`], as the publishing arm has them. A pass
/// that FAILED and published nothing says nothing about the current object:
/// its own store may never have opened, so the bucket may serve an object
/// older than the deletion the index would record.
pub fn current_object(
    published: bool,
    publish: Publish,
    step: PublishStep,
    pass_exit: PassExit,
) -> CurrentObject {
    match (published, publish, step) {
        (true, _, PublishStep::NoFailure) => CurrentObject::ThisPassPublished,
        (false, Publish::Skip, PublishStep::NoFailure)
            if !matches!(pass_exit, PassExit::Failed(_)) =>
        {
            CurrentObject::UnchangedSinceThisPassReadIt
        }
        _ => CurrentObject::Unknown,
    }
}

/// Whether the older versions of the index object are to be deleted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cleanup {
    Delete,
    Skip,
}

/// How the `last-pass.json` write of a pass ended (D-STZ-40).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecordStep {
    /// Written, or not attempted yet (the record's own exit is decided with
    /// this value, because it carries the exit decided before its own write).
    NoFailure,
    /// The write failed.
    Failed,
}

/// D-STZ-40: the exit the one `pass_summary` carries. A pass that already failed
/// keeps its cause (first failure wins); then a publish failure; then a record
/// failure; then the pass exit.
pub fn final_exit(pass_exit: PassExit, publish: PublishStep, record: RecordStep) -> PassExit {
    match (pass_exit, publish, record) {
        (PassExit::Failed(_), _, _) => pass_exit,
        (_, PublishStep::Conflict, _) => PassExit::Failed(PassFailure::PublishConflict),
        (_, PublishStep::Failed, _) => PassExit::Failed(PassFailure::PublishFailed),
        (_, PublishStep::OlderVersionsDeleteFailed, _) => {
            PassExit::Failed(PassFailure::OlderVersionsDeleteFailed)
        }
        (_, PublishStep::NoFailure, RecordStep::Failed) => {
            PassExit::Failed(PassFailure::PassRecordFailed)
        }
        (_, PublishStep::NoFailure, RecordStep::NoFailure) => pass_exit,
    }
}

/// Whether this invocation may write (D-STZ-44).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PassMode {
    Normal,
    NoPublish,
}

/// An event the pass does not accept: a function error, before any work and
/// any call (D-STZ-44).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EventRefused;

/// D-STZ-44, strict: `{}` is a normal pass, and an object whose only key is
/// `mode` with the known value `no-publish` is no-publish. Everything else is
/// refused: a non-object, `null`, a misspelled key, an extra key, an unknown mode.
pub fn pass_mode(event: &serde_json::Value) -> Result<PassMode, EventRefused> {
    let fields = event.as_object().ok_or(EventRefused)?;
    let mode = fields.get("mode").and_then(serde_json::Value::as_str);
    match (fields.len(), mode) {
        (0, _) => Ok(PassMode::Normal),
        (1, Some("no-publish")) => Ok(PassMode::NoPublish),
        _ => Err(EventRefused),
    }
}

/// What the public `/healthz` said about the index it serves (D-STZ-48).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServedIndex<'a> {
    /// `/healthz` failed.
    Unknown,
    /// It answered with `null`: it serves no published index.
    NothingPublished,
    /// It answered with this `published-at` text.
    PublishedAt(&'a str),
}

/// A served index that lags the record: the fields of
/// `indexer.lambda.served_index_stale`. `lag` is `None` when the served value is
/// `null`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StaleServedIndex {
    pub lag: Option<Duration>,
}

fn read_instant(text: &str) -> Option<DateTime<FixedOffset>> {
    DateTime::parse_from_rfc3339(text).ok()
}

/// How far `served` is behind `recorded`; `None` when it is not behind.
fn lag_behind(served: DateTime<FixedOffset>, recorded: DateTime<FixedOffset>) -> Option<Duration> {
    let lag = recorded.signed_duration_since(served).to_std().ok()?;
    (!lag.is_zero()).then_some(lag)
}

/// D-STZ-48, U-STZ-6. `recorded` is the record's `index_published_at`;
/// `record_age` is `None` when the record is missing or unreadable.
///
/// No comparison, so `None`, when the served value is unknown, the recorded
/// value is `None`, or the record's age is unknown. Otherwise stale when the
/// record is older than `margin` and the served value is older than the recorded
/// one, or `null`. Compares parsed instants, never text. A time that does not
/// parse is unreadable, so it means no comparison.
pub fn served_index_stale(
    served: ServedIndex<'_>,
    recorded: Option<&str>,
    record_age: Option<Duration>,
    margin: Duration,
) -> Option<StaleServedIndex> {
    let recorded_at = read_instant(recorded?)?;
    if record_age? <= margin {
        return None;
    }
    match served {
        ServedIndex::Unknown => None,
        ServedIndex::NothingPublished => Some(StaleServedIndex { lag: None }),
        ServedIndex::PublishedAt(text) => {
            let lag = lag_behind(read_instant(text)?, recorded_at)?;
            Some(StaleServedIndex { lag: Some(lag) })
        }
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    /// § Timeouts, stated here so a changed reserve shows.
    const OPERATION_TIMEOUT: Duration = Duration::from_secs(35);
    const TEN_SECONDS: Duration = Duration::from_secs(10);

    /// ADR-016 D9's hour, stated here so a changed constant shows.
    const AN_HOUR: i64 = 3_600;
    /// When the pass of these rows runs.
    const PASS_AT: i64 = 1_000_000;

    fn a_name(text: &str) -> RepoName {
        RepoName::parse_path(text).expect("a repo name")
    }

    fn row(
        repo_id: Option<u64>,
        confirmed_at_secs: i64,
        taken_over_at_secs: Option<i64>,
    ) -> RepoRow {
        RepoRow {
            repo_id,
            confirmed_at_secs,
            taken_over_at_secs,
        }
    }

    /// One name's memory, as a pass holds it.
    fn memory(rows: &[(&str, RepoRow)]) -> BTreeMap<RepoName, RepoRow> {
        rows.iter()
            .map(|(name, row)| (a_name(name), *row))
            .collect()
    }

    /// One row of the table below: why it is there, what it expects, the
    /// memory the object holds, and the memory the pass leaves.
    struct MemoryCase {
        case: &'static str,
        expected: MemoryChange,
        stored: Vec<(&'static str, RepoRow)>,
        now: Vec<(&'static str, RepoRow)>,
    }

    fn change(stored: &[(&str, RepoRow)], now: &[(&str, RepoRow)]) -> MemoryChange {
        memory_change(&memory(stored), &memory(now), PASS_AT, CONFIRMATION_MAX_LAG)
    }

    proptest! {
        // ADR-016 D9: a confirmation that only MOVED ON is no reason to store
        // the memory, and one nobody could refresh is no reason either. Only
        // both together are — at most one extra version an hour.
        #[test]
        fn a_confirmation_alone_stores_the_memory_only_when_it_moved_on_from_an_hour_behind(
            stored_at in (PASS_AT - 5 * AN_HOUR)..=PASS_AT,
            fresh_at in (PASS_AT - 5 * AN_HOUR)..=PASS_AT,
        ) {
            let stored = [("cargo/pin", row(Some(7), stored_at, None))];
            let now = [("cargo/pin", row(Some(7), fresh_at, None))];

            let decided = change(&stored, &now);

            prop_assert_eq!(
                decided == MemoryChange::Storable,
                fresh_at > stored_at && PASS_AT - stored_at >= AN_HOUR,
                "stored {} fresh {}", stored_at, fresh_at,
            );
        }

        // The cleanup is due for exactly one pair of values, whatever the pass
        // knows about the current object; knowing nothing only ever skips.
        #[test]
        fn a_cleanup_is_due_only_when_the_record_does_not_name_the_indexs_own_deletion(
            recorded in prop::option::of(0..4_i64),
            cleaned_for in prop::option::of(0..4_i64),
            current in prop_oneof![
                Just(CurrentObject::ThisPassPublished),
                Just(CurrentObject::UnchangedSinceThisPassReadIt),
                Just(CurrentObject::Unknown),
            ],
        ) {
            let decided = older_versions_cleanup(current, recorded, cleaned_for);

            let due = recorded.is_some() && recorded != cleaned_for;
            prop_assert_eq!(
                decided == Cleanup::Delete,
                due && current != CurrentObject::Unknown,
            );
        }

        // Any time left: the limit is the most the 35 s and the reserve allow.
        #[test]
        fn a_publish_gets_all_the_time_it_may_and_never_the_records_and_summarys_seconds(
            time_left in prop_oneof![
                prop::sample::select(vec![0, 1, 9_999, 10_000, 10_001, 44_999, 45_000, 45_001]),
                0_u64..=900_000,
            ].prop_map(Duration::from_millis),
        ) {
            let limit = publish_time_limit(time_left, OPERATION_TIMEOUT);

            prop_assert!(limit <= OPERATION_TIMEOUT);
            prop_assert!(limit.is_zero() || limit + TEN_SECONDS <= time_left);
            prop_assert!(
                limit == OPERATION_TIMEOUT
                    || limit + TEN_SECONDS == time_left
                    || (limit.is_zero() && time_left <= TEN_SECONDS),
                "{limit:?} wastes time out of {time_left:?}"
            );
        }
    }

    // bypass: ADR-016 D9 (settled) names four reasons to store the memory and
    // two near-misses; each row is one of them, over fixed rows, because what
    // varies is WHICH field moved, not its value.
    #[test]
    fn the_memory_is_stored_for_a_new_name_a_changed_row_or_a_lagging_confirmation() {
        let held = row(Some(7), PASS_AT, None);
        let rows = [
            MemoryCase {
                case: "nothing moved",
                expected: MemoryChange::Nothing,
                stored: vec![("cargo/pin", held)],
                now: vec![("cargo/pin", held)],
            },
            MemoryCase {
                case: "a name came",
                expected: MemoryChange::Storable,
                stored: vec![("cargo/pin", held)],
                now: vec![("cargo/pin", held), ("ferrite/core", held)],
            },
            MemoryCase {
                case: "a name went",
                expected: MemoryChange::Storable,
                stored: vec![("cargo/pin", held), ("ferrite/core", held)],
                now: vec![("cargo/pin", held)],
            },
            MemoryCase {
                case: "another repo took the name",
                expected: MemoryChange::Storable,
                stored: vec![("cargo/pin", held)],
                now: vec![("cargo/pin", row(Some(8), PASS_AT, None))],
            },
            MemoryCase {
                case: "the takeover was recorded",
                expected: MemoryChange::Storable,
                stored: vec![("cargo/pin", held)],
                now: vec![("cargo/pin", row(Some(7), PASS_AT, Some(PASS_AT)))],
            },
            MemoryCase {
                case: "a confirmation an hour behind moved on",
                expected: MemoryChange::Storable,
                stored: vec![("cargo/pin", row(Some(7), PASS_AT - AN_HOUR, None))],
                now: vec![("cargo/pin", held)],
            },
            MemoryCase {
                case: "a confirmation a second short of the hour moved on",
                expected: MemoryChange::Nothing,
                stored: vec![("cargo/pin", row(Some(7), PASS_AT - AN_HOUR + 1, None))],
                now: vec![("cargo/pin", held)],
            },
            MemoryCase {
                case: "an old confirmation nobody could refresh",
                expected: MemoryChange::Nothing,
                stored: vec![("cargo/pin", row(Some(7), PASS_AT - 5 * AN_HOUR, None))],
                now: vec![("cargo/pin", row(Some(7), PASS_AT - 5 * AN_HOUR, None))],
            },
        ];

        for MemoryCase {
            case,
            expected,
            stored,
            now,
        } in rows
        {
            assert_eq!(change(&stored, &now), expected, "{case}");
        }
    }

    // bypass: ADR-016 D9's record rule over the two values and the three
    // things a pass can know about the current object.
    #[test]
    fn the_older_versions_go_only_for_a_deletion_the_current_object_holds() {
        let holds = [
            CurrentObject::ThisPassPublished,
            CurrentObject::UnchangedSinceThisPassReadIt,
        ];
        let rows: [(&str, Cleanup, Option<i64>, Option<i64>); 5] = [
            ("the record covers it", Cleanup::Skip, Some(90), Some(90)),
            ("the record is older", Cleanup::Delete, Some(90), Some(50)),
            // A record that somehow names a LATER value is not this deletion
            // either: equality, never order.
            ("the record is later", Cleanup::Delete, Some(90), Some(99)),
            ("no record at all", Cleanup::Delete, Some(90), None),
            ("no deletion ever", Cleanup::Skip, None, Some(90)),
        ];

        for (case, expected, recorded, cleaned_for) in rows {
            for current in holds {
                assert_eq!(
                    older_versions_cleanup(current, recorded, cleaned_for),
                    expected,
                    "{case} ({current:?})"
                );
            }
            assert_eq!(
                older_versions_cleanup(CurrentObject::Unknown, recorded, cleaned_for),
                Cleanup::Skip,
                "{case}: an object nobody can vouch for is never cleaned around"
            );
        }
    }

    // bypass: the closed product of what a publishing arm can have ended with.
    #[test]
    fn only_this_passes_own_file_or_an_untouched_good_one_is_the_current_object() {
        let failed = PassExit::Failed(PassFailure::UpsertFailed);
        let rows: [(&str, CurrentObject, bool, Publish, PublishStep, PassExit); 7] = [
            (
                "this pass published",
                CurrentObject::ThisPassPublished,
                true,
                Publish::Publish,
                PublishStep::NoFailure,
                PassExit::Completed,
            ),
            (
                "a failed pass still published its file",
                CurrentObject::ThisPassPublished,
                true,
                Publish::Publish,
                PublishStep::NoFailure,
                failed,
            ),
            (
                "a good pass had nothing to publish",
                CurrentObject::UnchangedSinceThisPassReadIt,
                false,
                Publish::Skip,
                PublishStep::NoFailure,
                PassExit::Completed,
            ),
            (
                "every PDS was down and nothing changed",
                CurrentObject::UnchangedSinceThisPassReadIt,
                false,
                Publish::Skip,
                PublishStep::NoFailure,
                PassExit::TotalOutage,
            ),
            (
                "a FAILED pass published nothing",
                CurrentObject::Unknown,
                false,
                Publish::Skip,
                PublishStep::NoFailure,
                failed,
            ),
            (
                "the publish lost the race",
                CurrentObject::Unknown,
                false,
                Publish::Publish,
                PublishStep::Conflict,
                PassExit::Completed,
            ),
            (
                "the publish failed",
                CurrentObject::Unknown,
                false,
                Publish::Publish,
                PublishStep::Failed,
                PassExit::Completed,
            ),
        ];

        for (case, expected, published, publish, step, exit) in rows {
            assert_eq!(
                current_object(published, publish, step, exit),
                expected,
                "{case}"
            );
        }
    }

    // bypass: CORE-8's generators reach a later-sorting older instant only when
    // two random instants fall within a day, so one fixed row pins that direction.
    #[test]
    fn a_served_index_behind_the_record_is_stale_even_when_its_text_sorts_later() {
        let ten_utc_written_at_fifteen = ServedIndex::PublishedAt("2026-10-27T15:00:00+05:00");
        let found = served_index_stale(
            ten_utc_written_at_fifteen,
            Some("2026-10-27T14:00:00Z"),
            Some(Duration::from_secs(600)),
            SERVED_INDEX_MARGIN,
        );
        assert_eq!(
            found,
            Some(StaleServedIndex {
                lag: Some(Duration::from_secs(4 * 60 * 60)),
            })
        );
    }
}
