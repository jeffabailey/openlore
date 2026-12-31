//! `public_repo` — the PURE half of the public-repo gate (ADR-016 D1/D2,
//! I-PUB-1).
//!
//! No page of this app may print the name of a GitHub repo unless GitHub
//! said, at most 5 minutes before, that the repo is public — the repo's own
//! owner included. Hiding is the default, and it is the default by
//! construction, not by remembering to check:
//!
//! - [`PublicRepoAnswer`] is the ONLY thing that can turn a [`RepoName`]
//!   into a [`ShownRepo`], and a `ShownRepo`'s field is private to this
//!   module, so no other module of `review-domain` — and no handler — can
//!   build one out of a string it happens to hold.
//! - A name the answer does not carry is NOT public. An empty answer is what
//!   "GitHub did not say" looks like, so an outage hides every repo rather
//!   than showing one (fail closed, ADR-016 D1).
//! - Which names a claim carries is decided HERE, over the subject and every
//!   other text a page renders of it ([`ClaimRepos::of`]), and not by the
//!   authority gate's `requirement`: that one answers `Exempt` for a counter
//!   or a retraction, which would let a counter-claim carry an unchecked
//!   repo name onto a page.
//!
//! The decision is pure and total: the request to GitHub and the 5-minute
//! memory are the app's (`public_repo_gate`), and this module never sees
//! them.

use std::collections::{BTreeMap, BTreeSet};

use ports::{PublicRepo, RepoName};

/// The host whose addresses name GitHub repos, and the `www.` form of it.
const GITHUB_HOSTS: [&str; 2] = ["github.com", "www.github.com"];

/// What GitHub said, at most 5 minutes ago, about the names that were asked
/// about (ADR-016 D1).
///
/// A name that is absent is not known to be public — which is also what a
/// failed request looks like, since a failure never becomes an answer
/// ([`PublicRepoAnswer::nothing`]).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PublicRepoAnswer {
    public: BTreeMap<RepoName, PublicRepo>,
}

impl PublicRepoAnswer {
    /// GitHub said nothing: no repo is known to be public. What an outage,
    /// a rate limit, a refused token and "nobody asked yet" all give.
    pub fn nothing() -> Self {
        Self::default()
    }

    /// The answer GitHub gave, by the name asked for.
    pub fn of(public: BTreeMap<RepoName, PublicRepo>) -> Self {
        Self { public }
    }

    /// Whether GitHub said this repo is public.
    pub fn is_public(&self, name: &RepoName) -> bool {
        self.public.contains_key(name)
    }

    /// The repo, as a page may name it — `None` when GitHub did not say it
    /// is public. The ONLY way a [`ShownRepo`] comes into being.
    pub fn shown(&self, name: &RepoName) -> Option<ShownRepo> {
        self.public.get(name).map(|repo| ShownRepo {
            full_name: repo.full_name.clone(),
            repo_id: repo.repo_id,
        })
    }
}

/// A repo name a page is allowed to print (ADR-016 D2).
///
/// The field is private to this module and no constructor takes a string,
/// so the only path to one runs through [`PublicRepoAnswer::shown`] — a page
/// that takes a `ShownRepo` instead of a `&str` cannot be given an unchecked
/// name by mistake. The spelling is GitHub's own `nameWithOwner`, never the
/// one a claim happened to carry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShownRepo {
    full_name: String,
    repo_id: u64,
}

impl ShownRepo {
    /// `owner/name` as GitHub spells it.
    pub fn full_name(&self) -> &str {
        &self.full_name
    }

    /// GitHub's immutable numeric id.
    pub fn repo_id(&self) -> u64 {
        self.repo_id
    }
}

/// What a claim's subject names (ADR-016 D2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SubjectNames {
    /// A GitHub account, or a subject outside GitHub: it names no repo and
    /// shows as it does today. GitHub accounts are public.
    NoRepo,
    /// This repo: the claim shows only while GitHub says it is public.
    Repo(RepoName),
    /// A `github:` subject that names neither an account nor a repo
    /// (`github:`, `github:a/b/c`, `github:-x`): it NEVER shows. Fail
    /// closed — an unreadable name is not a safe name.
    Never,
}

