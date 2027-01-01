//! `repo_gate` — what one pass does about ONE repo name (ADR-016 D9). PURE
//! and total.
//!
//! The index serves a claim about a repo only while GitHub says that repo is
//! public under exactly that name. The pass asks GitHub, then deletes, then
//! adds (D9, settled 2026-12-31), and everything it decides in between is
//! decided here: the answer, the remembered row and the clock in, one
//! [`NameDecision`] out. No I/O, no store, no clock of its own.
//!
//! What the index remembers per name ([`RepoRow`]) is GitHub's `repo_id`,
//! when the name was last confirmed public, and — when another repo took the
//! name — the time of the pass that saw that. The 24 hours of D9 are counted
//! from the last confirmation; the takeover time keeps the OLD claims out
//! without keeping the new repo's out.

use chrono::DateTime;

/// What GitHub said about ONE name (ADR-016 D1, D8), as the pass's shell
/// reads it out of `ports::PublicRepos`.
///
/// `Unsaid` is every shape of silence — no request, a failed request, a
/// refused token, a missing field, an error that is not `NOT_FOUND` — and it
/// is never evidence: nothing is deleted for it on this pass's own account.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NameAnswer {
    /// GitHub serves a public repo under exactly this name, with this id.
    Public { repo_id: u64 },
    /// GitHub finished saying that nothing public is there under this name:
    /// private, `NOT_FOUND`, `INTERNAL`, or public under another name.
    NotPublic,
    /// GitHub said nothing about this name.
    Unsaid,
}

/// What the index remembers about one repo name: defined by the port that
/// stores it (`ports::RepoRow`), read by the rules here. One shape, one
/// owner — a second copy could lose the unknown id of F1.
pub use ports::RepoRow;

/// What happens to the claims the index holds under one name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClaimsAction {
    /// Nothing is deleted for this name on this pass.
    Keep,
    /// Delete every claim the index holds under this name (ADR-016 D8/D9).
    Delete,
}

/// What happens to the name's remembered row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowAction {
    /// Leave the row exactly as it is.
    Keep,
    /// Write this row for the name.
    Write(RepoRow),
    /// Hold no row for this name: no table keeps a name that GitHub says is
    /// not public (ADR-016 D9, settled 2026-12-31).
    Forget,
}

/// What one pass does about one name: the claims, the row, and whether the
/// name counts as unconfirmed in `indexer.ingest.repos_unconfirmed`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NameDecision {
    pub claims: ClaimsAction,
    pub row: RowAction,
    /// How long ago the name was last confirmed public, when this pass could
    /// not confirm it; `None` when it was confirmed now or is not counted.
    pub unconfirmed_age_secs: Option<u64>,
    /// Whether a claim naming it may be indexed by THIS pass. Only a name
    /// GitHub confirmed public in this very pass may be (ADR-016 D9: no
    /// stored value ever makes a repo public).
    pub may_index: bool,
}

/// Whether the index holds a claim under the name this pass is deciding
/// about (ADR-016 D9).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Held {
    /// The index serves claims under this name today.
    Claims,
    /// Nothing is served under it: a name an incoming record carries, which
    /// this pass is asking about for the first time.
    Nothing,
}

impl NameDecision {
    /// The row this decision writes, if it writes one: what a caller holds
    /// about the name once the decision is carried out.
    #[must_use]
    pub const fn row_written(&self) -> Option<RepoRow> {
        match self.row {
            RowAction::Write(row) => Some(row),
            RowAction::Keep | RowAction::Forget => None,
        }
    }
}

/// How long a name may go unconfirmed before its claims are deleted
/// (ADR-016 D9: *claims whose repo was not confirmed for 24 hours are
/// deleted*).
pub const UNCONFIRMED_LIMIT_SECS: i64 = 24 * 60 * 60;

