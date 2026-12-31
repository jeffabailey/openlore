//! The public repo page's projection and states (ADR-014 D6, D7). PURE:
//! GitHub's answers in, what a visitor may see out.
//!
//! The page shows two things that must never be mistaken for each other: a
//! repo's public details, and what OpenLore INFERRED from public signals.
//! An inference names no author and carries no confidence, so nothing here
//! projects one (D7). Nothing in this module can read private state: it
//! never sees a suggestion, a queue or a store row — only a
//! [`RepoProfile`] and the candidates the pure derivation made from public
//! signals.

use ports::claim_domain::authority::{requirement, ClaimShape, Requirement};
use ports::claim_domain::identity_link::is_reserved_predicate;
use ports::claim_domain::{bare_did, ClaimLineage, RetractionIndex};
use ports::{
    CandidateClaim, GithubError, HarvestCoverage, NetworkResultRowRaw, RankedContributor,
    RawContributor, RepoProfile,
};
use scraper_domain::select_contributors;

use crate::network_claim::{network_claim_row, NetworkClaimRow};
use crate::philosophy_slug;
use crate::views::safe_http_url;

/// Public repo details, ready to render: every external URL already
/// admitted by [`safe_http_url`], the last push already a date (ADR-014 D8,
/// D9). Its own fields, never GitHub's raw body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepoCard {
    /// `owner/name` as GitHub serves it NOW (a renamed repo shows under its
    /// current name, ADR-014 D3).
    pub full_name: String,
    pub owner_login: String,
    pub description: Option<String>,
    /// The repo's website, only when it is an `http(s)` address.
    pub homepage: Option<String>,
    pub language: Option<String>,
    pub topics: Vec<String>,
    /// The licence's SPDX id, when GitHub identified one.
    pub license: Option<String>,
    pub stars: u64,
    pub forks: u64,
    /// The last push as its date (`2026-09-01`), never a timestamp.
    pub last_push_date: Option<String>,
    pub owner_avatar_url: Option<String>,
    /// Where the repo itself lives.
    pub html_url: String,
    pub inferred: Inferred,
    /// What the page must say about how completely the scan read the repo's
    /// files, when there is something to say (ADR-015 D3). `None` when every
    /// read came back whole, when GitHub listed no files at all (there is
    /// nothing to warn about), and when the scan did not finish at all — then
    /// the section says so itself.
    pub scan_notice: Option<&'static str>,
    /// The people GitHub says write the code. No philosophy is ever
    /// attached to one of them: an inference is nobody's belief (ADR-014
    /// §7).
    pub contributors: Contributors,
}

/// What the scan of public signals produced, or that it did not finish
/// (ADR-014 D6): a failure is NEVER shown as "none inferred".
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Inferred {
    Scanned(Vec<InferredPhilosophy>),
    Unavailable,
}

/// One philosophy the scanner inferred, with the signals that produced it.
/// No author and no confidence: every inference carries the same default,
/// which shown as a number would look like a measurement (ADR-014 D7).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InferredPhilosophy {
    /// `dependency-pinning` of `org.openlore.philosophy.dependency-pinning`.
    pub slug: String,
    pub signals: Vec<InferredSignal>,
}

/// One public signal behind an inference: what was seen, and where.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InferredSignal {
    /// The signal in the scanner's own words ("Cargo.lock committed").
    pub value: String,
    /// The public GitHub URL evidencing it, when it is an `http(s)` one.
    pub evidence_url: Option<String>,
}

/// Who GitHub says contributes to the repo (ADR-014 D6). GitHub's own "I
/// will not list them" is its ANSWER, not a failure: it is told apart from
/// a read that did not come back, and only it may be remembered (D5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Contributors {
    /// The top human contributors, most commits first. Empty when only
    /// bots, or nobody, contributed.
    Listed(Vec<RankedContributor>),
    /// GitHub answered that it does not list this repo's contributors (the
    /// list is too large, or the repo is empty).
    NotListedByGithub,
    /// The read did not come back. Never "none", never "GitHub does not
    /// list them" (law `failuresAreNamed`).
    Unavailable,
}

/// The claims people published about the repo (ADR-014 D6, D7). An index
/// that said nothing is never shown as "nobody has claimed anything".
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RepoClaims {
    Listed(Vec<NetworkClaimRow>),
    Unavailable,
}

impl RepoClaims {
    /// These claims, when the search could not prove there are no others:
    /// the claims found still show, and finding none is `Unavailable`, never
    /// "nobody has claimed anything" (ADR-014 D6). PURE.
    #[must_use]
    pub fn possibly_incomplete(self) -> Self {
        match self {
            Self::Listed(claims) if claims.is_empty() => Self::Unavailable,
            found => found,
        }
    }

    /// The distinct author DIDs of the claims SHOWN, sorted (ADR-014 D7).
    /// A withdrawn claim is not shown, so its author is not named here, and
    /// a visitor cannot read who withdrew what off this list.
    pub fn authors(&self) -> Vec<&str> {
        match self {
            Self::Unavailable => Vec::new(),
            Self::Listed(claims) => {
                let mut dids: Vec<&str> = claims
                    .iter()
                    .map(|claim| claim.author_did.as_str())
                    .collect();
                dids.sort_unstable();
                dids.dedup();
                dids
            }
        }
    }
}

/// How many human contributors the public page shows (ADR-014 D4).
pub const PUBLIC_CONTRIBUTOR_COUNT: usize = 10;

/// The top human contributors of the raw rows GitHub served: the bot rule
/// and the ranking are `scraper_domain::select_contributors`'s, unchanged —
/// this page does not get its own idea of who is a person. PURE.
pub fn contributors_from(rows: &[RawContributor]) -> Contributors {
    Contributors::Listed(select_contributors(rows, PUBLIC_CONTRIBUTOR_COUNT).people)
}

/// Classify one failed contributor read (ADR-014 D6, law `failuresAreNamed`).
/// Exhaustive over [`GithubError`] with no wildcard arm: a new failure mode
/// cannot silently become "GitHub does not list them", which the page
/// remembers for 15 minutes. PURE.
pub fn contributors_outcome(error: &GithubError) -> Contributors {
    match error {
        GithubError::ContributorsUnavailable { .. } => Contributors::NotListedByGithub,
        GithubError::NotFound { .. }
        | GithubError::NotPublic { .. }
        | GithubError::RateLimited { .. }
        | GithubError::TokenRejected
        | GithubError::Network(_)
        | GithubError::Unavailable { .. }
        | GithubError::ApiShape(_) => Contributors::Unavailable,
    }
}

