//! `repo_gate_pass` — the public-repo gate inside one ingest pass (ADR-016
//! D9): **ask GitHub, then delete, then add**.
//!
//! This module is the EFFECT shell of that order. Every decision it carries
//! out is the pure `appview_domain::repo_gate`'s: what an answer and a
//! remembered row mean for the claims, for the row and for the figures. The
//! shell asks, deletes, writes and reports; it decides nothing.
//!
//! One pass, in order:
//!
//! 1. [`GatePass::start`] asks about every repo name the index's own claims
//!    carry (and every name it still remembers a row for), deletes what
//!    GitHub does not call public under that exact name, and writes the rows.
//! 2. While the pass reads one account's records, [`GatePass::write_or_hold`]
//!    writes a claim that names NO repo at once — as before the gate, GitHub
//!    answering or not — and HOLDS a claim that names one. Nothing that names
//!    a repo reaches the index before that repo is confirmed, not even for a
//!    single commit.
//! 3. After EACH account, [`GatePass::admit_waiting`] asks about the names
//!    its held claims carry that this pass has not asked about yet, deletes
//!    on any definite "not public" answer, and writes the claims whose every
//!    repo GitHub confirmed in THIS pass and that were composed after any
//!    takeover of their names. A pass that is killed or overruns its
//!    deadline therefore keeps every account it finished.
//! 4. [`GatePass::close_reading`] deletes the claims that name something
//!    nobody can check, and [`GatePass::finish`] writes the figures ONCE for
//!    the whole pass, each name counted once, naming no repo.
//!
//! A pass with no token asks nothing, deletes nothing on that evidence, says
//! so once, and lets the 24-hour rule run (ADR-016 D9, settled 2026-12-31).

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use appview_domain::ingest_pass::PassFailure;
use appview_domain::repo_gate::{
    composed_after_takeover, decide, refuses_a_held_claim, row_after, ClaimsAction, Held,
    NameAnswer, RowAction,
};
use ports::claim_domain::repo_names::ClaimRepos;
use ports::{IndexStoreError, IndexedClaim, PublicRepos, RepoName, RepoRow};

use crate::run::{current_thread_runtime, IndexerWiring};
use crate::runner_contract::{PassLabel, RunnerPurge};

/// How many claims one pass holds at a time. When the hold is full the pass
/// asks about their names and empties it, then reads on: a pass's memory is
/// bounded and NO claim is dropped — every pass re-reads the same accounts
/// in the same order, so a dropped claim would be a claim that never gets in.
const MAX_WAITING_CLAIMS: usize = 5_000;

/// How many names travel in one request. The gate crate batches by the same
/// number; the pass does it here too so it can stop at its deadline between
/// two requests. Each name is asked about at most ONCE per pass, so the
/// number of requests follows the number of distinct names, not the reading.
const NAMES_PER_REQUEST: usize = 100;

/// How many names one deletion call carries. The whole set in one call is
/// one read of the index; a chunk bounds how much work a pass can lose when
/// it runs out of time between two calls (review 2027-01-01).
const NAMES_PER_DELETION: usize = 64;

/// How long one gate request may take (the gate crate's own timeout). A
/// request that cannot end before the pass's deadline is not started.
const GATE_REQUEST_BUDGET: Duration = Duration::from_secs(10);

/// How long one deletion call may take: an estimate, not a measurement. A
/// wrong one costs a repeated pass, never a kept claim. A chunk that cannot end before the
/// pass's deadline is not started: a pass killed in the middle of a deletion
/// loses the work of the whole chunk, and the next pass does it again
/// (review 2027-01-01).
const DELETION_CHUNK_BUDGET: Duration = Duration::from_secs(2);

/// What a pass really holds back for one deletion chunk: the chunk's budget,
/// but never more than a quarter of the pass's own deadline, so a pass with a
/// short but reasonable deadline still deletes instead of reserving its whole
/// time. PURE.
const fn deletion_reserve(pass_deadline: Duration) -> Duration {
    let quarter = Duration::from_nanos(pass_deadline.as_nanos() as u64 / 4);
    if quarter.as_nanos() < DELETION_CHUNK_BUDGET.as_nanos() {
        quarter
    } else {
        DELETION_CHUNK_BUDGET
    }
}

/// What one pass's gate came to, for the figures.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct SweptRepos {
    /// How many claims the gate deleted (never which repo they named).
    pub claims_removed: u64,
    /// How many names this pass could not confirm, each counted once.
    pub unconfirmed: u64,
    /// How long ago the oldest unconfirmed name was last confirmed public.
    pub oldest_age_secs: u64,
}

