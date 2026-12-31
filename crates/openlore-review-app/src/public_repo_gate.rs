//! The public-repo gate's effect shell (ADR-016 D1, I-PUB-1): the 5-minute
//! memory the composition root holds, and the ONE GitHub read that fills it.
//!
//! The decision itself is pure and lives in
//! `review_domain::public_repo`; this module only asks GitHub and remembers.
//! Nothing stored ever makes a repo public: a failed request is NOT held, and
//! the answer handed back for a name GitHub did not confirm is the absence of
//! that name, so every page that asks fails closed on its own.
//!
//! The lock is held to read the memory and again to write it, never across
//! the GitHub request: a page read must not block every other page while
//! GitHub is slow.

use std::sync::{Mutex, PoisonError};

use ports::{PublicRepoGatePort, RepoName};
use review_domain::public_repo::{ClaimRepos, GateMemory, PublicRepoAnswer};

use crate::limiter::unix_now;

/// What GitHub has said about repo names in the last 5 minutes.
#[derive(Default)]
pub(crate) struct PublicRepoGate {
    memory: Mutex<GateMemory>,
    /// The `gate_holds_nothing` test fault: every answer is used once and
    /// dropped. Always `false` in a release build.
    holds_nothing: bool,
}

impl PublicRepoGate {
    /// A gate that asks GitHub every time (the test fault).
    #[cfg(debug_assertions)]
    pub(crate) fn holding_nothing() -> Self {
        Self {
            holds_nothing: true,
            ..Self::default()
        }
    }

    /// Which of `names` GitHub says are public right now (ADR-016 D1).
    ///
    /// A name answered less than 5 minutes ago is not asked about again. A
    /// name GitHub refuses, or does not answer for, is simply absent from
    /// the answer — the caller cannot tell "private" from "GitHub is down",
    /// and must hide the repo either way.
    pub(crate) async fn public(
        &self,
        gate: &dyn PublicRepoGatePort,
        names: &[RepoName],
    ) -> PublicRepoAnswer {
        if names.is_empty() {
            return PublicRepoAnswer::nothing();
        }
        let now = unix_now();
        let (held, ask) = self.memory().fresh(names, now);
        if ask.is_empty() {
            return held;
        }
        let Ok(answer) = gate.public_repos(&ask).await else {
            // GitHub did not answer. Nothing is held (ADR-016 D1), and the
            // names of this batch stay out of the answer: they do not show.
            return held;
        };
        {
            let mut memory = self.memory();
            let held_now = std::mem::take(&mut *memory);
            *memory = held_now.stored(&answer, now);
        }
        let (fresh, _) = self.memory().fresh(names, now);
        if self.holds_nothing {
            *self.memory() = GateMemory::default();
        }
        fresh
    }

    /// One answer for every repo the texts of `claims` could name
    /// (ADR-016 D3). The ONE place a page turns "what I am about to
    /// render" into the gate's single question: load the names, ask once,
    /// then partition the rows with the answer. A page that asks per row
    /// would ask GitHub per row, and a page that builds its own name list
    /// can forget a text; both are why this lives here and not in a route.
    pub(crate) async fn for_claims(
        &self,
        gate: &dyn PublicRepoGatePort,
        claims: &[ClaimRepos],
    ) -> PublicRepoAnswer {
        let mut names: Vec<RepoName> = claims
            .iter()
            .flat_map(|claim| claim.names().cloned().collect::<Vec<_>>())
            .collect();
        names.sort();
        names.dedup();
        self.public(gate, &names).await
    }

    /// The gate's clock: when a read that may be held starts.
    pub(crate) fn now(&self) -> u64 {
        unix_now()
    }

    /// Hold what a LIVE details read just said: GitHub served this repo with
    /// `private: false` (ADR-014 D3), which is the gate's own question
    /// already answered. The next view inside the 5 minutes then asks
    /// nothing (ADR-016 D1). Only a finished read may be held: a caller
    /// whose harvest answered "private" holds nothing. `asked_at` is when the
    /// read STARTED, so a slow scan does not stretch the 5 minutes.
    pub(crate) fn hold_served(&self, repo: ports::PublicRepo, asked_at: u64) {
        if self.holds_nothing {
            return;
        }
        let Some(name) = RepoName::parse_path(&repo.full_name) else {
            return;
        };
        let answer = ports::PublicRepos {
            answered: [name.clone()].into(),
            public: [(name, repo)].into(),
            ..Default::default()
        };
        let mut memory = self.memory();
        let held = std::mem::take(&mut *memory);
        *memory = held.stored(&answer, asked_at);
    }

    /// Hold what a LIVE read just found instead: GitHub serves nothing
    /// public under this name (it is gone, or no longer called public).
    /// That is the gate's own question answered in the negative: the name
    /// is answered and absent from `public`, so every page fails closed on
    /// it instead of naming, for five more minutes, a repo GitHub has
    /// stopped disclosing (ADR-016 I-PUB-1).
    ///
    /// `asked_at` is when the read STARTED — both so a slow harvest does
    /// not stretch the five minutes, and because
    /// [`GateMemory::stored`](review_domain::public_repo::GateMemory::stored)
    /// keeps the answer asked LATER: a gate request still in flight across
    /// this read cannot put "public" back. What it does NOT do is reach a
    /// page already rendering, or any other process.
    pub(crate) fn hold_refused(&self, full_name: &str, asked_at: u64) {
        if self.holds_nothing {
            return;
        }
        let Some(name) = RepoName::parse_path(full_name) else {
            return;
        };
        let answer = ports::PublicRepos {
            answered: [name].into(),
            ..Default::default()
        };
        let mut memory = self.memory();
        let held = std::mem::take(&mut *memory);
        *memory = held.stored(&answer, asked_at);
    }

    /// Hold what a SWEEP just learnt (ADR-016 D8): the same answer the
    /// store was swept with, so the pages agree with the store at once and
    /// ask GitHub nothing again for five minutes. A sweep that GitHub did
    /// not answer holds nothing, because it reaches this with no answer.
    pub(crate) fn hold_answer(&self, answer: &ports::PublicRepos, asked_at: u64) {
        if self.holds_nothing {
            return;
        }
        let mut memory = self.memory();
        let held = std::mem::take(&mut *memory);
        *memory = held.stored(answer, asked_at);
    }

    /// What the gate holds about `names` at `now` — read by the tests of
    /// the sweep, which must see that an answer is held under the moment
    /// the ASKING started (ADR-016 D1).
    #[cfg(test)]
    pub(crate) fn held(&self, names: &[RepoName], now: u64) -> PublicRepoAnswer {
        self.memory().fresh(names, now).0
    }

    fn memory(&self) -> std::sync::MutexGuard<'_, GateMemory> {
        self.memory.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