/// The claims about the repo a visitor may see, from EVERY row the index
/// returned for its subject (ADR-014 D7). PURE.
///
/// Three kinds of row never show, and the index returns all of them:
/// a claim its OWN author withdrew, the withdrawal records themselves, and
/// an identity link, which is not a claim about the repo (U-27). A counter,
/// and a `retracts` by anybody but the claim's author, hide nothing: they
/// are not the author's own withdrawal (ADR-060 I-RF-4). The whole set is
/// read before anything is dropped, so a withdrawal that arrived after what
/// it withdraws still counts.
pub fn claims_about(rows: &[NetworkResultRowRaw]) -> RepoClaims {
    let lineages: Vec<ClaimLineage<'_>> = rows.iter().map(row_lineage).collect();
    let withdrawn = RetractionIndex::build(&lineages);
    let mut shown: Vec<NetworkClaimRow> = rows
        .iter()
        .zip(&lineages)
        .filter(|(row, lineage)| {
            !lineage.is_retraction()
                && !withdrawn.is_self_retracted(lineage)
                && !is_reserved_predicate(&row.predicate)
        })
        .map(|(row, lineage)| NetworkClaimRow {
            author_did: lineage.author_did.to_string(),
            ..network_claim_row(row)
        })
        .collect();
    // One order for every visitor, whatever order the index answered in.
    shown.sort_by(|left, right| claim_order(left).cmp(&claim_order(right)));
    RepoClaims::Listed(shown)
}

/// The order claims are shown in: the philosophy, then its author, then the
/// claim itself — total, so the page is a function of the rows alone.
fn claim_order(row: &NetworkClaimRow) -> (&str, &str, &str) {
    (&row.object, &row.author_did, &row.cid)
}

/// The reference-graph facts of one indexed row the withdrawal rules read.
/// The author is the bare DID: the index names an app-signed row's author by
/// a DID URL (`{did}#org.openlore.application`) and a self-attested row's by
/// the DID alone, and both are one person.
fn row_lineage(row: &NetworkResultRowRaw) -> ClaimLineage<'_> {
    ClaimLineage {
        author_did: bare_did(&row.author_did.0),
        cid: &row.cid.0,
        references: &row.references,
    }
}

/// What the page answers (ADR-014 D6). A repo GitHub does not serve is not
/// a state here: it has its own "not found" answer, which tells nothing
/// apart about a missing and a private repo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RepoPageState {
    Found(Box<RepoCard>),
    Unavailable(ScanRefusal),
}

/// Why no page could be built now, each with a cause time removes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScanRefusal {
    /// The hour's public allowance is spent, or GitHub's budget is at the
    /// floor: nothing was asked of GitHub.
    Busy,
    /// GitHub did not answer (down, rate limited, or a body we cannot read),
    /// or its last answer said our requests are used up until its reset.
    GithubUnreachable,
}

/// What GitHub's answer to the DETAILS read means for the page (ADR-014 D6,
/// law `failuresAreNamed`). Exhaustive over [`GithubError`] with no wildcard
/// arm, so a new failure mode cannot silently become "not found".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DetailsOutcome {
    /// GitHub answered that no public repo is there (missing, or private:
    /// the public API cannot tell them apart).
    Gone,
    /// GitHub gave no answer at all. Never "not found", never "none".
    Unreachable,
}

/// Classify one failed details read. PURE.
pub fn details_outcome(error: &GithubError) -> DetailsOutcome {
    match error {
        GithubError::NotFound { .. } | GithubError::NotPublic { .. } => DetailsOutcome::Gone,
        GithubError::RateLimited { .. }
        | GithubError::TokenRejected
        | GithubError::Network(_)
        | GithubError::Unavailable { .. }
        | GithubError::ApiShape(_)
        | GithubError::ContributorsUnavailable { .. } => DetailsOutcome::Unreachable,
    }
}

/// What the page says when GitHub listed only part of a repo's files
/// (ADR-015 D3). A reader who sees fewer philosophies than they expect is
/// owed the reason.
pub const FILE_LIST_CUT_SHORT_NOTICE: &str =
    "GitHub lists only part of this repo's files, so some philosophies may be missing.";

/// What the page says when the file CONTENTS could not be read at all — no
/// token, or the one request failed (ADR-015 D3). Without it, silence reads as
/// proof that the repo has nothing to show.
pub const CONTENTS_NOT_READ_NOTICE: &str =
    "Some files could not be read, so some philosophies may be missing.";

/// What the page says when a wanted file was left unread because it is too
/// large, binary, or past a limit of the contents read (ADR-015 D3).
pub const CONTENTS_CUT_SHORT_NOTICE: &str =
    "Some files are too large to read, so some philosophies may be missing.";

/// What a coverage owes the page and the cache (ADR-015 D3's coverage table).
///
/// One owner for the whole row, because the two answers are decided by the
/// same fact and must never disagree: a scan the reader is warned about
/// because nothing could be read is also the scan that must NOT be remembered,
/// while one whose answer will be identical next time is remembered with its
/// warning.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScanDisclosure {
    /// The notice the reader is owed, if any.
    pub notice: Option<&'static str>,
    /// How long the next views may be served from this scan instead of
    /// asking GitHub again. `None` is a scan nobody may be shown twice.
    pub held_for: Option<u64>,
}

/// The row ADR-015 D3's coverage table gives `coverage`. PURE + total.
pub fn scan_disclosure(coverage: HarvestCoverage) -> ScanDisclosure {
    match coverage {
        HarvestCoverage::Complete
        | HarvestCoverage::FileListUnavailable
        | HarvestCoverage::LanguagesNotCounted => ScanDisclosure {
            notice: None,
            held_for: Some(PUBLIC_SCAN_LIFETIME_SECS),
        },
        HarvestCoverage::FileListCutShort => ScanDisclosure {
            notice: Some(FILE_LIST_CUT_SHORT_NOTICE),
            held_for: Some(PUBLIC_SCAN_LIFETIME_SECS),
        },
        // Soon read again: a token may arrive, and GitHub may answer, so this
        // scan is held for five minutes and not the usual fifteen
        // (ADR-015 D3).
        HarvestCoverage::ContentsNotRead => ScanDisclosure {
            notice: Some(CONTENTS_NOT_READ_NOTICE),
            held_for: Some(UNREAD_CONTENTS_SCAN_LIFETIME_SECS),
        },
        // A file too large to read is too large next time too.
        HarvestCoverage::ContentsCutShort => ScanDisclosure {
            notice: Some(CONTENTS_CUT_SHORT_NOTICE),
            held_for: Some(PUBLIC_SCAN_LIFETIME_SECS),
        },
    }
}

