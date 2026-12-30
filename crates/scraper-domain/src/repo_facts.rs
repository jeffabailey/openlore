//! `repo_facts` — the structured facts the pure signal detection reads.
//!
//! One type per file (nw-code-craftsmanship, File layout): [`RepoFacts`] is
//! the value the effect shell (`adapter-github`) reshapes a repo's public
//! GitHub answers into, and the sole input of
//! [`detect_signals`](crate::detect_signals). PURE: a plain value, no I/O.

use crate::file_contents::FileContents;

/// The structured facts signal detection reads out of a real public repo.
///
/// The effect shell (`adapter-github::client::parse_repo_facts`) reshapes the
/// live public answers into this pure value; `detect_signals` then decides
/// which signals fire — no I/O reaches this crate (WD-56).
///
/// Every field is evidence a reader could check for themselves (ADR-015 D2):
/// how much of the code each language is, which files the repo holds, and
/// which topics its owner declared. A fact that was not read is absent, and an
/// absent fact fires nothing — a rule never guesses (ADR-015 D2, Silence).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RepoFacts {
    /// The public GitHub URL of the repo — the evidence a share rule names,
    /// and the base every file URL is built from.
    pub source_url: String,
    /// Default branch name from `/repos/{o}/{r}` (e.g. `"main"`), used to
    /// build blob/tree evidence URLs from `tree_paths`.
    pub default_branch: Option<String>,
    /// Repository `topics` from `/repos/{o}/{r}`. A declared topic is how an
    /// owner states a philosophy no file can prove (ADR-015 D2, last row).
    pub topics: Vec<String>,
    /// How many bytes of each language GitHub counted, from
    /// `GET /repos/{o}/{r}/languages`, in the order it served them. EMPTY
    /// when nothing was counted (an empty repo, or the read did not happen),
    /// and then every share rule is silent: a share cannot be measured
    /// against nothing (ADR-015 D2, Share + Silence).
    pub language_bytes: Vec<(String, u64)>,
    /// Relative paths from `GET /repos/{o}/{r}/git/trees/{ref}?recursive=1`.
    pub tree_paths: Vec<String>,
    /// Whether GitHub cut the file list short (`truncated: true`). A path
    /// that is missing from a cut-short list proves nothing, which is why a
    /// cut-short scan withdraws no suggestion (ADR-015 D3/D4).
    pub tree_truncated: bool,
    /// The committed root `Cargo.lock`'s public file URL, from the
    /// single-file probe the shell runs when GitHub lists no files at all.
    /// `Some(url)` means a lockfile sits at the repo root, which is what
    /// dependency-pinning asks for (ADR-015 D2, Place).
    pub cargo_lock_url: Option<String>,
    /// The version tags the repo published, from `GET /repos/{o}/{r}/tags`, in
    /// the order GitHub served them. Three or more RELEASED versions are half
    /// of what semantic-versioning asks for (ADR-015 D2); an empty list is
    /// silence, never "no releases".
    pub tags: Vec<String>,
    /// What the files the scan asked for HOLD (ADR-015 D3). `NotRead` when no
    /// contents were read at all — no token, or the one request failed — and
    /// then every content rule is silent. A file the read skipped is absent
    /// from the map, which is the same silence for that file alone.
    pub contents: FileContents,
}
