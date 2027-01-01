//! `ingest_pass` — the pure decisions of one per-DID ingest pass (ADR-077).
//!
//! Every repo DID is resolved to its own PDS every pass; the shell asks this
//! module where to list it ([`plan_listing`]), which origin its records carry
//! ([`origin_of`]), which listed records belong to it ([`records_of`]), why a
//! failed listing skips it ([`classify_fetch_failure`]) and how the pass is
//! summarised ([`summarize`]). Total functions over ADTs; no I/O.
//!
//! Earned Trust, subtype layer: [`ListingSource::Fallback`] carries no resolved
//! endpoint, and [`origin_of`] takes no URL into account on that arm — the
//! fallback can never be classified as the author's PDS.

use claim_domain::{decode_claim_record, ClaimRecord, Did, ProvenanceRejection, RecordOrigin};
use ports::net_policy::{url_admissible, TransportPolicy};
use ports::{RepoListing, RepoRecord};

use crate::RejectReason;

/// Base URL without its trailing `/` (the form origin comparison uses).
fn base_url(url: &str) -> String {
    url.trim_end_matches('/').to_string()
}

/// The `#atproto_pds` endpoint freshly resolved from a DID's document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PdsEndpoint(String);

impl PdsEndpoint {
    pub fn new(url: &str) -> Self {
        Self(base_url(url))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// The operator-configured fallback listing source (`OPENLORE_INDEXER_SOURCE_URL`).
/// Whatever it serves is relay origin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FallbackUrl(String);

impl FallbackUrl {
    /// `None` for a blank setting (no fallback configured).
    pub fn new(url: &str) -> Option<Self> {
        let trimmed = base_url(url.trim());
        (!trimmed.is_empty()).then_some(Self(trimmed))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Why a DID did not yield a PDS this pass (fallback-eligible).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResolutionFailure {
    NotFound,
    Unavailable,
    TimedOut,
}

/// Where a DID's records are listed from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ListingSource {
    /// The freshly resolved PDS: the only arm that can yield author-PDS origin.
    OwnPds(PdsEndpoint),
    /// The fallback: relay origin by construction.
    Fallback(FallbackUrl),
}

/// Which per-DID budget a listing runs under (ADR-078 §4, amended 2026-10-05
/// by fix-indexer-follow-ups D1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListingBudget {
    /// What is left of the one deadline that also covered resolving.
    RemainingOfShared,
    /// A fresh per-DID budget, started when the listing starts.
    Fresh,
}

impl ListingSource {
    /// The budget this listing runs under: the DID's own PDS shares the
    /// resolve+list deadline; the fallback gets a fresh one, so a resolution
    /// that used up the budget still leaves the fallback a full budget
    /// (ADR-077 NFR-3). The worst case per DID is two budgets.
    pub const fn budget(&self) -> ListingBudget {
        match self {
            Self::OwnPds(_) => ListingBudget::RemainingOfShared,
            Self::Fallback(_) => ListingBudget::Fresh,
        }
    }

    /// The base URL the listing is requested from.
    pub fn base(&self) -> &str {
        match self {
            Self::OwnPds(endpoint) => endpoint.as_str(),
            Self::Fallback(fallback) => fallback.as_str(),
        }
    }
}

/// Why a DID contributed nothing this pass (ADR-078).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkipReason {
    DidUnresolvable,
    PdsUnreachable,
    PdsTimeout,
    ListingFailed,
    PdsAddressRefused,
}

impl SkipReason {
    /// The event token (`indexer.ingest.source_skipped` / `source_fallback`).
    pub const fn token(self) -> &'static str {
        match self {
            Self::DidUnresolvable => "did_unresolvable",
            Self::PdsUnreachable => "pds_unreachable",
            Self::PdsTimeout => "pds_timeout",
            Self::ListingFailed => "listing_failed",
            Self::PdsAddressRefused => "pds_address_refused",
        }
    }
}

/// Why a planned listing failed, as the shell reports it (mapped from the
/// listing port's error and the per-DID deadline).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FetchFailure {
    /// Transport error, HTTP 5xx, HTTP 429.
    Unreachable,
    /// Any other non-2xx (redirects included — never followed), non-JSON, malformed.
    BadResponse,
    /// No admissible address was left for the source's host.
    AddressRefused,
    TimedOut,
}

