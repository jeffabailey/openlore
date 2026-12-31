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

use ports::claim_domain::UnsignedClaim;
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

/// Every host whose addresses name a GitHub repo (ADR-016 D2, §3). One
/// repo is reachable under more than one of them — a web page, a raw file,
/// a tarball, the REST API — and a claim that carries any of them carries
/// the repo's name. Any other host is not one: `gist.github.com/{login}/{id}`
/// and `docs.github.com/en/rest` name no repo, and neither does
/// `mygithub.com`.
const GITHUB_HOSTS: [&str; 11] = [
    "github.com",
    "www.github.com",
    "m.github.com",
    "ssh.github.com",
    "api.github.com",
    "uploads.github.com",
    "codeload.github.com",
    "raw.github.com",
    "raw.githubusercontent.com",
    "media.githubusercontent.com",
    "github.dev",
];

/// What every host above ends in: where an address is looked for.
const GITHUB_DOMAINS: [&str; 3] = ["github.com", "githubusercontent.com", "github.dev"];

/// How many times percent-encoding is undone before a text is read. Encoded
/// encoding (`%252F`) is a name in disguise, so decoding repeats until it
/// stops changing — bounded, because a hostile text must not loop.
const MAX_DECODE_ROUNDS: usize = 4;

/// What the repo names inside one text are (ADR-016 D2).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TextRepos {
    /// Every repo an address in the text names.
    pub repos: Vec<RepoName>,
    /// The text carries a GitHub address of two or more parts that is NOT a
    /// readable repo name. Nobody can check it, so nothing it belongs to
    /// shows (fail closed).
    pub unreadable: bool,
}

/// What a claim's subject names (ADR-016 D2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SubjectNames {
    /// A GitHub account, or a subject outside GitHub: it names no repo and
    /// shows as it does today. GitHub accounts are public.
    NoRepo,
    /// These repos: the claim shows only while GitHub says every one of
    /// them is public.
    Repos(Vec<RepoName>),
    /// A `github:` subject that names neither an account nor a repo
    /// (`github:`, `github:a/b/c`, `github:-x`), or a GitHub address nobody
    /// can read: it NEVER shows. Fail closed — an unreadable name is not a
    /// safe name.
    Never,
}

/// What the texts of one claim need before a page may render them
/// (ADR-016 D2).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ClaimRepos {
    /// A name no answer can confirm: a `github:` subject naming neither an
    /// account nor a repo, or an unreadable GitHub address.
    never: bool,
    /// Every repo any rendered text of the claim names.
    repos: BTreeSet<RepoName>,
}

impl ClaimRepos {
    /// The repos the claim's `subject` and every `other` text a page renders
    /// of it name. `other` is the object, the evidence links, the headline,
    /// the title — EVERY string that reaches the response, because any of
    /// them can carry an address.
    pub fn of(subject: &str, other: &[&str]) -> Self {
        let mut repos = BTreeSet::new();
        let mut never = match subject_names(subject) {
            SubjectNames::Never => true,
            SubjectNames::Repos(names) => {
                repos.extend(names);
                false
            }
            SubjectNames::NoRepo => false,
        };
        for text in other {
            let found = repos_in_text(text);
            repos.extend(found.repos);
            never = never || found.unreadable;
        }
        Self { never, repos }
    }

    /// Also require the repo at this `owner/name` path — what a saved
    /// choice, an import, a scan row or a skipped-repo line names instead
    /// of an address. A path nobody can read never shows (fail closed).
    #[must_use]
    pub fn and_path(mut self, path: &str) -> Self {
        match RepoName::parse_path(path) {
            Some(name) => {
                self.repos.insert(name);
            }
            None => self.never = true,
        }
        self
    }

    /// The names a gate must ask GitHub about before this claim can show.
    pub fn names(&self) -> impl Iterator<Item = &RepoName> {
        self.repos.iter()
    }

