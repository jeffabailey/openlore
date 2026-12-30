//! Reconcile (BR-1 / BR-2, ADR-015 D4): combine the keys the owner already
//! holds with the suggestions a scan just derived. Only keys never seen
//! before (in any state) become new pending suggestions; already-published
//! and declined keys are counted, never re-offered.
//!
//! A scan that read a repo WHOLE also decides what leaves the queue: a
//! waiting suggestion about that repo which no rule supports any more was
//! made by evidence that is gone. Published, retracted and declined keys are
//! never touched — a published claim is its author's signed record — and any
//! read short of whole withdraws nothing, because a file the read did not
//! see may still be there (ADR-015 D3/D4).

use std::collections::{BTreeMap, BTreeSet};

use review_ports::{ScanCounts, Suggestion, SuggestionKey, SuggestionState};

/// What a scan adds, what it found already settled, and what it takes back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reconciled {
    /// New pending suggestions, one per never-seen key.
    pub new: Vec<Suggestion>,
    /// Derived keys already published (or published then retracted).
    pub already_published: usize,
    /// Derived keys the owner declined; they stay hidden.
    pub declined_hidden: usize,
    /// Waiting keys of the repo just read whole that no rule supports any
    /// more (ADR-015 D4), in a stable order. EMPTY for every read short of
    /// whole. The store is what actually removes them, and how many it
    /// removed is what the summary counts.
    pub withdrawn: Vec<SuggestionKey>,
}

impl Reconciled {
    /// This reconcile's contribution to its scan's summary (DWD-11). The
    /// withdrawn count is left at zero: only the store knows how many rows
    /// were still waiting when it removed them (ADR-015 D4).
    pub fn counts(&self) -> ScanCounts {
        ScanCounts {
            new: self.new.len(),
            already_published: self.already_published,
            declined_hidden: self.declined_hidden,
            withdrawn: 0,
        }
    }
}

/// What this scan's read of one repo allows it to withdraw (ADR-015 D3/D4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Withdrawal {
    /// The harvest read the repo WHOLE: a waiting key of `subject` that the
    /// scan did not derive rests on evidence that is gone, and is withdrawn.
    AfterCompleteScan { subject: String },
    /// Every other coverage, and every failed read: a file that was not
    /// listed may still be there, so nothing is withdrawn.
    Nothing,
}

impl Withdrawal {
    /// The keys of `subject` waiting in `existing` that `derived_keys` does
    /// not name. PURE: a set difference, scoped to one repo and to the
    /// `Pending` state.
    fn of(
        &self,
        existing: &BTreeMap<SuggestionKey, SuggestionState>,
        derived_keys: &BTreeSet<&SuggestionKey>,
    ) -> Vec<SuggestionKey> {
        let Self::AfterCompleteScan { subject } = self else {
            return Vec::new();
        };
        existing
            .iter()
            .filter(|(key, state)| {
                **state == SuggestionState::Pending
                    && &key.subject == subject
                    && !derived_keys.contains(key)
            })
            .map(|(key, _)| key.clone())
            .collect()
    }
}

/// Two parts of one scan, counted together. A scan reconciles repo by repo;
/// each repo derives keys of its own subject, so the parts never overlap.
pub fn add_counts(left: ScanCounts, right: ScanCounts) -> ScanCounts {
    ScanCounts {
        new: left.new + right.new,
        already_published: left.already_published + right.already_published,
        declined_hidden: left.declined_hidden + right.declined_hidden,
        withdrawn: left.withdrawn + right.withdrawn,
    }
}

/// Reconcile `derived` against the owner's `existing` keys, and decide what
/// `withdrawal` allows this scan to take back (ADR-015 D4).
pub fn reconcile(
    existing: &BTreeMap<SuggestionKey, SuggestionState>,
    derived: Vec<Suggestion>,
    withdrawal: &Withdrawal,
) -> Reconciled {
    let derived_keys: BTreeSet<&SuggestionKey> = derived.iter().map(|s| &s.key).collect();
    let count_in = |wanted: &[SuggestionState]| {
        derived_keys
            .iter()
            .filter(|key| {
                existing
                    .get(**key)
                    .is_some_and(|state| wanted.contains(state))
            })
            .count()
    };
    let already_published = count_in(&[SuggestionState::Published, SuggestionState::Retracted]);
    let declined_hidden = count_in(&[SuggestionState::Declined]);
    let withdrawn = withdrawal.of(existing, &derived_keys);
    Reconciled {
        new: first_of_each_unseen_key(existing, derived),
        already_published,
        declined_hidden,
        withdrawn,
    }
}