/// A skip with its reason; when the fallback was the source that failed, the
/// DID stays `DidUnresolvable` and the fallback's own failure rides along.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClassifiedSkip {
    pub reason: SkipReason,
    pub fallback_failure: Option<SkipReason>,
}

impl ClassifiedSkip {
    /// A skip decided before any listing (the fallback was never tried).
    pub const fn planned(reason: SkipReason) -> Self {
        Self {
            reason,
            fallback_failure: None,
        }
    }

    /// Whether the fallback was tried (and failed) for this DID.
    pub const fn fallback_used(&self) -> bool {
        self.fallback_failure.is_some()
    }
}

/// The reason a failure of the DID's own PDS is reported under.
const fn own_pds_reason(failure: FetchFailure) -> SkipReason {
    match failure {
        FetchFailure::Unreachable => SkipReason::PdsUnreachable,
        FetchFailure::TimedOut => SkipReason::PdsTimeout,
        FetchFailure::BadResponse => SkipReason::ListingFailed,
        FetchFailure::AddressRefused => SkipReason::PdsAddressRefused,
    }
}

/// Every listing failure skips exactly that DID with one documented reason. A
/// failing fallback keeps the DID `DidUnresolvable` (the reason it was on the
/// fallback) and records what went wrong with the fallback.
pub fn classify_fetch_failure(source: &ListingSource, failure: FetchFailure) -> ClassifiedSkip {
    match source {
        ListingSource::OwnPds(_) => ClassifiedSkip::planned(own_pds_reason(failure)),
        ListingSource::Fallback(_) => ClassifiedSkip {
            reason: SkipReason::DidUnresolvable,
            fallback_failure: Some(own_pds_reason(failure)),
        },
    }
}

/// The decision for one DID before any listing happens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ListingPlan {
    List(ListingSource),
    Skip(SkipReason),
}

/// A resolved PDS address the transport policy does not admit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AddressRefused;

/// The pre-check on a resolved PDS address (DD-IPF-5): the shared
/// [`url_admissible`] rule — `https`, or `http` only to a loopback IP literal
/// under [`TransportPolicy::HttpsOrLoopbackHttp`]; no userinfo; an IP-literal
/// host outside the refused ranges. Hostnames are checked after DNS by the
/// guarded adapters, not here.
pub fn pds_endpoint_admissible(
    endpoint: &str,
    policy: TransportPolicy,
) -> Result<PdsEndpoint, AddressRefused> {
    url::Url::parse(endpoint)
        .ok()
        .filter(|url| url_admissible(url, policy))
        .map(|_| PdsEndpoint::new(endpoint))
        .ok_or(AddressRefused)
}

/// An admissible resolved PDS is listed (never the fallback); a refused one is
/// skipped (never the fallback); an unresolved DID goes to the fallback when
/// there is one, else it is skipped.
pub fn plan_listing(
    resolution: Result<String, ResolutionFailure>,
    policy: TransportPolicy,
    fallback: Option<&FallbackUrl>,
) -> ListingPlan {
    match (resolution, fallback) {
        (Ok(endpoint), _) => match pds_endpoint_admissible(&endpoint, policy) {
            Ok(endpoint) => ListingPlan::List(ListingSource::OwnPds(endpoint)),
            Err(AddressRefused) => ListingPlan::Skip(SkipReason::PdsAddressRefused),
        },
        (Err(_), Some(fallback)) => ListingPlan::List(ListingSource::Fallback(fallback.clone())),
        (Err(_), None) => ListingPlan::Skip(SkipReason::DidUnresolvable),
    }
}

/// The origin of records listed from `source`: author-PDS only when they were
/// fetched from the resolved PDS itself; anything read through the fallback is
/// relay, whatever URL it came from.
pub fn origin_of(source: &ListingSource, fetched_from: &str) -> RecordOrigin {
    match source {
        ListingSource::OwnPds(endpoint) => RecordOrigin::of(fetched_from, endpoint.as_str()),
        ListingSource::Fallback(_) => RecordOrigin::Relay,
    }
}