/// Project the candidates the pure derivation made from public signals into
/// what the inferred section shows, in the order the derivation produced
/// them. PURE.
pub fn inferred_from(candidates: &[CandidateClaim]) -> Inferred {
    Inferred::Scanned(
        candidates
            .iter()
            .map(|candidate| InferredPhilosophy {
                slug: philosophy_slug(&candidate.object).to_string(),
                signals: candidate
                    .source_signals()
                    .iter()
                    .map(|signal| InferredSignal {
                        value: signal.value.clone(),
                        evidence_url: safe_http_url(&signal.source_url),
                    })
                    .collect(),
            })
            .collect(),
    )
}

/// The date of an RFC 3339 instant (`2026-09-01T00:00:00Z` -> `2026-09-01`),
/// or `None` when GitHub served something else. PURE.
fn push_date(pushed_at: Option<&String>) -> Option<String> {
    let at = pushed_at?.trim();
    let date = at.split('T').next().unwrap_or_default();
    let shaped = date.len() == 10
        && date.chars().enumerate().all(|(i, c)| {
            if i == 4 || i == 7 {
                c == '-'
            } else {
                c.is_ascii_digit()
            }
        });
    shaped.then(|| date.to_string())
}

/// Project one public repo and its inferences into the card the page
/// renders. Every external URL passes [`safe_http_url`], so a `javascript:`
/// website is simply not there to render (ADR-014 D8). PURE.
pub fn repo_card(
    profile: &RepoProfile,
    inferred: Inferred,
    scan_notice: Option<&'static str>,
    contributors: Contributors,
) -> RepoCard {
    RepoCard {
        contributors,
        scan_notice,
        html_url: format!("https://github.com/{}", profile.facts.full_name),
        full_name: profile.facts.full_name.clone(),
        owner_login: profile.facts.owner_login.clone(),
        description: profile.description.clone(),
        homepage: profile.homepage.as_deref().and_then(safe_http_url),
        language: profile.language.clone(),
        topics: profile.topics.clone(),
        license: profile.license.clone(),
        stars: profile.stars,
        forks: profile.forks,
        last_push_date: push_date(profile.pushed_at.as_ref()),
        owner_avatar_url: profile.owner_avatar_url.as_deref().and_then(safe_http_url),
        inferred,
    }
}

// -----------------------------------------------------------------------------
// Which repo an address or a claim subject names (ADR-014 D1, R3)
// -----------------------------------------------------------------------------

/// Where every public repo page lives. Both directions below read this one
/// prefix, so an address a page links to is an address the page serves.
pub const REPO_PAGE_PREFIX: &str = "/repo/";

/// The relation the repo page asks the authority rules about. It asks only
/// which repo a subject names, so any assertion predicate answers the same;
/// this is the one every suggestion carries.
const EMBODIES_PHILOSOPHY: &str = "embodiesPhilosophy";

/// The repo a claim subject names, by the existing authority parser — no
/// second repo-name parser exists (ADR-014 D1, §4). A bare login, an extra
/// segment, a character GitHub does not allow and a name only the looser
/// import shape would accept (`..`) all name no repo.
fn repo_in(subject: &str) -> Option<(String, String)> {
    match requirement(ClaimShape {
        subject,
        predicate: EMBODIES_PHILOSOPHY,
        reference_types: &[],
    }) {
        Requirement::Repo { owner, name } => Some((owner, name)),
        _ => None,
    }
}

/// The page this claim subject's repo has here, when the subject names
/// exactly one repo: `/repo/{owner}/{name}`. Anything else — a person, a
/// malformed `github:` subject, another scheme — has no page, and the
/// caller keeps whatever link it had (R3). PURE.
pub fn repo_page_path(subject: &str) -> Option<String> {
    let (owner, name) = repo_in(subject)?;
    Some(format!("{REPO_PAGE_PREFIX}{owner}/{name}"))
}

/// The repo the address `path` names: the inverse of [`repo_page_path`].
/// An address naming anything else names no repo, and nothing is asked of
/// GitHub for it (ADR-014 D1). PURE.
pub fn repo_named_by(path: &str) -> Option<(String, String)> {
    repo_in(&format!("github:{}", path.strip_prefix(REPO_PAGE_PREFIX)?))
}

// -----------------------------------------------------------------------------
// The in-memory cache of complete public scans (ADR-014 D5), as a VALUE
// -----------------------------------------------------------------------------

/// How long a public scan may be shown (ADR-014 D5).
pub const PUBLIC_SCAN_LIFETIME_SECS: u64 = 15 * 60;

/// How long a scan that could not read the file contents may be shown
/// (ADR-015 D3). A token may arrive and GitHub may answer, so this scan is
/// held long enough to spare GitHub a second read of a repo a visitor is
/// reading now, and no longer.
pub const UNREAD_CONTENTS_SCAN_LIFETIME_SECS: u64 = 5 * 60;

/// How many repos the public scan cache holds; the oldest goes out first.
pub const PUBLIC_SCAN_CACHE_LIMIT: usize = 256;

/// The cache key of a requested repo: its name in lower case, so the same
/// repo asked for in any letter case is the same entry (ADR-014 D5). PURE.
pub fn scan_key(owner: &str, name: &str) -> String {
    format!("{owner}/{name}").to_ascii_lowercase()
}

/// A scan the cache may hold: one whose inferences AND contributors came
/// back. There is no other way to build one, so a temporary failure cannot
/// be cached and later shown as what the repo is (ADR-014 D5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompleteScan(Box<RepoCard>);

impl CompleteScan {
    /// `Some` only when every read the card holds came back: the harvest
    /// gave its inferences, and GitHub either listed the contributors or
    /// answered that it will not list them — its own answer, which may be
    /// remembered. A read that did not come back is not a complete scan.
    pub fn of(card: RepoCard) -> Option<Self> {
        let scanned = matches!(card.inferred, Inferred::Scanned(_));
        let answered = match card.contributors {
            Contributors::Listed(_) | Contributors::NotListedByGithub => true,
            Contributors::Unavailable => false,
        };
        (scanned && answered).then(|| Self(Box::new(card)))
    }

    pub fn card(&self) -> &RepoCard {
        &self.0
    }
}

/// One held scan, when it was stored, and how long it may be shown: a scan
/// that read less than the rules wanted is held for less time than one that
/// read everything (ADR-015 D3).
#[derive(Debug, Clone, PartialEq, Eq)]
struct HeldScan {
    key: String,
    stored_at: u64,
    held_for: u64,
    scan: CompleteScan,
}

