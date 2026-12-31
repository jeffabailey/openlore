//! What a person typed into the search box, READ (ADR-009 Amendment S1–S6).
//! PURE and total: text in, what is searched out. No I/O, no clock.
//!
//! The index matches a subject and an author exactly, so `/search` cannot
//! pass the typed text on unchanged: `owner/repo`, a GitHub address, a
//! handle, a GitHub login and a claim address all name something the index
//! stores under one spelling of its own. ONE function answers what a text
//! names, so the route, the menu the page shows back and the property test
//! cannot disagree.

use ports::claim_domain::identity_link::typed_bluesky_profile;
use ports::lexicon::claim::NSID as CLAIM_NSID;
use ports::{RepoName, SearchDimension};

use crate::network_claim::{searched_philosophy, shown_rows, NetworkClaimRow};
use crate::public_repo::{
    bare_repo_named, github_account_named, subject_names, ClaimRepos, PublicRepoAnswer, ShownRepo,
    ShowsOnAPage, SubjectNames,
};
use crate::published::{profile_subject, ProfileSubject};

/// Which entry of the menu a person chose, and which one the page shows
/// back (S6).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dimension {
    Philosophy,
    Subject,
    Contributor,
}

impl Dimension {
    /// The dimension a `dim` value names; anything else is the philosophy
    /// dimension, as the menu's own first entry is.
    pub fn chosen(dim: &str) -> Self {
        match dim {
            "subject" => Self::Subject,
            "contributor" => Self::Contributor,
            _ => Self::Philosophy,
        }
    }

    /// The `dim` value the form sends and the menu shows as chosen.
    pub fn name(self) -> &'static str {
        match self {
            Self::Philosophy => "object",
            Self::Subject => "subject",
            Self::Contributor => "contributor",
        }
    }
}

/// One person, as a typed text names them (S3). A handle still needs the
/// directory; a GitHub login still needs GitHub's own public profile (S4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Person {
    Did(String),
    Handle(String),
    GithubLogin(String),
}

/// What a typed text is searched as (S2, S3, S5, S6).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Searched {
    /// A philosophy, by the one object id its claims are stored under.
    Philosophy(String),
    /// A GitHub repo. The gate answers for it before anything is said about
    /// it, so its spellings are not known here (ADR-016 D3).
    Repo(RepoName),
    /// One person, named in any form of S3.
    Person(Person),
    /// One claim of one person, by its address (S5): the author's rows
    /// whose CID is the record key.
    Claim { author: Person, rkey: String },
    /// Nothing unmistakable: searched exactly as typed, in the dimension
    /// that was chosen.
    AsTyped(Dimension, String),
}

impl Searched {
    /// The dimension that was searched, which the menu shows back (S6).
    pub fn dimension(&self) -> Dimension {
        match self {
            Self::Philosophy(_) => Dimension::Philosophy,
            Self::Repo(_) => Dimension::Subject,
            Self::Person(_) | Self::Claim { .. } => Dimension::Contributor,
            Self::AsTyped(dimension, _) => *dimension,
        }
    }
}

/// What `typed` is searched as in `dimension` (S1, S2, S3, S5, S6).
///
/// Read in this order, because an earlier form is the more definite one: a
/// claim address works in every dimension; a repo form of S2 names a repo in
/// every dimension; then the person forms the chosen dimension admits; then
/// the dimension's own reading of the rest. Outer spaces do not count (S1).
pub fn searched(dimension: Dimension, typed: &str) -> Searched {
    let typed = typed.trim();
    if let Some((author, rkey)) = claim_address(typed) {
        return Searched::Claim { author, rkey };
    }
    if let Some(repo) = github_repo_named(typed) {
        return Searched::Repo(repo);
    }
    match dimension {
        // Nothing but an unmistakable person form moves the repo dimension:
        // a claim can be about a DID, so a DID here stays a subject (S6).
        Dimension::Subject => Searched::AsTyped(Dimension::Subject, typed.to_string()),
        Dimension::Philosophy => unmistakable_person(typed)
            .map(Searched::Person)
            .unwrap_or_else(|| Searched::Philosophy(searched_philosophy(typed))),
        Dimension::Contributor => named_person(typed)
            .map(Searched::Person)
            .unwrap_or_else(|| Searched::AsTyped(Dimension::Contributor, typed.to_string())),
    }
}

