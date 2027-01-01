//! `adapter-github-visibility` — the public-repo gate, and nothing else
//! (ADR-016 D1, D8, D9).
//!
//! The one question this crate can ask GitHub: *is a public repo served under
//! exactly this name, and what is its `repo_id`?* It reads no file, no
//! contributor, no authority marker; it decides no ownership and holds no
//! store. That is what lets the two index programs link it while
//! `adapter-github` stays out of their dependency graph (C-OOS-8 as amended
//! 2026-12-31, ADR-016 D9).
//!
//! * [`public_repos_query`] / [`public_repos_variables`] / [`read_public_repos`]
//!   are PURE: the GraphQL question, its variables, and the reading of one
//!   answer, with the control repo of ADR-016 D8 in every request.
//! * [`GithubVisibilityGate`] is the EFFECT shell around them: one bounded
//!   `POST {base}/graphql` per batch of [`ports::PUBLIC_REPOS_PER_REQUEST`]
//!   names, with the token in the `Authorization` header and nowhere else.
//!
//! The web app reaches the same code through `adapter-github`, which now calls
//! this crate instead of carrying the gate itself: one authority for the gate,
//! no copy.

#![forbid(unsafe_code)]

mod github_visibility_gate;
mod public_repos_answer;
mod public_repos_query;

pub use github_visibility_gate::GithubVisibilityGate;
pub use public_repos_answer::read_public_repos;
pub use public_repos_query::{
    public_repos_query, public_repos_variables, PublicReposQuery, CONTROL_REPO,
};
// The token's type lives in `ports` (ADR-016 D9): the pass reads it through
// `ports::GithubTokenSourcePort`, and this crate is the one that spends it.
pub use ports::SecretToken;
