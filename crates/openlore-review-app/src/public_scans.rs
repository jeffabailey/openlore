//! The public repo page's cache and hourly allowance (ADR-014 D5): the
//! state the composition root holds, so the pure core can decide.
//!
//! In memory, like the scan limiter: a restart clears the cache and the
//! hour's allowance, and the 300-request floor still holds. The whole
//! admission — is a fresh scan held, may another scan start, and spending
//! its share — happens under ONE lock, so two views arriving together
//! cannot both be admitted past the allowance. No GitHub request is made
//! while the lock is held: `admit` is not `async` and nothing awaits inside
//! it.

use std::sync::{Mutex, PoisonError};

use review_domain::budget::{github_is_exhausted, public_scan_allowed, HOUR_SECS};
use review_domain::repo_page::{CompleteScan, RepoCard, ScanCache, ScanRefusal};

use crate::limiter::unix_now;

/// What one public view of a repo may do.
pub(crate) enum ScanAdmission {
    /// A fresh scan of this repo is held: show it and ask GitHub nothing.
    /// A cached view is free — it spends no allowance.
    Cached(Box<RepoCard>),
    /// This view may scan; its share of the hour is already spent, however
    /// the scan ends (ADR-014 D5).
    Admitted,
    /// No public scan may start now, and why: the hour's allowance or the
    /// floor (busy), or GitHub refusing us until its reset.
    Refused(ScanRefusal),
}

/// The public scans held in memory and when each was admitted.
#[derive(Default)]
pub(crate) struct PublicRepoScans(Mutex<PublicScanState>);

#[derive(Default)]
struct PublicScanState {
    cache: ScanCache,
    /// Unix seconds at which each public scan of the last hour started.
    admitted: Vec<u64>,
}

impl PublicRepoScans {
    /// Decide one public view of the repo at `key`, given the rate budget
    /// GitHub reported on its last answer. An admitted view's share is
    /// spent here, before any request is made, so a view that ends in "not
    /// found" or a failure still counts.
    pub(crate) fn admit(&self, key: &str, budget: Option<(u64, i64)>) -> ScanAdmission {
        let mut state = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let now = unix_now();
        if let Some(card) = state.cache.fresh(key, now) {
            return ScanAdmission::Cached(Box::new(card.clone()));
        }
        state
            .admitted
            .retain(|at| now.saturating_sub(*at) < HOUR_SECS);
        let ages: Vec<u64> = state
            .admitted
            .iter()
            .map(|at| now.saturating_sub(*at))
            .collect();
        let unix = i64::try_from(now).unwrap_or_default();
        if github_is_exhausted(budget, unix) {
            return ScanAdmission::Refused(ScanRefusal::GithubUnreachable);
        }
        if !public_scan_allowed(&ages, budget, unix) {
            return ScanAdmission::Refused(ScanRefusal::Busy);
        }
        state.admitted.push(now);
        ScanAdmission::Admitted
    }

    /// Hold a finished scan for `key`. Only a [`CompleteScan`] can be
    /// passed, so a temporary failure or a "not found" answer is never
    /// cached (ADR-014 D5).
    ///
    /// `held_for` is how long this scan may be shown: a scan that could not
    /// read the file contents is held for less time than a complete one
    /// (ADR-015 D3).
    pub(crate) fn store(&self, key: String, scan: CompleteScan, held_for: u64) {
        let mut state = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let now = unix_now();
        state.cache = std::mem::take(&mut state.cache).stored(key, scan, now, held_for);
    }
}

impl PublicRepoScans {
    /// Drop the held scan of `key` (ADR-016 D3): the gate says the repo is
    /// not public, so the card may not be shown again.
    pub(crate) fn forget(&self, key: &str) {
        let mut state = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        state.cache = std::mem::take(&mut state.cache).without(key);
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use review_domain::budget::{GITHUB_REMAINING_FLOOR, PUBLIC_REPO_SCANS_PER_HOUR};
    use review_domain::repo_page::{repo_card, scan_key, Contributors, Inferred};

    use super::*;

    pub(crate) fn card(full_name: &str) -> RepoCard {
        repo_card(
            &ports::RepoProfile {
                facts: ports::RepoFacts {
                    repo_id: 1,
                    full_name: full_name.to_string(),
                    owner_id: 2,
                    owner_login: full_name.split('/').next().unwrap_or_default().to_string(),
                    owner_kind: ports::RepoOwnerKind::User,
                    fork: false,
                    archived: false,
                },
                description: None,
                homepage: None,
                language: None,
                topics: Vec::new(),
                license: None,
                stars: 0,
                forks: 0,
                pushed_at: None,
                owner_avatar_url: None,
            },
            Inferred::Scanned(Vec::new()),
            None,
            Contributors::Listed(Vec::new()),
        )
    }

    fn admitted(scans: &PublicRepoScans, key: &str) -> bool {
        matches!(scans.admit(key, None), ScanAdmission::Admitted)
    }

    /// ADR-014 D5: the hour's scans stop at the allowance, a held scan is
    /// served without spending any of it, and nothing is held for a repo
    /// nobody scanned.
    #[test]
    fn a_held_scan_is_free_and_the_hours_scans_stop_at_the_allowance() {
        let scans = PublicRepoScans::default();
        let key = scan_key("priyaraman", "tidepool");
        assert!(admitted(&scans, &key));
        scans.store(
            key.clone(),
            CompleteScan::of(card("priyaraman/tidepool")).expect("a finished scan"),
            review_domain::repo_page::PUBLIC_SCAN_LIFETIME_SECS,
        );
        // Every later view of that repo is served from the cache, whatever
        // letter case it was asked for, and spends nothing.
        for _ in 0..200 {
            assert!(matches!(
                scans.admit(&scan_key("PriyaRaman", "TidePool"), None),
                ScanAdmission::Cached(_)
            ));
        }
        for n in 1..PUBLIC_REPO_SCANS_PER_HOUR {
            assert!(admitted(&scans, &format!("priyaraman/missing-{n}")), "{n}");
        }
        assert!(matches!(
            scans.admit(&scan_key("dvolkov", "ferrite"), None),
            ScanAdmission::Refused(ScanRefusal::Busy)
        ));
        assert!(matches!(scans.admit(&key, None), ScanAdmission::Cached(_)));
    }

    /// ADR-014 D5: a reading under the floor holds scans back only until
    /// its reset has passed.
    #[test]
    fn a_low_github_budget_holds_scans_back_until_its_reset() {
        let scans = PublicRepoScans::default();
        let now = i64::try_from(unix_now()).expect("a unix clock");
        let low = Some((GITHUB_REMAINING_FLOOR - 1, now + 3_600));
        assert!(matches!(
            scans.admit("dvolkov/ferrite", low),
            ScanAdmission::Refused(ScanRefusal::Busy)
        ));
        // Nothing left at all is GitHub refusing us, not us being busy.
        assert!(matches!(
            scans.admit("dvolkov/ferrite", Some((0, now + 3_600))),
            ScanAdmission::Refused(ScanRefusal::GithubUnreachable)
        ));
        let reset = Some((GITHUB_REMAINING_FLOOR - 1, now - 1));
        assert!(matches!(
            scans.admit("dvolkov/ferrite", reset),
            ScanAdmission::Admitted
        ));
    }
}