/// A listing bound to its requested repo: the repo's own records (rkey +
/// decoded record) and how many records of other repos it also returned.
#[derive(Debug, Clone, PartialEq)]
pub struct BoundRecords {
    pub own: Vec<(String, Result<ClaimRecord, String>)>,
    pub foreign: u64,
}

/// The records a listing holds for `repo_did`, each with its rkey and decoded
/// through the one shared decoder. A listing answers for one repo; anything
/// it returns from another repo is never this repo's record and is counted
/// as foreign (FR-4).
pub fn records_of(repo_did: &Did, listed: &[RepoRecord]) -> BoundRecords {
    let (own, foreign): (Vec<&RepoRecord>, Vec<&RepoRecord>) = listed
        .iter()
        .partition(|record| record.repo_did == repo_did.0);
    BoundRecords {
        own: own
            .into_iter()
            .map(|record| (record.rkey.clone(), decode_claim_record(&record.value, "")))
            .collect(),
        foreign: foreign.len() as u64,
    }
}

/// Why the pass refused a record, as reported in
/// `indexer.ingest.rejected.by_reason`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum RefusalCause {
    Unsigned,
    BadSignature,
    CidMismatch,
    SchemaUnknown,
    Provenance,
    ForeignRepo,
}

impl RefusalCause {
    /// Every cause, in reporting order.
    pub const ALL: [Self; 6] = [
        Self::Unsigned,
        Self::BadSignature,
        Self::CidMismatch,
        Self::SchemaUnknown,
        Self::Provenance,
        Self::ForeignRepo,
    ];

    /// The `by_reason` key.
    pub const fn token(self) -> &'static str {
        match self {
            Self::Unsigned => "unsigned",
            Self::BadSignature => "bad_signature",
            Self::CidMismatch => "cid_mismatch",
            Self::SchemaUnknown => "schema_unknown",
            Self::Provenance => "provenance",
            Self::ForeignRepo => "foreign_repo",
        }
    }
}

/// The reported cause of a gate refusal. A self-attested record whose content
/// does not hash to its rkey is a CID mismatch, wherever it was read from.
pub fn refusal_cause_of(reason: &RejectReason) -> RefusalCause {
    match reason {
        RejectReason::Unsigned => RefusalCause::Unsigned,
        RejectReason::BadSignature => RefusalCause::BadSignature,
        RejectReason::CidMismatch
        | RejectReason::Provenance(ProvenanceRejection::IntegrityFailure) => {
            RefusalCause::CidMismatch
        }
        RejectReason::SchemaUnknown => RefusalCause::SchemaUnknown,
        RejectReason::Provenance(_) => RefusalCause::Provenance,
    }
}

/// What one DID's fetch phase produced.
#[derive(Debug, Clone, PartialEq)]
pub enum DidFetch {
    Read {
        did: Did,
        source: ListingSource,
        listing: RepoListing,
    },
    Skipped {
        did: Did,
        skip: ClassifiedSkip,
        /// The source that failed (own PDS, or the fallback when it was
        /// used), when one was known.
        pds_url: Option<String>,
    },
}

/// How one configured DID ended the pass.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PassOutcome {
    ReadFromOwnPds,
    ReadFromFallback,
    Skipped,
}

impl DidFetch {
    /// The DID's outcome, as the pass summary counts it.
    pub const fn outcome(&self) -> PassOutcome {
        match self {
            Self::Read {
                source: ListingSource::OwnPds(_),
                ..
            } => PassOutcome::ReadFromOwnPds,
            Self::Read {
                source: ListingSource::Fallback(_),
                ..
            } => PassOutcome::ReadFromFallback,
            Self::Skipped { .. } => PassOutcome::Skipped,
        }
    }
}

/// The per-pass accounting: `own_pds + fallback + skipped == configured`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PassSummary {
    pub configured: u64,
    pub own_pds: u64,
    pub fallback: u64,
    pub skipped: u64,
}

impl PassSummary {
    fn count(self, outcome: PassOutcome) -> Self {
        let configured = self.configured + 1;
        match outcome {
            PassOutcome::ReadFromOwnPds => Self {
                configured,
                own_pds: self.own_pds + 1,
                ..self
            },
            PassOutcome::ReadFromFallback => Self {
                configured,
                fallback: self.fallback + 1,
                ..self
            },
            PassOutcome::Skipped => Self {
                configured,
                skipped: self.skipped + 1,
                ..self
            },
        }
    }
}