/// What became of one admitted claim.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Written {
    /// It is in the index.
    Indexed,
    /// It names a repo this pass has not confirmed yet; it waits for the
    /// second round, or for the next pass.
    Waiting,
    /// It names something nobody can check (ADR-016 D2), so it never goes in.
    Refused,
}

/// One claim held back until its repos are confirmed.
struct WaitingClaim {
    claim: IndexedClaim,
    repos: ClaimRepos,
}

/// The gate of ONE pass: what it asked, what it remembers, what it holds.
pub struct GatePass<'a> {
    wiring: &'a IndexerWiring,
    pass: PassLabel,
    purge: Option<&'a RunnerPurge<'a>>,
    now_secs: i64,
    /// Every name this pass asked about, and GitHub's answer for it.
    answers: BTreeMap<RepoName, NameAnswer>,
    /// The rows as they stand after this pass's decisions.
    rows: BTreeMap<RepoName, RepoRow>,
    /// The names the index holds claims under, as the pass started.
    held_names: BTreeSet<RepoName>,
    /// Each name this pass could not confirm, with its age: once per name,
    /// for the whole pass.
    unconfirmed: BTreeMap<RepoName, u64>,
    claims_removed: u64,
    /// Claims this gate has admitted since the caller last read the figure.
    newly_indexed: u64,
    waiting: Vec<WaitingClaim>,
    /// How many claims were refused for naming something nobody can check.
    unnameable: u64,
    /// The FIRST store failure of this gate. A pass that could not delete a
    /// private repo's claims, or could not read what it holds, adds nothing
    /// more and ends as a failed pass (never exit 0, never a publish).
    fault: Option<PassFailure>,
    /// Whether the gate could read what the index remembers. Without it no
    /// claim that names a repo may go in: a takeover would be invisible.
    rows_known: bool,
    /// When this pass must be over: a gate request that cannot end before it
    /// is not started, and counts as no answer.
    deadline_at: Instant,
}

impl<'a> GatePass<'a> {
    /// Stage 1: ask, then delete, then write the rows — before the pass
    /// fetches anything, so nothing this pass adds is deleted by its own
    /// answer.
    pub fn start(
        wiring: &'a IndexerWiring,
        pass: PassLabel,
        purge: Option<&'a RunnerPurge<'a>>,
        started: Instant,
    ) -> Self {
        let mut gate = Self {
            wiring,
            pass,
            purge,
            now_secs: now_secs(wiring),
            answers: BTreeMap::new(),
            rows: BTreeMap::new(),
            held_names: BTreeSet::new(),
            unconfirmed: BTreeMap::new(),
            claims_removed: 0,
            newly_indexed: 0,
            waiting: Vec::new(),
            unnameable: 0,
            fault: None,
            rows_known: true,
            deadline_at: started + wiring.pass_deadline,
        };
        // The names and the rows are the INDEX's own memory, so every pass
        // reads them through the store port it already holds — the `ingest`
        // verb included, which has no purge capability (ADR-016 D9).
        match wiring.index_store.indexed_repos() {
            Ok(names) => gate.held_names = names,
            Err(err) => gate.store_failed("read the index's repo names", &err),
        }
        match wiring.index_store.repo_rows() {
            Ok(rows) => gate.rows = rows,
            Err(err) => {
                gate.rows_known = false;
                gate.store_failed("read what the index remembers per repo name", &err);
            }
        }
        let names: BTreeSet<RepoName> = gate
            .held_names
            .iter()
            .chain(gate.rows.keys())
            .cloned()
            .collect();
        gate.ask_and_decide(&names);
        gate
    }

