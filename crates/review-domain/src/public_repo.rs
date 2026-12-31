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

use ports::{PublicRepo, PublicRepos, RepoName};

/// What GitHub said about ONE name (ADR-016 D1, D8).
///
/// Showing needs [`RepoVerdict::Public`], so hiding stays the default for
/// the other two. The two are kept apart because what may FOLLOW differs:
/// a definite "not public" is evidence, so a held card may be dropped and a
/// row deleted (ADR-016 D8); no answer is no evidence, so the page hides
/// the name and keeps what it holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RepoVerdict {
    /// GitHub said, at most 5 minutes ago, that the repo is public.
    Public(ShownRepo),
    /// GitHub answered about this name and did not call it public: it is
    /// private, missing, or something else nobody may see.
    NotPublic,
    /// GitHub was not asked, or did not answer: an outage, a rate limit, a
    /// refused token, an unreadable name.
    Unanswered,
}

impl RepoVerdict {
    /// The repo a page may name, or nothing. Every caller that only has to
    /// HIDE uses this; the two hiding cases read alike here on purpose.
    pub fn public(&self) -> Option<&ShownRepo> {
        match self {
            Self::Public(shown) => Some(shown),
            Self::NotPublic | Self::Unanswered => None,
        }
    }

    /// Whether GitHub said outright that this repo is not public — the only
    /// verdict that may drop what OpenLore holds (ADR-016 D8).
    pub fn is_definitely_not_public(&self) -> bool {
        matches!(self, Self::NotPublic)
    }
}

/// What GitHub said, at most 5 minutes ago, about the names that were asked
/// about (ADR-016 D1).
///
/// A name that is absent from `public` is not known to be public — which is
/// also what a failed request looks like, since a failure never becomes an
/// answer ([`PublicRepoAnswer::nothing`]). `answered` records which names
/// GitHub really answered about, so a caller that must act on a definite
/// "not public" can tell it from silence ([`PublicRepoAnswer::verdict`]).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PublicRepoAnswer {
    answered: BTreeSet<RepoName>,
    public: BTreeMap<RepoName, PublicRepo>,
    /// GitHub answered the name with a public repo under ANOTHER name: it
    /// was renamed or transferred (ADR-016 D8). The name asked for is NOT
    /// public — nothing here ever shows a repo — but the name GitHub gave
    /// instead is what a search must look for (ADR-009 S2).
    elsewhere: BTreeMap<RepoName, PublicRepo>,
}

impl PublicRepoAnswer {
    /// GitHub said nothing: no repo is known to be public. What an outage,
    /// a rate limit, a refused token and "nobody asked yet" all give.
    pub fn nothing() -> Self {
        Self::default()
    }

    /// The answer GitHub gave, by the name asked for: it answered about
    /// exactly these names, and called every one of them public.
    pub fn of(public: BTreeMap<RepoName, PublicRepo>) -> Self {
        Self {
            answered: public.keys().cloned().collect(),
            public,
            elsewhere: BTreeMap::new(),
        }
    }

    /// The same answer, plus the names GitHub answered with a public repo
    /// under another name (ADR-016 D8). A name in `elsewhere` stays absent
    /// from `public`, so nothing it names shows; only a search reads it, to
    /// look for the repo under the name GitHub gave (ADR-009 S2).
    #[must_use]
    pub fn and_elsewhere(mut self, elsewhere: BTreeMap<RepoName, PublicRepo>) -> Self {
        self.elsewhere = elsewhere;
        self
    }

    /// The repo GitHub named INSTEAD of `name` — its current name, when the
    /// one asked for was renamed or transferred. `None` otherwise.
    pub fn renamed(&self, name: &RepoName) -> Option<ShownRepo> {
        self.elsewhere.get(name).map(|repo| ShownRepo {
            full_name: repo.full_name.clone(),
            repo_id: repo.repo_id,
        })
    }

    /// What GitHub answered about `answered`, of which `public` are public.
    /// A name in `answered` that is not in `public` got a definite "not
    /// public"; a name in neither got no answer at all.
    pub fn about(answered: BTreeSet<RepoName>, public: BTreeMap<RepoName, PublicRepo>) -> Self {
        Self {
            answered,
            public,
            elsewhere: BTreeMap::new(),
        }
    }

