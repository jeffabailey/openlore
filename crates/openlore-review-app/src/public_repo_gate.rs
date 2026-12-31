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

use ports::{GithubPort, RepoName};
use review_domain::public_repo::{GateMemory, PublicRepoAnswer};

use crate::limiter::unix_now;

/// What GitHub has said about repo names in the last 5 minutes.
#[derive(Default)]
pub(crate) struct PublicRepoGate(Mutex<GateMemory>);

impl PublicRepoGate {
    /// Which of `names` GitHub says are public right now (ADR-016 D1).
    ///
    /// A name answered less than 5 minutes ago is not asked about again. A
    /// name GitHub refuses, or does not answer for, is simply absent from
    /// the answer — the caller cannot tell "private" from "GitHub is down",
    /// and must hide the repo either way.
    pub(crate) async fn public(
        &self,
        github: &dyn GithubPort,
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
        let Ok(answer) = github.public_repos(&ask).await else {
            // GitHub did not answer. Nothing is held (ADR-016 D1), and the
            // names of this batch stay out of the answer: they do not show.
            return held;
        };
        {
            let mut memory = self.memory();
            let held_now = std::mem::take(&mut *memory);
            *memory = held_now.stored(&ask, &answer, now);
        }
        let (fresh, _) = self.memory().fresh(names, now);
        fresh
    }

    fn memory(&self) -> std::sync::MutexGuard<'_, GateMemory> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