    /// Stage 2: one admitted claim. A claim that names no repo is written at
    /// once, as it always was; a claim that names one waits for GitHub.
    ///
    /// A claim the index ALREADY HOLDS gets its repo names written first, so
    /// a "not public" answer can find and delete it. Before this gate the
    /// index stored no names at all, so without that write an old claim
    /// whose `reason` alone carries a private repo would stay in for ever:
    /// held, refused, and never deleted.
    pub fn write_or_hold(
        &mut self,
        claim: IndexedClaim,
        repos: ClaimRepos,
    ) -> Result<Written, IndexStoreError> {
        if self.fault.is_some() {
            // A gate that could not delete or read adds nothing more.
            return Ok(Written::Waiting);
        }
        let already_held = self.index_holds(&claim)?;
        if !repos.all_public(|_| true) {
            // One of its texts names something nobody can check (ADR-016
            // D2): fail closed, now and at every later pass.
            self.unnameable += 1;
            if already_held {
                // Mark it, so the sweep after the reading deletes it.
                self.wiring.index_store.upsert_naming(&claim, &repos)?;
            }
            return Ok(Written::Refused);
        }
        if repos.names().next().is_none() {
            self.wiring.index_store.upsert_naming(&claim, &repos)?;
            return Ok(Written::Indexed);
        }
        if already_held {
            self.wiring.index_store.upsert_naming(&claim, &repos)?;
            self.held_names.extend(repos.names().cloned());
            // Before this write the index knew no name for this claim, so a
            // deletion earlier in THIS pass could not find it. Now it can:
            // delete it in this pass, not in the next one.
            self.delete_what_this_pass_already_refused(&claim, &repos);
        }
        if self.waiting.len() >= MAX_WAITING_CLAIMS {
            // The hold is full: ask about what it carries and empty it, then
            // read on. Nothing is dropped.
            self.admit_waiting()?;
        }
        self.waiting.push(WaitingClaim { claim, repos });
        Ok(Written::Waiting)
    }

    /// Delete the claims of every name this pass has ALREADY answered for,
    /// where the answer was "not public" or a takeover this claim precedes.
    /// The pure rule decided that when the name was asked; this carries it
    /// out for a claim the index only now knows the name of.
    fn delete_what_this_pass_already_refused(&mut self, claim: &IndexedClaim, repos: &ClaimRepos) {
        let composed_at = composed_at_of(claim);
        let refused: Vec<RepoName> = repos
            .names()
            .filter(|name| {
                self.answers.get(*name).is_some_and(|answer| {
                    refuses_a_held_claim(*answer, self.rows.get(*name).copied(), &composed_at)
                })
            })
            .cloned()
            .collect();
        let refused: BTreeSet<RepoName> = refused.into_iter().collect();
        let deleted = self.delete_claims_of(&refused);
        for left in refused.difference(&deleted) {
            // Not deleted, so nothing about this name may be admitted in
            // this pass either, and its row stays as it was.
            self.answers.remove(left);
        }
    }

    /// Whether the index already holds this claim, by its CID.
    fn index_holds(&mut self, claim: &IndexedClaim) -> Result<bool, IndexStoreError> {
        match self.wiring.index_store.get_by_cid(&claim.cid) {
            Ok(found) => Ok(found.is_some()),
            Err(err) => {
                self.store_failed("read whether the index already holds a claim", &err);
                Err(err)
            }
        }
    }

    /// Stage 3: ask about the held claims' names, delete on a definite
    /// answer, and write the claims GitHub confirmed in this pass. Reports
    /// how many claims went in.
    ///
    /// If an ask fails, nothing is confirmed by it: the claims it would have
    /// admitted wait for the next pass and nothing is deleted on its
    /// evidence.
    pub fn admit_waiting(&mut self) -> Result<(), IndexStoreError> {
        if self.fault.is_some() {
            self.waiting.clear();
            return Ok(());
        }
        let wanted: BTreeSet<RepoName> = self
            .waiting
            .iter()
            .flat_map(|held| held.repos.names().cloned())
            .filter(|name| !self.answers.contains_key(name))
            .collect();
        if !wanted.is_empty() {
            self.ask_and_decide(&wanted);
        }
        let admitted: Vec<WaitingClaim> = std::mem::take(&mut self.waiting);
        for held in admitted {
            if self.fault.is_some() {
                break;
            }
            if self.may_index(&held.repos, &held.claim) {
                self.wiring
                    .index_store
                    .upsert_naming(&held.claim, &held.repos)?;
                self.newly_indexed += 1;
            }
        }
        Ok(())
    }

    /// How many claims the gate has admitted since this was last read. The
    /// pass adds it to its own verified figure, author by author.
    pub fn take_indexed(&mut self) -> u64 {
        std::mem::take(&mut self.newly_indexed)
    }

    /// The end of the reading: admit what GitHub confirmed, then delete every
    /// claim that names something nobody can check — the ones this pass
    /// refused as well as any an earlier pass marked.
    pub fn close_reading(&mut self) -> Result<(), PassFailure> {
        self.admit_waiting()
            .map_err(|_| PassFailure::UpsertFailed)?;
        if let Some(purge) = self.purge {
            if Instant::now() + deletion_reserve(self.wiring.pass_deadline) > self.deadline_at {
                // The claims nobody can check are still in the index; the
                // next pass deletes them, and this pass is not a success.
                self.out_of_time_to_delete(0);
            } else {
                match purge.purge_unnameable_claims() {
                    Ok(report) => self.claims_removed += report.claims_removed,
                    Err(err) => self.store_failed("delete the claims nobody can check", &err),
                }
            }
        }
        match self.fault {
            Some(failure) => Err(failure),
            None => Ok(()),
        }
    }