/// What the texts of one claim need before a page may render them
/// (ADR-016 D2).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ClaimRepos {
    /// A `github:` subject naming neither an account nor a repo: no answer
    /// can let this claim show.
    never: bool,
    /// Every repo any rendered text of the claim names.
    repos: BTreeSet<RepoName>,
}

impl ClaimRepos {
    /// The repos the claim's `subject` and every `other` text a page renders
    /// of it name. `other` is the evidence links, the headline, the title —
    /// every string that reaches the response.
    pub fn of(subject: &str, other: &[&str]) -> Self {
        let mut repos = BTreeSet::new();
        let never = match subject_names(subject) {
            SubjectNames::Never => true,
            SubjectNames::Repo(name) => {
                repos.insert(name);
                false
            }
            SubjectNames::NoRepo => false,
        };
        for text in other {
            repos.extend(addressed_repos(text));
        }
        Self { never, repos }
    }

    /// The names a gate must ask GitHub about before this claim can show.
    pub fn names(&self) -> impl Iterator<Item = &RepoName> {
        self.repos.iter()
    }

    /// Whether a page may render this claim, given what GitHub said. Every
    /// repo any of its texts names must be public; a subject that names no
    /// readable GitHub target never shows.
    pub fn shows(&self, answer: &PublicRepoAnswer) -> bool {
        !self.never && self.repos.iter().all(|name| answer.is_public(name))
    }
}

/// What `subject` names (ADR-016 D2). PURE and total.
///
/// `github:` in any letter case is read as GitHub; a `github.com` web
/// address in any scheme and letter case is read as the repo it addresses.
/// A trailing `.git` and percent-encoding are undone first, so
/// `GitHub:Owner%2FRepo.git` and `github:owner/repo` name one repo.
pub fn subject_names(subject: &str) -> SubjectNames {
    if let Some(path) = github_scheme_path(subject) {
        let path = normalized_path(path);
        if let Some(name) = RepoName::parse_path(&path) {
            return SubjectNames::Repo(name);
        }
        // `github:<login>` names an account, which is public on GitHub.
        if !path.contains('/') && is_account_path(&path) {
            return SubjectNames::NoRepo;
        }
        return SubjectNames::Never;
    }
    match addressed_repos(subject).into_iter().next() {
        Some(name) => SubjectNames::Repo(name),
        None => SubjectNames::NoRepo,
    }
}

/// Every repo a `github.com` address inside `text` names, in any scheme and
/// any letter case. A person's page, a gist or a short address names none.
pub fn addressed_repos(text: &str) -> Vec<RepoName> {
    let lowered = text.to_ascii_lowercase();
    let mut found = Vec::new();
    for host in GITHUB_HOSTS {
        let needle = format!("{host}/");
        let mut from = 0;
        while let Some(at) = lowered[from..].find(&needle) {
            let start = from + at + needle.len();
            from = start;
            if let Some(name) = repo_at(&text[start.min(text.len())..]) {
                found.push(name);
            }
        }
    }
    found
}

/// The repo the first two path segments of `rest` name.
fn repo_at(rest: &str) -> Option<RepoName> {
    let end = rest
        .find(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '<' | '>' | '?' | '#'))
        .unwrap_or(rest.len());
    let path = normalized_path(rest[..end].trim_end_matches('/'));
    let mut parts = path.split('/');
    let owner = parts.next()?;
    let name = parts.next()?;
    RepoName::parse(owner, name)
}

/// The path after a `github:` scheme in any letter case; `None` for any
/// other subject. Mirrors the authority gate's own scheme reading.
fn github_scheme_path(subject: &str) -> Option<&str> {
    let (scheme, path) = subject.split_once(':')?;
    scheme.eq_ignore_ascii_case("github").then_some(path)
}

/// Percent-encoding undone once and a trailing `.git` dropped: the forms a
/// repo name arrives in that still name one repo (ADR-016 §3).
///
/// A trailing SLASH is not dropped here. In a web address it ends the path
/// and means nothing (`repo_at` drops it); in a `github:` subject
/// `github:owner/` names no repo and no account, and fails closed.
fn normalized_path(path: &str) -> String {
    let decoded = percent_decoded(path);
    match decoded.strip_suffix(".git") {
        Some(shorter) if !shorter.is_empty() && !shorter.ends_with('/') => shorter.to_string(),
        _ => decoded,
    }
}

