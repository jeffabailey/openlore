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
    composed_after_takeover, decide, refuses_a_held_claim, ClaimsAction, Held, NameAnswer,
    RowAction,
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

/// How long one gate request may take (the gate crate's own timeout). A
/// request that cannot end before the pass's deadline is not started.
const GATE_REQUEST_BUDGET: Duration = Duration::from_secs(10);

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
        for name in refused {
            self.delete_claims_of(&name);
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
            match purge.purge_unnameable_claims() {
                Ok(report) => self.claims_removed += report.claims_removed,
                Err(err) => self.store_failed("delete the claims nobody can check", &err),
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
                self.delete_claims_of(name);
            }
            match decided.row {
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

    /// Delete the claims of one name. A pass that cannot delete them — for
    /// a store failure or for want of the purge capability — must not end as
    /// a good pass: a private repo would stay in the index.
    fn delete_claims_of(&mut self, name: &RepoName) {
        let Some(purge) = self.purge else {
            self.cannot_delete();
            return;
        };
        match purge.purge_repo_claims(name) {
            Ok(report) => self.claims_removed += report.claims_removed,
            Err(err) => self.store_failed("delete the claims about a repo", &err),
        }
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

/// The pass's own clock, moved on by the TEST-ONLY offset in a debug build
/// (ADR-016 D9; the configuration refuses that seam in a release build, so
/// the offset is always zero there).
fn now_secs(wiring: &IndexerWiring) -> i64 {
    wiring
        .clock
        .now_utc()
        .timestamp()
        .saturating_add(wiring.gate_clock_offset_secs)
}