    /// The failure this gate ran into, if any.
    pub fn fault(&self) -> Option<PassFailure> {
        self.fault
    }

    /// Remember the FIRST store failure and say so without naming a repo.
    fn store_failed(&mut self, what: &str, err: &IndexStoreError) {
        if self.fault.is_none() {
            self.fault = Some(PassFailure::PurgeFailed);
        }
        eprintln!("openlore-indexer: the gate could not {what}: {err}");
        self.wiring.events.emit_in(
            Some(self.pass),
            serde_json::json!({
                "event": "indexer.ingest.repo_gate_store_failed",
                "could_not": what,
                "effect": "the pass fails; no further claim is indexed",
            }),
        );
    }

    /// Whether every repo this claim names was confirmed public in THIS pass
    /// and the claim was composed after any takeover of those names
    /// (ADR-016 D9, settled 2026-12-31).
    fn may_index(&self, repos: &ClaimRepos, claim: &IndexedClaim) -> bool {
        let composed_at = composed_at_of(claim);
        if !self.rows_known {
            // Without the index's memory a takeover is invisible, so no
            // claim that names a repo may go in (ADR-016 D9, settled).
            return false;
        }
        repos.all_public(|name| {
            matches!(self.answers.get(name), Some(NameAnswer::Public { .. }))
                && composed_after_takeover(&composed_at, self.rows.get(name).copied())
        })
    }

    /// Write the figures ONCE for the whole pass (ADR-016 D9, settled
    /// 2026-12-31) and report what the gate did.
    pub fn finish(self) -> SweptRepos {
        let swept = SweptRepos {
            claims_removed: self.claims_removed,
            unconfirmed: self.unconfirmed.len() as u64,
            oldest_age_secs: self.unconfirmed.values().copied().max().unwrap_or(0),
        };
        self.wiring.events.emit_in(
            Some(self.pass),
            serde_json::json!({
                "event": "indexer.ingest.repos_unconfirmed",
                "count": swept.unconfirmed,
                "oldest_age_secs": swept.oldest_age_secs,
                "claims_unnameable": self.unnameable,
            }),
        );
        if swept.claims_removed > 0 {
            self.wiring.events.emit_in(
                Some(self.pass),
                serde_json::json!({
                    "event": "indexer.ingest.repo_claims_removed",
                    "claims_removed": swept.claims_removed,
                }),
            );
        }
        swept
    }

    /// Ask GitHub about `names` and carry out what the pure core decides for
    /// each: delete the claims, write or forget the row, count the name.
    fn ask_and_decide(&mut self, names: &BTreeSet<RepoName>) {
        let answer = self.ask_github(names);
        // The deletions of the WHOLE round go first, in ONE call: each name
        // costs a full read of the claims, their evidence and their name
        // rows, so a name-by-name deletion read everything K times and a
        // pass could run out of time before it had deleted anything
        // (review 2027-01-01). Deletion stays ahead of every write.
        let mut doomed: BTreeSet<RepoName> = BTreeSet::new();
        let mut decisions = Vec::with_capacity(names.len());
        for name in names {
            let said = answer_for(&answer, name);
            self.answers.insert(name.clone(), said);
            let decided = decide(
                said,
                self.rows.get(name).copied(),
                if self.held_names.contains(name) {
                    Held::Claims
                } else {
                    Held::Nothing
                },
                self.now_secs,
            );
            if decided.claims == ClaimsAction::Delete {
                doomed.insert(name.clone());
            }
            decisions.push((name, decided));
        }
        let deleted = self.delete_claims_of(&doomed);
        for (name, decided) in decisions {
            let deletion_done = deleted.contains(name);
            if decided.claims == ClaimsAction::Delete && !deletion_done {
                // The deletion did not happen: out of time, a store failure
                // or no purge capability. Nothing about this name is
                // admitted in this pass, and its row stays as it was, so
                // the next pass decides the very same deletion again
                // (review 2027-01-01, `row_after`).
                self.answers.remove(name);
            }
            match row_after(&decided, deletion_done) {
                RowAction::Write(row) => {
                    self.write_row(name, row);
                    self.rows.insert(name.clone(), row);
                }
                RowAction::Forget => {
                    self.forget_row(name);
                    self.rows.remove(name);
                }
                RowAction::Keep => {}
            }
            match decided.unconfirmed_age_secs {
                Some(age) => {
                    // Once per name for the whole pass, and the oldest age
                    // of the two rounds stands.
                    let held = self.unconfirmed.entry(name.clone()).or_insert(age);
                    *held = (*held).max(age);
                }
                None => {
                    self.unconfirmed.remove(name);
                }
            }
        }
    }