/// `%XX` decoded ONCE. A sequence that is not two hex digits is left as it
/// stands: a name nobody can read is refused later, never guessed at.
fn percent_decoded(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).ok();
            if let Some(byte) = hex.and_then(|h| u8::from_str_radix(h, 16).ok()) {
                if byte.is_ascii() {
                    out.push(byte as char);
                    i += 3;
                    continue;
                }
            }
        }
        out.push(bytes[i] as char);
        i += 1;
    }
    out
}

/// Whether a one-segment `github:` path names an account. A repo name is
/// the strictest of the two rules GitHub has, so a path that is not a
/// readable login is `Never`, not an account.
fn is_account_path(path: &str) -> bool {
    (1..=39).contains(&path.len())
        && path.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
        && !path.starts_with('-')
        && !path.ends_with('-')
}

/// How long one gate answer, positive or negative, may be reused
/// (ADR-016 D1).
pub const GATE_LIFETIME_SECS: u64 = 300;

/// How many names the gate remembers at once; the one answered longest ago
/// goes first (ADR-016 D1).
pub const GATE_MAX_NAMES: usize = 5_000;

/// What GitHub said about one name, and when.
#[derive(Debug, Clone, PartialEq, Eq)]
struct HeldAnswer {
    at: u64,
    public: Option<PublicRepo>,
}

/// The gate's 5-minute memory, as a VALUE (ADR-016 D1). PURE.
///
/// It holds negatives as well as positives, so a repo nobody may see is not
/// asked about once per page. A FAILED request is never stored: only an
/// answer GitHub actually gave reaches [`GateMemory::stored`], which is why
/// an outage cannot fill the memory with "not public" and then keep a repo
/// hidden after GitHub comes back.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GateMemory {
    held: BTreeMap<RepoName, HeldAnswer>,
}

impl GateMemory {
    /// What is still fresh at `now`, for the names asked about: the answer
    /// so far, and the names GitHub must still be asked about.
    pub fn fresh(&self, names: &[RepoName], now: u64) -> (PublicRepoAnswer, Vec<RepoName>) {
        let mut public = BTreeMap::new();
        let mut ask = Vec::new();
        for name in names {
            match self.held.get(name) {
                Some(held) if now.saturating_sub(held.at) < GATE_LIFETIME_SECS => {
                    if let Some(repo) = &held.public {
                        public.insert(name.clone(), repo.clone());
                    }
                }
                _ => ask.push(name.clone()),
            }
        }
        (PublicRepoAnswer::of(public), ask)
    }

    /// Hold what GitHub answered at `now` for every name it was asked about:
    /// the repos it named public, and a negative for each other name.
    #[must_use]
    pub fn stored(
        mut self,
        asked: &[RepoName],
        answer: &BTreeMap<RepoName, PublicRepo>,
        now: u64,
    ) -> Self {
        for name in asked {
            self.held.insert(
                name.clone(),
                HeldAnswer {
                    at: now,
                    public: answer.get(name).cloned(),
                },
            );
        }
        while self.held.len() > GATE_MAX_NAMES {
            let Some(oldest) = self
                .held
                .iter()
                .min_by_key(|(name, held)| (held.at, (*name).clone()))
                .map(|(name, _)| name.clone())
            else {
                break;
            };
            self.held.remove(&oldest);
        }
        self
    }

    /// How many names are held.
    pub fn len(&self) -> usize {
        self.held.len()
    }

