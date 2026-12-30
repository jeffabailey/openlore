//! `repo_facts` — the structured facts the pure signal detection reads.
//!
//! One type per file (nw-code-craftsmanship, File layout): [`RepoFacts`] is
//! the value the effect shell (`adapter-github`) reshapes a repo's public
//! GitHub answers into, and the sole input of
//! [`detect_signals`](crate::detect_signals). PURE: a plain value, no I/O.

/// The structured facts signal detection reads out of a real public repo.
///
/// The effect shell (`adapter-github::client::parse_repo_facts`) reshapes the
/// live `/repos/{owner}/{repo}` JSON into this pure value; `detect_signals`
/// then decides which signals fire — no I/O reaches this crate (WD-56).
///
/// RGSD-1 walking skeleton carries only what the `MemorySafetyLanguage` arm
/// needs: the primary `language` (absent when the API reports `null`) and the
/// `source_url` a language-derived signal names as its public evidence. Later
/// slices extend this with `has_cargo_lock`, `readme_bytes`, `tags`, … (design
/// §2).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RepoFacts {
    /// The repo's primary language as GitHub reports it (`Some("Rust")`), or
    /// `None` when the API returns `language: null` (e.g. an empty repo).
    pub language: Option<String>,
    /// The public GitHub URL of the repo — flows into a detected signal's
    /// `source_url` (and thus the candidate's evidence).
    pub source_url: String,
    /// The committed `Cargo.lock`'s public file URL (RGSD-2). `Some(url)` when
    /// the effect shell's `content_exists(owner, repo, "Cargo.lock")` probe
    /// returned 200 (a committed Cargo.lock — the dependency manifest is
    /// pinned); `None` when it returned 404 (absent). Flows into the
    /// [`ports::SignalKind::DependencyManifestPinned`] signal's `source_url` so the
    /// derived candidate names the Cargo.lock as its evidence (design §2/§3).
    pub cargo_lock_url: Option<String>,
    /// A semver-shaped tag name the repo publishes (RGSD-3). `Some(tag)` when
    /// the effect shell's `list_tags(owner, repo)` probe found at least one tag
    /// matching `is_semver_tag` (via [`crate::pick_semver_tag`]) — the repo follows
    /// semantic versioning in its release tags; `None` when it has no
    /// semver-shaped tag. One HALF of the [`ports::SignalKind::SemverAndChangelog`]
    /// CONJUNCTION (design §2).
    pub semver_tag: Option<String>,
    /// The committed `CHANGELOG.md`'s public file URL (RGSD-3). `Some(url)` when
    /// the effect shell's `content_exists(owner, repo, "CHANGELOG.md")` probe
    /// returned 200 (a committed CHANGELOG); `None` when it returned 404
    /// (absent). The OTHER half of the [`ports::SignalKind::SemverAndChangelog`]
    /// CONJUNCTION, and the emitted signal's `source_url` so the derived
    /// candidate names the CHANGELOG as its evidence (design §2/§3).
    pub changelog_url: Option<String>,
    /// The repo's README size in bytes (RGSD-4). `Some(bytes)` when the effect
    /// shell's `fetch_readme(owner, repo)` probe found a README (`GET
    /// /repos/{o}/{r}/readme` -> 200 carries the file `size`); `None` when the
    /// repo has no README (404). One disjunct of the
    /// [`ports::SignalKind::DocsPresentAndSubstantial`] DISJUNCTION: a README fires the
    /// signal only when it is SUBSTANTIAL (`bytes >= README_SUBSTANTIAL_BYTES`).
    pub readme_bytes: Option<u64>,
    /// The README's public file URL (RGSD-4). `Some(url)` alongside
    /// `readme_bytes` when a README was found; flows into the
    /// [`ports::SignalKind::DocsPresentAndSubstantial`] signal's `source_url` when the
    /// README disjunct fires, so the derived candidate names the README as its
    /// evidence (design section 3).
    pub readme_url: Option<String>,
    /// The `docs/` directory's public URL (RGSD-4). `Some(url)` when the effect
    /// shell's `content_exists(owner, repo, "docs")` probe returned 200 (a
    /// `docs/` directory is present); `None` when it returned 404 (absent). The
    /// OTHER disjunct of the [`ports::SignalKind::DocsPresentAndSubstantial`]
    /// DISJUNCTION -- a `docs/` dir alone fires the signal even without a
    /// substantial README (design section 2/5).
    pub docs_url: Option<String>,
    /// The `.github/workflows` CI directory's public URL (RGSD-5). `Some(url)`
    /// when the effect shell's `content_exists(owner, repo, ".github/workflows")`
    /// probe returned 200 (the repo runs CI workflows); `None` when it returned
    /// 404 (absent). One disjunct of the [`ports::SignalKind::TestRatioOrCiMatrix`]
    /// DISJUNCTION -- CI workflows alone fire the signal (design section 2/5).
    /// Reuses the RGSD-2 `content_exists` probe (no new effect method).
    pub ci_workflows_url: Option<String>,
    /// The `tests/` directory's public URL (RGSD-5). `Some(url)` when the effect
    /// shell's `content_exists(owner, repo, "tests")` probe returned 200 (the
    /// repo invests in a test suite); `None` when it returned 404 (absent). The
    /// OTHER disjunct of the [`ports::SignalKind::TestRatioOrCiMatrix`] DISJUNCTION -- a
    /// `tests/` dir alone fires the signal even without CI workflows (design
    /// section 2/5). The deferred "test/source ratio > 0.5" precision (a full
    /// recursive tree walk) is NOT claimed; the cheap directory-presence proxy is
    /// used.
    pub tests_dir_url: Option<String>,
    /// Default branch name from `/repos/{o}/{r}` (e.g. `"main"`), used to
    /// build accurate blob/tree evidence URLs from `tree_paths` (ADR-093).
    pub default_branch: Option<String>,
    /// Repository `topics` from `/repos/{o}/{r}` (ADR-093).
    pub topics: Vec<String>,
    /// Language names from `/repos/{o}/{r}/languages` (ADR-093).
    pub languages: Vec<String>,
    /// Relative paths returned by `GET /repos/{o}/{r}/git/trees/HEAD?recursive=1` (ADR-093).
    pub tree_paths: Vec<String>,
    /// Whether GitHub truncated the recursive tree response (`truncated: true`).
    pub tree_truncated: bool,
    /// Public URL of `CONTRIBUTING.md` from `/community/profile`, if present.
    pub community_contributing_url: Option<String>,
    /// Public URL of `SECURITY.md` from `/community/profile`, if present.
    pub community_security_url: Option<String>,
}