impl HeldScan {
    /// Whether this scan may still be shown at `now`.
    fn fresh_at(&self, now: u64) -> bool {
        now.saturating_sub(self.stored_at) < self.held_for
    }
}

/// The public scans held in memory, oldest first. A value: the composition
/// root holds it and the clock, every decision is here (ADR-014 D5).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ScanCache {
    held: Vec<HeldScan>,
}

impl ScanCache {
    /// The cache without the scan for `key` (ADR-016 D3): the gate says
    /// the repo is not public, so its card may not be shown again. PURE.
    #[must_use]
    pub fn without(self, key: &str) -> Self {
        Self {
            held: self
                .held
                .into_iter()
                .filter(|held| held.key != key)
                .collect(),
        }
    }

    /// The scan for `key` while it is younger than the time it was held for;
    /// an older one is never shown. PURE.
    pub fn fresh(&self, key: &str, now: u64) -> Option<&RepoCard> {
        self.held
            .iter()
            .find(|held| held.key == key && held.fresh_at(now))
            .map(|held| held.scan.card())
    }

    /// The cache with `scan` stored for `key` at `now` for `held_for`
    /// seconds: any entry of that key is replaced, scans past their own
    /// lifetime are dropped, and the oldest go out until at most
    /// [`PUBLIC_SCAN_CACHE_LIMIT`] remain. PURE.
    pub fn stored(self, key: String, scan: CompleteScan, now: u64, held_for: u64) -> Self {
        let mut held: Vec<HeldScan> = self
            .held
            .into_iter()
            .filter(|held| held.key != key && held.fresh_at(now))
            .collect();
        held.push(HeldScan {
            key,
            stored_at: now,
            held_for,
            scan,
        });
        let over = held.len().saturating_sub(PUBLIC_SCAN_CACHE_LIMIT);
        held.drain(..over);
        Self { held }
    }