/// The GitHub repo `typed` names, in any form of S2 and any letter case.
///
/// Every form but one is already the ADR-016 D2 reading of a text that
/// carries a GitHub address, which is why this is not a second address
/// reader: a look-alike host (`github.com.example`, `notgithub.com`) is not
/// GitHub there, and so it is not GitHub here. The one form D2 does not
/// read is the bare `owner/repo` a person types, which carries no address
/// at all.
pub fn github_repo_named(typed: &str) -> Option<RepoName> {
    let typed = typed.trim();
    match subject_names(typed) {
        SubjectNames::Repos(names) => names.into_iter().next(),
        // A `github:` text nobody can read names no repo to search for.
        SubjectNames::Never => None,
        SubjectNames::NoRepo => bare_repo_named(typed),
    }
}

/// Every repo the typed text itself names (ADR-016 D3): what the gate must
/// confirm before the box may read the text back.
///
/// It is the claim rule over the one text the page renders of a search, PLUS
/// the bare `owner/repo` form of S2, so a private repo typed as `owner/repo`
/// is no more echoed than one typed as an address.
pub fn typed_repos(typed: &str) -> ClaimRepos {
    let typed = typed.trim();
    let carried = ClaimRepos::of(typed, &[]);
    match bare_repo_named(typed) {
        Some(name) => carried.and_path(&name.full_name()),
        None => carried,
    }
}

// =============================================================================
// What the page says about one search (S4, S7) — ONE pure description
// =============================================================================

/// Where an answer shows the way on (ADR-009 S7). A repo reaches a page only
/// as GitHub spells it and only once the gate has confirmed it, because the
/// only path to one is [`ShownRepo`] (ADR-016 I-PUB-1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SearchWayOn {
    /// A repo GitHub calls public, with no claims: its page.
    Repo { path: String, full_name: String },
    /// A person who was found: their profile, which reads their account
    /// live and so shows claims the index does not hold.
    Profile { path: String, subject: String },
}

/// What happened when a search found nobody (ADR-009 S7). One case, one
/// plain sentence: a visitor must not read "no claims" where the answer is
/// "no such person".
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SearchNothing {
    NobodyHasTheHandle(String),
    GithubKnowsNoAccount(String),
    ProfileNamesNobody(String),
}

/// What the reads answered for one search: the route's whole report, carried
/// to the pure core as data (ADR-007).
#[derive(Debug, Clone, Default)]
pub struct Answers {
    /// Every row every index question gave, in the order they were asked.
    pub rows: Vec<NetworkClaimRow>,
    /// The repo that was searched, as GitHub spells it — present only when
    /// the gate confirmed it (ADR-016 D3).
    pub repo: Option<ShownRepo>,
    /// The typed text names a repo the gate did NOT confirm: it is private,
    /// renamed, or GitHub said nothing. The page tells none of these apart
    /// (I-PUB-1).
    pub repo_refused: bool,
    /// The people the search found, by the subject their profile is at.
    pub people: Vec<String>,
    /// What each GitHub profile that was read says: its login, and the
    /// person it names (S4).
    pub links_to: Vec<(String, String)>,
    /// Nobody was found at all (S7).
    pub nothing: Option<SearchNothing>,
}

impl Answers {
    /// Each person once, in the order they were found: two links of one
    /// GitHub profile can lead to the same one.
    fn people_once(&self) -> impl Iterator<Item = &str> {
        let mut seen = std::collections::BTreeSet::new();
        self.people
            .iter()
            .map(String::as_str)
            .filter(move |did| seen.insert(*did))
    }
}

/// Everything the page says about one search (S2 to S7). ONE description,
/// so the rows, the ways on and the sentences cannot contradict each other.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SearchFindings {
    /// The dimension that was searched, which the menu shows back (S6).
    pub dimension: &'static str,
    /// What the box reads back: the typed text, or nothing at all when it
    /// names a repo the gate did not confirm (ADR-016 I-PUB-1).
    pub query_value: String,
    pub rows: Vec<NetworkClaimRow>,
    /// The gate left at least one row, or the typed repo itself, out.
    pub hidden: bool,
    pub ways_on: Vec<SearchWayOn>,
    pub links_to: Vec<(String, String)>,
    pub nothing: Option<SearchNothing>,
}