/// Fold the pass's per-DID outcomes into its summary.
pub fn summarize_outcomes(outcomes: impl IntoIterator<Item = PassOutcome>) -> PassSummary {
    outcomes
        .into_iter()
        .fold(PassSummary::default(), PassSummary::count)
}

/// Fold the pass's per-DID fetches into its summary.
pub fn summarize(fetches: &[DidFetch]) -> PassSummary {
    summarize_outcomes(fetches.iter().map(DidFetch::outcome))
}

/// The exit code of a pass that listed at least one DID, or had none to list.
pub const EXIT_PASS_COMPLETED: i32 = 0;
/// The exit code of a pass in which every configured DID was skipped.
pub const EXIT_TOTAL_OUTAGE: i32 = 3;

/// The exit code of a pass that ended on a local failure (fix the deployment).
pub const EXIT_LOCAL_FAILURE: i32 = 2;

/// The pass's exit code (DD-IPF-6) when no local failure ended it:
/// [`EXIT_TOTAL_OUTAGE`] exactly when at least one DID was configured and none
/// was listed; [`EXIT_PASS_COMPLETED`] otherwise.
pub const fn pass_exit_code(summary: &PassSummary) -> i32 {
    pass_exit(None, summary).code()
}

/// The local fault that ended a pass (`pass_summary.cause`, ADR-078 am.).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PassFailure {
    ListMalformed,
    ListUnreadable,
    UpsertFailed,
    PurgeFailed,
    PassPanicked,
    PassDeadlineExceeded,
    /// The Lambda pass could not get a usable starting index (D-STZ-41). Only
    /// the Lambda root produces this and the next three.
    StartingIndexUnusable,
    /// A publish lost to another version: HTTP 412 (D-STZ-41).
    PublishConflict,
    /// Any other store error on publish (D-STZ-41).
    PublishFailed,
    /// `last-pass.json` could not be written (D-STZ-41).
    PassRecordFailed,
    /// Older versions of the index object could not be deleted after a claim
    /// deletion (ADR-016 D9).
    OlderVersionsDeleteFailed,
}

impl PassFailure {
    /// The `cause` token of the pass summary.
    pub const fn token(self) -> &'static str {
        match self {
            Self::ListMalformed => "repo_dids_malformed",
            Self::ListUnreadable => "repo_dids_unreadable",
            Self::UpsertFailed => "upsert_failed",
            Self::PurgeFailed => "purge_failed",
            Self::PassPanicked => "pass_panicked",
            Self::PassDeadlineExceeded => "pass_deadline_exceeded",
            Self::StartingIndexUnusable => "starting_index_unusable",
            Self::PublishConflict => "publish_conflict",
            Self::PublishFailed => "publish_failed",
            Self::PassRecordFailed => "pass_record_failed",
            Self::OlderVersionsDeleteFailed => "older_versions_delete_failed",
        }
    }
}

/// How a pass ended, as the timer and the pass summary report it. Only a
/// failed pass carries a cause.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PassExit {
    Completed,
    TotalOutage,
    Failed(PassFailure),
}

impl PassExit {
    /// The exit code `trigger` returns and the summary records.
    pub const fn code(self) -> i32 {
        match self {
            Self::Completed => EXIT_PASS_COMPLETED,
            Self::TotalOutage => EXIT_TOTAL_OUTAGE,
            Self::Failed(_) => EXIT_LOCAL_FAILURE,
        }
    }

    /// The failure named by the summary; present exactly on exit 2.
    pub const fn cause(self) -> Option<PassFailure> {
        match self {
            Self::Failed(failure) => Some(failure),
            Self::Completed | Self::TotalOutage => None,
        }
    }
}

/// The pass's exit over its whole outcome: a local failure (2) outranks a
/// total outage (3), which outranks completion (0). A pass ends at its first
/// local failure, so it has at most one.
pub const fn pass_exit(failure: Option<PassFailure>, summary: &PassSummary) -> PassExit {
    let listed = summary.own_pds + summary.fallback;
    match failure {
        Some(failure) => PassExit::Failed(failure),
        None if summary.configured >= 1 && listed == 0 => PassExit::TotalOutage,
        None => PassExit::Completed,
    }
}