    /// Ask the gate about `names`, in its own bounded batches. A failure is
    /// silence: nothing is deleted on this pass's own evidence (ADR-016 D8).
    fn ask_github(&mut self, names: &BTreeSet<RepoName>) -> PublicRepos {
        let Some(gate) = &self.wiring.repo_gate else {
            self.wiring.events.emit_in(
                Some(self.pass),
                serde_json::json!({
                    "event": "indexer.ingest.github_token_missing",
                    "effect": "no claim about a repo is indexed; nothing is deleted for it",
                }),
            );
            return PublicRepos::default();
        };
        if names.is_empty() {
            return PublicRepos::default();
        }
        let runtime = match current_thread_runtime() {
            Ok(runtime) => runtime,
            Err(err) => {
                eprintln!("openlore-indexer: the gate could not run: {err}");
                return PublicRepos::default();
            }
        };
        let asked: Vec<RepoName> = names.iter().cloned().collect();
        let mut answer = PublicRepos::default();
        for batch in asked.chunks(NAMES_PER_REQUEST) {
            if Instant::now() + GATE_REQUEST_BUDGET > self.deadline_at {
                // A request that cannot end before the pass's deadline is
                // not started, and an ask with a request missing is NO
                // answer at all (ADR-016 D8): the good batches are dropped
                // with it, so this pass deletes nothing on its evidence.
                self.wiring.events.emit_in(
                    Some(self.pass),
                    serde_json::json!({
                        "event": "indexer.ingest.repo_gate_out_of_time",
                        "names_asked": asked.len(),
                        "effect": "no answer; nothing is deleted and nothing is added for them",
                    }),
                );
                return PublicRepos::default();
            }
            match runtime.block_on(gate.public_repos(batch)) {
                Ok(served) => {
                    answer.answered.extend(served.answered);
                    answer.public.extend(served.public);
                    answer.elsewhere.extend(served.elsewhere);
                }
                Err(refused) => {
                    // The error names a COUNT of names, never a repo, and
                    // the gate crate puts no token in an error. ONE failed
                    // request makes the whole ask no answer (ADR-016 D8).
                    eprintln!("openlore-indexer: the public-repo gate did not answer: {refused}");
                    return PublicRepos::default();
                }
            }
        }
        answer
    }

    /// Delete the claims of a SET of names, in one read of the index. A pass
    /// that cannot delete them — for a store failure or for want of the
    /// purge capability — must not end as a good pass: a private repo would
    /// stay in the index.
    ///
    /// The set is deleted in chunks, and the pass's own deadline is checked
    /// between them: a pass that runs out of time keeps the deletions it
    /// achieved, adds nothing it did not confirm, deletes the rest at the
    /// next pass, and does NOT report success.
    fn delete_claims_of(&mut self, names: &BTreeSet<RepoName>) -> BTreeSet<RepoName> {
        let mut done = BTreeSet::new();
        if names.is_empty() {
            return done;
        }
        let Some(purge) = self.purge else {
            self.cannot_delete();
            return done;
        };
        let ordered: Vec<RepoName> = names.iter().cloned().collect();
        let reserve = deletion_reserve(self.wiring.pass_deadline);
        for chunk in ordered.chunks(NAMES_PER_DELETION) {
            if Instant::now() + reserve > self.deadline_at {
                self.out_of_time_to_delete(ordered.len() - done.len());
                return done;
            }
            let set: BTreeSet<RepoName> = chunk.iter().cloned().collect();
            match purge.purge_repos_claims(&set) {
                Ok(report) => {
                    self.claims_removed += report.claims_removed;
                    done.extend(set);
                }
                Err(err) => {
                    self.store_failed("delete the claims about a repo", &err);
                    return done;
                }
            }
        }
        done
    }

    /// The pass ran out of time with deletions left. What it deleted stands
    /// and may be published; what is left is deleted by the next pass, which
    /// reads the same names again. The pass does not report success.
    fn out_of_time_to_delete(&mut self, names_due: usize) {
        if self.fault.is_none() {
            self.fault = Some(PassFailure::PassDeadlineExceeded);
        }
        self.wiring.events.emit_in(
            Some(self.pass),
            serde_json::json!({
                "event": "indexer.ingest.repo_gate_deletion_unfinished",
                "names_due": names_due,
                "claims_removed": self.claims_removed,
                "effect": "what was deleted stands; the next pass deletes the rest",
            }),
        );
    }