/// What the page says, given what was searched, what was typed and what the
/// reads answered (S2 to S7). PURE and total.
///
/// The gate decides three things here at once, so none of them can be
/// forgotten: which rows show, whether the box reads the typed text back,
/// and whether the page says that something is hidden.
pub fn findings(
    searched: &Searched,
    typed: &str,
    answers: &Answers,
    gate: &PublicRepoAnswer,
) -> SearchFindings {
    let mut found: Vec<NetworkClaimRow> = Vec::new();
    for row in &answers.rows {
        // One claim answers once, however many spellings or people found it
        // (S2): the CID is the claim, and each row keeps its own author
        // (I-AV-2).
        if !found
            .iter()
            .any(|kept: &NetworkClaimRow| kept.cid == row.cid)
        {
            found.push(row.clone());
        }
    }
    if let Searched::Claim { rkey, .. } = searched {
        // An address names ONE claim of that author (S5).
        found.retain(|row| &row.cid == rkey);
    }
    let (rows, hidden) = shown_rows(&found, gate);
    let repo_way_on = answers
        .repo
        .as_ref()
        .filter(|_| rows.is_empty())
        .map(|repo| SearchWayOn::Repo {
            path: crate::repo_page::repo_page_path(&format!("github:{}", repo.full_name()))
                .unwrap_or_default(),
            full_name: repo.full_name().to_string(),
        });
    let ways_on = repo_way_on
        .into_iter()
        .chain(answers.people_once().map(|subject| SearchWayOn::Profile {
            path: format!("/@{subject}"),
            subject: subject.to_string(),
        }))
        .collect();
    SearchFindings {
        dimension: searched.dimension().name(),
        query_value: if typed_repos(typed).shows(gate) {
            typed.trim().to_string()
        } else {
            String::new()
        },
        rows,
        hidden: hidden || answers.repo_refused,
        ways_on,
        links_to: answers.links_to.clone(),
        nothing: answers.nothing.clone(),
    }
}

/// Which questions the index must answer for one search (S2, S3, S5).
///
/// A repo's claims are stored in the spelling their author used, so the repo
/// is asked for under GitHub's own spelling, under the one that was typed,
/// and under the letter-case-folded one every reader of this workspace
/// compares by — each once, in that order. A person is asked for by DID.
pub fn questions(
    searched: &Searched,
    typed: &str,
    answers: &Answers,
) -> Vec<(SearchDimension, String)> {
    match searched {
        Searched::Philosophy(object) => vec![(SearchDimension::Object, object.clone())],
        Searched::AsTyped(dimension, value) => vec![(dimension_port(*dimension), value.clone())],
        // A repo the gate refused is still ASKED about, under the spellings
        // that are known without GitHub's answer: every row it gives is one
        // the gate leaves out (ADR-016 D3), and an index that cannot answer
        // must still read as "could not be checked" rather than as an empty
        // answer, whatever the gate said about the repo.
        Searched::Repo(name) => repo_spellings(name, typed, answers.repo.as_ref())
            .into_iter()
            .map(|spelling| (SearchDimension::Subject, format!("github:{spelling}")))
            .collect(),
        Searched::Person(_) | Searched::Claim { .. } => answers
            .people_once()
            .map(|did| (SearchDimension::Contributor, did.to_string()))
            .collect(),
    }
}

/// The spellings one repo's claims could be stored under (S2).
fn repo_spellings(name: &RepoName, typed: &str, shown: Option<&ShownRepo>) -> Vec<String> {
    let mut spellings: Vec<String> = Vec::new();
    for spelling in shown
        .map(|repo| repo.full_name().to_string())
        .into_iter()
        .chain(typed_spelling(name, typed))
        .chain([name.to_string()])
    {
        if !spellings.contains(&spelling) {
            spellings.push(spelling);
        }
    }
    spellings
}

/// How the typed text itself spells `name`, whatever form it stands in.
/// Folding ASCII case moves no byte, so the place found in the folded text
/// is the place in the typed one.
fn typed_spelling(name: &RepoName, typed: &str) -> Option<String> {
    let folded = name.full_name();
    let start = typed.to_ascii_lowercase().find(&folded)?;
    typed
        .get(start..start + folded.len())
        .map(ToString::to_string)
}