    pub fn is_empty(&self) -> bool {
        self.held.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn answer(names: &[(&str, u64)]) -> PublicRepoAnswer {
        PublicRepoAnswer::of(
            names
                .iter()
                .map(|(full, id)| {
                    let name = RepoName::parse_path(full).expect("a repo name");
                    (
                        name.clone(),
                        PublicRepo {
                            repo_id: *id,
                            full_name: full.to_string(),
                        },
                    )
                })
                .collect(),
        )
    }

    fn repo(full: &str) -> RepoName {
        RepoName::parse_path(full).expect("a repo name")
    }

    /// ADR-016 D1: a name the answer does not carry is not public, and an
    /// answer GitHub never gave shows nothing at all.
    #[test]
    fn a_name_github_did_not_confirm_is_never_shown() {
        let said = answer(&[("priyaraman/tidepool", 7)]);
        assert!(said.is_public(&repo("priyaraman/tidepool")));
        assert!(said.shown(&repo("PriyaRaman/TidePool")).is_some());
        assert!(!said.is_public(&repo("acme/secret")));
        assert!(said.shown(&repo("acme/secret")).is_none());
        assert!(!PublicRepoAnswer::nothing().is_public(&repo("priyaraman/tidepool")));
        assert!(PublicRepoAnswer::nothing()
            .shown(&repo("priyaraman/tidepool"))
            .is_none());
    }

    /// ADR-016 D2: a page prints GitHub's own spelling, not the claim's.
    #[test]
    fn a_shown_repo_carries_githubs_own_spelling() {
        let said = answer(&[("priyaraman/tidepool", 7)]);
        let shown = said.shown(&repo("PRIYARAMAN/TIDEPOOL")).expect("shown");
        assert_eq!(shown.full_name(), "priyaraman/tidepool");
        assert_eq!(shown.repo_id(), 7);
    }

    /// ADR-016 D2, the subject table, row by row.
    // bypass: the table IS a closed set of subject shapes; one case per row.
    #[test]
    fn the_subject_table_decides_what_a_subject_names() {
        assert_eq!(
            subject_names("github:priyaraman/tidepool"),
            SubjectNames::Repo(repo("priyaraman/tidepool"))
        );
        assert_eq!(
            subject_names("GitHub:PriyaRaman/TidePool"),
            SubjectNames::Repo(repo("priyaraman/tidepool"))
        );
        assert_eq!(subject_names("github:priyaraman"), SubjectNames::NoRepo);
        assert_eq!(subject_names("did:plc:dmitri"), SubjectNames::NoRepo);
        assert_eq!(subject_names("github:"), SubjectNames::Never);
        assert_eq!(subject_names("github:a/b/c"), SubjectNames::Never);
        assert_eq!(subject_names("github:-nope"), SubjectNames::Never);
        assert_eq!(subject_names("github:owner/"), SubjectNames::Never);
        // A trailing slash ends a web address; in a `github:` subject it is
        // not a shape the lexicon knows, so it fails closed.
        assert_eq!(
            subject_names("github:priyaraman/tidepool/"),
            SubjectNames::Never
        );
        for address in [
            "https://github.com/priyaraman/tidepool",
            "HTTPS://GitHub.com/PriyaRaman/TidePool",
            "http://www.github.com/priyaraman/tidepool/",
            "git://github.com/priyaraman/tidepool.git",
            "github.com/priyaraman/tidepool",
        ] {
            assert_eq!(
                subject_names(address),
                SubjectNames::Repo(repo("priyaraman/tidepool")),
                "{address}"
            );
        }
        // A person's GitHub page addresses no repo.
        assert_eq!(
            subject_names("https://github.com/priyaraman"),
            SubjectNames::NoRepo
        );
    }

    /// ADR-016 §3: the unexpected forms still name the repo they name.
    #[test]
    fn percent_encoding_and_a_trailing_git_still_name_the_repo() {
        for subject in [
            "github:priyaraman%2Ftidepool",
            "github:priyaraman/tidepool.git",
            "github:PriyaRaman%2FTidePool.git",
        ] {
            assert_eq!(
                subject_names(subject),
                SubjectNames::Repo(repo("priyaraman/tidepool")),
                "{subject}"
            );
        }
    }

    /// ADR-016 D2: every rendered text counts, the evidence links included.
    #[test]
    fn a_repo_named_only_by_an_evidence_link_is_checked_too() {
        let claim = ClaimRepos::of(
            "github:priyaraman",
            &["https://github.com/acme/secret/blob/main/README.md"],
        );
        assert_eq!(
            claim.names().cloned().collect::<Vec<_>>(),
            vec![repo("acme/secret")]
        );
        assert!(!claim.shows(&answer(&[("priyaraman/tidepool", 7)])));
        assert!(claim.shows(&answer(&[("acme/secret", 9)])));
    }

    /// ADR-016 D2: a counter or a retraction carries no unchecked name —
    /// the decision is over the texts, never over the claim's kind.
    #[test]
    fn a_counter_claim_about_a_private_repo_does_not_show() {
        let claim = ClaimRepos::of("github:acme/secret", &["https://github.com/acme/secret"]);
        assert!(!claim.shows(&PublicRepoAnswer::nothing()));
        assert!(claim.shows(&answer(&[("acme/secret", 1)])));
    }

    /// ADR-016 D1: an answer is reused for 5 minutes and no longer, a
    /// negative as well as a positive.
    #[test]
    fn an_answer_is_reused_for_five_minutes_and_no_longer() {
        let names = vec![repo("priyaraman/tidepool"), repo("acme/secret")];
        let said = answer(&[("priyaraman/tidepool", 7)]);
        let memory = GateMemory::default().stored(
            &names,
            &BTreeMap::from([(
                repo("priyaraman/tidepool"),
                PublicRepo {
                    repo_id: 7,
                    full_name: "priyaraman/tidepool".to_string(),
                },
            )]),
            1_000,
        );
        let (held, ask) = memory.fresh(&names, 1_000 + GATE_LIFETIME_SECS - 1);
        assert_eq!(held, said, "both answers stay held");
        assert!(ask.is_empty(), "nothing needs asking again: {ask:?}");
        let (held, ask) = memory.fresh(&names, 1_000 + GATE_LIFETIME_SECS);
        assert_eq!(held, PublicRepoAnswer::nothing());
        assert_eq!(ask, names, "a stale answer is asked about again");
    }

    /// ADR-016 D1: the memory holds at most 5,000 names, the one answered
    /// longest ago going first.
    #[test]
    fn the_memory_holds_at_most_five_thousand_names() {
        let mut memory = GateMemory::default();
        let first = repo("owner0/repo0");
        for n in 0..=GATE_MAX_NAMES {
            let name = RepoName::parse(&format!("owner{n}"), &format!("repo{n}")).expect("a name");
            memory = memory.stored(&[name], &BTreeMap::new(), 1_000 + n as u64);
        }
        assert_eq!(memory.len(), GATE_MAX_NAMES);
        let (_, ask) = memory.fresh(std::slice::from_ref(&first), 1_000);
        assert_eq!(ask, vec![first], "the oldest answer went first");
    }

    proptest! {
        /// ADR-016 §4: for ANY claim texts and ANY answer, a claim shows
        /// only when every repo its texts name is in the answer.
        #[test]
        fn a_claim_shows_only_when_every_repo_it_names_is_public(
            owner in "[a-z][a-z0-9-]{0,10}[a-z0-9]",
            name in "[a-z][a-z0-9-]{0,10}[a-z0-9]",
            other_owner in "[a-z][a-z0-9-]{0,10}[a-z0-9]",
            other_name in "[a-z][a-z0-9-]{0,10}[a-z0-9]",
            subject_public: bool,
            evidence_public: bool,
        ) {
            let subject_repo = format!("{owner}/{name}");
            let evidence_repo = format!("{other_owner}/{other_name}");
            let mut said: Vec<(&str, u64)> = Vec::new();
            if subject_public { said.push((subject_repo.as_str(), 1)); }
            if evidence_public { said.push((evidence_repo.as_str(), 2)); }
            let said = answer(&said);
            let evidence = format!("https://github.com/{evidence_repo}");
            let claim = ClaimRepos::of(&format!("github:{subject_repo}"), &[evidence.as_str()]);
            let every_repo_public = claim.names().all(|n| said.is_public(n));
            prop_assert_eq!(claim.shows(&said), every_repo_public);
            prop_assert!(!claim.shows(&PublicRepoAnswer::nothing()));
        }
    }

    proptest! {
        /// ADR-016 D1, fail closed: whatever the texts are, nothing shows
        /// when GitHub said nothing — unless the claim names no repo at all.
        #[test]
        fn nothing_github_did_not_confirm_shows(subject in "[ -~]{0,40}") {
            let claim = ClaimRepos::of(&subject, &[]);
            let names_a_repo = claim.names().next().is_some();
            prop_assert_eq!(
                claim.shows(&PublicRepoAnswer::nothing()),
                !names_a_repo && !matches!(subject_names(&subject), SubjectNames::Never)
            );
        }
    }
}
