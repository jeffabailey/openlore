//! Rate-budget arithmetic (ADR-076 §2). PURE: the caller passes the ages of
//! the recent events or the current time (the clock stays in the shell), and
//! the scan budget is state in, state out (the root holds the state).

use std::collections::{BTreeMap, BTreeSet};

use review_ports::ScanStatus;

/// Verify attempts allowed per DID per hour.
pub const VERIFY_ATTEMPTS_PER_HOUR: usize = 20;

/// One hour, in seconds.
pub const HOUR_SECS: u64 = 60 * 60;

/// An action is allowed iff fewer than `limit` actions happened inside the
/// window; actions older than the window never count.
pub fn budget_allows(recent_event_ages_secs: &[u64], limit: usize, window_secs: u64) -> bool {
    recent_event_ages_secs
        .iter()
        .filter(|age| **age < window_secs)
        .count()
        < limit
}

/// Scans allowed per DID per day.
pub const SCANS_PER_DAY: usize = 6;

/// One day, in seconds.
pub const DAY_SECS: u64 = 24 * HOUR_SECS;

/// Share posts allowed per DID per day (OD-BRA-12).
pub const SHARES_PER_DAY: usize = 5;

/// Spend one share post for a DID that posted at `posted_at` (Unix seconds)
/// before, at `now`: the posts still inside the day, plus `now` when the
/// budget allows it (`None` when it does not).
pub fn spend_share(posted_at: &[u64], now: u64) -> Option<Vec<u64>> {
    let recent: Vec<u64> = posted_at
        .iter()
        .copied()
        .filter(|at| now.saturating_sub(*at) < DAY_SECS)
        .collect();
    let ages: Vec<u64> = recent.iter().map(|at| now.saturating_sub(*at)).collect();
    budget_allows(&ages, SHARES_PER_DAY, DAY_SECS).then(|| [recent, vec![now]].concat())
}

/// Scans that may run at once, across everyone, unless the operator sets
/// another limit (the review app's `OPENLORE_REVIEW_SCAN_CONCURRENCY`).
pub const DEFAULT_CONCURRENT_SCANS: usize = 2;

/// How long a scan that stopped with `status` waits before resuming on its
/// own, in seconds, or `None` when only its owner resumes it: a scan paused
/// for GitHub's budget waits for `resume_after` (at once when that has
/// passed), and one the app's restart interrupted resumes at once. A scan a
/// GitHub fault interrupted waits for its owner, so a lasting fault cannot
/// spend her day's scans.
pub fn auto_resume_wait(
    status: ScanStatus,
    resume_after: Option<i64>,
    now: i64,
    interrupted_by_restart: bool,
) -> Option<u64> {
    match status {
        ScanStatus::RateLimited => {
            Some(resume_after.map_or(0, |at| u64::try_from(at.saturating_sub(now)).unwrap_or(0)))
        }
        ScanStatus::Interrupted if interrupted_by_restart => Some(0),
        _ => None,
    }
}

/// Below this many remaining GitHub requests a scan pauses before its next repo.
pub const GITHUB_REMAINING_FLOOR: u64 = 300;

/// Public repo-page scans admitted in one hour, app-wide (ADR-014 D5): at
/// most 1,400 of the server token's 5,000 requests an hour, so a visitor —
/// or a crawler — can never take the budget signed-in scans run on. It is
/// separate from [`APP_PAGE_READS_PER_HOUR`], so public views cannot block
/// "Choose repos" either.
pub const PUBLIC_REPO_SCANS_PER_HOUR: usize = 100;

/// Whether GitHub's last answer said our requests are used up and that has
/// not reset: a request now would be refused. The public page names this as
/// GitHub not answering, never as "busy" (ADR-014 D6). PURE.
pub fn github_is_exhausted(budget: Option<(u64, i64)>, now: i64) -> bool {
    budget.is_some_and(|(remaining, reset_at)| remaining == 0 && now < reset_at)
}