    /// A deletion is due and this pass holds no capability to do it.
    fn cannot_delete(&mut self) {
        if self.fault.is_none() {
            self.fault = Some(PassFailure::PurgeFailed);
        }
        self.wiring.events.emit_in(
            Some(self.pass),
            serde_json::json!({
                "event": "indexer.ingest.repo_gate_cannot_delete",
                "could_not": "delete the claims about a repo GitHub no longer calls public",
                "effect": "the pass fails; this runner holds no purge capability",
            }),
        );
    }

    fn write_row(&mut self, name: &RepoName, row: RepoRow) {
        if let Err(err) = self.wiring.index_store.write_repo_row(name, row) {
            self.store_failed("write what it remembers about a repo name", &err);
        }
    }

    fn forget_row(&mut self, name: &RepoName) {
        let Some(purge) = self.purge else {
            self.cannot_delete();
            return;
        };
        if let Err(err) = purge.forget_repo_row(name) {
            self.store_failed("forget what it remembered about a repo name", &err);
        }
    }
}

/// When a claim was composed, as the pure rule reads it.
fn composed_at_of(claim: &IndexedClaim) -> String {
    claim
        .composed_at
        .to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

/// What GitHub said about one name, as the pure core reads it. A name absent
/// from `answered` got no answer at all.
fn answer_for(answer: &PublicRepos, name: &RepoName) -> NameAnswer {
    match answer.public.get(name) {
        Some(public) => NameAnswer::Public {
            repo_id: public.repo_id,
        },
        None if answer.answered.contains(name) => NameAnswer::NotPublic,
        None => NameAnswer::Unsaid,
    }
}

/// The pass's own clock: `IndexerWiring::gate_now_secs`, which the Lambda
/// root's publish decision reads too (ADR-016 D9).
fn now_secs(wiring: &IndexerWiring) -> i64 {
    wiring.gate_now_secs()
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use adapter_atproto_did::AtProtoDidAdapter;
    use appview_domain::pass_runner::PassId;
    use ports::claim_domain::{Cid, Did, KeyId};
    use ports::{
        AuthorRelationship, GithubError, IndexPurgePort, PeerClaimProvenance, ProbeOutcome,
        PublicRepoGatePort, PurgeReport,
    };

    use super::*;
    use crate::config::{parse_config, BuildProfile};
    use crate::events::{EventWriter, Events};
    use crate::runner_contract::BootNonce;

    /// ADR-016 D9, review 2027-01-01: a deletion chunk that cannot end before
    /// the pass's deadline is not started, because a pass killed in the
    /// middle of one loses the whole chunk. A pass with a short but
    /// reasonable deadline must still delete, so the reserve is never more
    /// than a quarter of the pass's own time.
    #[test]
    fn a_deletion_chunk_reserves_time_without_eating_a_short_pass() {
        assert_eq!(
            deletion_reserve(Duration::from_secs(60)),
            DELETION_CHUNK_BUDGET,
            "a whole pass has room for a chunk's budget"
        );
        assert_eq!(
            deletion_reserve(Duration::from_secs(4)),
            Duration::from_secs(1),
            "a four-second pass holds back one second and deletes in three"
        );
        for deadline in [
            Duration::from_millis(200),
            Duration::from_secs(1),
            Duration::from_secs(8),
            Duration::from_secs(900),
        ] {
            let reserve = deletion_reserve(deadline);
            assert!(
                reserve < deadline,
                "{deadline:?} leaves {reserve:?} for the deletions"
            );
            assert!(reserve <= DELETION_CHUNK_BUDGET, "{deadline:?}");
        }
    }

    const PASS_DEADLINE: Duration = Duration::from_secs(60);
    const PRIVATE: &str = "acme/secret";

    /// A GitHub that calls no name public, and remembers what it was asked.
    #[derive(Default)]
    struct NothingIsPublic(Mutex<Vec<RepoName>>);

    #[async_trait::async_trait]
    impl PublicRepoGatePort for NothingIsPublic {
        async fn public_repos(&self, names: &[RepoName]) -> Result<PublicRepos, GithubError> {
            self.0.lock().unwrap().extend(names.iter().cloned());
            Ok(PublicRepos {
                answered: names.iter().cloned().collect(),
                ..PublicRepos::default()
            })
        }
    }

    #[derive(Default)]
    struct Lines(Mutex<Vec<serde_json::Value>>);

    impl EventWriter for Lines {
        fn write_line(&self, line: &str) -> std::io::Result<()> {
            let event = serde_json::from_str(line).expect("an event is one JSON object");
            self.0.lock().unwrap().push(event);
            Ok(())
        }

        fn flush(&self) -> std::io::Result<()> {
            Ok(())
        }
    }

    impl Lines {
        fn the_unfinished_deletion(&self) -> serde_json::Value {
            let lines = self.0.lock().unwrap();
            let unfinished: Vec<_> = lines
                .iter()
                .filter(|line| line["event"] == "indexer.ingest.repo_gate_deletion_unfinished")
                .collect();
            assert_eq!(unfinished.len(), 1, "one line says so: {lines:?}");
            unfinished[0].clone()
        }
    }

    /// A real index in a scratch directory, and a GitHub that answers.
    struct World {
        wiring: IndexerWiring,
        github: Arc<NothingIsPublic>,
        lines: Arc<Lines>,
        _scratch: tempfile::TempDir,
    }

    impl World {
        fn new() -> Self {
            let scratch = tempfile::tempdir().expect("a scratch directory");
            let index_path = scratch.path().join("index.duckdb").display().to_string();
            let config = parse_config(
                |name| (name == "OPENLORE_INDEXER_INDEX_PATH").then(|| index_path.clone()),
                BuildProfile::Development,
            )
            .expect("a configuration");
            let lines = Arc::new(Lines::default());
            let resolver = Box::new(AtProtoDidAdapter::resolve_only());
            let mut wiring =
                IndexerWiring::production(config, Events::new(lines.clone()), resolver)
                    .expect("a wiring")
                    .wiring;
            let github = Arc::new(NothingIsPublic::default());
            wiring.repo_gate = Some(github.clone());
            wiring.pass_deadline = PASS_DEADLINE;
            Self {
                wiring,
                github,
                lines,
                _scratch: scratch,
            }
        }

        fn holds(&self, claim: &IndexedClaim) -> bool {
            let found = self.wiring.index_store.get_by_cid(&claim.cid);
            found.expect("a read").is_some()
        }
    }

    fn a_pass<'a>(world: &'a World, purge: &'a RunnerPurge<'a>) -> GatePass<'a> {
        let label = PassLabel::new(BootNonce::now(), PassId(1));
        GatePass::start(&world.wiring, label, Some(purge), Instant::now())
    }

    fn a_claim(cid: &str) -> IndexedClaim {
        IndexedClaim {
            author_did: Did("did:plc:priya".to_string()),
            cid: Cid(cid.to_string()),
            subject: "https://example.invalid/a".to_string(),
            predicate: "embodiesPhilosophy".to_string(),
            object: "org.openlore.philosophy.reproducible-builds".to_string(),
            confidence: 0.8,
            composed_at: "2026-10-27T14:00:00Z".parse().expect("a fixed instant"),
            verified_against: KeyId("did:plc:priya".to_string()),
            evidence: Vec::new(),
            references: Vec::new(),
            relationship: AuthorRelationship::NetworkUnfollowed,
            provenance: PeerClaimProvenance::AppSigned,
        }
    }

    fn naming_the_private_repo() -> ClaimRepos {
        ClaimRepos::of(&format!("github:{PRIVATE}"), &[])
    }

    /// Something nobody can check (ADR-016 D2).
    fn naming_nothing_anyone_can_check() -> ClaimRepos {
        let repos = ClaimRepos::of("github:", &[]);
        assert!(!repos.all_public(|_| true), "no answer can confirm it");
        repos
    }

    /// ADR-016 D9: an index from before the gate knows no names. A pass that
    /// learns an old claim names a repo it already refused deletes the claim
    /// at once, not at the next pass, and asks GitHub about the name once.
    #[test]
    fn an_old_claim_whose_private_repo_becomes_known_is_deleted_in_this_pass() {
        let world = World::new();
        let (known, old) = (a_claim("bafyknown"), a_claim("bafyold"));
        let store = &world.wiring.index_store;
        store
            .upsert_naming(&known, &naming_the_private_repo())
            .expect("a claim under its name");
        store.upsert(&old).expect("a claim from before the gate");
        let purge = RunnerPurge::lent(world.wiring.store_condition.as_ref());

        let mut gate = a_pass(&world, &purge);
        assert!(!world.holds(&known), "the first answer deletes it");
        assert!(world.holds(&old), "the index does not know its name yet");

        gate.write_or_hold(old.clone(), naming_the_private_repo())
            .expect("a write");
        assert!(!world.holds(&old), "a private repo's claim stayed");

        gate.close_reading().expect("a good pass");
        assert!(!world.holds(&old), "a refused claim came back");
        assert_eq!(gate.finish().claims_removed, 2);
        let asked: Vec<String> = world
            .github
            .0
            .lock()
            .unwrap()
            .iter()
            .map(ToString::to_string)
            .collect();
        assert_eq!(asked, [PRIVATE], "each name is asked about once a pass");
    }

    /// ADR-016 D2: a held claim that names something nobody can check goes at
    /// the end of the reading, and the pass counts it.
    #[test]
    fn a_held_claim_nobody_can_check_is_deleted_and_counted() {
        let world = World::new();
        let claim = a_claim("bafyunnameable");
        world.wiring.index_store.upsert(&claim).expect("a claim");
        let purge = RunnerPurge::lent(world.wiring.store_condition.as_ref());

        let mut gate = a_pass(&world, &purge);
        let written = gate.write_or_hold(claim.clone(), naming_nothing_anyone_can_check());
        assert_eq!(written.expect("a write"), Written::Refused);
        gate.close_reading().expect("a good pass");

        assert!(!world.holds(&claim));
        assert_eq!(gate.finish().claims_removed, 1);
    }

    /// A pass with no time for a deletion does not start it, and does not
    /// report success: the claim is still there.
    #[test]
    fn a_pass_with_no_time_to_delete_at_the_end_fails_and_says_so() {
        let world = World::new();
        let claim = a_claim("bafyunnameable");
        world.wiring.index_store.upsert(&claim).expect("a claim");
        let purge = RunnerPurge::lent(world.wiring.store_condition.as_ref());

        let mut gate = a_pass(&world, &purge);
        gate.write_or_hold(claim.clone(), naming_nothing_anyone_can_check())
            .expect("a write");
        gate.deadline_at = Instant::now() + deletion_reserve(PASS_DEADLINE) / 2;

        assert_eq!(
            gate.close_reading(),
            Err(PassFailure::PassDeadlineExceeded),
            "a claim that had to go is still in the index"
        );
        assert!(world.holds(&claim), "a deletion that cannot end began");
        world.lines.the_unfinished_deletion();
    }

    /// A purge that deletes one claim per name, and takes its time.
    struct SlowPurge(Duration);

    impl IndexPurgePort for SlowPurge {
        fn purge_repos_claims(
            &self,
            names: &BTreeSet<RepoName>,
        ) -> Result<PurgeReport, IndexStoreError> {
            std::thread::sleep(self.0);
            Ok(PurgeReport {
                claims_removed: names.len() as u64,
            })
        }

        fn probe(&self) -> ProbeOutcome {
            unreachable!("this test only deletes")
        }

        fn indexed_authors(&self) -> Result<BTreeSet<String>, IndexStoreError> {
            unreachable!("this test only deletes")
        }

        fn purge_author(&self, _bare_did: &str) -> Result<PurgeReport, IndexStoreError> {
            unreachable!("this test only deletes")
        }

        fn forget_repo_row(&self, _name: &RepoName) -> Result<(), IndexStoreError> {
            unreachable!("this test only deletes")
        }

        fn purge_unnameable_claims(&self) -> Result<PurgeReport, IndexStoreError> {
            unreachable!("this test only deletes")
        }

        fn last_claim_deletion_at(&self) -> Result<Option<i64>, IndexStoreError> {
            unreachable!("this test only deletes")
        }
    }

    /// Time that runs out between two calls keeps what the first one deleted,
    /// starts no second one, and reports how many names are still due.
    #[test]
    fn a_pass_out_of_time_between_two_deletions_reports_what_is_still_due() {
        let world = World::new();
        let still_due = 6;
        let names: BTreeSet<RepoName> = (0..NAMES_PER_DELETION + still_due)
            .map(|n| RepoName::parse_path(&format!("acme/r{n}")).expect("a name"))
            .collect();
        // Room for the reserve and one second more; the first call takes it.
        let slow = SlowPurge(Duration::from_millis(1_200));
        let purge = RunnerPurge::lent(&slow);
        let mut gate = a_pass(&world, &purge);
        gate.deadline_at =
            Instant::now() + deletion_reserve(PASS_DEADLINE) + Duration::from_secs(1);

        let deleted = gate.delete_claims_of(&names);

        assert_eq!(deleted.len(), NAMES_PER_DELETION);
        assert_eq!(gate.fault(), Some(PassFailure::PassDeadlineExceeded));
        let said = world.lines.the_unfinished_deletion();
        assert_eq!(said["names_due"], still_due);
        assert_eq!(said["claims_removed"], NAMES_PER_DELETION);
    }
}