fn dimension_port(dimension: Dimension) -> SearchDimension {
    match dimension {
        Dimension::Philosophy => SearchDimension::Object,
        Dimension::Subject => SearchDimension::Subject,
        Dimension::Contributor => SearchDimension::Contributor,
    }
}

/// The claim `at://<did or handle>/org.openlore.claim/<rkey>` names (S5);
/// `None` for any other text.
fn claim_address(typed: &str) -> Option<(Person, String)> {
    let rest = typed
        .get(.."at://".len())
        .filter(|scheme| scheme.eq_ignore_ascii_case("at://"))
        .map(|scheme| &typed[scheme.len()..])?;
    let [authority, collection, rkey] = rest.split('/').collect::<Vec<_>>()[..] else {
        return None;
    };
    if collection != CLAIM_NSID || rkey.is_empty() {
        return None;
    }
    Some((as_person(authority)?, rkey.to_string()))
}

/// The person a DID, an `@handle` or a `bsky.app` profile address names —
/// the forms that name a person wherever they are typed (S6).
fn unmistakable_person(typed: &str) -> Option<Person> {
    if let Some(did) = bare_did(typed) {
        return Some(Person::Did(did));
    }
    if let Some(handle) = typed.strip_prefix('@').and_then(handle_of) {
        return Some(Person::Handle(handle));
    }
    typed_bluesky_profile(typed).and_then(|link| as_person(link.subject()))
}

/// The person any form of S3 names: the unmistakable ones, a bare handle,
/// and a GitHub login. A handle has a dot and a GitHub login never has one,
/// so the two cannot be confused.
fn named_person(typed: &str) -> Option<Person> {
    unmistakable_person(typed)
        .or_else(|| handle_of(typed).map(Person::Handle))
        .or_else(|| github_account_named(typed).map(Person::GithubLogin))
}

/// The person a DID or a handle names, as an `at://` authority and a Bluesky
/// profile address both carry one.
fn as_person(subject: &str) -> Option<Person> {
    match profile_subject(subject)? {
        ProfileSubject::Did(did) => Some(Person::Did(did)),
        ProfileSubject::Handle(handle) => Some(Person::Handle(handle)),
    }
}

/// The DID `typed` names, without its `#fragment` (S3): `did:plc:…#atproto`
/// names the same person as `did:plc:…`.
fn bare_did(typed: &str) -> Option<String> {
    let bare = typed.split('#').next().unwrap_or(typed);
    match profile_subject(bare)? {
        ProfileSubject::Did(did) => Some(did),
        ProfileSubject::Handle(_) => None,
    }
}