/// Whether one more PUBLIC repo-page scan may start (ADR-014 D5), given the
/// ages (seconds) of the public scans already admitted this hour and the
/// rate budget GitHub reported on its last answer (`remaining`, `reset_at`
/// in Unix seconds; `None` = not yet observed, so nothing is known against
/// it).
///
/// Two conditions, both of which time removes — a refused page makes no
/// GitHub request, so a "busy" that nothing could clear would be permanent:
/// the hour's admitted scans stay under [`PUBLIC_REPO_SCANS_PER_HOUR`], and
/// GitHub's reported budget is at or above [`GITHUB_REMAINING_FLOOR`] or has
/// since reset (`now >= reset_at`). The floor leaves the last of the budget
/// to signed-in scans. PURE.
pub fn public_scan_allowed(recent_ages_secs: &[u64], budget: Option<(u64, i64)>, now: i64) -> bool {
    github_budget_allows(budget, now)
        && budget_allows(recent_ages_secs, PUBLIC_REPO_SCANS_PER_HOUR, HOUR_SECS)
}

/// Who is scanning now, and when each DID started its recent scans.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ScanBudget {
    running: BTreeSet<String>,
    started: BTreeMap<String, Vec<u64>>,
}

/// Whether a scan may start.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScanAdmission {
    Admitted,
    /// This DID already has a scan running (1 at a time per DID).
    AlreadyScanning,
    /// This DID started its daily allowance of scans in the last day.
    DailyLimitReached,
    /// The app is already running its maximum of concurrent scans.
    AppBusy,
}

/// Admit (or refuse) a scan by `owner_did` at `now` (Unix seconds), with at
/// most `max_running` scans running at once across everyone.
pub fn admit_scan(
    budget: ScanBudget,
    owner_did: &str,
    now: u64,
    max_running: usize,
) -> (ScanBudget, ScanAdmission) {
    let ScanBudget {
        mut running,
        mut started,
    } = budget;
    let recent: Vec<u64> = started
        .remove(owner_did)
        .unwrap_or_default()
        .into_iter()
        .filter(|at| now.saturating_sub(*at) < DAY_SECS)
        .collect();
    let ages: Vec<u64> = recent.iter().map(|at| now.saturating_sub(*at)).collect();
    let admission = if running.contains(owner_did) {
        ScanAdmission::AlreadyScanning
    } else if !budget_allows(&ages, SCANS_PER_DAY, DAY_SECS) {
        ScanAdmission::DailyLimitReached
    } else if running.len() >= max_running {
        ScanAdmission::AppBusy
    } else {
        ScanAdmission::Admitted
    };
    let recent = match admission {
        ScanAdmission::Admitted => {
            running.insert(owner_did.to_string());
            [recent, vec![now]].concat()
        }
        _ => recent,
    };
    if !recent.is_empty() {
        started.insert(owner_did.to_string(), recent);
    }
    (ScanBudget { running, started }, admission)
}

/// The scan by `owner_did` ended (however it ended).
pub fn release_scan(budget: ScanBudget, owner_did: &str) -> ScanBudget {
    let ScanBudget {
        mut running,
        started,
    } = budget;
    running.remove(owner_did);
    ScanBudget { running, started }
}

/// Whether GitHub's reported budget leaves room for one more request, at
/// Unix second `now`: the budget GitHub named on its last answer
/// (`remaining`, `reset_at`; `None` = not yet observed, so nothing is known
/// against it) is at or above [`GITHUB_REMAINING_FLOOR`], or the hour it
/// was reported for has since reset (`now >= reset_at`).
///
/// The reset is half the rule, not a detail of it: a scan reading only
/// imports asks GitHub nothing before its first repo, so it never learns a
/// newer number. Read without the reset, one exhausted hour would pause
/// every later run of that scan for ever — the very wedge that leaves a
/// picked-up run pausing again at the repo it was going to read. The same
/// condition decides a public page's scan ([`public_scan_allowed`]). PURE.
pub fn github_budget_allows(budget: Option<(u64, i64)>, now: i64) -> bool {
    budget
        .is_none_or(|(remaining, reset_at)| remaining >= GITHUB_REMAINING_FLOOR || now >= reset_at)
}

