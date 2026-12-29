//! `repo_profile` — what GitHub says one public repo IS (ADR-014 D3).
//!
//! The public repo page shows a repo's description, website, topics,
//! language, counts, license and last push. None of that decides authority,
//! so it does NOT belong on [`RepoFacts`](crate::RepoFacts) — that type is
//! authority evidence with ten-odd construction sites, and display data must
//! never decide who may sign (ADR-014 §3). `RepoProfile` carries the facts
//! BESIDE the display fields: one `GET /repos/{owner}/{name}` body, reshaped
//! once, identity still read by the one strict parser.

use crate::RepoFacts;

/// One public repo as `GET /repos/{owner}/{name}` serves it (ADR-014 D3).
///
/// Optional fields are the ones GitHub serves as `null` or `""` when the
/// owner left them blank; a license GitHub could not identify
/// (`NOASSERTION`) is `None`, not a licence named "NOASSERTION".
/// `owner_avatar_url` and `homepage` are RAW GitHub strings: a renderer
/// admits them through `safe_http_url` (ADR-014 D8) before linking them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepoProfile {
    /// Identity and authority facts, from the one strict repo parser.
    pub facts: RepoFacts,
    pub description: Option<String>,
    pub homepage: Option<String>,
    pub language: Option<String>,
    pub topics: Vec<String>,
    /// The licence's SPDX id, when GitHub identified one.
    pub license: Option<String>,
    pub stars: u64,
    pub forks: u64,
    /// RFC 3339 time of the last push, verbatim.
    pub pushed_at: Option<String>,
    /// The owner's public avatar, as the repo's own body names it (no
    /// second request).
    pub owner_avatar_url: Option<String>,
}