/// The handle `typed` is, lowercased; `None` when it is not one.
fn handle_of(typed: &str) -> Option<String> {
    match profile_subject(typed)? {
        ProfileSubject::Handle(handle) => Some(handle),
        ProfileSubject::Did(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    const DIMENSIONS: [Dimension; 3] = [
        Dimension::Philosophy,
        Dimension::Subject,
        Dimension::Contributor,
    ];

    proptest! {
        /// Every form of S2, for any name GitHub could serve, names the ONE
        /// repo — in every dimension, because a repo form is unmistakable
        /// (S6). A look-alike host names none of them.
        #[test]
        fn every_form_of_a_repo_names_the_same_repo(
            owner in "[a-zA-Z][a-zA-Z0-9-]{0,12}[a-zA-Z0-9]",
            name in "[a-zA-Z][a-zA-Z0-9._-]{0,12}[a-zA-Z0-9]",
            spaces in "[ ]{0,3}",
        ) {
            let full = format!("{owner}/{name}");
            let wanted = RepoName::parse(&owner, &name).expect("a repo");
            for form in [
                full.clone(),
                full.to_ascii_uppercase(),
                full.to_ascii_lowercase(),
                format!("github:{full}"),
                format!("github.com/{full}"),
                format!("www.github.com/{full}"),
                format!("http://github.com/{full}"),
                format!("https://github.com/{full}"),
                format!("https://www.github.com/{full}"),
                format!("https://github.com/{full}/"),
                format!("https://github.com/{full}.git"),
                format!("https://github.com/{full}/tree/main"),
                format!("https://github.com/{full}?tab=readme-ov-file"),
                format!("https://github.com/{full}#readme"),
                format!("git@github.com:{full}.git"),
                format!("ssh://git@github.com/{full}.git"),
                format!("{spaces}{full}{spaces}"),
            ] {
                for dimension in DIMENSIONS {
                    prop_assert_eq!(
                        searched(dimension, &form),
                        Searched::Repo(wanted.clone()),
                        "{:?} in {:?}", form, dimension
                    );
                }
            }
            for look_alike in [
                format!("github.com.example/{full}"),
                format!("https://github.com.example/{full}"),
                format!("notgithub.com/{full}"),
                format!("https://notgithub.com/{full}"),
            ] {
                prop_assert_ne!(
                    searched(Dimension::Subject, &look_alike),
                    Searched::Repo(wanted.clone()),
                    "{:?} is another host", look_alike
                );
            }
        }

        /// Total: any text at all, in any dimension, is read without a
        /// panic, and the dimension it is searched in is one of the three.
        #[test]
        fn any_text_is_read_without_a_panic(
            typed in ".{0,120}",
            which in 0usize..3,
        ) {
            let read = searched(DIMENSIONS[which % 3], &typed);
            prop_assert!(DIMENSIONS.contains(&read.dimension()));
            // The box's gate reads the same text and is total too.
            let _ = typed_repos(&typed);
        }
    }

    /// S5: an address names ONE claim of ONE person, in every dimension;
    /// another collection, or a missing part, names no claim.
    #[test]
    fn a_claim_address_names_one_claim_of_one_person() {
        let wanted = Searched::Claim {
            author: Person::Did("did:plc:dmitri".to_string()),
            rkey: "bafyreione".to_string(),
        };
        for dimension in DIMENSIONS {
            assert_eq!(
                searched(
                    dimension,
                    " at://did:plc:dmitri/org.openlore.claim/bafyreione "
                ),
                wanted
            );
        }
        assert_eq!(
            searched(
                Dimension::Contributor,
                "at://dmitri.bsky.social/org.openlore.claim/bafyreione"
            ),
            Searched::Claim {
                author: Person::Handle("dmitri.bsky.social".to_string()),
                rkey: "bafyreione".to_string(),
            }
        );
        for other in [
            "at://did:plc:dmitri/app.bsky.feed.post/abc",
            "at://did:plc:dmitri/org.openlore.claim/",
            "at://did:plc:dmitri/org.openlore.claim",
            "at://",
        ] {
            assert!(
                !matches!(
                    searched(Dimension::Contributor, other),
                    Searched::Claim { .. }
                ),
                "{other}"
            );
        }
    }

    /// S3 and S6: which person forms each dimension admits. A bare handle
    /// and a bare login name a person only where a person is asked for; a
    /// DID in the repo dimension stays a subject.
    #[test]
    fn each_dimension_admits_the_person_forms_adr_009_gives_it() {
        let did = "did:plc:ewvi7nxzyoun6zhxrhs64oiz";
        let handle = "priya.bsky.social";
        for typed in [
            did.to_string(),
            format!("{did}#atproto"),
            format!("@{handle}"),
            format!("bsky.app/profile/{handle}"),
            format!("https://bsky.app/profile/{handle}"),
            format!("https://bsky.app/profile/{did}"),
        ] {
            for dimension in [Dimension::Philosophy, Dimension::Contributor] {
                assert!(
                    matches!(searched(dimension, &typed), Searched::Person(_)),
                    "{typed} in {dimension:?}"
                );
            }
        }
        assert_eq!(
            searched(Dimension::Subject, did),
            Searched::AsTyped(Dimension::Subject, did.to_string())
        );
        // A bare handle and a bare login are a person only in the
        // contributor dimension; the philosophy dimension keeps them.
        for typed in [handle, "priyaraman", "@priyaraman", "github:priyaraman"] {
            assert!(
                matches!(searched(Dimension::Contributor, typed), Searched::Person(_)),
                "{typed}"
            );
            assert!(
                !matches!(searched(Dimension::Philosophy, typed), Searched::Person(_)),
                "{typed} must stay a philosophy"
            );
        }
        assert_eq!(
            searched(Dimension::Contributor, "github.com/priyaraman"),
            Searched::Person(Person::GithubLogin("priyaraman".to_string()))
        );
        assert_eq!(
            searched(Dimension::Contributor, "https://github.com/priyaraman"),
            Searched::Person(Person::GithubLogin("priyaraman".to_string()))
        );
        // Words are no login: GitHub is never asked about them.
        assert_eq!(
            searched(Dimension::Contributor, "two words"),
            Searched::AsTyped(Dimension::Contributor, "two words".to_string())
        );
        assert_eq!(
            searched(Dimension::Contributor, "https://notgithub.com/priyaraman"),
            Searched::AsTyped(
                Dimension::Contributor,
                "https://notgithub.com/priyaraman".to_string()
            )
        );
    }

    /// S2: the typed spelling is asked for in every form, not only the bare
    /// one: a claim can be stored in a spelling GitHub does not give.
    #[test]
    fn the_typed_spelling_is_asked_for_in_every_form() {
        for typed in [
            "Lumenforge/HarborLIGHT",
            "github:Lumenforge/HarborLIGHT",
            "https://GitHub.com/Lumenforge/HarborLIGHT/tree/main",
            "git@github.com:Lumenforge/HarborLIGHT.git",
        ] {
            let read = searched(Dimension::Subject, typed);
            let asked = questions(&read, typed, &Answers::default());
            assert!(
                asked.contains(&(
                    SearchDimension::Subject,
                    "github:Lumenforge/HarborLIGHT".to_string()
                )),
                "{typed}: {asked:?}"
            );
        }
    }

    /// S4: two links of one profile can lead to one person, who is asked
    /// for once and linked once.
    #[test]
    fn a_person_two_links_lead_to_is_one_person() {
        let read = searched(Dimension::Contributor, "priyaraman");
        let answers = Answers {
            people: ["did:plc:priya", "did:plc:sam", "did:plc:priya"]
                .map(str::to_string)
                .to_vec(),
            ..Answers::default()
        };
        assert_eq!(questions(&read, "priyaraman", &answers).len(), 2);
        let found = findings(&read, "priyaraman", &answers, &PublicRepoAnswer::nothing());
        assert_eq!(found.ways_on.len(), 2, "{:?}", found.ways_on);
    }

    /// ADR-016 §3: a name in an unexpected form is still the name. The box
    /// asks the gate about every one of these, and the search finds it.
    #[test]
    fn a_disguised_bare_name_is_still_the_repo() {
        let wanted = RepoName::parse("Lumenforge", "HarborLight").expect("a repo");
        for typed in [
            "Lumenforge%2FHarborLight",
            "Lumenforge%252fHarborLight",
            "%4cumenforge/HarborLight",
            "Lumenforge\\HarborLight",
            "Lumenforge\u{ff0f}HarborLight",
            "Lumen\u{200b}forge/HarborLight",
            "Lumenforge/\nHarborLight",
            "Lumenforge / HarborLight",
            "/Lumenforge/HarborLight/",
            "Lumenforge//HarborLight",
            "@Lumenforge/HarborLight",
            "Lumenforge/HarborLight.git",
            "Lumenforge/HarborLight/tree/main",
            "Lumenforge/HarborLight?tab=readme",
            "Lumenforge/HarborLight#readme",
        ] {
            assert_eq!(
                typed_repos(typed).names().collect::<Vec<_>>(),
                vec![&wanted],
                "{typed:?}"
            );
            assert_eq!(github_repo_named(typed), Some(wanted.clone()), "{typed:?}");
        }
        // Another host and a DID name no GitHub repo.
        for typed in ["gitlab.com/acme", "notgithub.com/a/b", "did:web:a.example"] {
            assert_eq!(github_repo_named(typed), None, "{typed:?}");
        }
    }

    /// ADR-016 D3: the box's gate reads the bare `owner/repo` form too, so
    /// a private repo typed that way is no more echoed than an address.
    #[test]
    fn the_box_gate_reads_the_bare_owner_repo_form() {
        let typed = typed_repos("Lumenforge/HarborLight");
        assert_eq!(
            typed.names().map(ToString::to_string).collect::<Vec<_>>(),
            vec!["lumenforge/harborlight".to_string()]
        );
        assert!(!typed.shows(&crate::public_repo::PublicRepoAnswer::nothing()));
        // A text that names no repo needs no answer: the box keeps it.
        assert!(
            typed_repos("memory-safety").shows(&crate::public_repo::PublicRepoAnswer::nothing())
        );
    }
}