/// GitHub requests one DID's page actions (opening "Choose repos", Save,
/// "Add repo", Verify, a publish's owner and bio reads) may make per hour
/// (review R3); each HTTP request counts, a listing page included (re-review
/// N2).
pub const PAGE_READS_PER_HOUR: usize = 200;

/// GitHub requests every DID's page actions together may make per hour
/// (re-review N2): a fifth of the server token's 5000, so page actions can
/// never take the budget scans run on, however many people use the app.
pub const APP_PAGE_READS_PER_HOUR: usize = 1_000;

/// Whether a page action may make its GitHub requests now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageReadAdmission {
    Admitted,
    /// This DID's page actions made their hour's allowance of requests.
    OwnerAllowanceSpent,
    /// Everyone's page actions together made the app's hourly share.
    AppAllowanceSpent,
}

/// The requests among `recent_ages_secs` made inside the last hour.
fn spent_in_hour(recent_ages_secs: &[u64]) -> usize {
    recent_ages_secs
        .iter()
        .filter(|age| **age < HOUR_SECS)
        .count()
}

/// Admit a page action of one DID that asks GitHub for `wanted` requests,
/// given the ages (seconds) of that DID's recent page requests: admitted
/// while her requests inside the hour, `wanted` included, stay within
/// [`PAGE_READS_PER_HOUR`].
pub fn admit_page_reads(recent_ages_secs: &[u64], wanted: usize) -> PageReadAdmission {
    if spent_in_hour(recent_ages_secs) + wanted <= PAGE_READS_PER_HOUR {
        PageReadAdmission::Admitted
    } else {
        PageReadAdmission::OwnerAllowanceSpent
    }
}

