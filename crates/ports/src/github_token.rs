//! `github_token` — where the index pass reads the public-repo gate's token
//! from (ADR-016 D9, settled 2026-12-31: *on Lambda the token is read from SSM
//! when the pass starts, never from the function's configuration*). ASYNC
//! (network parameter store), like [`crate::RepoDidListSourcePort`].
//!
//! The pass asks at the START OF EVERY pass, so a token the operator replaces
//! works at the next pass with no deploy. Every way of having no token — no
//! setting, no parameter, access denied, an empty value — is the ONE answer
//! [`GithubTokenError`]: *GitHub does not answer* (ADR-016 D9). The pass then
//! runs, adds no claim about a repo, says so on its named event line, and the
//! 24-hour rule applies. It never fails for it.
//!
//! The value travels as a [`SecretToken`], which carries nothing of the token
//! into a `Debug`, a log line, an error or an answer.

use async_trait::async_trait;

use crate::{ProbeOutcome, SecretToken};

/// Why the gate has no token. It names the parameter, never a value: an error
/// of this type is logged, so it may carry no part of a token.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum GithubTokenError {
    /// No parameter is configured: this deployment asks GitHub nothing.
    #[error("no GitHub token parameter is configured")]
    NotConfigured,
    /// The parameter store refused the read, could not be reached, holds no
    /// such parameter, or holds a blank value.
    #[error("the GitHub token could not be read: {detail}")]
    Unavailable { detail: String },
}

/// The source of the gate's own token.
#[async_trait]
pub trait GithubTokenSourcePort: Send + Sync {
    /// Earned-Trust probe — see ADR-009 + `probe.rs`. A token that cannot be
    /// read is NOT a refused start: it is "GitHub does not answer", so this
    /// probe reports [`ProbeOutcome::Ok`] for a source it could reach at all.
    fn probe(&self) -> ProbeOutcome;

    /// The token as the operator saved it, read again for every pass.
    async fn current(&self) -> Result<SecretToken, GithubTokenError>;
}