    /// Whether a page may render this claim, given what GitHub said. Every
    /// repo any of its texts names must be public; a text that names
    /// something no answer can confirm never shows.
    pub fn shows(&self, answer: &PublicRepoAnswer) -> bool {
        !self.never && self.repos.iter().all(|name| answer.is_public(name))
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

/// Every repo a page's rendering of one published record names
/// (ADR-016 D2).
///
/// A page built from the record itself — the counter pages, the retract
/// preview — prints the subject and the object, and a counter-claim its
/// reason too; each can carry a GitHub address. One owner for that rule, so
/// a second page cannot read one text fewer than the first.
pub fn claim_record_repos(claim: &UnsignedClaim) -> ClaimRepos {
    let reason = claim.reason.as_deref().unwrap_or_default();
    ClaimRepos::of(&claim.subject, &[claim.object.as_str(), reason])
}

/// What `subject` names (ADR-016 D2). PURE and total.
///
/// `github:` in any letter case is read as GitHub; a GitHub address in any
/// scheme, host and letter case is read as the repo it addresses. Leading
/// and trailing spaces, percent-encoding (however many times it was
/// applied) and a trailing `.git` are undone first, so
/// ` GitHub:Owner%252FRepo.git ` and `github:owner/repo` name one repo.
pub fn subject_names(subject: &str) -> SubjectNames {
    let subject = as_a_browser_reads(subject.trim());
    let subject = subject.trim();
    if let Some(path) = github_scheme_path(subject) {
        return scheme_path_names(path);
    }
    let found = repos_in_text(subject);
    match (found.unreadable, found.repos.is_empty()) {
        (true, _) => SubjectNames::Never,
        (false, true) => SubjectNames::NoRepo,
        (false, false) => SubjectNames::Repos(found.repos),
    }
}

/// The GitHub ACCOUNT one typed text names (ADR-009 S3): `login`,
/// `@login`, `github:login`, or a `github.com/login` address with or
/// without a scheme, `www.`, or a trailing slash. PURE and total.
///
/// `None` when the text names a repo (two path segments), a longer path, or
/// a host that is not GitHub's. It lives beside [`subject_names`] because it
/// reads the SAME addresses by the same host list: a second reader could
/// call `notgithub.com/login` an account while this one refuses it.
pub fn github_account_named(text: &str) -> Option<String> {
    let read = as_a_browser_reads(text.trim());
    let read = read.trim().trim_start_matches('@').to_string();
    if let Some(path) = github_scheme_path(&read) {
        return account_of_path(path);
    }
    let rest = without_scheme(&read);
    let Some((host, path)) = rest.split_once('/') else {
        return account_of_path(rest);
    };
    GITHUB_HOSTS
        .contains(&host.to_ascii_lowercase().as_str())
        .then(|| account_of_path(path.trim_end_matches('/')))
        .flatten()
}

/// The repo a text names that carries no address at all: the `owner/repo` a
/// person types (ADR-009 S2). PURE and total.
///
/// The text is read as a browser reads it and stray slashes and spaces do
/// not count, so an encoded or disguised name is read as the name it is
/// (ADR-016 §3). What follows the name (`/tree/main`, a query, a fragment)
/// does not change which repo it is. An owner has no dot, so another host
/// (`gitlab.com/acme`) names no repo here.
pub fn bare_repo_named(text: &str) -> Option<RepoName> {
    let read = as_a_browser_reads(text).replace(is_address_break, "");
    let mut parts = read
        .split('/')
        .map(str::trim)
        .filter(|part| !part.is_empty());
    let owner = parts.next()?.trim_start_matches('@');
    let name = parts.next()?.split(['?', '#']).next()?;
    RepoName::parse_path(&normalized_path(&format!("{owner}/{name}")))
}

/// The one path segment that names an account, or `None`.
fn account_of_path(path: &str) -> Option<String> {
    (!path.contains('/') && is_account_path(path)).then(|| path.to_string())
}

/// The text without an `http://` or `https://` scheme, in any letter case.
fn without_scheme(read: &str) -> &str {
    ["https://", "http://"]
        .into_iter()
        .find_map(|scheme| {
            read.get(..scheme.len())
                .filter(|head| head.eq_ignore_ascii_case(scheme))
                .map(|_| &read[scheme.len()..])
        })
        .unwrap_or(read)
}

/// What the path of a `github:` subject names: a repo, an account, or
/// nothing anyone can read.
fn scheme_path_names(path: &str) -> SubjectNames {
    let path = normalized_path(path);
    if let Some(name) = RepoName::parse_path(&path) {
        return SubjectNames::Repos(vec![name]);
    }
    // `github:<login>` names an account, which is public on GitHub.
    if !path.contains('/') && is_account_path(&path) {
        return SubjectNames::NoRepo;
    }
    SubjectNames::Never
}

/// The path after a `github:` scheme in any letter case; `None` for any
/// other subject. Mirrors the authority gate's own scheme reading.
fn github_scheme_path(subject: &str) -> Option<&str> {
    let (scheme, path) = subject.split_once(':')?;
    scheme.eq_ignore_ascii_case("github").then_some(path)
}

/// Every repo a GitHub address or a `github:` reference inside `text`
/// names, and whether the text carries one nobody can read (ADR-016 D2).
///
/// PURE and total. The text is decoded until it stops changing before
/// anything is looked for, so an encoded name is read as the name it is.
pub fn repos_in_text(text: &str) -> TextRepos {
    let mut found = TextRepos::default();
    let read = as_a_browser_reads(text);
    addresses_in(&read, &mut found);
    addresses_across_breaks(&read, &mut found);
    found.repos.sort();
    found.repos.dedup();
    found
}

/// Read into `found` the addresses that tabs and line breaks cut in two. A
/// browser drops both from a link, so the link still leads to the repo.
///
/// A text that is one address loses every break. In prose a line break also
/// ends a sentence: in `see github.com/owner/name`, then `It works` on the
/// next line, the joined name `nameIt` is no name anybody wrote. So a joined
/// repo is left out when the text already names the same owner's repo that
/// it starts with, and every other joined address counts, wherever the
/// break is: in the host, in `repos/` or in the owner.
fn addresses_across_breaks(text: &str, found: &mut TextRepos) {
    if !text.contains(is_address_break) {
        return;
    }
    let start = text.trim_start_matches(|c: char| c <= ' ');
    let is_link = start
        .get(..4)
        .is_some_and(|scheme| scheme.eq_ignore_ascii_case("http"));
    if is_link || !text.contains(' ') {
        addresses_in(&text.replace(is_address_break, ""), found);
        return;
    }
    // A tab ends no sentence, so it always goes.
    let text = text.replace('\t', "");
    addresses_in(&text, found);
    let mut joined = TextRepos::default();
    addresses_in(&lines_joined(&text), &mut joined);
    found.unreadable |= joined.unreadable;
    let across: Vec<RepoName> = joined
        .repos
        .into_iter()
        .filter(|repo| !found.repos.iter().any(|whole| runs_on_from(repo, whole)))
        .collect();
    found.repos.extend(across);
}

fn is_address_break(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\r')
}

/// Whether `joined` is `whole` with the next line run on behind its name: a
/// word, or a dash that starts a list item. A next line that goes on as a
/// name does (`acme/api`, then `-internal`) is part of the name.
fn runs_on_from(joined: &RepoName, whole: &RepoName) -> bool {
    let is_word = |c: char| c.is_ascii_alphanumeric();
    joined
        .to_string()
        .strip_prefix(&whole.to_string())
        .is_some_and(|next| next.starts_with(is_word) || !next.contains(is_word))
}

/// The lines of prose as one, where an address could go on: a line that
/// ends in a comma or a bracket ends the address too.
fn lines_joined(text: &str) -> String {
    let goes_on = |c: char| c.is_ascii_alphanumeric() || "/._-:%?=&#@~+".contains(c);
    let mut joined = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find(is_address_break) {
        joined.push_str(&rest[..at]);
        rest = rest[at..].trim_start_matches(is_address_break);
        if !(joined.ends_with(goes_on) && rest.starts_with(goes_on)) {
            joined.push('\n');
        }
    }
    joined.push_str(rest);
    joined
}

/// The text as a browser resolves the address in it: percent-encoding
/// undone, `\` read as `/`, full-width characters and full stops read as
/// plain ones, and characters that show as nothing left out.
fn as_a_browser_reads(text: &str) -> String {
    decoded_until_stable(text)
        .chars()
        .filter(|c| {
            !matches!(
                c,
                '\u{ad}' | '\u{180e}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}'
                    | '\u{2060}'..='\u{2064}' | '\u{fe00}'..='\u{fe0f}' | '\u{feff}'
            )
        })
        .map(|c| match c {
            '\\' => '/',
            '\u{3002}' | '\u{ff61}' => '.',
            // The full-width forms stand in the same order as ASCII.
            '\u{ff01}'..='\u{ff5e}' => char::from_u32(u32::from(c) - 0xfee0).unwrap_or(c),
            other => other,
        })
        .collect()
}

/// Read every GitHub address and `github:` reference of `text`, already as
/// a browser reads it, into `found`.
fn addresses_in(text: &str, found: &mut TextRepos) {
    let lowered = text.to_ascii_lowercase();
    let mut read = 0;
    for domain in GITHUB_DOMAINS {
        for start in occurrences(&lowered, domain) {
            let end = start + domain.len();
            if !GITHUB_HOSTS.contains(&host_ending_at(&lowered, end)) {
                continue;
            }
            if let Some(path) = path_after_host(&text[end..]) {
                read_address(path, found);
            }
            read += 1;
            found.unreadable |= read > MAX_ADDRESSES;
            // Such a text never shows, whatever else it names.
            if found.unreadable {
                return;
            }
        }
    }
    for start in occurrences(&lowered, "github:") {
        let rest = &text[start + "github:".len()..];
        read += 1;
        let names = address_end(rest)
            .filter(|_| read <= MAX_ADDRESSES)
            .map(|whole| scheme_path_names(&first_word(whole)));
        match names {
            Some(SubjectNames::Repos(names)) => found.repos.extend(names),
            Some(SubjectNames::NoRepo) => {}
            Some(SubjectNames::Never) | None => {
                found.unreadable = true;
                return;
            }
        }
    }
}

/// The whole host name that ends at `end`: `gist.github.com`, not only the
/// `github.com` it ends in. No more of a longer name than shows that it is
/// not one of [`GITHUB_HOSTS`], so a hostile text is not read over and over.
fn host_ending_at(lowered: &str, end: usize) -> &str {
    let longest = GITHUB_HOSTS
        .iter()
        .map(|host| host.len())
        .max()
        .unwrap_or(0);
    let length = lowered.as_bytes()[..end]
        .iter()
        .rev()
        .take(longest + 1)
        .take_while(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.'))
        .count();
    lowered[end - length..end].trim_start_matches('.')
}

/// What follows a host, up to its path: a full stop that ends the host name
/// (`github.com./owner/name`) and a port are skipped, and a colon stands
/// for the slash in `git@github.com:owner/name`. `None` when the host is
/// not followed by a path.
fn path_after_host(rest: &str) -> Option<&str> {
    let rest = rest.trim_start_matches('.');
    let Some(after_colon) = rest.strip_prefix(':') else {
        return rest.strip_prefix('/');
    };
    let after_port = after_colon.trim_start_matches(|c: char| c.is_ascii_digit());
    match after_port.strip_prefix('/') {
        // `:443/owner/name` is a port; `:443/name` is the account `443`.
        Some(path) if path.trim_start_matches('/').contains('/') => Some(path),
        _ => Some(after_colon),
    }
}

/// Read one GitHub address's path into `found`: the repo it names, or that
/// it names something unreadable.
fn read_address(path: &str, found: &mut TextRepos) {
    let Some(whole) = address_end(path) else {
        found.unreadable = true;
        return;
    };
    // `/public/repo/../../owner/name` leads to `owner/name`. Nothing honest
    // is written that way, so it is not resolved: it never shows.
    if whole
        .split(['/', '?', '#'])
        .any(|part| matches!(part, "." | ".."))
    {
        found.unreadable = true;
        return;
    }
    let path = first_word(whole);
    let path = collapsed_slashes(path.trim_start_matches('/'));
    // `api.github.com/repos/{owner}/{name}` carries one more segment.
    let path = path.strip_prefix("repos/").unwrap_or(&path).to_string();
    let parts: Vec<&str> = path.split('/').filter(|part| !part.is_empty()).collect();
    let [owner, name, ..] = parts.as_slice() else {
        // A bare host or one segment addresses no repo: a person's page is
        // public, and nothing is hidden by it. But a query can carry the
        // name (`/login?return_to=/owner/name`), and nobody reads those.
        found.unreadable |= whole
            .split_once(['?', '#'])
            .is_some_and(|(_, query)| query.contains('/'));
        return;
    };
    match readable_repo(owner, name) {
        Some(repo) => found.repos.push(repo),
        None => found.unreadable = true,
    }
}

/// The most addresses read in one text; a text with more never shows.
const MAX_ADDRESSES: usize = 256;

/// The longest address read. GitHub refuses a longer one, and a bound keeps
/// a hostile text of many addresses from being read to its end for each.
const MAX_ADDRESS_BYTES: usize = 8 * 1024;

/// The whole address, its query and fragment included; `None` when it is
/// longer than [`MAX_ADDRESS_BYTES`].
fn address_end(text: &str) -> Option<&str> {
    text.char_indices()
        .take_while(|(at, _)| *at <= MAX_ADDRESS_BYTES)
        .find(|(_, c)| c.is_whitespace() || matches!(c, '"' | '<' | '>'))
        .map(|(at, _)| at)
        .or((text.len() <= MAX_ADDRESS_BYTES).then_some(text.len()))
        .map(|end| &text[..end])
}

/// The repo `owner/name` names, with ordinary trailing punctuation dropped
/// only when the name does not read as a repo with it. A repo really named
/// `tidepool.` is asked about as `tidepool.`; `tidepool),` in a sentence is
/// asked about as `tidepool`.
fn readable_repo(owner: &str, name: &str) -> Option<RepoName> {
    let name = normalized_path(name);
    if let Some(repo) = RepoName::parse(owner, &name) {
        return Some(repo);
    }
    let trimmed = name.trim_end_matches(|c: char| {
        matches!(
            c,
            ')' | '(' | ',' | ';' | ':' | '!' | '?' | '\'' | '"' | ']' | '[' | '>' | '<' | '.'
        )
    });
    RepoName::parse(owner, trimmed)
}

/// Where `needle` starts in `haystack`, every time.
fn occurrences(haystack: &str, needle: &str) -> Vec<usize> {
    let mut at = Vec::new();
    let mut from = 0;
    while let Some(found) = haystack[from..].find(needle) {
        at.push(from + found);
        from += found + needle.len();
    }
    at
}

/// The text up to the first character that cannot be inside an address.
fn first_word(text: &str) -> String {
    let end = text
        .find(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '<' | '>' | '?' | '#' | '&'))
        .unwrap_or(text.len());
    text[..end].to_string()
}

/// Repeated slashes read as one: `github.com//owner/repo` is one repo.
fn collapsed_slashes(path: &str) -> String {
    let mut out = String::with_capacity(path.len());
    let mut last_slash = false;
    for c in path.chars() {
        if c == '/' && last_slash {
            continue;
        }
        last_slash = c == '/';
        out.push(c);
    }
    out
}

/// Percent-encoding undone and a trailing `.git` dropped: the forms a repo
/// name arrives in that still name one repo (ADR-016 §3).
///
/// A trailing SLASH is not dropped here. In a web address it ends the path
/// and means nothing (`read_address` drops it); in a `github:` subject
/// `github:owner/` names no repo and no account, and fails closed.
fn normalized_path(path: &str) -> String {
    let decoded = decoded_until_stable(path);
    match decoded.strip_suffix(".git") {
        Some(shorter) if !shorter.is_empty() && !shorter.ends_with('/') => shorter.to_string(),
        _ => decoded,
    }
}

/// `%XX` decoded until decoding changes nothing, at most
/// [`MAX_DECODE_ROUNDS`] times: `%252F` is a slash in two coats, and a
/// hostile text must not make this loop.
fn decoded_until_stable(text: &str) -> String {
    let mut current = text.to_string();
    for _ in 0..MAX_DECODE_ROUNDS {
        let next = percent_decoded(&current);
        if next == current {
            return current;
        }
        current = next;
    }
    current
}

/// `%XX` decoded ONCE. A sequence that is not two hex digits is left as it
/// stands: a name nobody can read is refused later, never guessed at.
///
/// Bytes are decoded before they are read as text, so an encoded character
/// outside ASCII (`%E3%80%82`, a full stop to a browser) is read whole.
fn percent_decoded(text: &str) -> String {
    let bytes = text.as_bytes();
    let hex = |at: usize| bytes.get(at).and_then(|b| char::from(*b).to_digit(16));
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while let Some(byte) = bytes.get(i) {
        match (byte, hex(i + 1), hex(i + 2)) {
            (b'%', Some(high), Some(low)) => {
                out.push(u8::try_from(high * 16 + low).unwrap_or(*byte));
                i += 3;
            }
            _ => {
                out.push(*byte);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Whether a one-segment `github:` path names an account; any other path is
/// `Never`. A login may END in a hyphen: GitHub refuses one today, but
/// older accounts have it, and their owners must still read their own link.
pub(crate) fn is_account_path(path: &str) -> bool {
    (1..=39).contains(&path.len())
        && path.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
        && !path.starts_with('-')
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
            let names = ClaimRepos::of("", &[text]).repos;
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
