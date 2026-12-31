//! `repo_names` — which GitHub repos a text, a subject or a whole claim
//! names (ADR-016 D2). PURE and total.
//!
//! One authority for the rule, read by two gates: the review app's pages
//! (`review-domain::public_repo`, which turns a name into a `ShownRepo` only
//! on GitHub's answer) and the claim index's pass (ADR-016 D9, which indexes
//! a claim only while GitHub calls every repo it names public). It lives in
//! the pure claim domain because both read the SAME claim texts; a second
//! reader could leave out the one text that carries a private repo's name.
//!
//! The reading is deliberately generous: percent-encoding (however often
//! applied), letter case, a trailing `.git`, repeated slashes, line breaks
//! inside an address and every GitHub host are undone or allowed for before
//! a name is looked for, and an address nobody can read fails closed
//! ([`TextRepos::unreadable`], [`SubjectNames::Never`]).

use std::collections::BTreeSet;

use crate::repo_name::RepoName;
use crate::UnsignedClaim;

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

    /// Whether every repo this claim names is public, by whatever the caller
    /// asked GitHub. A text that names something no answer can confirm is
    /// never public (fail closed, ADR-016 D2): `never` is checked first, so
    /// no predicate can override it.
    ///
    /// The caller supplies `is_public` because the ANSWER differs by reader:
    /// the app holds a five-minute memory of it, the claim index holds a
    /// per-name row with the last confirmation (ADR-016 D9). The rule which
    /// names must be public is one, and it is this.
    pub fn all_public(&self, is_public: impl Fn(&RepoName) -> bool) -> bool {
        !self.never && self.repos.iter().all(is_public)
    }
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

/// Every repo the index's rendering of one record names (ADR-016 D2/D9).
///
/// The index serves the subject, the object, every evidence link and — for a
/// counter — the reason, so the gate reads all of them. One owner for that
/// list, beside the page's own ([`claim_record_repos`]), so neither reader
/// can leave out the one text that carries a private repo's name.
#[must_use]
pub fn indexed_claim_repos(claim: &UnsignedClaim) -> ClaimRepos {
    let mut texts: Vec<&str> = Vec::with_capacity(2 + claim.evidence.len());
    texts.push(claim.object.as_str());
    if let Some(reason) = claim.reason.as_deref() {
        texts.push(reason);
    }
    texts.extend(claim.evidence.iter().map(String::as_str));
    ClaimRepos::of(&claim.subject, &texts)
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
pub const MAX_ADDRESSES: usize = 256;

/// The longest address read. GitHub refuses a longer one, and a bound keeps
/// a hostile text of many addresses from being read to its end for each.
pub const MAX_ADDRESS_BYTES: usize = 8 * 1024;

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
pub fn is_account_path(path: &str) -> bool {
    (1..=39).contains(&path.len())
        && path.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
        && !path.starts_with('-')
}