/// One step of a pass: its value, or the failure that ends the pass — still
/// carrying the step's value when it produced one (a DID whose store failed
/// was fetched, so the summary counts it).
pub type PassStep<T> = Result<T, (Option<T>, PassFailure)>;

/// What a pass's steps came to: their values in order and the failure that
/// ended them, if one did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PassProgress<T> {
    pub values: Vec<T>,
    pub failure: Option<PassFailure>,
}

/// "First failure ends the pass" (ADR-078 §2): consume `steps` until the
/// first failing one — no later step runs — and report that failure, with
/// the values before it followed by the failing step's own value.
pub fn until_first_failure<T>(steps: impl IntoIterator<Item = PassStep<T>>) -> PassProgress<T> {
    let progress = steps
        .into_iter()
        .try_fold(Vec::new(), |mut values, step| match step {
            Ok(value) => {
                values.push(value);
                Ok(values)
            }
            Err((carried, failure)) => {
                values.extend(carried);
                Err((values, failure))
            }
        });
    match progress {
        Ok(values) => PassProgress {
            values,
            failure: None,
        },
        Err((values, failure)) => PassProgress {
            values,
            failure: Some(failure),
        },
    }
}

/// The pass's exit once its deadline is taken into account (ADR-080 §8, B13):
/// a pass that ran past `deadline` failed `pass_deadline_exceeded`, whatever
/// it would otherwise have ended with; within it, `natural` stands.
///
/// Amended 2026-10-11 (fix-pass-failure-precedence): the first failure wins —
/// a pass that had already failed keeps its own failure even past the
/// deadline (its post-failure tail is not time-boxed); only a pass that
/// completed or saw a total outage becomes `pass_deadline_exceeded`.
#[must_use]
pub fn within_deadline(
    natural: PassExit,
    elapsed: std::time::Duration,
    deadline: std::time::Duration,
) -> PassExit {
    match natural {
        PassExit::Failed(_) => natural,
        PassExit::Completed | PassExit::TotalOutage if elapsed > deadline => {
            PassExit::Failed(PassFailure::PassDeadlineExceeded)
        }
        PassExit::Completed | PassExit::TotalOutage => natural,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn arb_url() -> impl Strategy<Value = String> {
        "[a-z]{1,10}\\.[a-z]{2,6}".prop_map(|host| format!("https://{host}"))
    }

    fn arb_failure() -> impl Strategy<Value = ResolutionFailure> {
        prop_oneof![
            Just(ResolutionFailure::NotFound),
            Just(ResolutionFailure::Unavailable),
            Just(ResolutionFailure::TimedOut),
        ]
    }

    #[derive(Debug, Clone, Copy)]
    enum Kind {
        Own,
        Fallback,
        Skip,
    }

    fn fetch_of(kind: Kind) -> DidFetch {
        let did = Did("did:plc:someone".to_string());
        let listing = RepoListing {
            fetched_from: "https://pds.example".to_string(),
            records: Vec::new(),
        };
        match kind {
            Kind::Own => DidFetch::Read {
                did,
                source: ListingSource::OwnPds(PdsEndpoint::new("https://pds.example")),
                listing,
            },
            Kind::Fallback => DidFetch::Read {
                did,
                source: ListingSource::Fallback(FallbackUrl::new("https://relay.example").unwrap()),
                listing,
            },
            Kind::Skip => DidFetch::Skipped {
                did,
                skip: ClassifiedSkip::planned(SkipReason::DidUnresolvable),
                pds_url: None,
            },
        }
    }

    /// A generated pass step: a value, or a failure that may carry one.
    #[derive(Debug, Clone, Copy)]
    enum StepSpec {
        Succeeds(u8),
        Fails(Option<u8>, PassFailure),
    }

    const fn step_of(spec: StepSpec) -> PassStep<u8> {
        match spec {
            StepSpec::Succeeds(value) => Ok(value),
            StepSpec::Fails(carried, failure) => Err((carried, failure)),
        }
    }

    fn arb_pass_failure() -> impl Strategy<Value = PassFailure> {
        prop_oneof![
            Just(PassFailure::ListMalformed),
            Just(PassFailure::ListUnreadable),
            Just(PassFailure::UpsertFailed),
            Just(PassFailure::PurgeFailed),
            Just(PassFailure::PassPanicked),
            Just(PassFailure::PassDeadlineExceeded),
        ]
    }

    fn arb_step() -> impl Strategy<Value = StepSpec> {
        prop_oneof![
            any::<u8>().prop_map(StepSpec::Succeeds),
            (proptest::option::of(any::<u8>()), arb_pass_failure())
                .prop_map(|(carried, failure)| StepSpec::Fails(carried, failure)),
        ]
    }

    /// Run `specs` through the combinator lazily; which steps ran, and what it
    /// returned.
    fn run_steps(specs: &[StepSpec]) -> (Vec<usize>, PassProgress<u8>) {
        let ran = std::cell::RefCell::new(Vec::new());
        let progress = until_first_failure(specs.iter().enumerate().map(|(index, spec)| {
            ran.borrow_mut().push(index);
            step_of(*spec)
        }));
        (ran.into_inner(), progress)
    }

    /// bypass: the readable twin of `a_pass_stops_at_its_first_failure_and_reports_it`
    /// — an upsert failure carrying its DID's value, then a purge failure.
    #[test]
    fn an_upsert_failure_then_a_purge_failure_reports_the_upsert_failure() {
        let (ran, progress) = run_steps(&[
            StepSpec::Fails(Some(b'a'), PassFailure::UpsertFailed),
            StepSpec::Fails(None, PassFailure::PurgeFailed),
        ]);
        assert_eq!(progress.failure, Some(PassFailure::UpsertFailed));
        assert_eq!(progress.values, vec![b'a']);
        assert_eq!(ran, vec![0]);
    }

    /// bypass: the readable twin of
    /// `past_its_deadline_only_a_pass_that_had_not_failed_becomes_deadline_exceeded`
    /// — an early upsert failure whose tail ran one nanosecond past the
    /// deadline still reports `upsert_failed` (fix-pass-failure-precedence);
    /// a completed pass that late is `pass_deadline_exceeded`.
    #[test]
    fn an_upsert_failure_past_the_deadline_still_reports_upsert_failed() {
        let deadline = std::time::Duration::from_secs(60);
        let late = deadline + std::time::Duration::from_nanos(1);
        let failed = within_deadline(PassExit::Failed(PassFailure::UpsertFailed), late, deadline);
        assert_eq!(failed, PassExit::Failed(PassFailure::UpsertFailed));
        assert_eq!(failed.code(), 2);
        assert_eq!(
            failed.cause().map(PassFailure::token),
            Some("upsert_failed")
        );
        assert_eq!(
            within_deadline(PassExit::Completed, late, deadline),
            PassExit::Failed(PassFailure::PassDeadlineExceeded)
        );
    }

    /// bypass: closed-world table — every gate refusal maps to exactly one
    /// reported cause; a self-attested integrity failure is a CID mismatch.
    #[test]
    fn every_gate_refusal_maps_to_its_reported_cause() {
        let table = [
            (RejectReason::Unsigned, RefusalCause::Unsigned),
            (RejectReason::BadSignature, RefusalCause::BadSignature),
            (RejectReason::CidMismatch, RefusalCause::CidMismatch),
            (RejectReason::SchemaUnknown, RefusalCause::SchemaUnknown),
            (
                RejectReason::Provenance(ProvenanceRejection::IntegrityFailure),
                RefusalCause::CidMismatch,
            ),
            (
                RejectReason::Provenance(ProvenanceRejection::UnverifiableProvenance),
                RefusalCause::Provenance,
            ),
            (
                RejectReason::Provenance(ProvenanceRejection::ForeignRepo),
                RefusalCause::Provenance,
            ),
            (
                RejectReason::Provenance(ProvenanceRejection::MalformedProvenance),
                RefusalCause::Provenance,
            ),
        ];
        for (reason, cause) in table {
            assert_eq!(refusal_cause_of(&reason), cause, "{reason:?}");
        }
    }

    proptest! {
        /// Universe {source, budget}: a resolved and admissible DID is listed
        /// on its own PDS under the remaining shared budget, never the
        /// fallback; any resolution failure goes to the fallback under a
        /// fresh budget iff one is configured, else it is skipped
        /// did_unresolvable.
        #[test]
        fn a_resolved_did_is_listed_on_its_own_pds(
            resolved in arb_url(), failure in arb_failure(),
            fallback in proptest::option::of(arb_url())
        ) {
            let fallback = fallback.and_then(|f| FallbackUrl::new(&f));
            let policy = TransportPolicy::HttpsPublicOnly;
            let budget_of = |plan: &ListingPlan| match plan {
                ListingPlan::List(source) => Some(source.budget()),
                ListingPlan::Skip(_) => None,
            };
            let resolved_plan = plan_listing(Ok(format!("{resolved}/")), policy, fallback.as_ref());
            prop_assert_eq!(
                &resolved_plan,
                &ListingPlan::List(ListingSource::OwnPds(PdsEndpoint::new(&resolved)))
            );
            prop_assert_eq!(budget_of(&resolved_plan), Some(ListingBudget::RemainingOfShared));
            // Every resolution failure (TimedOut included) with a fallback is
            // listed through it under a FRESH budget (fix-indexer-follow-ups D1).
            let (expected, expected_budget) = match &fallback {
                Some(f) => (
                    ListingPlan::List(ListingSource::Fallback(f.clone())),
                    Some(ListingBudget::Fresh),
                ),
                None => (ListingPlan::Skip(SkipReason::DidUnresolvable), None),
            };
            let failed_plan = plan_listing(Err(failure), policy, fallback.as_ref());
            prop_assert_eq!(&failed_plan, &expected);
            prop_assert_eq!(budget_of(&failed_plan), expected_budget);
        }

        /// Universe {configured, own_pds, fallback, skipped}: each DID moves
        /// `configured` and exactly one of the other three by one.
        #[test]
        fn the_summary_accounts_for_every_configured_did(
            kinds in proptest::collection::vec(
                prop_oneof![Just(Kind::Own), Just(Kind::Fallback), Just(Kind::Skip)], 0..20)
        ) {
            let fetches: Vec<DidFetch> = kinds.iter().copied().map(fetch_of).collect();
            let summary = summarize(&fetches);
            let count = |k: fn(&Kind) -> bool| kinds.iter().filter(|x| k(x)).count() as u64;
            prop_assert_eq!(summary, PassSummary {
                configured: kinds.len() as u64,
                own_pds: count(|k| matches!(k, Kind::Own)),
                fallback: count(|k| matches!(k, Kind::Fallback)),
                skipped: count(|k| matches!(k, Kind::Skip)),
            });
        }

        /// Universe {code, cause}: a local failure is exit 2 naming exactly
        /// that failure, whatever the DIDs did; without one the exit is the
        /// summary's own code and names no cause.
        #[test]
        fn a_local_failure_is_exit_2_and_names_itself(
            kinds in proptest::collection::vec(
                prop_oneof![Just(Kind::Own), Just(Kind::Fallback), Just(Kind::Skip)], 0..8),
            failure in proptest::option::of(prop_oneof![
                Just(PassFailure::ListMalformed), Just(PassFailure::ListUnreadable),
                Just(PassFailure::UpsertFailed), Just(PassFailure::PurgeFailed),
                Just(PassFailure::PassPanicked), Just(PassFailure::PassDeadlineExceeded),
            ]),
        ) {
            let fetches: Vec<DidFetch> = kinds.iter().copied().map(fetch_of).collect();
            let summary = summarize(&fetches);
            let exit = pass_exit(failure, &summary);
            prop_assert_eq!(exit.cause(), failure);
            match failure {
                Some(_) => prop_assert_eq!(exit.code(), EXIT_LOCAL_FAILURE),
                None => prop_assert_eq!(exit.code(), pass_exit_code(&summary)),
            }
        }

        /// Universe {code, cause}: a pass that had already failed keeps its
        /// own failure whatever the clock says; any other pass past the
        /// deadline is exit 2 `pass_deadline_exceeded`; at or within it the
        /// natural exit is unchanged (CORE-7's unit-level twin).
        ///
        /// INTENTIONAL SPEC CHANGE (fix-pass-failure-precedence, user decision
        /// 2026-10-11): this replaces
        /// `past_its_deadline_a_pass_fails_and_within_it_nothing_changes`, which
        /// expected a natural `UpsertFailed`/`PurgeFailed` past the deadline to
        /// become `PassDeadlineExceeded`. The first failure now wins.
        #[test]
        fn past_its_deadline_only_a_pass_that_had_not_failed_becomes_deadline_exceeded(
            deadline_ms in 1u64..10_000_000,
            elapsed_ms in 0u64..20_000_000,
            natural in prop_oneof![
                Just(PassExit::Completed),
                Just(PassExit::TotalOutage),
                arb_pass_failure().prop_map(PassExit::Failed),
            ],
        ) {
            let ms = std::time::Duration::from_millis;
            let exit = within_deadline(natural, ms(elapsed_ms), ms(deadline_ms));
            match natural {
                PassExit::Failed(failure) => {
                    prop_assert_eq!(exit, PassExit::Failed(failure));
                }
                PassExit::Completed | PassExit::TotalOutage if elapsed_ms > deadline_ms => {
                    prop_assert_eq!(exit, PassExit::Failed(PassFailure::PassDeadlineExceeded));
                }
                PassExit::Completed | PassExit::TotalOutage => prop_assert_eq!(exit, natural),
            }
        }

        /// Universe {steps run, failure, values}: the pass stops at its first
        /// failing step (no later step runs) and reports that failure, with
        /// the values before it plus the failing step's own value.
        #[test]
        fn a_pass_stops_at_its_first_failure_and_reports_it(
            specs in proptest::collection::vec(arb_step(), 0..16)
        ) {
            let (ran, progress) = run_steps(&specs);
            let mut expected_values = Vec::new();
            let mut first_failure = None;
            for (index, spec) in specs.iter().enumerate() {
                match *spec {
                    StepSpec::Succeeds(value) => expected_values.push(value),
                    StepSpec::Fails(carried, failure) => {
                        if let Some(value) = carried {
                            expected_values.push(value);
                        }
                        first_failure = Some((index, failure));
                        break;
                    }
                }
            }
            let steps_run = first_failure.map_or(specs.len(), |(index, _)| index + 1);
            prop_assert_eq!(ran, (0..steps_run).collect::<Vec<_>>());
            prop_assert_eq!(progress.failure, first_failure.map(|(_, failure)| failure));
            prop_assert_eq!(progress.values, expected_values);
        }

        /// Universe {steps run, failure, values}: with no failure every step
        /// runs in order and every value is returned in order.
        #[test]
        fn with_no_failure_every_step_runs_in_order(
            values in proptest::collection::vec(any::<u8>(), 0..16)
        ) {
            let specs: Vec<StepSpec> = values.iter().copied().map(StepSpec::Succeeds).collect();
            let (ran, progress) = run_steps(&specs);
            prop_assert_eq!(ran, (0..values.len()).collect::<Vec<_>>());
            prop_assert_eq!(progress.failure, None);
            prop_assert_eq!(progress.values, values);
        }

        /// Universe {own, foreign}: every record of the requested repo is
        /// kept in listing order, every other one is counted, none is lost.
        #[test]
        fn only_the_requested_repos_records_are_kept(
            repos in proptest::collection::vec(prop_oneof![Just("did:plc:a"), Just("did:plc:b")], 0..10)
        ) {
            let listed: Vec<RepoRecord> = repos.iter().enumerate().map(|(i, repo)| RepoRecord {
                repo_did: repo.to_string(),
                rkey: format!("r{i}"),
                value: serde_json::json!({}),
            }).collect();
            let bound = records_of(&Did("did:plc:a".to_string()), &listed);
            let kept: Vec<String> = bound.own.into_iter().map(|(rkey, _)| rkey).collect();
            let expected: Vec<String> = listed.iter()
                .filter(|r| r.repo_did == "did:plc:a").map(|r| r.rkey.clone()).collect();
            prop_assert_eq!(bound.foreign as usize, listed.len() - expected.len());
            prop_assert_eq!(kept, expected);
        }
    }
}