/// Admit a page action asking GitHub for `wanted` requests against both
/// allowances: the DID's own ([`admit_page_reads`]) and the app's share
/// across every DID ([`APP_PAGE_READS_PER_HOUR`]), given the ages (seconds)
/// of the DID's and of all recent page requests. GitHub's reported remaining
/// budget is not judged: scans pause at [`GITHUB_REMAINING_FLOOR`], and the
/// app's share caps what pages spend, so a page still works while a scan
/// waits at the floor; GitHub's own refusal of a page is relayed as it
/// answers.
pub fn admit_page_requests(
    owner_ages_secs: &[u64],
    app_ages_secs: &[u64],
    wanted: usize,
) -> PageReadAdmission {
    match admit_page_reads(owner_ages_secs, wanted) {
        PageReadAdmission::Admitted
            if spent_in_hour(app_ages_secs) + wanted > APP_PAGE_READS_PER_HOUR =>
        {
            PageReadAdmission::AppAllowanceSpent
        }
        admission => admission,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    /// One step of a day of scanning: someone starts, or someone finishes.
    #[derive(Debug, Clone)]
    enum Step {
        Start { did: usize, after_secs: u64 },
        Finish { did: usize },
    }

    fn step() -> impl Strategy<Value = Step> {
        prop_oneof![
            (0usize..4, 0u64..20_000).prop_map(|(did, after_secs)| Step::Start { did, after_secs }),
            (0usize..4).prop_map(|did| Step::Finish { did }),
        ]
    }

    const DIDS: [&str; 4] = [
        "did:plc:priya",
        "did:plc:dmitri",
        "did:plc:aisha",
        "did:plc:sam",
    ];

    /// A reference model of the scan budget written from the rules with
    /// literal values (6 scans per DID per 86 400 s; `limit` at once), not
    /// from the production code.
    #[derive(Default)]
    struct ReferenceBudget {
        running: BTreeSet<usize>,
        admitted_at: Vec<(usize, u64)>,
    }

    impl ReferenceBudget {
        fn start(&mut self, did: usize, now: u64, limit: usize) -> ScanAdmission {
            let in_last_day = self
                .admitted_at
                .iter()
                .filter(|(d, at)| *d == did && now - at < 86_400)
                .count();
            let admission = if self.running.contains(&did) {
                ScanAdmission::AlreadyScanning
            } else if in_last_day >= 6 {
                ScanAdmission::DailyLimitReached
            } else if self.running.len() >= limit {
                ScanAdmission::AppBusy
            } else {
                ScanAdmission::Admitted
            };
            if admission == ScanAdmission::Admitted {
                self.running.insert(did);
                self.admitted_at.push((did, now));
            }
            admission
        }

        fn finish(&mut self, did: usize) {
            self.running.remove(&did);
        }
    }

    /// bypass: literal oracle table; a generator would have to mirror the
    /// code under test. Paused waits for its reset (at once once past),
    /// restart-interrupted resumes at once, everything else waits for its
    /// owner.
    #[test]
    fn a_scan_resumes_on_its_own_only_when_paused_or_restarted() {
        let now = 1_000;
        for (status, resume_after, restarted, wait) in [
            (ScanStatus::RateLimited, Some(1_090), false, Some(90)),
            (ScanStatus::RateLimited, Some(1_000), false, Some(0)),
            (ScanStatus::RateLimited, Some(400), false, Some(0)),
            (ScanStatus::RateLimited, None, true, Some(0)),
            (ScanStatus::Interrupted, None, true, Some(0)),
            (ScanStatus::Interrupted, None, false, None),
            (ScanStatus::Completed, None, true, None),
            (ScanStatus::Running, None, true, None),
            (ScanStatus::OwnershipFailed, Some(1_090), true, None),
        ] {
            assert_eq!(
                auto_resume_wait(status, resume_after, now, restarted),
                wait,
                "{status:?} {resume_after:?} restarted={restarted}"
            );
        }
    }

    /// A post exactly one day old no longer counts, and is dropped.
    #[test]
    fn a_share_exactly_a_day_old_has_expired() {
        let now = 1_000_000;
        let posted = [now - 86_400, now - 1, now - 2, now - 3, now - 4];
        assert_eq!(
            spend_share(&posted, now),
            Some(vec![now - 1, now - 2, now - 3, now - 4, now])
        );
    }

    /// Mutation pin (re-review re-run): a page request exactly an hour old
    /// no longer counts against the DID's allowance or the app's.
    #[test]
    fn a_page_request_exactly_an_hour_old_has_expired() {
        let owner_full = vec![HOUR_SECS; PAGE_READS_PER_HOUR];
        let app_full = vec![HOUR_SECS; APP_PAGE_READS_PER_HOUR];
        assert_eq!(
            admit_page_requests(&owner_full, &app_full, 1),
            PageReadAdmission::Admitted
        );
    }

    proptest! {
        /// Universe: when a DID posted before, and now. A share is spent iff
        /// fewer than 5 of those posts are under 86 400 s old; the spent list
        /// keeps exactly those posts and adds now (literal model).
        #[test]
        fn a_share_is_spent_only_within_five_a_day(
            ages in prop::collection::vec(0u64..200_000, 0..9),
            now in 200_000u64..400_000,
        ) {
            let posted: Vec<u64> = ages.iter().map(|age| now - age).collect();
            let within: Vec<u64> = posted.iter().copied().filter(|at| now - at < 86_400).collect();
            let spent = spend_share(&posted, now);
            if within.len() < 5 {
                prop_assert_eq!(spent, Some([within, vec![now]].concat()));
            } else {
                prop_assert_eq!(spent, None);
            }
        }
    }

    proptest! {
        /// Universe: every limit L in 1..=4 x any interleaving of starts and
        /// finishes by four DIDs. State delta per step: the running set grows
        /// by exactly one on an admission, shrinks by one on a finish of a
        /// running scan, and is otherwise unchanged; it never exceeds L; a
        /// start is AppBusy exactly when L scans run and the DID is neither
        /// scanning nor over its daily allowance.
        #[test]
        fn running_scans_never_exceed_the_configured_concurrency(
            limit in 1usize..=4,
            steps in prop::collection::vec(step(), 0..60),
        ) {
            let mut budget = ScanBudget::default();
            let mut now = 1_000_000u64;
            let mut running: BTreeSet<usize> = BTreeSet::new();
            let mut admitted_at: Vec<(usize, u64)> = Vec::new();
            for step in steps {
                let before = running.len();
                match step {
                    Step::Start { did, after_secs } => {
                        now += after_secs;
                        let in_last_day = admitted_at
                            .iter()
                            .filter(|(d, at)| *d == did && now - at < 86_400)
                            .count();
                        let otherwise_admissible = !running.contains(&did) && in_last_day < 6;
                        let (next, admission) = admit_scan(budget, DIDS[did], now, limit);
                        budget = next;
                        prop_assert_eq!(
                            admission == ScanAdmission::AppBusy,
                            otherwise_admissible && before == limit
                        );
                        if admission == ScanAdmission::Admitted {
                            running.insert(did);
                            admitted_at.push((did, now));
                            prop_assert_eq!(running.len(), before + 1);
                        } else {
                            prop_assert_eq!(running.len(), before);
                        }
                    }
                    Step::Finish { did } => {
                        budget = release_scan(budget, DIDS[did]);
                        let was_running = running.remove(&did);
                        prop_assert_eq!(running.len(), before - usize::from(was_running));
                    }
                }
                prop_assert!(running.len() <= limit);
            }
        }

        /// Universe: any interleaving of starts and finishes by four DIDs.
        /// With a limit of 2, every admission equals the literal-2 reference
        /// model's, step for step (today's behaviour, unchanged).
        #[test]
        fn a_limit_of_two_admits_exactly_as_before(
            steps in prop::collection::vec(step(), 0..80),
        ) {
            let mut budget = ScanBudget::default();
            let mut reference = ReferenceBudget::default();
            let mut now = 1_000_000u64;
            for step in steps {
                match step {
                    Step::Start { did, after_secs } => {
                        now += after_secs;
                        let (next, admission) = admit_scan(budget, DIDS[did], now, 2);
                        budget = next;
                        prop_assert_eq!(admission, reference.start(did, now, 2));
                    }
                    Step::Finish { did } => {
                        budget = release_scan(budget, DIDS[did]);
                        reference.finish(did);
                    }
                }
            }
        }

        /// Universe: any interleaving of starts and finishes by four DIDs.
        /// At most 2 scans run at once, at most 1 per DID, and no DID is
        /// admitted more than 6 times within any one day.
        #[test]
        fn scans_never_exceed_the_concurrency_or_the_daily_allowance(
            steps in prop::collection::vec(step(), 0..60),
        ) {
            let mut budget = ScanBudget::default();
            let mut now = 1_000_000u64;
            let mut running: BTreeSet<usize> = BTreeSet::new();
            let mut admitted: Vec<(usize, u64)> = Vec::new();
            for step in steps {
                match step {
                    Step::Start { did, after_secs } => {
                        now += after_secs;
                        let (next, admission) = admit_scan(budget, DIDS[did], now, 2);
                        budget = next;
                        if admission == ScanAdmission::Admitted {
                            prop_assert!(running.insert(did), "one scan per DID at a time");
                            admitted.push((did, now));
                        }
                    }
                    Step::Finish { did } => {
                        budget = release_scan(budget, DIDS[did]);
                        running.remove(&did);
                    }
                }
                prop_assert!(running.len() <= 2);
                for (did, at) in &admitted {
                    let in_day = admitted.iter()
                        .filter(|(d, t)| d == did && *t >= *at && *t - *at < DAY_SECS)
                        .count();
                    prop_assert!(in_day <= SCANS_PER_DAY);
                }
            }
        }

        /// Universe: n back-to-back finished scans by one DID within a day.
        /// Exactly the first 6 are admitted; the 7th onward is refused for
        /// the day, and a day later one is admitted again.
        #[test]
        fn the_seventh_scan_in_a_day_is_refused_until_a_day_has_passed(n in 0usize..12, gap in 1u64..600) {
            let mut budget = ScanBudget::default();
            let start = 5_000_000u64;
            let mut admissions = Vec::new();
            for i in 0..n {
                let (next, admission) = admit_scan(budget, DIDS[0], start + i as u64 * gap, 2);
                budget = release_scan(next, DIDS[0]);
                admissions.push(admission);
            }
            let admitted = admissions.iter().filter(|a| **a == ScanAdmission::Admitted).count();
            prop_assert_eq!(admitted, n.min(SCANS_PER_DAY));
            prop_assert!(admissions.iter().skip(SCANS_PER_DAY).all(|a| *a == ScanAdmission::DailyLimitReached));
            let (_, tomorrow) = admit_scan(budget, DIDS[0], start + DAY_SECS + n as u64 * gap, 2);
            prop_assert_eq!(tomorrow, ScanAdmission::Admitted);
        }

        /// Universe: every remaining count, every reset either side of now.
        /// A scan reads on iff GitHub has at least the floor left, or the
        /// hour that number was reported for has reset (or it has not
        /// reported at all).
        #[test]
        fn a_scan_reads_on_at_or_above_the_github_floor_or_once_the_hour_reset(
            remaining in proptest::option::of(0u64..1_000),
            reset_offset in -3_600i64..3_600,
            now in 1_000_000i64..2_000_000,
        ) {
            let budget = remaining.map(|remaining| (remaining, now + reset_offset));
            prop_assert_eq!(
                github_budget_allows(budget, now),
                remaining.is_none_or(|r| r >= GITHUB_REMAINING_FLOOR || reset_offset <= 0)
            );
            // Both sides of each boundary, the reset one included: the
            // spent hour holds a scan back only until it is over.
            prop_assert!(!github_budget_allows(Some((GITHUB_REMAINING_FLOOR - 1, now + 1)), now));
            prop_assert!(github_budget_allows(Some((GITHUB_REMAINING_FLOOR, now + 1)), now));
            prop_assert!(github_budget_allows(Some((0, now)), now));
            prop_assert!(!github_budget_allows(Some((0, now + 1)), now));
            prop_assert!(github_budget_allows(None, now));
        }

        /// Review R3. Universe: (recent page-request ages, wanted). A page
        /// action is admitted exactly when the DID's requests in the last
        /// hour plus `wanted` stay within 200; requests an hour old or older
        /// never count.
        #[test]
        fn a_page_action_reads_github_only_within_the_owners_hourly_allowance(
            ages in prop::collection::vec(0u64..(3 * HOUR_SECS), 0..260),
            wanted in 0usize..6,
        ) {
            let in_hour = ages.iter().filter(|a| **a < 3_600).count();
            let expected = if in_hour + wanted <= 200 {
                PageReadAdmission::Admitted
            } else {
                PageReadAdmission::OwnerAllowanceSpent
            };
            prop_assert_eq!(admit_page_reads(&ages, wanted), expected);
            let with_old = [ages.clone(), vec![3_600]].concat();
            prop_assert_eq!(admit_page_reads(&with_old, wanted), expected);
        }

        /// Re-review N2. Universe: (the DID's recent page-request ages, the
        /// app's, wanted). Admitted exactly when the DID's hour plus
        /// `wanted` stays within 200 AND the app's hour plus `wanted` within
        /// 1000; the DID's own allowance is named first.
        #[test]
        fn a_page_action_reads_github_only_within_the_owners_and_the_apps_hourly_allowance(
            owner in prop::collection::vec(0u64..(2 * HOUR_SECS), 0..260),
            others in prop::collection::vec(0u64..(2 * HOUR_SECS), 0..1_300),
            wanted in 0usize..10,
        ) {
            let app = [owner.clone(), others].concat();
            let in_hour = |ages: &[u64]| ages.iter().filter(|a| **a < 3_600).count();
            let expected = if in_hour(&owner) + wanted > 200 {
                PageReadAdmission::OwnerAllowanceSpent
            } else if in_hour(&app) + wanted > 1_000 {
                PageReadAdmission::AppAllowanceSpent
            } else {
                PageReadAdmission::Admitted
            };
            prop_assert_eq!(admit_page_requests(&owner, &app, wanted), expected);
            let app_with_old = [app.clone(), vec![HOUR_SECS; 50]].concat();
            prop_assert_eq!(admit_page_requests(&owner, &app_with_old, wanted), expected);
        }

        /// ADR-014 D5 (`publicShareIsBounded`, `floorProtectsScans`).
        /// Universe: 0-300 public scan ages up to three hours, budgets
        /// 0-5,000 with resets on both sides of `now`. A public scan starts
        /// exactly when the scans inside the hour are under 100 AND GitHub
        /// has at least the floor left or that reading has since reset; a
        /// scan older than an hour never counts.
        #[test]
        fn a_public_scan_starts_only_within_its_hourly_share_and_above_the_floor(
            ages in prop::collection::vec(0u64..(3 * HOUR_SECS), 0..300),
            remaining in proptest::option::of(0u64..=5_000),
            reset_offset in -3_600i64..3_600,
            now in 1_000_000i64..2_000_000,
        ) {
            let budget = remaining.map(|remaining| (remaining, now + reset_offset));
            let in_hour = ages.iter().filter(|age| **age < HOUR_SECS).count();
            let budget_left = match budget {
                None => true,
                Some((remaining, reset_at)) => remaining >= 300 || now >= reset_at,
            };
            prop_assert_eq!(
                public_scan_allowed(&ages, budget, now),
                budget_left && in_hour < 100
            );
            let with_stale = [ages.clone(), vec![HOUR_SECS, 2 * HOUR_SECS]].concat();
            prop_assert_eq!(
                public_scan_allowed(&with_stale, budget, now),
                public_scan_allowed(&ages, budget, now)
            );
        }

        /// ADR-014 D6. Universe: any reading, on both sides of its reset.
        /// GitHub is exhausted only at zero left and before the reset, and
        /// then no public scan may start.
        #[test]
        fn github_is_exhausted_only_at_zero_and_before_its_reset(
            remaining in prop_oneof![Just(0u64), 0u64..=5_000],
            reset_offset in -3i64..=3,
            now in 1_000_000i64..2_000_000,
        ) {
            let budget = Some((remaining, now + reset_offset));
            let exhausted = github_is_exhausted(budget, now);
            prop_assert_eq!(exhausted, remaining == 0 && reset_offset > 0);
            prop_assert!(!(exhausted && public_scan_allowed(&[], budget, now)));
            prop_assert!(!github_is_exhausted(None, now));
        }

        /// ADR-014 D5 (`busyHasACauseThatPasses`). Universe: a budget one
        /// under the floor, resetting at any moment around `now`. It holds
        /// scans back only before its reset: once `now` reaches `reset_at`
        /// the same low reading blocks nobody, so every "busy" has a cause
        /// time removes.
        #[test]
        fn a_low_reading_stops_mattering_once_its_reset_has_passed(
            now in 1_000_000i64..2_000_000,
            ahead in 1i64..3_600,
            behind in 0i64..3_600,
        ) {
            let low = GITHUB_REMAINING_FLOOR - 1;
            prop_assert!(!public_scan_allowed(&[], Some((low, now + ahead)), now));
            prop_assert!(public_scan_allowed(&[], Some((low, now - behind)), now));
            prop_assert!(public_scan_allowed(&[], Some((GITHUB_REMAINING_FLOOR, now + ahead)), now));
            // The hour's share still binds, whatever GitHub has left.
            let spent = vec![0u64; PUBLIC_REPO_SCANS_PER_HOUR];
            prop_assert!(!public_scan_allowed(&spent, Some((5_000, now + ahead)), now));
            prop_assert!(!public_scan_allowed(&spent, None, now));
        }

        /// Universe: (event ages, limit, window). Allowed exactly while the
        /// events inside the window number fewer than the limit; adding an
        /// event outside the window never changes the answer.
        #[test]
        fn a_budget_allows_exactly_while_under_its_limit_within_the_window(
            ages in prop::collection::vec(0u64..200_000, 0..15),
            limit in 1usize..10, window in 1u64..100_000, stale in 0u64..100_000,
        ) {
            let inside = ages.iter().filter(|a| **a < window).count();
            prop_assert_eq!(budget_allows(&ages, limit, window), inside < limit);
            let with_stale = [ages.clone(), vec![window + stale]].concat();
            prop_assert_eq!(budget_allows(&with_stale, limit, window), budget_allows(&ages, limit, window));
        }
    }
}