/// What this pass does about `name`, given GitHub's `answer`, the `row` the
/// index remembers (`None` when it holds none), whether the index HOLDS a
/// claim under that name, and the pass's clock `now` (seconds since the
/// epoch). PURE and total.
///
/// | Answer | Row | Claims | Row after |
/// |---|---|---|---|
/// | public, same id | any | kept | confirmed now |
/// | public, another id | known id | DELETED | confirmed now, taken over now |
/// | not public | any | DELETED | forgotten |
/// | said nothing | none | kept | confirmed now (the 24 hours start) |
/// | said nothing | confirmed within a day | kept | kept |
/// | said nothing | confirmed a day ago or more | DELETED | kept |
///
/// A name GitHub said nothing about is never indexable, whatever the row
/// says: a stored confirmation is not GitHub's answer.
/// Whether an answer ALREADY given in this pass refuses a claim the index
/// still holds: GitHub does not call the name public, or another repo took
/// the name and this claim was composed before that.
///
/// The index learns which names an OLD claim carries only when it re-reads
/// its record, which can be after the name was asked about. Without this the
/// claim would stay in the index until the next pass, so the rule is stated
/// here, once, beside [`decide`].
#[must_use]
pub fn refuses_a_held_claim(answer: NameAnswer, row: Option<RepoRow>, composed_at: &str) -> bool {
    match answer {
        NameAnswer::NotPublic => true,
        NameAnswer::Public { .. } => {
            row.is_some_and(|known| known.taken_over_at_secs.is_some())
                && !composed_after_takeover(composed_at, row)
        }
        NameAnswer::Unsaid => false,
    }
}

/// The row action a name's decision really carries out, given whether its
/// deletion is DONE (review 2027-01-01).
///
/// A decision to delete and a row write belong together. If the deletion did
/// not happen — the pass ran out of time, the store refused, the runner holds
/// no purge capability — the row MUST stay as it was. A taken-over name whose
/// row took the new `repo_id` without the deletion reads as "the same repo"
/// at the next pass, which then decides `Keep`, and the previous owner's
/// claims stay in the index for ever.
#[must_use]
pub fn row_after(decided: &NameDecision, deletion_done: bool) -> RowAction {
    match decided.claims {
        ClaimsAction::Delete if !deletion_done => RowAction::Keep,
        _ => decided.row,
    }
}

pub fn decide(answer: NameAnswer, row: Option<RepoRow>, held: Held, now_secs: i64) -> NameDecision {
    match (answer, row) {
        (NameAnswer::Public { repo_id }, Some(known))
            if known.repo_id.is_some_and(|known_id| known_id != repo_id) =>
        {
            NameDecision {
                claims: ClaimsAction::Delete,
                row: RowAction::Write(RepoRow {
                    repo_id: Some(repo_id),
                    confirmed_at_secs: now_secs,
                    taken_over_at_secs: Some(now_secs),
                }),
                unconfirmed_age_secs: None,
                may_index: true,
            }
        }
        (NameAnswer::Public { repo_id }, known) => NameDecision {
            claims: ClaimsAction::Keep,
            row: RowAction::Write(RepoRow {
                repo_id: Some(repo_id),
                confirmed_at_secs: now_secs,
                taken_over_at_secs: known.and_then(|row| row.taken_over_at_secs),
            }),
            unconfirmed_age_secs: None,
            may_index: true,
        },
        (NameAnswer::NotPublic, _) => NameDecision {
            claims: ClaimsAction::Delete,
            row: RowAction::Forget,
            unconfirmed_age_secs: None,
            may_index: false,
        },
        (NameAnswer::Unsaid, None) => NameDecision {
            claims: ClaimsAction::Keep,
            // A name the index ALREADY HOLDS claims about, without a row,
            // starts its 24 hours at the first pass that finds it (D9,
            // settled). A name only an incoming record carries gets no row:
            // nobody knows whether that repo is private, and a row is the
            // index's memory of a name it serves, not of a name it refused.
            row: match held {
                Held::Claims => RowAction::Write(RepoRow {
                    repo_id: None,
                    confirmed_at_secs: now_secs,
                    taken_over_at_secs: None,
                }),
                Held::Nothing => RowAction::Keep,
            },
            unconfirmed_age_secs: Some(0),
            may_index: false,
        },
        (NameAnswer::Unsaid, Some(known)) => {
            let age = now_secs.saturating_sub(known.confirmed_at_secs).max(0);
            NameDecision {
                claims: if age >= UNCONFIRMED_LIMIT_SECS {
                    ClaimsAction::Delete
                } else {
                    ClaimsAction::Keep
                },
                row: RowAction::Keep,
                #[allow(clippy::cast_sign_loss)]
                unconfirmed_age_secs: Some(age as u64),
                may_index: false,
            }
        }
    }
}