/// The first suggestion for each key absent from `existing`, in order.
fn first_of_each_unseen_key(
    existing: &BTreeMap<SuggestionKey, SuggestionState>,
    derived: Vec<Suggestion>,
) -> Vec<Suggestion> {
    let mut seen: BTreeSet<SuggestionKey> = existing.keys().cloned().collect();
    derived
        .into_iter()
        .filter(|suggestion| seen.insert(suggestion.key.clone()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn key() -> impl Strategy<Value = SuggestionKey> {
        (
            prop::sample::select(vec![
                "github:p/tidepool",
                "github:p/quill",
                "github:d/ferrite",
            ]),
            prop::sample::select(vec![
                "org.openlore.philosophy.dependency-pinning",
                "org.openlore.philosophy.memory-safety",
                "org.openlore.philosophy.test-driven",
            ]),
        )
            .prop_map(|(subject, object)| SuggestionKey {
                subject: subject.into(),
                predicate: "embodiesPhilosophy".into(),
                object: object.into(),
            })
    }

    fn state() -> impl Strategy<Value = SuggestionState> {
        prop::sample::select(SuggestionState::ALL.to_vec())
    }

    fn suggestion(key: SuggestionKey) -> Suggestion {
        Suggestion {
            source_repo: key.subject.trim_start_matches("github:").to_string(),
            key,
            confidence_bp: 2500,
            evidence: vec!["https://github.com/p/tidepool/blob/main/Cargo.lock".into()],
            why: vec!["Cargo.lock committed".into()],
        }
    }

    proptest! {
        /// Universe: (existing keys + states, derived suggestions). New =
        /// exactly the derived keys never seen, once each; the counts are
        /// the derived keys already published/retracted and declined; and
        /// reconciling again after storing the new ones adds nothing.
        #[test]
        fn reconcile_offers_only_unseen_keys_once_and_is_idempotent(
            existing in prop::collection::btree_map(key(), state(), 0..9),
            derived_keys in prop::collection::vec(key(), 0..12),
        ) {
            let derived: Vec<Suggestion> = derived_keys.iter().cloned().map(suggestion).collect();
            let out = reconcile(&existing, derived.clone(), &Withdrawal::Nothing);
            let new_keys: Vec<&SuggestionKey> = out.new.iter().map(|s| &s.key).collect();
            let distinct: BTreeSet<&SuggestionKey> = derived_keys.iter().collect();
            let expected: BTreeSet<&SuggestionKey> =
                distinct.iter().copied().filter(|k| !existing.contains_key(*k)).collect();
            prop_assert_eq!(new_keys.len(), expected.len(), "each new key once");
            prop_assert_eq!(new_keys.iter().copied().collect::<BTreeSet<_>>(), expected);
            let published = distinct.iter().filter(|k| matches!(
                existing.get(**k), Some(SuggestionState::Published | SuggestionState::Retracted))).count();
            let declined = distinct.iter().filter(|k| existing.get(**k) == Some(&SuggestionState::Declined)).count();
            prop_assert_eq!(out.already_published, published);
            prop_assert_eq!(out.declined_hidden, declined);
            let mut after = existing.clone();
            after.extend(out.new.iter().map(|s| (s.key.clone(), SuggestionState::Pending)));
            prop_assert!(reconcile(&after, derived, &Withdrawal::Nothing).new.is_empty());
        }

        /// ADR-015 §7 `partialReadWithdrawsNothing`. Universe: any queue and
        /// any derived set. A read short of whole withdraws NOTHING, however
        /// little the scan derived — a file GitHub did not list may still be
        /// there.
        #[test]
        fn a_read_short_of_whole_withdraws_nothing(
            existing in prop::collection::btree_map(key(), state(), 0..9),
            derived_keys in prop::collection::vec(key(), 0..12),
        ) {
            let derived: Vec<Suggestion> = derived_keys.into_iter().map(suggestion).collect();
            let out = reconcile(&existing, derived, &Withdrawal::Nothing);
            prop_assert!(out.withdrawn.is_empty());
            prop_assert_eq!(out.counts().withdrawn, 0);
        }

        /// ADR-015 §7 `decisionsSurviveScans`. Universe: any queue and any
        /// derived set, read whole. A key the owner published, retracted or
        /// declined is NEVER withdrawn and never re-offered: it is her
        /// decision, not a suggestion.
        #[test]
        fn what_the_owner_settled_survives_a_complete_scan(
            existing in prop::collection::btree_map(key(), state(), 0..9),
            derived_keys in prop::collection::vec(key(), 0..12),
            subject in prop::sample::select(vec![
                "github:p/tidepool",
                "github:p/quill",
                "github:d/ferrite",
            ]),
        ) {
            let derived: Vec<Suggestion> = derived_keys.into_iter().map(suggestion).collect();
            let withdrawal = Withdrawal::AfterCompleteScan { subject: subject.to_string() };
            let out = reconcile(&existing, derived, &withdrawal);
            for (key, state) in &existing {
                if *state != SuggestionState::Pending {
                    prop_assert!(
                        !out.withdrawn.contains(key),
                        "{key:?} was {state:?}, not waiting, and must not be withdrawn"
                    );
                    prop_assert!(out.new.iter().all(|s| &s.key != key));
                }
            }
        }

        /// ADR-015 §7 `completeScanLeavesNoStaleRule`. Universe: any queue
        /// and any derived set. After a complete scan of ONE repo, every
        /// waiting key of THAT repo is either derived again or withdrawn,
        /// and no key of another repo is ever touched.
        #[test]
        fn a_complete_scan_leaves_no_waiting_key_its_rules_do_not_support(
            existing in prop::collection::btree_map(key(), state(), 0..9),
            derived_keys in prop::collection::vec(key(), 0..12),
            subject in prop::sample::select(vec![
                "github:p/tidepool",
                "github:p/quill",
                "github:d/ferrite",
            ]),
        ) {
            let derived: Vec<Suggestion> =
                derived_keys.iter().cloned().map(suggestion).collect();
            let derived_now: BTreeSet<&SuggestionKey> = derived_keys.iter().collect();
            let withdrawal = Withdrawal::AfterCompleteScan { subject: subject.to_string() };
            let out = reconcile(&existing, derived, &withdrawal);
            for (key, state) in &existing {
                let waiting_here =
                    *state == SuggestionState::Pending && key.subject == subject;
                if waiting_here && !derived_now.contains(key) {
                    prop_assert!(
                        out.withdrawn.contains(key),
                        "{key:?} rests on evidence this complete scan did not find"
                    );
                }
                if !waiting_here || derived_now.contains(key) {
                    prop_assert!(
                        !out.withdrawn.contains(key),
                        "{key:?} must not be withdrawn (state {state:?}, subject {})",
                        key.subject
                    );
                }
            }
            // Withdrawing again after the store removed them finds nothing.
            let mut after = existing.clone();
            after.retain(|key, _| !out.withdrawn.contains(key));
            let again = reconcile(
                &after,
                derived_keys.into_iter().map(suggestion).collect(),
                &withdrawal,
            );
            prop_assert!(again.withdrawn.is_empty(), "withdrawing twice withdraws nothing");
        }

        /// Universe: (existing keys + states, derived suggestions split at
        /// an arbitrary subject boundary). Reconciling repo by repo — each
        /// part stored before the next — counts exactly what reconciling
        /// the whole scan at once counts, so a scan's summary covers only
        /// the keys that scan derived, each once.
        #[test]
        fn a_scan_counted_repo_by_repo_counts_the_whole_scan(
            existing in prop::collection::btree_map(key(), state(), 0..9),
            derived_keys in prop::collection::vec(key(), 0..12),
        ) {
            let (first, second): (Vec<SuggestionKey>, Vec<SuggestionKey>) =
                derived_keys.iter().cloned().partition(|k| k.subject == "github:p/tidepool");
            let whole = reconcile(
                &existing,
                derived_keys.iter().cloned().map(suggestion).collect(),
                &Withdrawal::Nothing,
            );
            let first_part = reconcile(
                &existing,
                first.into_iter().map(suggestion).collect(),
                &Withdrawal::Nothing,
            );
            let mut stored = existing.clone();
            stored.extend(first_part.new.iter().map(|s| (s.key.clone(), SuggestionState::Pending)));
            let second_part = reconcile(
                &stored,
                second.into_iter().map(suggestion).collect(),
                &Withdrawal::Nothing,
            );
            prop_assert_eq!(add_counts(first_part.counts(), second_part.counts()), whole.counts());
            prop_assert_eq!(add_counts(ScanCounts::default(), whole.counts()), whole.counts());
        }
    }
}