    /// How many scans are held (the cap's observation).
    #[cfg(test)]
    fn held_count(&self) -> usize {
        self.held.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    /// R3: a subject naming one repo has a page here, in the letter case it
    /// names; a person, an extra segment, `..`, a name GitHub would not
    /// serve and any other scheme have none.
    #[test]
    fn only_a_subject_naming_one_repo_has_a_page() {
        assert_eq!(
            repo_page_path("github:priyaraman/tidepool").as_deref(),
            Some("/repo/priyaraman/tidepool")
        );
        assert_eq!(
            repo_page_path("github:PriyaRaman/Tide.Pool_1").as_deref(),
            Some("/repo/PriyaRaman/Tide.Pool_1")
        );
        for nothing in [
            "github:priyaraman",
            "github:priyaraman/",
            "github:-priyaraman/tidepool",
            "github:priyaraman/tide pool",
            "github:priyaraman/tidepool/issues",
            "github:priyaraman/..",
            "github:priyaraman/.",
            "github:",
            "gitlab:priyaraman/tidepool",
            "did:plc:priya",
            "priyaraman/tidepool",
            "",
        ] {
            assert_eq!(repo_page_path(nothing), None, "{nothing}");
        }
    }

    /// ADR-014 D1: only an address naming one public repo goes further; a
    /// bare login, an extra segment, a character GitHub does not allow and
    /// a name the import shape would accept (`..`) all name no repo.
    #[test]
    fn only_an_address_naming_one_repo_names_a_repo() {
        assert_eq!(
            repo_named_by("/repo/priyaraman/tidepool"),
            Some(("priyaraman".to_string(), "tidepool".to_string()))
        );
        assert_eq!(
            repo_named_by("/repo/PriyaRaman/Tide.Pool_1"),
            Some(("PriyaRaman".to_string(), "Tide.Pool_1".to_string()))
        );
        for nothing in [
            "/repo/priyaraman",
            "/repo/priyaraman/",
            "/repo/-priyaraman/tidepool",
            "/repo/priyaraman/tide%20pool",
            "/repo/priyaraman/tide pool",
            "/repo/priyaraman/tidepool/issues",
            "/repo/priyaraman/..",
            "/repo/",
            "/repos",
        ] {
            assert_eq!(repo_named_by(nothing), None, "{nothing}");
        }
    }

    proptest! {
        /// R3's law: every address [`repo_page_path`] hands a link is an
        /// address the page's own parser accepts, and it names the same
        /// repo. A link into the app can therefore never 404.
        #[test]
        fn every_address_linked_is_served_for_the_same_repo(
            owner in "[a-zA-Z0-9][a-zA-Z0-9-]{0,20}[a-zA-Z0-9]",
            name in "[a-zA-Z0-9._-]{1,40}",
        ) {
            prop_assume!(name != "." && name != "..");
            let subject = format!("github:{owner}/{name}");
            let path = repo_page_path(&subject).expect("a subject naming one repo");
            prop_assert_eq!(path, format!("/repo/{owner}/{name}"));
            prop_assert_eq!(
                repo_named_by(&format!("/repo/{owner}/{name}")),
                Some((owner, name))
            );
        }

        /// A subject that names more than a repo, or no repo, never links
        /// into the app.
        #[test]
        fn a_subject_that_is_not_one_repo_links_nowhere_here(
            owner in "[a-zA-Z0-9]{1,20}",
            name in "[a-zA-Z0-9]{1,20}",
            extra in "[a-zA-Z0-9]{1,20}",
        ) {
            prop_assert_eq!(repo_page_path(&format!("github:{owner}")), None);
            prop_assert_eq!(
                repo_page_path(&format!("github:{owner}/{name}/{extra}")),
                None
            );
            prop_assert_eq!(repo_page_path(&format!("github:{owner}/..")), None);
            prop_assert_eq!(repo_page_path(&format!("gitlab:{owner}/{name}")), None);
        }
    }

    fn facts(full_name: &str) -> ports::RepoFacts {
        ports::RepoFacts {
            repo_id: 913_477_201,
            full_name: full_name.to_string(),
            owner_id: 4_210_001,
            owner_login: full_name.split('/').next().unwrap_or_default().to_string(),
            owner_kind: ports::RepoOwnerKind::User,
            fork: false,
            archived: false,
        }
    }

    fn profile(full_name: &str) -> RepoProfile {
        RepoProfile {
            facts: facts(full_name),
            description: Some("Tide models".to_string()),
            homepage: None,
            language: Some("Rust".to_string()),
            topics: vec!["oceanography".to_string()],
            license: Some("MIT".to_string()),
            stars: 120,
            forks: 17,
            pushed_at: Some("2026-09-01T00:00:00Z".to_string()),
            owner_avatar_url: None,
        }
    }

    fn scanned_card(full_name: &str) -> RepoCard {
        repo_card(
            &profile(full_name),
            Inferred::Scanned(Vec::new()),
            None,
            Contributors::Listed(Vec::new()),
        )
    }

    fn contributor(login: &str, user_id: u64, contributions: u64) -> RawContributor {
        RawContributor {
            login: login.to_string(),
            user_id,
            account_type: "User".to_string(),
            contributions,
        }
    }

    /// One indexed row: who signed it, its own CID, its predicate and what
    /// it references.
    fn indexed(
        author_did: &str,
        cid: &str,
        predicate: &str,
        references: Vec<ports::claim_domain::ClaimReference>,
    ) -> NetworkResultRowRaw {
        NetworkResultRowRaw {
            author_did: ports::claim_domain::Did(author_did.to_string()),
            cid: ports::claim_domain::Cid(cid.to_string()),
            subject: "github:priyaraman/tidepool".to_string(),
            predicate: predicate.to_string(),
            object: "org.openlore.philosophy.reproducible-builds".to_string(),
            confidence: 0.85,
            composed_at: "2026-10-04T15:02:11Z".parse().expect("an instant"),
            verified_against: ports::claim_domain::KeyId(author_did.to_string()),
            evidence: Vec::new(),
            references,
            provenance: ports::PeerClaimProvenance::AppSigned,
        }
    }

    fn references(
        ref_type: ports::claim_domain::ReferenceType,
        cid: &str,
    ) -> Vec<ports::claim_domain::ClaimReference> {
        vec![ports::claim_domain::ClaimReference {
            ref_type,
            cid: ports::claim_domain::Cid(cid.to_string()),
        }]
    }

    fn shown_cids(claims: &RepoClaims) -> Vec<&str> {
        match claims {
            RepoClaims::Unavailable => Vec::new(),
            RepoClaims::Listed(rows) => rows.iter().map(|row| row.cid.as_str()).collect(),
        }
    }

    fn signal(kind: ports::SignalKind, value: &str, source_url: &str) -> ports::Signal {
        ports::Signal {
            kind,
            value: value.to_string(),
            source_url: source_url.to_string(),
        }
    }

    /// Law `failuresAreNamed` (ADR-014 §6): the exhaustive table over every
    /// `GithubError`. Only GitHub's own "no public repo there" is `Gone`;
    /// every other failure is named as no answer, never as "not found".
    // bypass: a closed error set; one row per variant IS the universe.
    #[test]
    fn only_a_gone_answer_is_gone_and_every_other_failure_is_unreachable() {
        let target = || "priyaraman/tidepool".to_string();
        for (error, expected) in [
            (
                GithubError::NotFound { target: target() },
                DetailsOutcome::Gone,
            ),
            (
                GithubError::NotPublic { target: target() },
                DetailsOutcome::Gone,
            ),
            (
                GithubError::RateLimited {
                    authenticated: true,
                },
                DetailsOutcome::Unreachable,
            ),
            (
                GithubError::RateLimited {
                    authenticated: false,
                },
                DetailsOutcome::Unreachable,
            ),
            (GithubError::TokenRejected, DetailsOutcome::Unreachable),
            (
                GithubError::Network("connection refused".to_string()),
                DetailsOutcome::Unreachable,
            ),
            (
                GithubError::ApiShape("unexpected HTTP status 503".to_string()),
                DetailsOutcome::Unreachable,
            ),
            (
                GithubError::ContributorsUnavailable {
                    target: target(),
                    reason: "too large".to_string(),
                },
                DetailsOutcome::Unreachable,
            ),
        ] {
            assert_eq!(details_outcome(&error), expected, "{error:?}");
            assert_eq!(
                details_outcome(&error) == DetailsOutcome::Gone,
                error.is_gone(),
                "{error:?} must agree with GitHub's own gone answer"
            );
        }
    }

    /// The last push reads as a date; anything else GitHub might serve is
    /// shown as no date at all, never as a timestamp.
    #[test]
    fn the_last_push_is_projected_as_a_date_or_nothing() {
        let date_of = |pushed_at: Option<&str>| {
            repo_card(
                &RepoProfile {
                    pushed_at: pushed_at.map(str::to_string),
                    ..profile("priyaraman/tidepool")
                },
                Inferred::Unavailable,
                None,
                Contributors::Unavailable,
            )
            .last_push_date
        };
        assert_eq!(
            date_of(Some("2026-09-01T00:00:00Z")).as_deref(),
            Some("2026-09-01")
        );
        assert_eq!(date_of(Some("2026-09-01")).as_deref(), Some("2026-09-01"));
        for odd in ["", "yesterday", "2026-9-1T00:00:00Z", "20260901"] {
            assert_eq!(date_of(Some(odd)), None, "{odd:?}");
        }
        assert_eq!(date_of(None), None);
    }

    /// ADR-014 D8 (law `shownLinksAreHttp`, the `safe_http_url` property
    /// extended to `RepoCard`). Universe: every website and avatar scheme.
    /// Only `http(s)` reaches the card.
    #[test]
    fn only_http_websites_and_avatars_reach_the_card() {
        for unsafe_url in [
            "javascript:alert(1)",
            "data:text/html;base64,PHM+",
            "file:///etc/passwd",
            "ftp://example.test/x",
            "//example.test/x",
            "",
        ] {
            let card = repo_card(
                &RepoProfile {
                    homepage: Some(unsafe_url.to_string()),
                    owner_avatar_url: Some(unsafe_url.to_string()),
                    ..profile("priyaraman/tidepool")
                },
                Inferred::Unavailable,
                None,
                Contributors::Unavailable,
            );
            assert_eq!(card.homepage, None, "{unsafe_url}");
            assert_eq!(card.owner_avatar_url, None, "{unsafe_url}");
        }
        let card = repo_card(
            &RepoProfile {
                homepage: Some("https://tidepool.example/docs".to_string()),
                owner_avatar_url: Some(
                    "https://avatars.githubusercontent.com/u/4210001".to_string(),
                ),
                ..profile("priyaraman/tidepool")
            },
            Inferred::Unavailable,
            None,
            Contributors::Unavailable,
        );
        assert_eq!(
            card.homepage.as_deref(),
            Some("https://tidepool.example/docs")
        );
        assert!(card.owner_avatar_url.is_some());
    }

    /// Law `inferencesArePublicOnly` (ADR-014 §6): an inference is exactly
    /// what the public signals gave — one row per candidate, its slug, its
    /// signals in order, and no other philosophy.
    #[test]
    fn every_inference_comes_from_the_signals_that_produced_it() {
        let mapping = scraper_domain::load_mapping(scraper_domain::EMBEDDED_MAPPING_YAML)
            .expect("the embedded SSOT mapping");
        let signals = vec![
            signal(
                ports::SignalKind::DependencyManifestPinned,
                "Cargo.lock committed",
                "https://github.com/priyaraman/tidepool/blob/main/Cargo.lock",
            ),
            signal(
                ports::SignalKind::MemorySafetyLanguage,
                "primary language Rust",
                "javascript:alert(1)",
            ),
        ];
        let candidates =
            scraper_domain::derive_candidates("github:priyaraman/tidepool", &signals, &mapping);
        let Inferred::Scanned(inferred) = inferred_from(&candidates) else {
            panic!("a finished scan is Scanned");
        };
        assert_eq!(
            inferred.iter().map(|i| i.slug.as_str()).collect::<Vec<_>>(),
            ["dependency-pinning", "memory-safety"]
        );
        assert_eq!(
            inferred[0].signals,
            [InferredSignal {
                value: "Cargo.lock committed".to_string(),
                evidence_url: Some(
                    "https://github.com/priyaraman/tidepool/blob/main/Cargo.lock".to_string()
                ),
            }]
        );
        // An evidence URL that is not an http(s) address is not linked, and
        // its signal is still named.
        assert_eq!(inferred[1].signals[0].evidence_url, None);
        assert_eq!(inferred[1].signals[0].value, "primary language Rust");
        // No signal, no inference: the scan finished and found nothing.
        assert_eq!(inferred_from(&[]), Inferred::Scanned(Vec::new()));
    }

    /// Only a finished scan can be cached: a card whose scan failed cannot
    /// be made into a [`CompleteScan`] at all.
    #[test]
    fn a_failed_scan_cannot_be_cached() {
        let failed = repo_card(
            &profile("priyaraman/tidepool"),
            Inferred::Unavailable,
            None,
            Contributors::Listed(Vec::new()),
        );
        assert_eq!(CompleteScan::of(failed), None);
        assert!(CompleteScan::of(scanned_card("priyaraman/tidepool")).is_some());
    }

    /// ADR-014 D5: a card whose contributor read did not come back is not a
    /// complete scan either, so "Contributors are unavailable right now" is
    /// never remembered for 15 minutes. GitHub's OWN answer that it will not
    /// list them is remembered: it is an answer, not a failure.
    // bypass: a closed three-way outcome; one card per arm IS the universe.
    #[test]
    fn a_card_whose_contributors_did_not_come_back_cannot_be_cached() {
        let card_with = |contributors: Contributors| {
            repo_card(
                &profile("priyaraman/tidepool"),
                Inferred::Scanned(Vec::new()),
                None,
                contributors,
            )
        };
        assert_eq!(CompleteScan::of(card_with(Contributors::Unavailable)), None);
        assert!(CompleteScan::of(card_with(Contributors::NotListedByGithub)).is_some());
        assert!(CompleteScan::of(card_with(Contributors::Listed(Vec::new()))).is_some());
    }

    /// Law `failuresAreNamed` (ADR-014 §6) for the contributor read: the
    /// exhaustive table over every `GithubError`. Only GitHub's own refusal
    /// to list them is `NotListedByGithub` — the one answer the page
    /// remembers; every other failure is unavailable, never "none" and never
    /// "GitHub does not list them".
    // bypass: a closed error set; one row per variant IS the universe.
    #[test]
    fn only_githubs_own_refusal_to_list_contributors_is_named_as_one() {
        let target = || "priyaraman/tidepool".to_string();
        for (error, expected) in [
            (
                GithubError::ContributorsUnavailable {
                    target: target(),
                    reason: "the contributor list is too large".to_string(),
                },
                Contributors::NotListedByGithub,
            ),
            (
                GithubError::ContributorsUnavailable {
                    target: target(),
                    reason: "the repository is empty".to_string(),
                },
                Contributors::NotListedByGithub,
            ),
            (
                GithubError::NotFound { target: target() },
                Contributors::Unavailable,
            ),
            (
                GithubError::NotPublic { target: target() },
                Contributors::Unavailable,
            ),
            (
                GithubError::RateLimited {
                    authenticated: true,
                },
                Contributors::Unavailable,
            ),
            (
                GithubError::RateLimited {
                    authenticated: false,
                },
                Contributors::Unavailable,
            ),
            (GithubError::TokenRejected, Contributors::Unavailable),
            (
                GithubError::Network("connection refused".to_string()),
                Contributors::Unavailable,
            ),
            (
                GithubError::ApiShape("unexpected HTTP status 503".to_string()),
                Contributors::Unavailable,
            ),
        ] {
            assert_eq!(contributors_outcome(&error), expected, "{error:?}");
        }
    }

    /// ADR-014 D4: the page shows the top ten HUMAN contributors, most
    /// commits first, by the selection the scraper already owns — bots out,
    /// GitHub's own order not trusted.
    #[test]
    fn the_page_shows_the_top_ten_humans_most_commits_first() {
        let mut rows: Vec<RawContributor> = (1..=12)
            .map(|n| contributor(&format!("coder-{n:02}"), n, n * 10))
            .collect();
        rows.push(RawContributor {
            account_type: "Bot".to_string(),
            ..contributor("release-helper", 90, 900)
        });
        rows.push(contributor("dependabot[bot]", 91, 800));
        let Contributors::Listed(people) = contributors_from(&rows) else {
            panic!("a contributor list that came back is Listed");
        };
        assert_eq!(people.len(), PUBLIC_CONTRIBUTOR_COUNT);
        assert_eq!(
            people.iter().map(|p| p.login.as_str()).collect::<Vec<_>>(),
            (3..=12)
                .rev()
                .map(|n| format!("coder-{n:02}"))
                .collect::<Vec<_>>()
        );
        assert_eq!(people[0].contributions, 120);
        // Nobody contributed, or only bots did: a finished read with nothing
        // in it, never a failure.
        assert_eq!(contributors_from(&[]), Contributors::Listed(Vec::new()));
    }

    /// ADR-014 D7: an identity link is not a claim about the repo (U-27),
    /// and the authors named are exactly those of the claims SHOWN, sorted.
    #[test]
    fn an_identity_link_is_no_claim_and_the_authors_are_those_of_the_claims_shown() {
        let rows = vec![
            indexed("did:plc:dmitri", "bafyreilink", "sameAs", Vec::new()),
            indexed(
                "did:plc:dmitri",
                "bafyreidmitri",
                "embodiesPhilosophy",
                Vec::new(),
            ),
            indexed(
                "did:plc:aisha",
                "bafyreiaisha",
                "embodiesPhilosophy",
                references(
                    ports::claim_domain::ReferenceType::Counters,
                    "bafyreidmitri",
                ),
            ),
        ];
        let claims = claims_about(&rows);
        assert_eq!(shown_cids(&claims), ["bafyreiaisha", "bafyreidmitri"]);
        assert_eq!(claims.authors(), ["did:plc:aisha", "did:plc:dmitri"]);
        // An index that said nothing names nobody: "unavailable" is not
        // "nobody has claimed anything".
        assert_eq!(RepoClaims::Unavailable.authors(), Vec::<&str>::new());
        assert_eq!(claims_about(&[]), RepoClaims::Listed(Vec::new()));
    }

    /// The key is the requested name in lower case, so any letter case of
    /// the same repo is one entry.
    #[test]
    fn the_key_is_the_requested_name_in_lower_case() {
        assert_eq!(scan_key("PriyaRaman", "TidePool"), "priyaraman/tidepool");
        assert_eq!(scan_key("priyaraman", "tidepool"), "priyaraman/tidepool");
    }

    /// The edge of `shownScanIsFresh`, which random ages seldom hit: at
    /// exactly 15 minutes a scan is no longer shown, and storing another
    /// repo then drops it.
    #[test]
    fn a_scan_is_gone_at_exactly_fifteen_minutes() {
        let scan = |name: &str| CompleteScan::of(scanned_card(name)).expect("a finished scan");
        let tidepool = "priyaraman/tidepool";
        let cache = ScanCache::default().stored(
            tidepool.to_string(),
            scan(tidepool),
            1_000,
            PUBLIC_SCAN_LIFETIME_SECS,
        );
        let edge = 1_000 + PUBLIC_SCAN_LIFETIME_SECS;
        assert!(cache.fresh(tidepool, edge - 1).is_some());
        assert!(cache.fresh(tidepool, edge).is_none());
        let ferrite = "dvolkov/ferrite";
        let before = cache.clone().stored(
            ferrite.to_string(),
            scan(ferrite),
            edge - 1,
            PUBLIC_SCAN_LIFETIME_SECS,
        );
        assert_eq!(before.held_count(), 2);
        let after = cache.stored(
            ferrite.to_string(),
            scan(ferrite),
            edge,
            PUBLIC_SCAN_LIFETIME_SECS,
        );
        assert_eq!(after.held_count(), 1);
    }

    /// ADR-015 D3: a scan that could not read the file contents is shown for
    /// five minutes, not fifteen — long enough to spare GitHub a second read
    /// of a repo a visitor is reading now, and short enough that a token
    /// arriving is noticed soon.
    #[test]
    fn a_scan_that_read_no_contents_is_gone_at_exactly_five_minutes() {
        let disclosure = scan_disclosure(HarvestCoverage::ContentsNotRead);
        let held_for = disclosure
            .held_for
            .expect("a scan that read no contents is still held");
        assert_eq!(held_for, UNREAD_CONTENTS_SCAN_LIFETIME_SECS);
        assert_eq!(
            held_for, 300,
            "five MINUTES, which is 5 * 60 seconds: a reader who comes back \
             after five minutes gets a fresh read, and the hold is not some \
             other arithmetic on 5 and 60"
        );
        assert!(
            held_for < PUBLIC_SCAN_LIFETIME_SECS,
            "and for less time than a scan that read everything"
        );
        let tidepool = "priyaraman/tidepool";
        let cache = ScanCache::default().stored(
            tidepool.to_string(),
            CompleteScan::of(scanned_card(tidepool)).expect("a finished scan"),
            1_000,
            held_for,
        );
        assert!(cache.fresh(tidepool, 1_000 + held_for - 1).is_some());
        assert!(
            cache.fresh(tidepool, 1_000 + held_for).is_none(),
            "at exactly five minutes the repo is read again"
        );
    }

    proptest! {
        /// Law `shownScanIsFresh` (ADR-014 §6). Universe: a scan stored at
        /// any moment, read at any later one. It is shown exactly while it
        /// is under 15 minutes old, and never under another key.
        #[test]
        fn a_scan_shows_only_while_it_is_under_fifteen_minutes_old(
            stored_at in 0u64..100_000,
            age in 0u64..3_600,
        ) {
            let now = stored_at + age;
            let cache = ScanCache::default().stored(
                "priyaraman/tidepool".to_string(),
                CompleteScan::of(scanned_card("priyaraman/tidepool")).expect("a finished scan"),
                stored_at,
                PUBLIC_SCAN_LIFETIME_SECS,
            );
            prop_assert_eq!(
                cache.fresh("priyaraman/tidepool", now).is_some(),
                age < PUBLIC_SCAN_LIFETIME_SECS
            );
            prop_assert!(cache.fresh("dvolkov/ferrite", now).is_none());
        }

        /// ADR-014 D5. Universe: any run of stored repos. The cache holds at
        /// most 256, the newest 256 keys are the ones held, and storing the
        /// same key again replaces its entry rather than adding one.
        #[test]
        fn the_cache_holds_at_most_two_hundred_and_fifty_six_repos_oldest_out_first(
            keys in prop::collection::vec(0usize..300, 0..400),
        ) {
            let mut cache = ScanCache::default();
            let mut now = 1_000u64;
            let mut expected: Vec<String> = Vec::new();
            for key in keys {
                let key = format!("owner/repo{key}");
                now += 1;
                cache = cache.stored(
                    key.clone(),
                    CompleteScan::of(scanned_card(&key)).expect("a finished scan"),
                    now,
                    PUBLIC_SCAN_LIFETIME_SECS,
                );
                expected.retain(|held| *held != key);
                expected.push(key);
                let over = expected.len().saturating_sub(PUBLIC_SCAN_CACHE_LIMIT);
                expected.drain(..over);
                prop_assert_eq!(cache.held_count(), expected.len());
                prop_assert!(cache.held_count() <= PUBLIC_SCAN_CACHE_LIMIT);
            }
            for key in &expected {
                prop_assert!(cache.fresh(key, now).is_some(), "{} went out early", key);
            }
        }

        /// How an author signed never changes the page (ADR-014 D7): rows whose
        /// author the index names by a DID URL give exactly the page the same
        /// rows give by bare DID, withdrawals across the two forms included.
        #[test]
        fn the_form_of_an_authors_did_never_changes_the_page(
            specs in prop::collection::vec(
                (0usize..3, prop::option::of(0usize..12), any::<bool>()),
                0..=12,
            ),
        ) {
            use ports::claim_domain::ReferenceType;
            let rows_named = |name: &dyn Fn(&str, bool) -> String| -> Vec<NetworkResultRowRaw> {
                specs
                    .iter()
                    .enumerate()
                    .map(|(index, (author, withdraws, app_signed))| {
                        let refs = withdraws.map_or_else(Vec::new, |cid| {
                            references(ReferenceType::Retracts, &format!("bafy{cid:02}"))
                        });
                        let did = ["did:plc:aisha", "did:plc:dmitri", "did:plc:priya"][*author];
                        indexed(
                            &name(did, *app_signed),
                            &format!("bafy{index:02}"),
                            "embodiesPhilosophy",
                            refs,
                        )
                    })
                    .collect()
            };
            let bare = claims_about(&rows_named(&|did, _| did.to_string()));
            let mixed = claims_about(&rows_named(&|did, app_signed| {
                if app_signed {
                    format!("{did}#org.openlore.application")
                } else {
                    did.to_string()
                }
            }));
            prop_assert_eq!(mixed, bare);
        }

        /// Law `withdrawnClaimsAreHidden` (ADR-014 §6, ADR-060 I-RF-4).
        /// Universe: up to 40 claims by four authors, countering each other
        /// freely, some of them identity links. Three observations, none of
        /// them the projection's own filter read back:
        ///
        /// 1. with no withdrawal anywhere, every claim stands and only an
        ///    identity link is absent — a counter hides nothing;
        /// 2. adding a `retracts` by EVERY OTHER author, for every claim at
        ///    once, changes the page not at all, and no withdrawal record
        ///    appears as a claim of its own;
        /// 3. one `retracts` by a claim's OWN author removes that claim and
        ///    leaves every other where it was, and the authors named stay a
        ///    sorted, distinct subset of who was named before.
        #[test]
        fn only_a_claims_own_author_withdraws_it_from_the_public_page(
            specs in prop::collection::vec(
                (0usize..4, prop::bool::weighted(0.15), prop::option::of(0usize..40)),
                0..=40,
            ),
            target in 0usize..40,
        ) {
            use ports::claim_domain::ReferenceType;
            const AUTHORS: [&str; 4] = [
                "did:plc:aisha",
                "did:plc:dmitri",
                "did:plc:priya",
                "did:plc:sven",
            ];
            let cid_of = |index: usize| format!("bafy{index:02}");
            let rows: Vec<NetworkResultRowRaw> = specs
                .iter()
                .enumerate()
                .map(|(index, (author, reserved, counters))| {
                    let predicate = if *reserved { "sameAs" } else { "embodiesPhilosophy" };
                    let refs = (*counters).map_or_else(Vec::new, |countered| {
                        references(ReferenceType::Counters, &cid_of(countered % specs.len()))
                    });
                    indexed(AUTHORS[*author], &cid_of(index), predicate, refs)
                })
                .collect();
            let base = claims_about(&rows);
            let shown = shown_cids(&base);

            // 1. Nothing is withdrawn here, so every claim stands.
            let standing: Vec<String> = specs
                .iter()
                .enumerate()
                .filter(|(_, (_, reserved, _))| !reserved)
                .map(|(index, _)| cid_of(index))
                .collect();
            let mut expected_standing: Vec<&str> =
                standing.iter().map(String::as_str).collect();
            expected_standing.sort_unstable();
            let mut sorted_shown = shown.clone();
            sorted_shown.sort_unstable();
            prop_assert_eq!(sorted_shown, expected_standing);

            // Every visitor reads one order, whatever order the index
            // answered in.
            let reversed: Vec<NetworkResultRowRaw> = rows.iter().rev().cloned().collect();
            let reversed_claims = claims_about(&reversed);
            prop_assert_eq!(shown_cids(&reversed_claims), shown.clone());

            // 2. Every other author retracts every claim: nothing changes.
            let mut heckled = rows.clone();
            for (index, (author, _, _)) in specs.iter().enumerate() {
                for step in 1..AUTHORS.len() {
                    let heckler = AUTHORS[(author + step) % AUTHORS.len()];
                    heckled.push(indexed(
                        heckler,
                        &format!("heckle{index:02}by{step}"),
                        "embodiesPhilosophy",
                        references(ReferenceType::Retracts, &cid_of(index)),
                    ));
                }
            }
            let heckled_claims = claims_about(&heckled);
            prop_assert_eq!(shown_cids(&heckled_claims), shown.clone());

            // 3. The claim's own author withdraws exactly that claim.
            if !specs.is_empty() {
                let chosen = target % specs.len();
                let gone = cid_of(chosen);
                let mut withdrawn = rows.clone();
                withdrawn.push(indexed(
                    AUTHORS[specs[chosen].0],
                    &format!("withdraw{chosen:02}"),
                    "embodiesPhilosophy",
                    references(ReferenceType::Retracts, &gone),
                ));
                let after = claims_about(&withdrawn);
                let expected: Vec<&str> = shown
                    .iter()
                    .copied()
                    .filter(|cid| *cid != gone.as_str())
                    .collect();
                prop_assert_eq!(shown_cids(&after), expected);
                let before_authors = base.authors();
                let after_authors = after.authors();
                prop_assert!(after_authors.iter().all(|did| before_authors.contains(did)));
                prop_assert!(after_authors.windows(2).all(|pair| pair[0] < pair[1]));
            }
        }

        /// Universe: a repo read under any letter case. The card always
        /// names the repo as GitHub does, and the key is its lower case, so
        /// a second visitor typing another case is served the same scan.
        #[test]
        fn a_card_names_the_repo_as_github_does_whatever_case_was_asked_for(
            asked_upper in any::<bool>(),
        ) {
            let card = scanned_card("priyaraman/tidepool");
            prop_assert_eq!(&card.full_name, "priyaraman/tidepool");
            let (owner, name) = if asked_upper { ("PriyaRaman", "TidePool") } else { ("priyaraman", "tidepool") };
            let cache = ScanCache::default().stored(
                scan_key("priyaraman", "tidepool"),
                CompleteScan::of(card).expect("a finished scan"),
                10,
                PUBLIC_SCAN_LIFETIME_SECS,
            );
            prop_assert!(cache.fresh(&scan_key(owner, name), 10).is_some());
        }
    }
}