/// When an RFC 3339 time is, in whole seconds since the epoch; `None` when
/// nobody can read it. PURE and total — a time that cannot be read is not
/// guessed at.
#[must_use]
pub fn seconds_of(rfc3339: &str) -> Option<i64> {
    DateTime::parse_from_rfc3339(rfc3339)
        .ok()
        .map(|at| at.timestamp())
}

/// Whether a claim composed at `composed_at` (RFC 3339, as the record
/// carries it) may be indexed under a name whose row is `row` (ADR-016 D9,
/// settled 2026-12-31: *a reused name: the old claims stay out*).
///
/// After a takeover only claims composed later go in, so the pass that
/// deleted the old claims does not take them back in from the account. A
/// `composed_at` nobody can read stays out: an unreadable time cannot be
/// shown to be later. PURE and total.
#[must_use]
pub fn composed_after_takeover(composed_at: &str, row: Option<RepoRow>) -> bool {
    let Some(taken_over) = row.and_then(|row| row.taken_over_at_secs) else {
        return true;
    };
    seconds_of(composed_at).is_some_and(|composed| composed > taken_over)
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    const NOW: i64 = 1_800_000_000;
    const AN_HOUR: i64 = 3_600;

    fn row(repo_id: u64, confirmed_at_secs: i64) -> RepoRow {
        RepoRow {
            repo_id: Some(repo_id),
            confirmed_at_secs,
            taken_over_at_secs: None,
        }
    }

    /// ADR-016 D8/D9, row by row: what each answer does to the claims and to
    /// the remembered row. Every row is reported, not only the first.
    #[test]
    fn every_answer_decides_the_claims_and_the_row() {
        let a_day = UNCONFIRMED_LIMIT_SECS;
        /// One row of the table: why, GitHub's answer, the remembered row,
        /// and what must follow for the claims, the row and this pass.
        type Case = (
            &'static str,
            NameAnswer,
            Option<RepoRow>,
            ClaimsAction,
            RowAction,
            bool,
        );
        let cases: [Case; 7] = [
            (
                "public under the same id keeps the claims and confirms now",
                NameAnswer::Public { repo_id: 7 },
                Some(row(7, NOW - a_day)),
                ClaimsAction::Keep,
                RowAction::Write(row(7, NOW)),
                true,
            ),
            (
                "a first confirmation writes the row",
                NameAnswer::Public { repo_id: 7 },
                None,
                ClaimsAction::Keep,
                RowAction::Write(row(7, NOW)),
                true,
            ),
            (
                "another id is a takeover: the old claims go, the time is kept",
                NameAnswer::Public { repo_id: 8 },
                Some(row(7, NOW - AN_HOUR)),
                ClaimsAction::Delete,
                RowAction::Write(RepoRow {
                    repo_id: Some(8),
                    confirmed_at_secs: NOW,
                    taken_over_at_secs: Some(NOW),
                }),
                true,
            ),
            (
                "not public deletes the claims and forgets the name",
                NameAnswer::NotPublic,
                Some(row(7, NOW)),
                ClaimsAction::Delete,
                RowAction::Forget,
                false,
            ),
            (
                "no answer and no row starts the 24 hours, id still unknown",
                NameAnswer::Unsaid,
                None,
                ClaimsAction::Keep,
                RowAction::Write(RepoRow {
                    repo_id: None,
                    confirmed_at_secs: NOW,
                    taken_over_at_secs: None,
                }),
                false,
            ),
            (
                "no answer inside the day keeps everything",
                NameAnswer::Unsaid,
                Some(row(7, NOW - a_day + 1)),
                ClaimsAction::Keep,
                RowAction::Keep,
                false,
            ),
            (
                "no answer for a whole day deletes the claims, row kept",
                NameAnswer::Unsaid,
                Some(row(7, NOW - a_day)),
                ClaimsAction::Delete,
                RowAction::Keep,
                false,
            ),
        ];

        let mut wrong = Vec::new();
        for (why, answer, known, claims, after, may_index) in cases {
            let decided = decide(answer, known, Held::Claims, NOW);
            if decided.claims != claims || decided.row != after || decided.may_index != may_index {
                wrong.push(format!("{why}: {decided:?}"));
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    /// F1: an index whose token was late starts a row by SILENCE, with no
    /// id. The first real answer is a first confirmation — never a takeover
    /// — so the claims it already holds stay, and nothing is barred from
    /// coming back.
    #[test]
    fn a_row_started_by_silence_takes_the_first_answer_as_a_confirmation() {
        let silent = decide(NameAnswer::Unsaid, None, Held::Claims, NOW);
        let RowAction::Write(started) = silent.row else {
            panic!("silence over a held name starts a row: {silent:?}");
        };
        assert_eq!(started.repo_id, None, "nothing was confirmed yet");
        assert_eq!(silent.claims, ClaimsAction::Keep);

        let answered = decide(
            NameAnswer::Public { repo_id: 7 },
            Some(started),
            Held::Claims,
            NOW + AN_HOUR,
        );

        assert_eq!(
            answered.claims,
            ClaimsAction::Keep,
            "a first confirmation deletes nothing: {answered:?}"
        );
        assert_eq!(
            answered.row,
            RowAction::Write(RepoRow {
                repo_id: Some(7),
                confirmed_at_secs: NOW + AN_HOUR,
                taken_over_at_secs: None,
            }),
            "and it records no takeover, so no later claim is barred"
        );
        // The claim its author publishes again is indexable at once.
        assert!(composed_after_takeover(
            "2026-10-04T15:02:11Z",
            answered.row_written()
        ));
    }

    /// Review 2027-01-01: a row write belongs to its deletion. When the
    /// deletion of a taken-over name does not happen, the row stays as it
    /// was, so the NEXT pass decides the same deletion again; only a
    /// deletion that is done moves the row on.
    #[test]
    fn a_row_moves_on_only_when_its_deletion_is_done() {
        let old_owner = RepoRow {
            repo_id: Some(7),
            confirmed_at_secs: NOW - 100,
            taken_over_at_secs: None,
        };
        let took_over = NameAnswer::Public { repo_id: 9 };

        for (answer, what) in [
            (took_over, "another repo took the name"),
            (
                NameAnswer::NotPublic,
                "GitHub does not call the name public",
            ),
        ] {
            let decided = decide(answer, Some(old_owner), Held::Claims, NOW);
            assert_eq!(
                decided.claims,
                ClaimsAction::Delete,
                "{what}: the claims go"
            );
            assert_eq!(
                row_after(&decided, false),
                RowAction::Keep,
                "{what}: a deletion that did not happen moves no row"
            );
            assert_eq!(
                row_after(&decided, true),
                decided.row,
                "{what}: a deletion that is done carries out its row action"
            );
        }

        // With the row unmoved, the next pass decides the very same thing.
        let first = decide(took_over, Some(old_owner), Held::Claims, NOW);
        assert_eq!(
            decide(took_over, Some(old_owner), Held::Claims, NOW + 600).claims,
            ClaimsAction::Delete,
            "the next pass deletes the previous owner's claims after all"
        );
        // And once it is done, the new row says the name is settled.
        let RowAction::Write(moved) = row_after(&first, true) else {
            panic!("a takeover writes a row");
        };
        assert_eq!(
            decide(took_over, Some(moved), Held::Claims, NOW + 600).claims,
            ClaimsAction::Keep,
            "and only then does the name stop being deleted over and over"
        );
    }

    /// An answer given earlier in the same pass refuses the old claim the
    /// index only now knows the name of: it goes in this pass, not the next.
    #[test]
    fn an_answer_already_given_refuses_the_claim_the_index_only_now_knows_about() {
        let taken_over = RepoRow {
            repo_id: Some(42),
            confirmed_at_secs: 1_000,
            taken_over_at_secs: Some(2_000),
        };
        let before = "1970-01-01T00:16:39Z"; // 999 seconds: before the takeover
        let after = "1970-01-01T00:50:00Z"; // 3000 seconds: after it

        assert!(
            refuses_a_held_claim(NameAnswer::NotPublic, None, after),
            "a name GitHub does not call public refuses every claim that names it"
        );
        assert!(
            refuses_a_held_claim(NameAnswer::Public { repo_id: 42 }, Some(taken_over), before),
            "a claim composed before the takeover of its name is refused"
        );
        assert!(
            !refuses_a_held_claim(NameAnswer::Public { repo_id: 42 }, Some(taken_over), after),
            "a claim composed after the takeover is about the repo that holds the name now"
        );
        assert!(
            !refuses_a_held_claim(NameAnswer::Unsaid, Some(taken_over), before),
            "silence refuses nothing: the 24-hour rule decides, not this"
        );
    }

    /// F2: a name only an incoming record carries, which GitHub did not
    /// answer for, leaves NO row: nobody knows whether that repo is private,
    /// and a row would start a clock for a name the index does not serve.
    #[test]
    fn silence_about_a_name_the_index_does_not_hold_leaves_no_row() {
        let decided = decide(NameAnswer::Unsaid, None, Held::Nothing, NOW);

        assert_eq!(decided.row, RowAction::Keep, "{decided:?}");
        assert_eq!(decided.claims, ClaimsAction::Keep);
        assert!(!decided.may_index);
        assert_eq!(
            decided.unconfirmed_age_secs,
            Some(0),
            "it still counts as a name this pass could not confirm"
        );
    }

    /// A takeover keeps the OLD claims out and lets a later one in; a time
    /// nobody can read stays out.
    #[test]
    fn only_a_claim_composed_after_the_takeover_goes_in() {
        let taken_over = RepoRow {
            repo_id: Some(8),
            confirmed_at_secs: NOW,
            taken_over_at_secs: Some(NOW),
        };

        assert!(!composed_after_takeover(
            "2026-10-04T15:02:11Z",
            Some(taken_over)
        ));
        assert!(!composed_after_takeover("", Some(taken_over)));
        assert!(!composed_after_takeover("not a time", Some(taken_over)));
        assert!(!composed_after_takeover(
            "2026-13-45T99:99:99Z",
            Some(taken_over)
        ));
        assert!(composed_after_takeover(
            "2126-10-04T15:02:11Z",
            Some(taken_over)
        ));
        // No takeover, no bar: any claim about the name may go in.
        assert!(composed_after_takeover("not a time", None));
        assert!(composed_after_takeover("not a time", Some(row(7, NOW))));
    }

    proptest! {
        /// For ANY answer, row and clock: nothing a pass could not confirm is
        /// ever indexable, and no name GitHub called not public keeps a row.
        #[test]
        fn silence_never_confirms_and_a_refused_name_keeps_no_row(
            repo_id in 1u64..1_000,
            known_id in 1u64..1_000,
            confirmed_at in 0i64..2_000_000_000,
            now in 0i64..2_000_000_000,
            has_row in proptest::bool::ANY,
            answer_kind in 0u8..3,
        ) {
            let known = has_row.then_some(row(known_id, confirmed_at));
            let answer = match answer_kind {
                0 => NameAnswer::Public { repo_id },
                1 => NameAnswer::NotPublic,
                _ => NameAnswer::Unsaid,
            };

            let decided = decide(answer, known, Held::Claims, now);

            match answer {
                NameAnswer::Public { .. } => prop_assert!(decided.may_index),
                _ => prop_assert!(!decided.may_index, "{decided:?}"),
            }
            if answer == NameAnswer::NotPublic {
                prop_assert_eq!(decided.row, RowAction::Forget);
                prop_assert_eq!(decided.claims, ClaimsAction::Delete);
            }
            // A deletion is only ever decided on evidence or on the day's
            // passing, never on a fresh silence.
            if decided.claims == ClaimsAction::Delete {
                let aged = decided
                    .unconfirmed_age_secs
                    .is_some_and(|age| age >= UNCONFIRMED_LIMIT_SECS.unsigned_abs());
                prop_assert!(
                    answer == NameAnswer::NotPublic
                        || matches!(answer, NameAnswer::Public { .. })
                        || aged,
                    "{decided:?}"
                );
            }
        }
    }
}