    /// What GitHub said about this one name (ADR-016 D1, D8).
    pub fn verdict(&self, name: &RepoName) -> RepoVerdict {
        match self.shown(name) {
            Some(shown) => RepoVerdict::Public(shown),
            None if self.answered.contains(name) => RepoVerdict::NotPublic,
            None => RepoVerdict::Unanswered,
        }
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

/// The repo-naming rules of ADR-016 D2 live in the pure claim domain, so
/// the claim index reads a claim's names by the SAME code as these pages
/// (ADR-016 D9). They are re-exported here: `public_repo` stays the one
/// module a page reads the gate through.
pub use claim_domain::repo_names::{
    bare_repo_named, claim_record_repos, github_account_named, is_account_path, repos_in_text,
    subject_names, ClaimRepos, SubjectNames, TextRepos, MAX_ADDRESSES, MAX_ADDRESS_BYTES,
};

/// Whether a page may render what these repos belong to, given what GitHub
/// said (ADR-016 D2). The rule itself is `ClaimRepos::all_public`; this is
/// the page's answer put to it, and the only `shows` a handler may use.
pub trait ShowsOnAPage {
    /// Every repo any of its texts names is public in `answer`.
    fn shows(&self, answer: &PublicRepoAnswer) -> bool;
}

impl ShowsOnAPage for ClaimRepos {
    fn shows(&self, answer: &PublicRepoAnswer) -> bool {
        self.all_public(|name| answer.is_public(name))
    }
}

/// Whether a page may name the repo at this `owner/name` path
/// (ADR-016 D2): what a row that carries a path and no claim names — a
/// choose-list row, an import, a saved choice, a scan summary line. One
/// owner for the rule, so such a row cannot read one text fewer than a
/// claim does; a path nobody can read never shows (fail closed).
pub fn shows_path(answer: &PublicRepoAnswer, path: &str) -> bool {
    ClaimRepos::of("", &[]).and_path(path).shows(answer)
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
    /// The public repo GitHub named instead of this name (ADR-016 D8): held
    /// beside the negative, because losing it on the way out of the memory
    /// would turn a rename back into "nothing is there" (ADR-009 S2).
    elsewhere: Option<PublicRepo>,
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
        let mut answered = BTreeSet::new();
        let mut public = BTreeMap::new();
        let mut elsewhere = BTreeMap::new();
        let mut ask = Vec::new();
        for name in names {
            match self.held.get(name) {
                Some(held) if now.saturating_sub(held.at) < GATE_LIFETIME_SECS => {
                    // A negative is an ANSWER too: it is held, and it is
                    // what lets a caller drop a held card (ADR-016 D8).
                    answered.insert(name.clone());
                    if let Some(repo) = &held.public {
                        public.insert(name.clone(), repo.clone());
                    }
                    if let Some(repo) = &held.elsewhere {
                        elsewhere.insert(name.clone(), repo.clone());
                    }
                }
                _ => ask.push(name.clone()),
            }
        }
        (
            PublicRepoAnswer::about(answered, public).and_elsewhere(elsewhere),
            ask,
        )
    }

    /// Hold what GitHub answered at `now` for every name it was asked about:
    /// the repos it named public, and a negative for each other name.
    #[must_use]
    pub fn stored(mut self, answer: &PublicRepos, now: u64) -> Self {
        for name in &answer.answered {
            let fresh = HeldAnswer {
                at: now,
                public: answer.public.get(name).cloned(),
                elsewhere: answer.elsewhere.get(name).cloned(),
            };
            // An answer ASKED FOR EARLIER never replaces a later one. A gate
            // request still in flight while a scan finds the repo gone would
            // otherwise put "public" back for the rest of the five minutes,
            // and a page would name a repo GitHub no longer calls public
            // (ADR-016 I-PUB-1). Asked in the same second, the negative
            // stands: the gate fails closed on a tie it cannot order.
            let keep_held = match self.held.get(name) {
                Some(held) => held.at > fresh.at || (held.at == fresh.at && held.public.is_none()),
                None => false,
            };
            if keep_held {
                continue;
            }
            self.held.insert(name.clone(), fresh);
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

    /// GitHub answered about `names` and called none of them public.
    fn not_public(names: &[RepoName]) -> PublicRepos {
        PublicRepos {
            answered: names.iter().cloned().collect(),
            ..Default::default()
        }
    }

    /// GitHub answered about `full` and called it public.
    fn is_public(full: &str) -> PublicRepos {
        let name = repo(full);
        PublicRepos {
            answered: [name.clone()].into(),
            public: [(
                name,
                PublicRepo {
                    repo_id: 7,
                    full_name: full.to_string(),
                },
            )]
            .into(),
            ..Default::default()
        }
    }

    /// ADR-016 I-PUB-1. Two answers about the SAME name, asked at different
    /// moments — a page's gate request in flight across the scan's read that
    /// found the repo gone. Whichever lands last, what is held is the one
    /// asked LATER; asked in the same second, the negative stands.
    #[test]
    fn the_answer_asked_later_is_the_one_held() {
        let name = repo("tidal-labs/streamline");
        let held_is_public = |memory: &GateMemory, now: u64| {
            memory
                .fresh(std::slice::from_ref(&name), now)
                .0
                .is_public(&name)
        };

        // The gone-answer was asked later: it stands, whichever order the
        // two land in.
        let gone_last = GateMemory::default()
            .stored(&is_public("tidal-labs/streamline"), 100)
            .stored(&not_public(std::slice::from_ref(&name)), 110);
        assert!(!held_is_public(&gone_last, 110), "the later gone answer");
        let public_landed_last = GateMemory::default()
            .stored(&not_public(std::slice::from_ref(&name)), 110)
            .stored(&is_public("tidal-labs/streamline"), 100);
        assert!(
            !held_is_public(&public_landed_last, 110),
            "an answer asked earlier does not put 'public' back"
        );

        // Asked in the same second, the gate cannot order them: it fails
        // closed, whichever lands last.
        for memory in [
            GateMemory::default()
                .stored(&is_public("tidal-labs/streamline"), 100)
                .stored(&not_public(std::slice::from_ref(&name)), 100),
            GateMemory::default()
                .stored(&not_public(std::slice::from_ref(&name)), 100)
                .stored(&is_public("tidal-labs/streamline"), 100),
        ] {
            assert!(!held_is_public(&memory, 100), "a tie holds the negative");
        }

        // A NEWER answer still replaces an older one: a repo called public
        // again after it was gone shows again.
        let public_again = GateMemory::default()
            .stored(&not_public(std::slice::from_ref(&name)), 100)
            .stored(&is_public("tidal-labs/streamline"), 110);
        assert!(
            held_is_public(&public_again, 110),
            "the newer answer replaces the older one"
        );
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

    /// ADR-016 D1/D8: "GitHub says it is not public" and "GitHub did not
    /// answer" both HIDE, and a caller can still tell them apart — only the
    /// first may drop what OpenLore holds.
    #[test]
    fn silence_is_not_the_same_answer_as_not_public() {
        let answered = BTreeSet::from([repo("priyaraman/tidepool"), repo("acme/secret")]);
        let said = PublicRepoAnswer::about(
            answered,
            BTreeMap::from([(
                repo("priyaraman/tidepool"),
                PublicRepo {
                    repo_id: 7,
                    full_name: "priyaraman/tidepool".to_string(),
                },
            )]),
        );
        assert!(matches!(
            said.verdict(&repo("priyaraman/tidepool")),
            RepoVerdict::Public(_)
        ));
        assert_eq!(said.verdict(&repo("acme/secret")), RepoVerdict::NotPublic);
        assert_eq!(said.verdict(&repo("acme/unasked")), RepoVerdict::Unanswered);
        // Both hiding verdicts name nothing a page may print.
        assert!(said.verdict(&repo("acme/secret")).public().is_none());
        assert!(said.verdict(&repo("acme/unasked")).public().is_none());
        // Only the definite one may drop a held card or a stored row.
        assert!(said
            .verdict(&repo("acme/secret"))
            .is_definitely_not_public());
        assert!(!said
            .verdict(&repo("acme/unasked"))
            .is_definitely_not_public());
        // An outage answers nothing at all, for every name.
        assert_eq!(
            PublicRepoAnswer::nothing().verdict(&repo("acme/secret")),
            RepoVerdict::Unanswered
        );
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
            SubjectNames::Repos(vec![repo("priyaraman/tidepool")])
        );
        assert_eq!(
            subject_names("GitHub:PriyaRaman/TidePool"),
            SubjectNames::Repos(vec![repo("priyaraman/tidepool")])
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
                SubjectNames::Repos(vec![repo("priyaraman/tidepool")]),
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
                SubjectNames::Repos(vec![repo("priyaraman/tidepool")]),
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
        let said_both = PublicRepos {
            public: [(
                repo("priyaraman/tidepool"),
                PublicRepo {
                    repo_id: 7,
                    full_name: "priyaraman/tidepool".to_string(),
                },
            )]
            .into(),
            ..not_public(&names)
        };
        let memory = GateMemory::default().stored(&said_both, 1_000);
        let (held, ask) = memory.fresh(&names, 1_000 + GATE_LIFETIME_SECS - 1);
        // ADR-016 D8: the held NEGATIVE is an answer as well, so the whole
        // answer is no longer only the public half (`said`).
        assert!(held.is_public(&repo("priyaraman/tidepool")));
        assert_eq!(
            held.shown(&repo("priyaraman/tidepool")),
            said.shown(&repo("priyaraman/tidepool")),
            "the public half is what GitHub gave"
        );
        assert_eq!(
            held.verdict(&repo("acme/secret")),
            RepoVerdict::NotPublic,
            "a held negative stays a definite answer"
        );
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
            memory = memory.stored(&not_public(&[name]), 1_000 + n as u64);
        }
        assert_eq!(memory.len(), GATE_MAX_NAMES);
        let (_, ask) = memory.fresh(std::slice::from_ref(&first), 1_000);
        assert_eq!(ask, vec![first], "the oldest answer went first");
    }

    /// ADR-016 §3 and the review of 2026-12-30: every form a repo name
    /// arrives in still names the repo, so it is checked.
    // bypass: a closed list of ADDRESS FORMS; one case per form IS the universe.
    #[test]
    fn every_address_form_names_the_repo_it_addresses() {
        for text in [
            " github:priyaraman/tidepool ",
            "see github:priyaraman/tidepool for the code",
            "git@github.com:priyaraman/tidepool.git",
            "ssh://git@github.com/priyaraman/tidepool",
            "https://raw.githubusercontent.com/priyaraman/tidepool/main/README.md",
            "https://codeload.github.com/priyaraman/tidepool/tar.gz/refs/heads/main",
            "https://api.github.com/repos/priyaraman/tidepool",
            "https://github.com//priyaraman/tidepool",
            "https://github%2Ecom/priyaraman/tidepool",
            "https://github.com/priyaraman%252Ftidepool",
            "it lives at github.com/priyaraman/tidepool), really",
            // The independent review of 2026-12-30, and what it led to.
            "https://github.com./priyaraman/tidepool",
            "https://github.com.:443/priyaraman/tidepool",
            "https://github.com:443/priyaraman/tidepool",
            "ssh://git@ssh.github.com:443/priyaraman/tidepool.git",
            r"https://github.com\priyaraman\tidepool",
            r"https:\\github.com/priyaraman\tidepool",
            "https://\u{ff47}ithub\u{3002}com/priyaraman/tidepool",
            "https://github.com/priyaraman/tide\u{200b}pool",
            "https://github%E3%80%82com/priyaraman/tidepool",
            "GitHub\u{ff1a}priyaraman/tidepool",
            "https://user:pw@github.com/priyaraman/tidepool",
            "https://raw.github.com/priyaraman/tidepool/main/x",
            "https://media.githubusercontent.com/priyaraman/tidepool/main/x",
            "https://uploads.github.com/repos/priyaraman/tidepool/releases",
            "https://github.dev/priyaraman/tidepool",
            "https://pkg.go.dev/github.com/priyaraman/tidepool",
        ] {
            let claim = ClaimRepos::of(text, &[]);
            assert_eq!(
                claim.names().cloned().collect::<Vec<_>>(),
                vec![repo("priyaraman/tidepool")],
                "{text:?} names the repo"
            );
            assert!(!claim.shows(&PublicRepoAnswer::nothing()), "{text:?}");
            assert!(
                claim.shows(&answer(&[("priyaraman/tidepool", 1)])),
                "{text:?}"
            );
        }
    }

    /// The review of 2026-12-30: every address in a text is checked, not
    /// only the first.
    #[test]
    fn every_address_in_one_text_is_checked() {
        let claim = ClaimRepos::of(
            "github.com/priyaraman/tidepool and github.com/acme/secret",
            &[],
        );
        assert_eq!(
            claim.names().cloned().collect::<Vec<_>>(),
            vec![repo("acme/secret"), repo("priyaraman/tidepool")]
        );
        assert!(!claim.shows(&answer(&[("priyaraman/tidepool", 1)])));
        assert!(claim.shows(&answer(&[("priyaraman/tidepool", 1), ("acme/secret", 2)])));
    }

    /// The review of 2026-12-30: a GitHub address nobody can read is not a
    /// safe address. Nothing that carries one shows.
    #[test]
    fn an_unreadable_github_address_never_shows() {
        for text in [
            "https://github.com/-priyaraman/tidepool",
            "https://github.com/priyaraman/tide pool"
                .replace(' ', "%20")
                .as_str(),
            "https://api.github.com/repos/priyaraman/a/b/c"
                .replace("/a/b/c", "/-a/b")
                .as_str(),
            // These lead to acme/secret, past a repo that IS public.
            "https://github.com/priyaraman/tidepool/../../acme/secret",
            "https://github.com/priyaraman/tidepool%23/%2e%2e/../acme/secret",
            r"https://github.com/priyaraman/tidepool\..\..\acme\secret",
            "https://github.com/login?return_to=/acme/secret",
            "https://github.com/login?return_to=%2Facme%2Fsecret",
        ] {
            let claim = ClaimRepos::of(text, &[]);
            assert!(
                !claim.shows(&answer(&[("priyaraman/tidepool", 1)])),
                "{text:?} must never show"
            );
        }
    }

    /// The review of 2026-12-30: a host that only looks like GitHub's, or a
    /// GitHub host that serves no repo, names none. A claim whose evidence
    /// is a gist or a docs page must not be hidden.
    #[test]
    fn an_address_outside_the_repo_hosts_names_no_repo() {
        for text in [
            "https://gist.github.com/priyaraman/ab12cd",
            "https://docs.github.com/en/rest",
            "https://avatars.githubusercontent.com/u/42",
            "https://mygithub.com/a/b",
            "https://github.com.example.org/a/b",
            "https://github.com@example.org/a/b",
            "I like github.com. And/or gitlab.com",
            "https://github.com/priyaraman",
            "https://github.com/priyaraman?tab=repositories",
        ] {
            assert_eq!(repos_in_text(text), TextRepos::default(), "{text:?}");
            assert!(ClaimRepos::of(text, &[text]).shows(&PublicRepoAnswer::nothing()));
        }
    }

    /// A browser drops a tab or line break inside an address; between lines
    /// of prose it ends one.
    #[test]
    fn a_line_break_inside_an_address_hides_no_name() {
        for text in [
            "https://github.com/acme/sec\tret",
            "https://github.com/acme/sec\r\nret",
            "https://git\nhub.com/acme/secret",
            "https://github.com/acme/sec\nret?tab=a b",
            // The second review of 2026-12-30: the same, inside prose.
            "evidence: https://api.github.com/repos\t/acme/secret",
            "see https://api.github.com/repos\r\n/acme/secret for it",
            "see github.com/acme/\nsecret for it",
            "see github.com/acme/sec\tret for it",
            // The third: the break may be anywhere.
            "evidence: https://api.github.com/rep\nos/acme/secret",
            "evidence: https://git\nhub.com/acme/secret",
            "it is git\nhub:acme/secret and more",
            "it is github.com/ac\r\nme/secret, really",
        ] {
            let claim = ClaimRepos::of("", &[text]);
            let names: Vec<_> = claim.names().cloned().collect();
            assert!(names.contains(&repo("acme/secret")), "{text:?}: {names:?}");
        }
        assert!(repos_in_text("see github.com/acme/api\n-internal here")
            .repos
            .contains(&repo("acme/api-internal")));
        for text in [
            "the code: github.com/priyaraman/tidepool\nand more",
            "the code: github.com/priyaraman/tidepool\n\nIt works",
            "the code (github.com/priyaraman/tidepool),\nand more",
            "the code: github.com/priyaraman/tidepool/tree/main\nand more",
            "the subject github:priyaraman/tidepool\nand more",
            "github.com/priyaraman/tidepool\nis the code",
            "two reasons: github.com/priyaraman/tidepool\n- it has no tests",
        ] {
            let expected = TextRepos {
                repos: vec![repo("priyaraman/tidepool")],
                unreadable: false,
            };
            assert_eq!(repos_in_text(text), expected, "{text:?}");
        }
    }

    /// Every page reads every claim through the gate, so no text may take
    /// long: neither one long host name nor thousands of addresses.
    #[test]
    fn a_hostile_text_is_read_in_little_time() {
        let long_host = format!("{}github.com", "a".repeat(1_000)).repeat(1_000);
        let many = "github.com/".repeat(100_000);
        let many_schemes = "github:a".repeat(100_000);
        let many_repos = "github.com/a/b".repeat(100_000);
        let started = std::time::Instant::now();
        for text in [&long_host, &many, &many_schemes, &many_repos] {
            let _ = repos_in_text(text);
        }
        let took = started.elapsed();
        assert!(took < std::time::Duration::from_secs(10), "{took:?}");
    }

    /// The bound on addresses, on either side of it.
    #[test]
    fn a_text_of_too_many_addresses_never_shows() {
        for address in ["github.com/a/b ", "github:a/b "] {
            assert!(!repos_in_text(&address.repeat(MAX_ADDRESSES)).unreadable);
            assert!(repos_in_text(&address.repeat(MAX_ADDRESSES + 1)).unreadable);
        }
    }

    /// An address too long to read never shows, on either side of the bound.
    #[test]
    fn an_address_longer_than_the_bound_is_unreadable() {
        let of_length = |n: usize| {
            let start = "priyaraman/tidepool?";
            format!("github.com/{start}{}", "x".repeat(n - start.len()))
        };
        assert!(!repos_in_text(&of_length(MAX_ADDRESS_BYTES)).unreadable);
        assert!(repos_in_text(&of_length(MAX_ADDRESS_BYTES + 1)).unreadable);
        let ended = format!("{} and more", of_length(MAX_ADDRESS_BYTES));
        assert_eq!(
            repos_in_text(&ended).repos,
            vec![repo("priyaraman/tidepool")]
        );
        assert!(!repos_in_text(&ended).unreadable);
    }

    /// `:443/name` with no second part is the scp form of account `443`.
    #[test]
    fn a_number_after_the_colon_is_an_account_when_only_a_name_follows() {
        assert_eq!(
            repos_in_text("git@github.com:443/tidepool.git").repos,
            vec![repo("443/tidepool")]
        );
    }

    proptest! {
        /// Wherever breaks cut an address to a secret repo, in prose or
        /// alone, the text does not show while nothing is confirmed.
        #[test]
        fn no_break_in_an_address_gets_a_name_past(
            before in "(|see |evidence: |https is )",
            address in "(https://api\\.github\\.com/repos/|https://github\\.com/|github:|git@github\\.com:|https://codeload\\.github\\.com/)acme/secret",
            after in "(| for it|\nand more| and\nmore)",
            cuts in proptest::collection::vec((any::<proptest::sample::Index>(), "[\t\n\r]{1,2}"), 0..4),
        ) {
            let mut cut = address;
            for (at, breaks) in cuts {
                let at = at.index(cut.len() + 1);
                cut.insert_str(at, &breaks);
            }
            let text = format!("{before}{cut}{after}");
            prop_assert!(!ClaimRepos::of("", &[&text]).shows(&PublicRepoAnswer::nothing()), "{text:?}");
        }

        /// The browser's own URL rules are the judge: whatever way an
        /// address to a secret repo is written, if a browser would open that
        /// repo, the text does not show while GitHub confirms only a decoy.
        #[test]
        fn no_spelling_a_browser_follows_to_a_repo_gets_past(
            scheme in "(https:|HTTP:|ssh:)",
            slashes in r"[/\\]{2,3}",
            user in "(git@|u:p@)?",
            host in "(github|GitHub|\u{ff47}ithub|git\thub|git%68ub)(\\.|%2e|\u{3002}|\u{ff0e})com",
            after in r"(\.)?(:443|:22|:)?",
            path in r"[/\\]{1,2}(\./|decoy/repo/\.\./\.\./|decoy/repo\\\.\.\\%2e%2e/|decoy/\.\./)?acme[/\\](sec\nret|secret)(\.git|/tree/main|\?tab=x|#top)?",
        ) {
            let text = format!("{scheme}{slashes}{user}{host}{after}{path}");
            let leads_there = url::Url::parse(&text).is_ok_and(|url| {
                let host = url.host_str().unwrap_or_default().trim_end_matches('.').to_ascii_lowercase();
                host == "github.com" && url.path().trim_start_matches('/').starts_with("acme/secret")
            });
            let only_decoy = answer(&[("decoy/repo", 1)]);
            if leads_there {
                prop_assert!(!ClaimRepos::of(&text, &[]).shows(&only_decoy), "subject {text:?}");
                prop_assert!(!ClaimRepos::of("github:decoy/repo", &[&text]).shows(&only_decoy), "evidence {text:?}");
            }
        }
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
