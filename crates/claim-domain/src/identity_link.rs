//! `identity_link` — the GitHub ↔ DID identity link, decided PURELY
//! (ADR-084 wire contract, ADR-085 verification and reader semantics).
//!
//! This module is the single home of the link's rules: the bio proof (the
//! DID-token matcher hoisted verbatim from `review-domain::ownership`,
//! ADR-085 §1), the recorded check verdicts (ADR-085 §4) and the link
//! predicate readers select candidate rows with (Q-RM-4/Q-RM-5: the predicate
//! literal appears nowhere else).

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::num::NonZeroU64;

use chrono::{DateTime, Utc};
use serde_json::Value;

use crate::{
    bare_did, claim_record_json, is_self_retracted, is_superseded_by_author, ClaimLineage,
    Confidence, Did, Provenance, UnsignedClaim,
};

/// The reserved predicate of an identity-link claim (ADR-084 §2).
const LINK_PREDICATE: &str = "sameAs";

/// The predicate readers select candidate link rows with. Selection is only
/// a pre-filter: what is a link is decided by the projection, never by the
/// predicate alone (Q-RM-5).
pub fn link_predicate() -> &'static str {
    LINK_PREDICATE
}

/// Is `predicate` reserved for identity links? Exact, case-sensitive match:
/// generic composers refuse it and point to `openlore identity link`
/// (ADR-084 §4); `claim counter` never asks (D-b).
pub fn is_reserved_predicate(predicate: &str) -> bool {
    predicate == LINK_PREDICATE
}

// =============================================================================
// Bio proof (ADR-076 §4, hoisted by ADR-085 §1)
// =============================================================================

/// Characters a bio token is made of: maximal runs of `[A-Za-z0-9._:%-]`.
fn is_token_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | ':' | '%' | '-')
}

/// Sentence punctuation stripped from the end of a token (`(did:…).`).
fn is_trailing_punctuation(c: char) -> bool {
    matches!(c, '.' | ',' | ';' | ':' | '!' | '?' | ')' | ']' | '}' | '>')
}

/// `did:<lowercase method>:<non-empty rest>`.
pub(crate) fn is_did_shaped(token: &str) -> bool {
    let mut parts = token.splitn(3, ':');
    let scheme = parts.next();
    let method = parts.next().unwrap_or_default();
    let rest = parts.next().unwrap_or_default();
    scheme == Some("did")
        && !method.is_empty()
        && method.chars().all(|c| c.is_ascii_lowercase())
        && !rest.is_empty()
}

/// The DID-shaped tokens of a bio, in order of appearance.
pub fn did_tokens(bio: &str) -> Vec<&str> {
    bio.split(|c: char| !is_token_char(c))
        .map(|run| run.trim_end_matches(is_trailing_punctuation))
        .filter(|token| is_did_shaped(token))
        .collect()
}

/// What a bio says about one DID.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BioVerdict {
    /// The DID is a byte-equal token of the bio.
    Verified,
    /// The bio holds no DID at all.
    DidMissing,
    /// The bio holds DIDs, none of them this one (the first found).
    DifferentDid(String),
    /// There is no public bio (absent or blank).
    NoBio,
}

/// The verdict of a bio against `did`: exact, case-sensitive token equality;
/// several DIDs may appear, only `did` counts.
pub fn bio_verdict(bio: Option<&str>, did: &str) -> BioVerdict {
    let Some(bio) = bio.filter(|b| !b.trim().is_empty()) else {
        return BioVerdict::NoBio;
    };
    let tokens = did_tokens(bio);
    if tokens.contains(&did) {
        BioVerdict::Verified
    } else {
        tokens
            .first()
            .map(|found| BioVerdict::DifferentDid((*found).to_string()))
            .unwrap_or(BioVerdict::DidMissing)
    }
}

// =============================================================================
// The social-accounts source (ADR-ADR-002)
// =============================================================================

/// One entry of a GitHub profile's social accounts, as
/// `GET /users/{login}/social_accounts` serves it. The provider slug is the
/// designation GitHub assigned (`bluesky`, `generic`, `mastodon`, …) and is
/// never a decision input: what an entry proves is decided from its URL.
///
/// Its home is the pure core, as [`crate::authority::RepoFacts`]' is, because
/// the proof rules and the signing gate both read it; `ports::github`
/// re-exports it as the port value the GitHub reads return.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SocialAccount {
    pub provider: String,
    pub url: String,
}

/// The one host a Bluesky profile link may name, and its `www.` form. These
/// two literals and [`BLUESKY_PROFILE_PATH`] live in this module and nowhere
/// else in production code (`bluesky_proof_admission_only_in_pure_core`).
const BLUESKY_HOST: &str = "bsky.app";
const BLUESKY_WWW_HOST: &str = "www.bsky.app";

/// The one path a Bluesky profile link may carry, exactly.
const BLUESKY_PROFILE_PATH: &str = "/profile/";

/// The most Bluesky profile links one proof check looks at, so a crowded
/// profile cannot amplify one check into many resolver requests for every
/// federated reader that re-checks it.
pub const BLUESKY_LINK_LIMIT: usize = 4;

/// The largest candidate URL admitted, measured EXACTLY as received —
/// query and fragment included, before any stripping.
const BLUESKY_URL_MAX_BYTES: usize = 2048;

/// The largest admitted handle, and its largest label.
const HANDLE_MAX_BYTES: usize = 253;
const HANDLE_LABEL_MAX_BYTES: usize = 63;

/// What an admitted Bluesky profile link names. Private, so the only way to
/// hold one is [`bluesky_profile_ref`]: a URL that is not exactly a
/// `bsky.app` profile URL cannot become one (C3), and there is no public raw
/// constructor and no `Deserialize` to go round it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum ProfileSubject {
    /// A DID as pasted: compared byte-equal, never case-folded (L4).
    Did(String),
    /// A handle, ASCII-lowercased because DNS names are case-insensitive.
    Handle(String),
}

/// An admitted Bluesky profile link, by what it names.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct BlueskyProfileRef(ProfileSubject);

impl BlueskyProfileRef {
    /// What the link names: the DID as pasted, or the lowercased handle.
    /// Two links are equal exactly when they name the same subject.
    pub fn subject(&self) -> &str {
        match &self.0 {
            ProfileSubject::Did(did) | ProfileSubject::Handle(did) => did,
        }
    }

    /// The DID this link names, when it is a DID-form link: compared at zero
    /// cost, before any handle is resolved.
    fn named_did(&self) -> Option<&str> {
        match &self.0 {
            ProfileSubject::Did(did) => Some(did),
            ProfileSubject::Handle(_) => None,
        }
    }

    /// The handle this link names, when it is a handle-form link: the one
    /// subject a resolution is spent on.
    fn handle(&self) -> Option<&str> {
        match &self.0 {
            ProfileSubject::Handle(handle) => Some(handle),
            ProfileSubject::Did(_) => None,
        }
    }

    /// The link in its one canonical form: `https://bsky.app/profile/<subject>`.
    /// Parsing it again yields this same reference (L2).
    pub fn canonical_url(&self) -> String {
        bluesky_profile_url(self.subject())
    }
}

/// The profile link of `subject` in canonical form — also the DID form a
/// refusal offers, which needs no resolver.
pub fn bluesky_profile_url(subject: &str) -> String {
    format!("https://{BLUESKY_HOST}{BLUESKY_PROFILE_PATH}{subject}")
}

/// The Bluesky profile link `url` is, if it is exactly one, in three ORDERED
/// steps (the order is part of the rule):
///
/// 1. Measure the candidate as given, BEFORE any stripping: at most
///    [`BLUESKY_URL_MAX_BYTES`] and ASCII only, both over the WHOLE
///    candidate, query and fragment included. The check inspects exactly the
///    bytes received, so no later step can change what was measured, and it
///    fails closed; its cost is that a valid link whose query alone is
///    oversize, or whose query or fragment carries a non-ASCII byte, is
///    refused ("paste the plain profile link").
/// 2. Strip in this order: cut at the FIRST `#` and discard it and
///    everything after, then cut what remains at its FIRST `?`. Fragment
///    first is what makes a fragment holding a `?` strip cleanly instead of
///    reading as a query.
/// 3. Admit what remains rigidly and only this: scheme `http` or `https`
///    (any letter case); host exactly `bsky.app` or `www.bsky.app` (any
///    letter case), which carries no userinfo and no port because the
///    comparison is exact; path exactly `/profile/<one non-empty segment>`
///    with at most one trailing slash; no percent-encoding.
///
/// Total, canonical and idempotent: anything else proves nothing.
pub fn bluesky_profile_ref(url: &str) -> Option<BlueskyProfileRef> {
    let segment = profile_segment(retained_part(url)?)?;
    profile_subject(segment).map(BlueskyProfileRef)
}

/// The Bluesky profile a person TYPED into a search box (ADR-009 S3): the
/// admitted link, with or without its scheme, because nobody types one.
/// Everything else about the form stays [`bluesky_profile_ref`]'s rule, so
/// the host literals keep their one home.
pub fn typed_bluesky_profile(typed: &str) -> Option<BlueskyProfileRef> {
    let typed = typed.trim();
    bluesky_profile_ref(typed).or_else(|| bluesky_profile_ref(&format!("https://{typed}")))
}

/// Steps 1 and 2: the part of the candidate admission reads, or `None` when
/// the candidate as given is over the byte cap or holds any non-ASCII byte.
fn retained_part(candidate: &str) -> Option<&str> {
    if candidate.len() > BLUESKY_URL_MAX_BYTES || !candidate.is_ascii() {
        return None;
    }
    let before_fragment = candidate.split('#').next().unwrap_or_default();
    Some(before_fragment.split('?').next().unwrap_or_default())
}

/// Step 3: the one profile segment the retained part names, or `None`.
fn profile_segment(retained: &str) -> Option<&str> {
    if retained.contains('%') {
        return None;
    }
    let after_scheme = ["https://", "http://"].into_iter().find_map(|scheme| {
        let head = retained.get(..scheme.len())?;
        head.eq_ignore_ascii_case(scheme)
            .then(|| &retained[scheme.len()..])
    })?;
    let (host, path) = after_scheme.split_at(after_scheme.find('/')?);
    if !(host.eq_ignore_ascii_case(BLUESKY_HOST) || host.eq_ignore_ascii_case(BLUESKY_WWW_HOST)) {
        return None;
    }
    let segment = path.strip_prefix(BLUESKY_PROFILE_PATH)?;
    let segment = segment.strip_suffix('/').unwrap_or(segment);
    (!segment.is_empty() && !segment.contains('/')).then_some(segment)
}

/// What an admitted segment names: a DID (shaped by the one
/// [`is_did_shaped`] rule, read case-insensitively so a link pasted in
/// capitals is still a DID-form link — and still refused, because the
/// comparison that verifies it is byte-equal, L4), else an admitted handle,
/// else nothing.
fn profile_subject(segment: &str) -> Option<ProfileSubject> {
    if is_did_shaped(&segment.to_ascii_lowercase()) {
        return Some(ProfileSubject::Did(segment.to_string()));
    }
    is_admitted_handle(segment).then(|| ProfileSubject::Handle(segment.to_ascii_lowercase()))
}

/// The admitted handle form: at most [`HANDLE_MAX_BYTES`], at least two
/// labels separated by dots, each label 1 to [`HANDLE_LABEL_MAX_BYTES`]
/// bytes of ASCII letters, digits or hyphen, neither starting nor ending
/// with a hyphen, and the final label starting with an ASCII letter.
fn is_admitted_handle(segment: &str) -> bool {
    if segment.len() > HANDLE_MAX_BYTES {
        return false;
    }
    let labels: Vec<&str> = segment.split('.').collect();
    labels.len() >= 2
        && labels.iter().all(|label| is_handle_label(label))
        && labels
            .last()
            .is_some_and(|last| last.starts_with(|c: char| c.is_ascii_alphabetic()))
}

fn is_handle_label(label: &str) -> bool {
    (1..=HANDLE_LABEL_MAX_BYTES).contains(&label.len())
        && !label.starts_with('-')
        && !label.ends_with('-')
        && label
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
}

/// The Bluesky profile links one check looks at, in the order GitHub serves
/// them: the admitted ones, duplicates by named subject counted once, at
/// most [`BLUESKY_LINK_LIMIT`]. The provider slug is never read.
pub fn bluesky_links_of(accounts: &[SocialAccount]) -> Vec<BlueskyProfileRef> {
    let mut seen = BTreeSet::new();
    accounts
        .iter()
        .filter_map(|account| bluesky_profile_ref(&account.url))
        .filter(|link| seen.insert(link.subject().to_string()))
        .take(BLUESKY_LINK_LIMIT)
        .collect()
}

/// One person a GitHub profile's PUBLIC side names (ADR-009 S4). A handle
/// still needs the directory; a DID names its person already.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum NamedPerson {
    Did(String),
    /// A handle, lowercased: the one subject a resolution is spent on.
    Handle(String),
}

impl NamedPerson {
    /// The DID or handle as the page reads it back.
    pub fn subject(&self) -> &str {
        match self {
            Self::Did(subject) | Self::Handle(subject) => subject,
        }
    }
}

/// Which people the PUBLIC side of ONE GitHub profile names (ADR-009 S4).
///
/// The same two sources, read by the same rules, as a proof CHECK reads —
/// but the author is not known beforehand here, so the question is "whom
/// does this profile name?" rather than "does it name this DID?". Hence one
/// function beside [`check_link_with_social`] and not a second reading of
/// the bio: the bio's DID tokens, then the admitted Bluesky profile links,
/// each subject once, in profile order.
///
/// Bounded by [`BLUESKY_LINK_LIMIT`] per source, so a crowded profile buys
/// no more resolver requests than one proof check does. PURE and total.
pub fn people_named_by(
    observation: &GithubObservation,
    accounts: &[SocialAccount],
) -> Vec<NamedPerson> {
    let mut seen = BTreeSet::new();
    let bio = observation.bio.as_deref().unwrap_or_default();
    let from_bio = did_tokens(bio)
        .into_iter()
        .take(BLUESKY_LINK_LIMIT)
        .map(|did| NamedPerson::Did(did.to_string()));
    let from_links = bluesky_links_of(accounts).into_iter().map(|link| {
        match (link.named_did(), link.handle()) {
            (Some(did), _) => NamedPerson::Did(did.to_string()),
            (None, Some(handle)) => NamedPerson::Handle(handle.to_string()),
            // `BlueskyProfileRef` is one or the other by construction.
            (None, None) => NamedPerson::Handle(link.subject().to_string()),
        }
    });
    from_bio
        .chain(from_links)
        .filter(|person| seen.insert(person.subject().to_string()))
        .collect()
}

/// Which source proved a link. A local observation: never published on the
/// wire, named on the public verification surfaces instead.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ProofSource {
    Bio,
    SocialAccounts,
}

impl ProofSource {
    /// Every proof source.
    pub const ALL: [ProofSource; 2] = [ProofSource::Bio, ProofSource::SocialAccounts];

    /// The stored token of the source.
    pub fn token(self) -> &'static str {
        match self {
            ProofSource::Bio => "bio",
            ProofSource::SocialAccounts => "social_accounts",
        }
    }

    /// How every public verification surface names the source that proved a
    /// link: the CLI's `identity list` and `identity verify` lines and the
    /// viewer's person page say the SAME phrase, because the proof source is
    /// never published on the wire and these surfaces are where a reader
    /// learns it (E14). One owner, so the two renderers cannot drift.
    pub fn plainly(self) -> &'static str {
        match self {
            ProofSource::Bio => "the bio names the DID",
            ProofSource::SocialAccounts => "the Bluesky link in the social accounts proved it",
        }
    }

    /// The source a stored token names, if any.
    pub fn from_token(token: &str) -> Option<ProofSource> {
        ProofSource::ALL
            .into_iter()
            .find(|source| source.token() == token)
    }
}

// =============================================================================
// Recorded check verdicts (ADR-085 §4)
// =============================================================================

/// The closed set of verdicts a local proof check records (ADR-076
/// spelling), extended additively by the two-source proof. `Verified` stays
/// ONE token, so every verdict-equals-Verified authority site keeps its
/// meaning. `DidMissing`, `DifferentDid` and `NoBio` stay decodable for the
/// insert-only history; a person link check no longer produces them, because
/// the actionable remediation is now the social-accounts link.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CheckVerdict {
    Verified,
    DidMissing,
    DifferentDid,
    NoBio,
    AccountNotFound,
    /// No Bluesky profile link among the links that were read, and no other
    /// source named the signer either.
    LinkAbsent,
    /// A Bluesky profile link names, or resolves to, another DID.
    LinkDifferentDid,
    /// A Bluesky handle does not resolve to a usable Bluesky account.
    HandleUnresolved,
}

impl CheckVerdict {
    /// Every recorded verdict.
    pub const ALL: [CheckVerdict; 8] = [
        CheckVerdict::Verified,
        CheckVerdict::DidMissing,
        CheckVerdict::DifferentDid,
        CheckVerdict::NoBio,
        CheckVerdict::AccountNotFound,
        CheckVerdict::LinkAbsent,
        CheckVerdict::LinkDifferentDid,
        CheckVerdict::HandleUnresolved,
    ];

    /// The stored token of the verdict.
    pub fn token(self) -> &'static str {
        match self {
            CheckVerdict::Verified => "verified",
            CheckVerdict::DidMissing => "did_missing",
            CheckVerdict::DifferentDid => "different_did",
            CheckVerdict::NoBio => "no_bio",
            CheckVerdict::AccountNotFound => "account_not_found",
            CheckVerdict::LinkAbsent => "link_absent",
            CheckVerdict::LinkDifferentDid => "link_different_did",
            CheckVerdict::HandleUnresolved => "handle_unresolved",
        }
    }

    /// What the verdict MEANS, said plainly: the ONE owner of this wording,
    /// read by the CLI's lines and by the viewer's page, so the two cannot
    /// drift. It names the OUTCOME; what the check found in each place it
    /// looked is [`RefusalFindings`], which a refusal carries beside it
    /// (E11: a refusal states its evidence, not only its verdict). The
    /// three retired bio verdicts keep their wording, because the
    /// insert-only history still holds rows that say them.
    pub fn plainly(self) -> &'static str {
        match self {
            CheckVerdict::Verified => "a source named the DID",
            CheckVerdict::DidMissing => "the bio names no DID",
            CheckVerdict::DifferentDid => "the bio names someone else's DID",
            CheckVerdict::NoBio => "the account has no bio",
            CheckVerdict::AccountNotFound => "the account no longer exists",
            CheckVerdict::LinkAbsent => "no Bluesky profile link in the social accounts",
            CheckVerdict::LinkDifferentDid => "the Bluesky link names someone else's DID",
            CheckVerdict::HandleUnresolved => {
                "the Bluesky handle does not resolve to a usable Bluesky account"
            }
        }
    }

    /// The verdict a stored token names, if any.
    pub fn from_token(token: &str) -> Option<CheckVerdict> {
        CheckVerdict::ALL
            .into_iter()
            .find(|verdict| verdict.token() == token)
    }
}

// =============================================================================
// Proof check over a fresh GitHub read (ADR-085 §2, §4)
// =============================================================================

/// What a refusal found in EVERY place the check looked (E11). A verdict
/// names the outcome and cannot name the evidence: the bio is read on every
/// check, because it arrives free in the body the check already had, so its
/// finding is never silent — and a Bluesky link that named or resolved to
/// another DID says WHICH one.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RefusalFindings {
    /// What the bio said about the signer, when a profile was read at all.
    /// `None`: no profile was read (the account itself is gone), so there
    /// was no bio to find anything in.
    bio: Option<BioVerdict>,
    /// The first other DID a Bluesky profile link named, or resolved to.
    link_did: Option<String>,
}

impl RefusalFindings {
    /// What each place said, as the clause a refusal adds after its
    /// verdict: the DID a link named first (the refusal's own subject),
    /// then the bio, which was read whatever the link said. Empty when
    /// there is nothing to add — no profile was read, or the verdict is
    /// itself the bio's finding.
    pub fn plainly(&self) -> String {
        let named = self
            .link_did
            .as_deref()
            .map(|did| format!(" ({did})"))
            .unwrap_or_default();
        let bio = match &self.bio {
            Some(BioVerdict::DidMissing) => ", and the bio names no DID".to_string(),
            // A bio that does not exist names no DID either, and which of
            // the two it was is worth saying: the fix differs (add a bio
            // versus edit the one there).
            Some(BioVerdict::NoBio) => {
                ", and the bio names no DID (the account has no public bio)".to_string()
            }
            Some(BioVerdict::DifferentDid(found)) => {
                format!(", and the bio names a different DID ({found})")
            }
            // A bio that proved the link never refuses, and no profile read
            // means no bio to report.
            Some(BioVerdict::Verified) | None => String::new(),
        };
        format!("{named}{bio}")
    }

    /// The DID a Bluesky link named or resolved to, when one did.
    pub fn link_did(&self) -> Option<&str> {
        self.link_did.as_deref()
    }
}

/// One fresh read of a GitHub profile: the login GitHub reported, the stable
/// numeric id and the public bio.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GithubObservation {
    pub login: String,
    pub user_id: u64,
    pub bio: Option<String>,
}

/// A GitHub answer that names no account: no positive account number or no
/// valid login. It is unreadable — it proves nothing and records nothing
/// (ADR-085 §4, fail closed).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MalformedObservation;

impl fmt::Display for MalformedObservation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("GitHub answered without a valid account number and login")
    }
}

/// The account a GitHub answer names: its positive number and valid login.
/// Account 0 or an invalid login names no account (ADR-085 §4, fail
/// closed). The one account rule, shared with the review app's ownership
/// proof.
pub fn account_named_by(
    user_id: u64,
    login: &str,
) -> Result<(NonZeroU64, &str), MalformedObservation> {
    let user_id = NonZeroU64::new(user_id).ok_or(MalformedObservation)?;
    is_github_login(login)
        .then_some((user_id, login))
        .ok_or(MalformedObservation)
}

/// A link a source proved on a fresh read. Built only by
/// [`check_link_with_social`] and [`proven_by_bio`]: holding one is the
/// capability to compose a link, always for a real account (a positive
/// number, a valid login) and always with the source that named the DID on
/// that very check (C1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProvenLink {
    author: Did,
    login: String,
    user_id: NonZeroU64,
    source: ProofSource,
}

impl ProvenLink {
    /// Which source named the DID on this check.
    pub fn source(&self) -> ProofSource {
        self.source
    }

    /// The DID the proving source names: the author's bare DID.
    pub fn did(&self) -> &str {
        bare_did(&self.author.0)
    }

    /// The login GitHub reported on the proving read.
    pub fn login(&self) -> &str {
        &self.login
    }

    pub fn user_id(&self) -> u64 {
        self.user_id.get()
    }
}

/// What one proof check decided.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProofCheck {
    /// A source names the author's DID: the link is proven.
    Verified(ProvenLink),
    /// No source read on this check names the author's DID.
    Disproved {
        verdict: CheckVerdict,
        login_seen: String,
        /// What each place the check looked said (E11).
        findings: RefusalFindings,
    },
}

impl ProofCheck {
    /// The verdict to record.
    pub fn verdict(&self) -> CheckVerdict {
        match self {
            ProofCheck::Verified(_) => CheckVerdict::Verified,
            ProofCheck::Disproved { verdict, .. } => *verdict,
        }
    }

    /// What a refusal found in every place it looked; a passing check has
    /// nothing to explain (E11).
    pub fn findings(&self) -> RefusalFindings {
        match self {
            ProofCheck::Verified(_) => RefusalFindings::default(),
            ProofCheck::Disproved { findings, .. } => findings.clone(),
        }
    }

    /// Which source proved it, when one did: only a passing check names a
    /// source, so a refusal carries none.
    pub fn proof_source(&self) -> Option<ProofSource> {
        match self {
            ProofCheck::Verified(proven) => Some(proven.source()),
            ProofCheck::Disproved { .. } => None,
        }
    }

    /// The login GitHub reported on the read.
    pub fn login_seen(&self) -> &str {
        match self {
            ProofCheck::Verified(proven) => proven.login(),
            ProofCheck::Disproved { login_seen, .. } => login_seen,
        }
    }
}

/// The link the BIO alone proves on a fresh read, when it does: the one
/// source a profile already in hand carries. `Ok(None)` when the bio does
/// not name the author's DID — a profile alone can prove a link but can no
/// longer DISPROVE one, because the second source was not read. An
/// observation naming no account is unreadable: it decides nothing.
pub fn proven_by_bio(
    author: &Did,
    observation: &GithubObservation,
) -> Result<Option<ProvenLink>, MalformedObservation> {
    let (user_id, login) = account_named_by(observation.user_id, &observation.login)?;
    Ok(
        match bio_verdict(observation.bio.as_deref(), bare_did(&author.0)) {
            BioVerdict::Verified => Some(ProvenLink {
                author: author.clone(),
                login: login.to_string(),
                user_id,
                source: ProofSource::Bio,
            }),
            _ => None,
        },
    )
}

/// What the second source answered for one check. `NotNeeded`: the caller
/// has no social-accounts answer to offer (a profile already in hand), so a
/// bio that does not prove the link decides nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SocialRead<E> {
    NotNeeded,
    Accounts(Vec<SocialAccount>),
    Unreadable(E),
}

/// What the public resolver answered for one handle. `NoAccount` is a
/// DECISION (no usable Bluesky account holds the handle, whichever of the
/// confirmation steps failed); `Unavailable` is an outage carrying its
/// reason as text, and records nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HandleResolution {
    Did(String),
    NoAccount,
    Unavailable(String),
}

/// The answer a request shell supplied for `handle`, from the answers it
/// collected for exactly the handles [`handles_to_resolve`] planned.
///
/// A planned handle the shell supplied NO answer for is an OUTAGE, never
/// "no account holds it": a check must not disprove a link on a resolution
/// nobody made. One owner of that rule, for every caller that hands
/// collected answers to [`check_link_with_social`] — the publish gate and
/// every request shell that cannot resolve lazily.
pub fn resolution_of(resolutions: &[(String, HandleResolution)], handle: &str) -> HandleResolution {
    resolutions
        .iter()
        .find(|(resolved, _)| resolved == handle)
        .map(|(_, answer)| answer.clone())
        .unwrap_or_else(|| {
            HandleResolution::Unavailable(format!("{handle} was not resolved in this check"))
        })
}

/// What the Bluesky links said about the signer, in the refusal precedence
/// of L8: another DID first, else a handle resolving to no account, else no
/// Bluesky profile link at all.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct LinksSeen {
    /// The FIRST other DID a link named or resolved to, in profile order,
    /// so a refusal can say which one it was (E11).
    other_did: Option<String>,
    handle_gone: bool,
}

impl LinksSeen {
    /// Remember the first other DID only: the refusal names what it found
    /// first, in the order the profile served.
    fn saw_other(&mut self, did: &str) {
        if self.other_did.is_none() {
            self.other_did = Some(did.to_string());
        }
    }

    /// The verdict to record when no source named the signer.
    fn verdict(&self) -> CheckVerdict {
        match self {
            Self {
                other_did: Some(_), ..
            } => CheckVerdict::LinkDifferentDid,
            Self {
                handle_gone: true, ..
            } => CheckVerdict::HandleUnresolved,
            _ => CheckVerdict::LinkAbsent,
        }
    }
}

/// Does the bio alone prove `signer`'s link? The one question an effect
/// shell asks before it spends the second GitHub request (L5), so that the
/// bio rule stays owned here and is never restated outside.
pub fn bio_proves(observation: &GithubObservation, signer: &str) -> bool {
    bio_verdict(observation.bio.as_deref(), signer) == BioVerdict::Verified
}

/// The handles one check must resolve, in profile order and at most
/// [`BLUESKY_LINK_LIMIT`] of them: EMPTY when the bio or a DID-form link
/// already proves `signer`, so an application root that cannot resolve
/// lazily (an async one) still spends no resolution in those cases (L6).
/// It is the plan of work, never a verdict: [`check_link_with_social`] alone
/// decides, and it never asks for a handle outside this plan.
pub fn handles_to_resolve(
    observation: &GithubObservation,
    accounts: &[SocialAccount],
    signer: &str,
) -> Vec<String> {
    if bio_proves(observation, signer) {
        return Vec::new();
    }
    let links = bluesky_links_of(accounts);
    if links.iter().any(|link| link.named_did() == Some(signer)) {
        return Vec::new();
    }
    links
        .iter()
        .filter_map(|link| link.handle().map(str::to_string))
        .collect()
}

/// Check `author`'s link to the account observed on a fresh read, from the
/// TWO public sources — bio first, because it arrives free in the body the
/// check already read (the order changes cost, never which DID verifies):
///
/// * the bio naming the DID as an exact token proves it, source `Bio`, and
///   the second source is not read at all;
/// * else the Bluesky profile links of the social accounts prove it, source
///   `SocialAccounts`: the DID-form links are compared byte-wise first at
///   zero cost, then the handle-form ones are resolved in profile order, at
///   most [`BLUESKY_LINK_LIMIT`] references, stopping at the first match;
/// * else ONE refusal names what was found, by the L8 precedence.
///
/// Fail closed: an unreadable source or an unreachable resolver decides
/// nothing and records nothing — the reason is returned instead. A resolver
/// answering that no account holds a handle is a DECISION, not an outage.
pub fn check_link_with_social<E>(
    author: &Did,
    observation: &GithubObservation,
    social: SocialRead<E>,
    mut resolve: impl FnMut(&str) -> HandleResolution,
) -> Result<ProofCheck, RecheckUnreadable<E>> {
    let (user_id, login) = account_named_by(observation.user_id, &observation.login)
        .map_err(RecheckUnreadable::Malformed)?;
    let signer = bare_did(&author.0);
    let proven = |source: ProofSource| {
        ProofCheck::Verified(ProvenLink {
            author: author.clone(),
            login: login.to_string(),
            user_id,
            source,
        })
    };
    // The bio is read on EVERY check and its finding is carried into the
    // refusal, whatever the links say (E11).
    let bio = bio_verdict(observation.bio.as_deref(), signer);
    if bio == BioVerdict::Verified {
        return Ok(proven(ProofSource::Bio));
    }
    let accounts = match social {
        SocialRead::Unreadable(failure) => return Err(RecheckUnreadable::Failed(failure)),
        SocialRead::NotNeeded => return Err(RecheckUnreadable::SecondSourceNotRead),
        SocialRead::Accounts(accounts) => accounts,
    };
    let links = bluesky_links_of(&accounts);
    let mut seen = LinksSeen::default();
    for named in links.iter().filter_map(BlueskyProfileRef::named_did) {
        if named == signer {
            return Ok(proven(ProofSource::SocialAccounts));
        }
        seen.saw_other(named);
    }
    for handle in links.iter().filter_map(BlueskyProfileRef::handle) {
        match resolve(handle) {
            HandleResolution::Did(did) if did == signer => {
                return Ok(proven(ProofSource::SocialAccounts))
            }
            HandleResolution::Did(other) => seen.saw_other(&other),
            HandleResolution::NoAccount => seen.handle_gone = true,
            HandleResolution::Unavailable(failure) => {
                return Err(RecheckUnreadable::ResolutionUnavailable(failure))
            }
        }
    }
    Ok(ProofCheck::Disproved {
        verdict: seen.verdict(),
        login_seen: login.to_string(),
        findings: RefusalFindings {
            bio: Some(bio),
            link_did: seen.other_did,
        },
    })
}

// =============================================================================
// Codec: ProvenLink → LinkDraft → UnsignedClaim (ADR-084 §2)
// =============================================================================

const GITHUB_SUBJECT_PREFIX: &str = "github:";
const PROFILE_URL_PREFIX: &str = "https://github.com/";
const ID_URI_PREFIX: &str = "https://api.github.com/user/";

/// An identity link is asserted at full confidence (ADR-084 §2).
const LINK_CONFIDENCE_BP: i64 = 10_000;

/// The link claim about to be signed or self-attested. Built only from a
/// [`ProvenLink`].
#[derive(Debug, Clone, PartialEq)]
pub struct LinkDraft {
    claim: UnsignedClaim,
}

impl LinkDraft {
    /// The owner's assertion: subject = the author's bare DID, object
    /// `github:<login>`, evidence [profile URL, id URI] in that order.
    pub fn new(proven: &ProvenLink, composed_at: &str) -> Self {
        Self {
            claim: UnsignedClaim {
                subject: proven.did().to_string(),
                predicate: LINK_PREDICATE.to_string(),
                object: format!("{GITHUB_SUBJECT_PREFIX}{}", proven.login),
                evidence: vec![
                    format!("{PROFILE_URL_PREFIX}{}", proven.login),
                    format!("{ID_URI_PREFIX}{}", proven.user_id),
                ],
                confidence: Confidence::from_basis_points(LINK_CONFIDENCE_BP),
                author_did: proven.author.clone(),
                composed_at: composed_at.to_string(),
                references: Vec::new(),
                reason: None,
            },
        }
    }

    /// The exact claim a confirmation would sign and publish.
    pub fn claim(&self) -> &UnsignedClaim {
        &self.claim
    }

    pub fn into_unsigned(self) -> UnsignedClaim {
        self.claim
    }
}

/// The self-attested record JSON of `did`'s link to the observed account,
/// when the observation proves it (the review app's create-only write).
pub fn self_attested_link_record(
    did: &str,
    observation: &GithubObservation,
    composed_at: &str,
) -> Option<Value> {
    let proven = proven_by_bio(&Did(did.to_string()), observation).ok()??;
    Some(claim_record_json(
        &LinkDraft::new(&proven, composed_at).into_unsigned(),
    ))
}

// =============================================================================
// Projection (ADR-084 §3)
// =============================================================================

/// The claim fields the projection reads.
#[derive(Debug, Clone, Copy)]
pub struct ClaimFields<'a> {
    pub author: &'a str,
    pub subject: &'a str,
    pub predicate: &'a str,
    pub object: &'a str,
    pub evidence: &'a [String],
}

impl<'a> ClaimFields<'a> {
    /// The fields of `claim` as the projection reads them.
    pub fn of(claim: &'a UnsignedClaim) -> Self {
        Self {
            author: &claim.author_did.0,
            subject: &claim.subject,
            predicate: &claim.predicate,
            object: &claim.object,
            evidence: &claim.evidence,
        }
    }
}

/// A projected link: (bare DID, login as signed, numeric id).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct IdentityLink {
    pub did: String,
    pub login: String,
    pub user_id: u64,
}

/// A GitHub login: 1..=39 ASCII alphanumerics or hyphens, not leading `-`
/// (ADR-076). Anything else names no account and never reaches a request.
pub fn is_github_login(login: &str) -> bool {
    (1..=39).contains(&login.len())
        && !login.starts_with('-')
        && login.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

/// The numeric id of an id-URI evidence entry; `None` when it is malformed
/// or names account 0 (no GitHub account has that number).
fn id_of_uri(digits: &str) -> Option<u64> {
    let all_digits = !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit());
    all_digits
        .then(|| digits.parse::<NonZeroU64>().ok())
        .flatten()
        .map(NonZeroU64::get)
}

/// The ids every id-URI evidence entry names; `None` if one is malformed.
fn evidence_ids(evidence: &[String]) -> Option<Vec<u64>> {
    evidence
        .iter()
        .filter_map(|entry| entry.strip_prefix(ID_URI_PREFIX))
        .map(id_of_uri)
        .collect()
}

/// Does a profile-URL evidence entry name `login` (case-insensitive)?
fn names_profile_of(evidence: &[String], login: &str) -> bool {
    evidence.iter().any(|entry| {
        entry
            .strip_prefix(PROFILE_URL_PREFIX)
            .is_some_and(|named| named.eq_ignore_ascii_case(login))
    })
}

/// Did the record's provenance pass for `author` itself: signed with the
/// author's own key, or self-attested from the author's own repo (ADR-071)?
fn provenance_passed_for(author: &str, provenance: &Provenance) -> bool {
    let attesting_did = match provenance {
        Provenance::AppSigned { key_id } => bare_did(key_id),
        Provenance::SelfAttested { repo_did } => bare_did(&repo_did.0),
    };
    attesting_did == bare_did(author)
}

/// A claim is a link iff (ADR-084 §3): its provenance passed for its author,
/// predicate `sameAs`, bare author == subject, object `github:<valid login>`,
/// exactly one id URI and a profile URL naming the same login.
pub fn project(claim: ClaimFields<'_>, provenance: &Provenance) -> Option<IdentityLink> {
    let login = claim.object.strip_prefix(GITHUB_SUBJECT_PREFIX)?;
    let ids = evidence_ids(claim.evidence)?;
    let is_link = provenance_passed_for(claim.author, provenance)
        && claim.predicate == LINK_PREDICATE
        && bare_did(claim.author) == claim.subject
        && is_github_login(login)
        && ids.len() == 1
        && names_profile_of(claim.evidence, login);
    is_link.then(|| IdentityLink {
        did: claim.subject.to_string(),
        login: login.to_string(),
        user_id: ids[0],
    })
}

// =============================================================================
// Reader view (ADR-085 §5)
// =============================================================================

/// One check this reader recorded for a link (insert-only, ADR-085 §7): the
/// latest one not dated after `now` decides (Q-RM-3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LatestCheck {
    pub subject_did: String,
    pub user_id: u64,
    /// The login GitHub reported on that check (a rename shows here).
    pub login_seen: String,
    pub verdict: CheckVerdict,
    /// Which source proved it, when that check proved it at all; `None` on a
    /// pre-v10 row, whose source was never recorded.
    pub proof_source: Option<ProofSource>,
    pub checked_at: DateTime<Utc>,
}

/// How a reader shows one link.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinkStanding {
    /// The sole DID this reader verified for the account, and which source
    /// proved it on the deciding check (`None`: a pre-v10 row, so the line
    /// carries no source phrase). Display only: no authority or contest
    /// decision reads it (L12).
    Associated {
        checked_at: DateTime<Utc>,
        proof_source: Option<ProofSource>,
    },
    /// An assertion this reader never checked.
    NotChecked,
    /// An assertion whose latest check failed.
    ProofGone {
        verdict: CheckVerdict,
        checked_at: DateTime<Utc>,
    },
    /// Several DIDs are verified for the account; none is associated.
    Contested,
}

/// One link as a reader shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkedIdentity {
    pub link: IdentityLink,
    pub standing: LinkStanding,
}

/// Past this many whole days a verified line suggests a re-check (U-8).
pub const RECHECK_AFTER_DAYS: u64 = 30;

/// How old a check is as of `now`, in whole elapsed days: never rounded up,
/// and a check dated after `now` is 0 days old.
pub fn check_age_days(checked_at: DateTime<Utc>, now: DateTime<Utc>) -> u64 {
    u64::try_from((now - checked_at).num_days()).unwrap_or(0)
}

/// Whether a line suggests a re-check as of `now`: only a verified line, and
/// only once its check is more than [`RECHECK_AFTER_DAYS`] whole days old (U-8).
pub fn suggests_recheck(standing: &LinkStanding, now: DateTime<Utc>) -> bool {
    match standing {
        LinkStanding::Associated { checked_at, .. } => {
            check_age_days(*checked_at, now) > RECHECK_AFTER_DAYS
        }
        LinkStanding::NotChecked | LinkStanding::ProofGone { .. } | LinkStanding::Contested => {
            false
        }
    }
}

/// Where a stored link stands in its author's own lineage (ADR-060).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkLifecycle {
    Active,
    Retracted,
    Superseded,
}

/// A projected link with its lifecycle, as a reader holds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReaderLink {
    pub link: IdentityLink,
    pub lifecycle: LinkLifecycle,
}

/// The check of `link` that decides as of `now`: the latest recorded one not
/// dated in the future (Q-RM-3); among equal instants the last recorded.
fn latest_for<'a>(
    link: &IdentityLink,
    checks: &'a [LatestCheck],
    now: DateTime<Utc>,
) -> Option<&'a LatestCheck> {
    checks
        .iter()
        .filter(|check| check.subject_did == link.did && check.user_id == link.user_id)
        .filter(|check| check.checked_at <= now)
        .max_by_key(|check| check.checked_at)
}

/// How many active links are verified per account id. Unchecked or
/// disproved links never count (no griefing by an unproven claimant).
fn verified_per_account(
    links: &[IdentityLink],
    checks: &[LatestCheck],
    now: DateTime<Utc>,
) -> BTreeMap<u64, usize> {
    links
        .iter()
        .filter(|link| {
            latest_for(link, checks, now).is_some_and(|c| c.verdict == CheckVerdict::Verified)
        })
        .fold(BTreeMap::new(), |mut counts, link| {
            *counts.entry(link.user_id).or_insert(0) += 1;
            counts
        })
}

/// `links` once per (DID, account id), ordered by that key; of duplicates
/// the last one stays.
fn once_per_link(links: impl IntoIterator<Item = IdentityLink>) -> Vec<IdentityLink> {
    links
        .into_iter()
        .map(|link| ((link.did.clone(), link.user_id), link))
        .collect::<BTreeMap<_, _>>()
        .into_values()
        .collect()
}

/// The active links, once per (DID, account id).
fn distinct_active(links: &[ReaderLink]) -> Vec<IdentityLink> {
    once_per_link(
        links
            .iter()
            .filter(|reader_link| reader_link.lifecycle == LinkLifecycle::Active)
            .map(|reader_link| reader_link.link.clone()),
    )
}

/// The association rule (ADR-085 §5) as of `now`: only active links are
/// shown; one is associated iff this reader's deciding check is Verified and
/// no other active DID is Verified for the same account (else Contested).
pub fn link_view(
    links: &[ReaderLink],
    checks: &[LatestCheck],
    now: DateTime<Utc>,
) -> Vec<LinkedIdentity> {
    let distinct = distinct_active(links);
    let verified = verified_per_account(&distinct, checks, now);
    distinct
        .into_iter()
        .map(|link| {
            let deciding = latest_for(&link, checks, now);
            let standing = match deciding {
                None => LinkStanding::NotChecked,
                Some(check) if check.verdict != CheckVerdict::Verified => LinkStanding::ProofGone {
                    verdict: check.verdict,
                    checked_at: check.checked_at,
                },
                Some(_) if verified.get(&link.user_id).copied().unwrap_or(0) >= 2 => {
                    LinkStanding::Contested
                }
                Some(check) => LinkStanding::Associated {
                    checked_at: check.checked_at,
                    proof_source: check.proof_source,
                },
            };
            LinkedIdentity {
                link: under_login_last_seen(link, deciding),
                standing,
            }
        })
        .collect()
}

/// `link` under the login its deciding check saw: after a rename the account
/// shows under its new name; an unchecked link keeps the signed one.
fn under_login_last_seen(link: IdentityLink, deciding: Option<&LatestCheck>) -> IdentityLink {
    match deciding {
        Some(check) => IdentityLink {
            login: check.login_seen.clone(),
            ..link
        },
        None => link,
    }
}

/// The login a re-check reads `link` under (ADR-085 §4): the one this
/// reader last saw on its latest check of the link, else the signed one.
pub fn login_to_read<'a>(link: &'a IdentityLink, checks: &'a [LatestCheck]) -> &'a str {
    checks
        .iter()
        .filter(|check| check.subject_did == link.did && check.user_id == link.user_id)
        .max_by_key(|check| check.checked_at)
        .map_or(link.login.as_str(), |check| check.login_seen.as_str())
}

// =============================================================================
// Link lifecycle (ADR-085 §5): same-author lineage, D-a / D-g / A-4
// =============================================================================

/// One stored claim that may be a link: its fields, the provenance it was
/// stored under and its place in the reference graph.
#[derive(Debug, Clone, Copy)]
pub struct StoredClaim<'a> {
    pub fields: ClaimFields<'a>,
    pub provenance: &'a Provenance,
    pub lineage: ClaimLineage<'a>,
}

/// Where `claim` stands in its own author's lineage (the shared claim-domain
/// withdrawal rules, read against `referrers`, the claims referencing it).
fn lifecycle_of(claim: &StoredClaim<'_>, referrers: &[ClaimLineage<'_>]) -> LinkLifecycle {
    if is_self_retracted(&claim.lineage, referrers) {
        LinkLifecycle::Retracted
    } else if is_superseded_by_author(&claim.lineage, referrers) {
        LinkLifecycle::Superseded
    } else {
        LinkLifecycle::Active
    }
}

/// The links still standing: every stored link its own author has neither
/// retracted nor superseded.
pub fn active_links(
    stored: &[StoredClaim<'_>],
    referrers: &[ClaimLineage<'_>],
) -> Vec<IdentityLink> {
    active_link_records(stored, referrers)
        .into_iter()
        .map(|record| record.link)
        .collect()
}

/// A link as one stored record states it, named by the record's ID (its
/// claim CID).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkRecord {
    pub record_id: String,
    pub link: IdentityLink,
}

/// The records stating a link that its own author has neither retracted nor
/// superseded. A record carrying a `retracts` reference is a retraction,
/// never a link, whatever fields it repeats (U-39).
pub fn active_link_records(
    stored: &[StoredClaim<'_>],
    referrers: &[ClaimLineage<'_>],
) -> Vec<LinkRecord> {
    stored
        .iter()
        .filter(|claim| !claim.lineage.is_retraction())
        .filter(|claim| lifecycle_of(claim, referrers) == LinkLifecycle::Active)
        .filter_map(|claim| {
            project(claim.fields, claim.provenance).map(|link| LinkRecord {
                record_id: claim.lineage.cid.to_string(),
                link,
            })
        })
        .collect()
}

/// The IDs of the records stating each link, grouped by (DID, account id) —
/// never by login (GDL-D9) — each group in ascending record-ID order (U-9).
pub fn record_ids_per_link(records: &[LinkRecord]) -> BTreeMap<(String, u64), Vec<String>> {
    records
        .iter()
        .fold(BTreeMap::new(), |mut groups, record| {
            groups
                .entry((record.link.did.clone(), record.link.user_id))
                .or_insert_with(BTreeSet::new)
                .insert(record.record_id.clone());
            groups
        })
        .into_iter()
        .map(|(key, ids)| (key, ids.into_iter().collect()))
        .collect()
}

/// One shown link and the IDs of every record stating it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListedLink {
    pub identity: LinkedIdentity,
    pub record_ids: Vec<String>,
}

/// Each shown link with the IDs of the records stating it (GDL-D9): a
/// person's duplicate records for one account read as one line.
pub fn listed_links(view: Vec<LinkedIdentity>, records: &[LinkRecord]) -> Vec<ListedLink> {
    let record_ids = record_ids_per_link(records);
    view.into_iter()
        .map(|identity| ListedLink {
            record_ids: record_ids
                .get(&(identity.link.did.clone(), identity.link.user_id))
                .cloned()
                .unwrap_or_default(),
            identity,
        })
        .collect()
}

/// How a person view's row is matched to the shown links (U-6).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PersonKey {
    /// The row carries GitHub account ids: a link joins on the id alone.
    AccountIds(BTreeSet<u64>),
    /// The row carries no account id: a link joins on its last-seen login,
    /// compared case-insensitively (ADR-064).
    Login(String),
}

impl PersonKey {
    /// A row's key: its account ids when it carries any (account 0 names
    /// no account), otherwise its login.
    pub fn of(login: &str, user_ids: impl IntoIterator<Item = u64>) -> Self {
        let ids: BTreeSet<u64> = user_ids.into_iter().filter(|id| *id != 0).collect();
        if ids.is_empty() {
            PersonKey::Login(login.to_string())
        } else {
            PersonKey::AccountIds(ids)
        }
    }

    /// A person row's key from its subject (`github:<login>`) and the
    /// contribution links' `(person subject, account id)` pairs: the ids of
    /// the links naming this person, subjects compared case-insensitively,
    /// else the login with the `github:` prefix (in any case) stripped (U-6).
    pub fn of_person<'a>(
        person_subject: &str,
        contribution_links: impl IntoIterator<Item = (&'a str, u64)>,
    ) -> Self {
        PersonKey::of(
            without_github_prefix(person_subject),
            contribution_links
                .into_iter()
                .filter(|(subject, _)| subject.eq_ignore_ascii_case(person_subject))
                .map(|(_, user_id)| user_id),
        )
    }

    /// Does `link` (under its last-seen login) belong to this person?
    pub fn owns(&self, link: &IdentityLink) -> bool {
        match self {
            PersonKey::AccountIds(ids) => ids.contains(&link.user_id),
            PersonKey::Login(login) => login.eq_ignore_ascii_case(&link.login),
        }
    }
}

/// `subject` without its `github:` prefix, the prefix matched in any case
/// (subjects compare case-insensitively); any other subject as given.
fn without_github_prefix(subject: &str) -> &str {
    subject
        .get(..GITHUB_SUBJECT_PREFIX.len())
        .filter(|prefix| prefix.eq_ignore_ascii_case(GITHUB_SUBJECT_PREFIX))
        .map_or(subject, |prefix| &subject[prefix.len()..])
}

/// The shown links that belong to one person (U-6), in shown order.
pub fn links_of_person(shown: &[ListedLink], person: &PersonKey) -> Vec<ListedLink> {
    shown
        .iter()
        .filter(|listed| person.owns(&listed.identity.link))
        .cloned()
        .collect()
}

/// Which links one re-check covers (`identity verify --did` / `--github`).
/// A scope only selects links; it never changes a verdict.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecheckScope {
    /// Every active link.
    Everyone,
    /// The links of one DID (compared bare).
    Person(String),
    /// The links of one GitHub account, by login (case-insensitive, as
    /// signed or as last seen).
    Account(String),
}

/// Is `link`, last seen under `login_last_seen`, within `scope`?
pub fn is_in_scope(scope: &RecheckScope, link: &IdentityLink, login_last_seen: &str) -> bool {
    match scope {
        RecheckScope::Everyone => true,
        RecheckScope::Person(did) => bare_did(did) == link.did,
        RecheckScope::Account(login) => {
            login.eq_ignore_ascii_case(&link.login) || login.eq_ignore_ascii_case(login_last_seen)
        }
    }
}

/// The shown lines within `scope`: a line is selected when a record stating
/// it is within `scope` under the line's last-seen login. Selection only —
/// every selected line is returned exactly as given, standing included.
pub fn lines_in_scope(
    scope: &RecheckScope,
    lines: Vec<ListedLink>,
    records: &[LinkRecord],
) -> Vec<ListedLink> {
    lines
        .into_iter()
        .filter(|line| {
            let shown = &line.identity.link;
            records.iter().any(|record| {
                record.link.did == shown.did
                    && record.link.user_id == shown.user_id
                    && is_in_scope(scope, &record.link, &shown.login)
            })
        })
        .collect()
}

/// What a listing within `scope` shows as of `now` (`identity list`, F7):
/// every standing is decided over ALL the active link records and ALL of
/// this reader's checks, and only then does the scope select lines — so
/// listing one person never hides that their account is contested.
pub fn listing_in_scope(
    scope: &RecheckScope,
    records: &[LinkRecord],
    checks: &[LatestCheck],
    now: DateTime<Utc>,
) -> Vec<ListedLink> {
    let links: Vec<ReaderLink> = records
        .iter()
        .map(|record| ReaderLink {
            link: record.link.clone(),
            lifecycle: LinkLifecycle::Active,
        })
        .collect();
    lines_in_scope(
        scope,
        listed_links(link_view(&links, checks, now), records),
        records,
    )
}

/// The links one re-check covers: every active link, once per
/// (DID, numeric id), so each account is read once (ADR-085 §7).
pub fn links_to_recheck(
    stored: &[StoredClaim<'_>],
    referrers: &[ClaimLineage<'_>],
) -> Vec<IdentityLink> {
    once_per_link(active_links(stored, referrers))
}

/// One GitHub answer as the check consumes it: the profile, "no such
/// account", or a failure (`E`) that records nothing (ADR-085 §4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GithubRead<E> {
    Profile(GithubObservation),
    NotFound,
    Unreadable(E),
}

/// The account was not found under its login nor by its number.
fn account_not_found(login_read: &str) -> ProofCheck {
    ProofCheck::Disproved {
        verdict: CheckVerdict::AccountNotFound,
        login_seen: login_read.to_string(),
        // No profile was read at all, so there was no bio to find
        // anything in and no link to name a DID.
        findings: RefusalFindings::default(),
    }
}

/// Why a check decided nothing and recorded nothing (ADR-085 §4, fail
/// closed): GitHub failed (`E`) on either read, it answered with a profile
/// naming no account, the public handle resolution could not be reached, or
/// the second source was not offered at all.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecheckUnreadable<E> {
    Failed(E),
    Malformed(MalformedObservation),
    /// The handle resolver or the DID directory could not be reached while a
    /// handle still had to be resolved. NOT a verdict: a resolver answering
    /// that no account holds the handle is `handle_unresolved` instead.
    ResolutionUnavailable(String),
    /// The caller offered no social-accounts answer and the bio did not
    /// prove the link: a profile in hand can prove a link, never disprove
    /// one, so nothing is decided.
    SecondSourceNotRead,
}

impl<E: fmt::Display> fmt::Display for RecheckUnreadable<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RecheckUnreadable::Failed(failure) => failure.fmt(f),
            RecheckUnreadable::Malformed(malformed) => malformed.fmt(f),
            RecheckUnreadable::ResolutionUnavailable(detail) => f.write_str(detail),
            RecheckUnreadable::SecondSourceNotRead => {
                f.write_str("the profile social accounts were not read")
            }
        }
    }
}

/// The two sources of the linked account decide, against the link's own
/// DID. An answer for any other account does not; one naming no account is
/// unreadable.
fn check_linked_account<E>(
    link: &IdentityLink,
    login_read: &str,
    observed: &GithubObservation,
    social: SocialRead<E>,
    resolve: impl FnMut(&str) -> HandleResolution,
) -> Result<ProofCheck, RecheckUnreadable<E>> {
    let (user_id, _) = account_named_by(observed.user_id, &observed.login)
        .map_err(RecheckUnreadable::Malformed)?;
    if user_id.get() == link.user_id {
        check_link_with_social(&Did(link.did.clone()), observed, social, resolve)
    } else {
        Ok(account_not_found(login_read))
    }
}

/// Re-check an active `link` over at most two account reads (ADR-085 §4)
/// and the second source. The login read (`login_read`, the last login
/// seen) answering the linked account decides on its two sources. A login
/// that is gone or now names another account (renamed, maybe re-registered)
/// asks `read_by_account_number` — the second and last account read: the
/// account's current profile decides, under its new login; no account under
/// that number is `account_not_found`. `read_social` is asked only once the
/// account is in hand and only for the account that decides, and
/// `resolve` only for the handles that account's links name. Any unreadable
/// answer — a GitHub failure, a profile naming no account, an unreachable
/// resolver — records nothing: the reason is returned.
pub fn recheck_link<E>(
    link: &IdentityLink,
    login_read: &str,
    login_answer: GithubRead<E>,
    read_by_account_number: impl FnOnce(u64) -> GithubRead<E>,
    read_social: impl FnOnce(&GithubObservation) -> SocialRead<E>,
    resolve: impl FnMut(&str) -> HandleResolution,
) -> Result<ProofCheck, RecheckUnreadable<E>> {
    let decide = |observed: GithubObservation| {
        let social = read_social(&observed);
        check_linked_account(link, login_read, &observed, social, resolve)
    };
    match login_answer {
        GithubRead::Unreadable(failure) => Err(RecheckUnreadable::Failed(failure)),
        GithubRead::Profile(observed) if observed.user_id == link.user_id => decide(observed),
        GithubRead::Profile(observed)
            if account_named_by(observed.user_id, &observed.login).is_err() =>
        {
            Err(RecheckUnreadable::Malformed(MalformedObservation))
        }
        GithubRead::Profile(_) | GithubRead::NotFound => {
            match read_by_account_number(link.user_id) {
                GithubRead::Profile(current) => decide(current),
                GithubRead::NotFound => Ok(account_not_found(login_read)),
                GithubRead::Unreadable(failure) => Err(RecheckUnreadable::Failed(failure)),
            }
        }
    }
}

/// The check one profile already read decides for `link` (UC-8 / U-5): a
/// profile in hand can still PROVE the link through its bio, but can no
/// longer DISPROVE it, because the second source was not read. Only a
/// profile of the linked account decides at all; anything else — another
/// account, a profile naming no account, a bio that does not name the DID —
/// decides nothing, so nothing is recorded and the standing is unchanged.
pub fn check_on_profile(link: &IdentityLink, profile: &GithubObservation) -> Option<ProofCheck> {
    (profile.user_id == link.user_id)
        .then(|| {
            proven_by_bio(&Did(link.did.clone()), profile)
                .ok()
                .flatten()
        })
        .flatten()
        .map(ProofCheck::Verified)
}

/// D-a: the proven account is already actively linked to the author's DID,
/// so linking it again is refused. A retracted link no longer counts (D-g),
/// and other accounts of the same DID never do (A-4).
pub fn is_already_linked(proven: &ProvenLink, active: &[IdentityLink]) -> bool {
    active
        .iter()
        .any(|link| link.did == proven.did() && link.user_id == proven.user_id())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_check_verdict_round_trips_through_its_token() {
        for verdict in CheckVerdict::ALL {
            assert_eq!(CheckVerdict::from_token(verdict.token()), Some(verdict));
        }
        assert_eq!(CheckVerdict::from_token("identity_changed"), None);
    }

    const DID: &str = "did:plc:abcdefghijklmnopqrstuvwx";

    fn observed(login: &str, user_id: u64) -> GithubObservation {
        GithubObservation {
            login: login.to_string(),
            user_id,
            bio: Some(DID.to_string()),
        }
    }

    fn linked(user_id: u64) -> IdentityLink {
        IdentityLink {
            did: DID.to_string(),
            login: "priyaraman".to_string(),
            user_id,
        }
    }

    /// Account 0 or an invalid login names no account: even a bio naming
    /// the DID proves nothing, composes nothing and records nothing.
    #[test]
    fn an_observation_naming_no_account_proves_nothing() {
        for malformed in [
            observed("priyaraman", 0),
            observed("", 4_210_001),
            observed("4210001/../x", 4_210_001),
            observed("-priya", 4_210_001),
        ] {
            assert_eq!(
                proven_by_bio(&Did(DID.to_string()), &malformed),
                Err(MalformedObservation),
                "{malformed:?}"
            );
            assert_eq!(
                bio_only_check(&Did(DID.to_string()), &malformed),
                Err(RecheckUnreadable::Malformed(MalformedObservation)),
                "{malformed:?}"
            );
            assert_eq!(
                self_attested_link_record(DID, &malformed, "2026-10-01T09:00:00Z"),
                None
            );
        }
        assert!(matches!(
            bio_only_check(&Did(DID.to_string()), &observed("priyaraman", 4_210_001)),
            Ok(ProofCheck::Verified(_))
        ));
    }

    /// The check a bio-only caller makes: no social-accounts answer is
    /// offered and no handle may be resolved.
    fn bio_only_check(
        author: &Did,
        observation: &GithubObservation,
    ) -> Result<ProofCheck, RecheckUnreadable<()>> {
        check_link_with_social(author, observation, SocialRead::NotNeeded, |handle| {
            panic!("a bio-only check resolves no handle, asked for {handle}")
        })
    }

    /// A re-check over an answer naming no account — by login or by number —
    /// records nothing, never `account_not_found`.
    #[test]
    fn a_recheck_over_an_answer_naming_no_account_records_nothing() {
        let link = linked(4_210_001);
        let no_social = |_: &GithubObservation| SocialRead::<()>::Accounts(Vec::new());
        let no_resolution = |handle: &str| panic!("no handle is resolved, asked for {handle}");
        let by_login = recheck_link::<()>(
            &link,
            "priyaraman",
            GithubRead::Profile(observed("priyaraman", 0)),
            |_| panic!("an unreadable login answer asks nothing more"),
            no_social,
            no_resolution,
        );
        assert_eq!(
            by_login,
            Err(RecheckUnreadable::Malformed(MalformedObservation))
        );
        let by_number = recheck_link::<()>(
            &link,
            "priyaraman",
            GithubRead::NotFound,
            |_| GithubRead::Profile(observed("priyaraman", 0)),
            no_social,
            no_resolution,
        );
        assert_eq!(
            by_number,
            Err(RecheckUnreadable::Malformed(MalformedObservation))
        );
        let bad_login = recheck_link::<()>(
            &link,
            "priyaraman",
            GithubRead::Profile(observed("not a login", 4_210_001)),
            |_| GithubRead::NotFound,
            no_social,
            no_resolution,
        );
        assert_eq!(
            bad_login,
            Err(RecheckUnreadable::Malformed(MalformedObservation))
        );
    }

    #[test]
    fn a_link_naming_account_zero_is_no_link() {
        let evidence = [
            "https://github.com/priyaraman".to_string(),
            "https://api.github.com/user/0".to_string(),
        ];
        let fields = ClaimFields {
            author: DID,
            subject: DID,
            predicate: LINK_PREDICATE,
            object: "github:priyaraman",
            evidence: &evidence,
        };
        let provenance = Provenance::SelfAttested {
            repo_did: Did(DID.to_string()),
        };
        assert_eq!(project(fields, &provenance), None);
        let numbered = [evidence[0].clone(), format!("{ID_URI_PREFIX}4210001")];
        assert!(project(
            ClaimFields {
                evidence: &numbered,
                ..fields
            },
            &provenance
        )
        .is_some());
    }

    /// A DID ending a sentence is still the DID: trailing punctuation is
    /// not part of the token.
    #[test]
    fn a_did_ending_a_sentence_verifies() {
        for bio in [
            "my DID is did:plc:abc.",
            "did:plc:abc, and more",
            "did:plc:abc; then prose",
        ] {
            assert_eq!(
                bio_verdict(Some(bio), "did:plc:abc"),
                BioVerdict::Verified,
                "{bio}"
            );
        }
    }

    proptest::proptest! {
        /// Universe: DID-shaped tokens and every stripped trailing character.
        #[test]
        fn a_did_followed_by_trailing_punctuation_verifies(
            did in "did:[a-z]{1,8}:[A-Za-z0-9]{1,24}",
            trailing in proptest::sample::select(vec!['.', ',', ';', ':', '!', '?', ')', ']', '}', '>']),
        ) {
            let bio = format!("see {did}{trailing}");
            proptest::prop_assert_eq!(bio_verdict(Some(&bio), &did), BioVerdict::Verified);
        }
    }

    proptest::proptest! {
        /// Exact-token matching: a bio naming a longer DID that starts with
        /// the signer's, or only a prefix of the signer's DID, never verifies it.
        #[test]
        fn a_did_prefix_or_extension_never_verifies(
            did in "did:[a-z]{1,8}:[A-Za-z0-9]{2,24}",
            extension in "[A-Za-z0-9]{1,8}",
        ) {
            let longer = format!("see {did}{extension} here");
            let shorter = format!("see {} here", &did[..did.len() - 1]);
            for bio in [longer, shorter] {
                proptest::prop_assert_ne!(bio_verdict(Some(&bio), &did), BioVerdict::Verified, "{}", bio);
            }
        }
    }

    /// A token is DID-shaped only as `did:<lowercase method>:<rest>`: an
    /// empty or uppercase method, or another scheme, is no DID at all.
    #[test]
    fn a_token_not_shaped_as_a_did_is_no_did() {
        for bio in ["did::x", "did:PLC:x", "foo:abc:def"] {
            assert_eq!(bio_verdict(Some(bio), DID), BioVerdict::DidMissing, "{bio}");
        }
    }

    /// The wording `openlore identity verify` shows for an answer naming no
    /// account.
    #[test]
    fn an_answer_naming_no_account_reads_as_such() {
        assert_eq!(
            RecheckUnreadable::<String>::Malformed(MalformedObservation).to_string(),
            "GitHub answered without a valid account number and login"
        );
    }

    /// The link a self-attested record projects when its id URI ends in `id`.
    fn link_naming_id(id: &str) -> Option<IdentityLink> {
        let evidence = [
            "https://github.com/priyaraman".to_string(),
            format!("{ID_URI_PREFIX}{id}"),
        ];
        let fields = ClaimFields {
            author: DID,
            subject: DID,
            predicate: LINK_PREDICATE,
            object: "github:priyaraman",
            evidence: &evidence,
        };
        let provenance = Provenance::SelfAttested {
            repo_did: Did(DID.to_string()),
        };
        project(fields, &provenance)
    }

    /// An id URI names an account only by plain decimal digits: a signed
    /// number such as `+5` is malformed, so the record is no link.
    #[test]
    fn a_signed_account_number_is_no_link() {
        assert_eq!(link_naming_id("+5"), None);
        assert_eq!(link_naming_id("5").map(|link| link.user_id), Some(5));
    }

    proptest::proptest! {
        /// Universe: non-empty id-URI tails holding at least one non-digit.
        #[test]
        fn an_id_with_a_non_digit_is_no_link(
            id in "[0-9]{0,6}[^0-9][0-9]{0,6}",
        ) {
            proptest::prop_assert_eq!(link_naming_id(&id), None);
        }
    }

    /// An account scope covers a renamed link by the login it was signed
    /// under and by the login last seen, case-insensitively, and no other.
    #[test]
    fn an_account_scope_covers_a_renamed_link_by_either_login() {
        let link = IdentityLink {
            did: DID.to_string(),
            login: "oldname".to_string(),
            user_id: 4_210_001,
        };
        let covers =
            |login: &str| is_in_scope(&RecheckScope::Account(login.to_string()), &link, "newname");
        assert!(covers("newname"));
        assert!(covers("OLDNAME"));
        assert!(!covers("someoneelse"));
    }

    proptest::proptest! {
        /// Universe: link records over two DIDs, two account ids, two logins
        /// and a handful of record IDs, in any order with repeats.
        /// GDL-D9 / U-9: one group per (DID, account id) — a login never
        /// splits or merges one — naming every record ID once, ascending.
        #[test]
        fn link_records_group_by_person_and_account_naming_every_record_id_ascending(
            records in proptest::collection::vec(
                (
                    proptest::sample::select(vec!["did:plc:a", "did:plc:b"]),
                    proptest::sample::select(vec!["rachelk", "renamed"]),
                    1u64..=2,
                    "bafy[a-e]{1,2}",
                ),
                0..12,
            ),
        ) {
            let records: Vec<LinkRecord> = records
                .into_iter()
                .map(|(did, login, user_id, record_id)| LinkRecord {
                    record_id,
                    link: IdentityLink { did: did.to_string(), login: login.to_string(), user_id },
                })
                .collect();
            let groups = record_ids_per_link(&records);
            let expected: BTreeMap<(String, u64), BTreeSet<String>> =
                records.iter().fold(BTreeMap::new(), |mut expected, record| {
                    expected
                        .entry((record.link.did.clone(), record.link.user_id))
                        .or_default()
                        .insert(record.record_id.clone());
                    expected
                });
            proptest::prop_assert_eq!(
                groups.keys().collect::<Vec<_>>(),
                expected.keys().collect::<Vec<_>>()
            );
            for (key, ids) in &groups {
                proptest::prop_assert!(ids.windows(2).all(|pair| pair[0] < pair[1]), "{ids:?}");
                proptest::prop_assert_eq!(
                    &ids.iter().cloned().collect::<BTreeSet<_>>(),
                    &expected[key]
                );
            }
        }
    }

    /// A shown link names its own records, and a link with one record names
    /// that one record ID.
    #[test]
    fn a_shown_link_names_the_records_stating_it() {
        let record = |record_id: &str, user_id: u64| LinkRecord {
            record_id: record_id.to_string(),
            link: linked(user_id),
        };
        let shown = |user_id: u64| LinkedIdentity {
            link: linked(user_id),
            standing: LinkStanding::NotChecked,
        };
        let listed = listed_links(
            vec![shown(1), shown(2)],
            &[record("bafyb", 1), record("bafyc", 2), record("bafya", 1)],
        );
        let named: Vec<&[String]> = listed.iter().map(|l| l.record_ids.as_slice()).collect();
        assert_eq!(
            named,
            vec![
                &["bafya".to_string(), "bafyb".to_string()][..],
                &["bafyc".to_string()][..]
            ]
        );
    }

    fn instant(rfc3339: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(rfc3339)
            .expect("a valid instant")
            .with_timezone(&Utc)
    }

    proptest::proptest! {
        /// Universe: a check instant and an elapsed time from -2 days to
        /// 60 days, to the second. N-3 / U-8: the age is the whole days
        /// elapsed, never rounded up (a future check is 0 days old); a
        /// verified line suggests a re-check iff that age exceeds 30 days;
        /// a proof-gone, not-checked or contested line never does.
        #[test]
        fn a_verified_line_suggests_a_recheck_only_past_thirty_whole_days(
            elapsed_seconds in -2 * 86_400i64..=60 * 86_400,
            verdict in proptest::sample::select(CheckVerdict::ALL.to_vec()),
        ) {
            let checked_at = instant("2026-10-01T09:00:00Z");
            let now = checked_at + chrono::Duration::seconds(elapsed_seconds);
            let whole_days = u64::try_from(elapsed_seconds.max(0) / 86_400).expect("non-negative");
            proptest::prop_assert_eq!(check_age_days(checked_at, now), whole_days);
            proptest::prop_assert_eq!(
                suggests_recheck(
                    &LinkStanding::Associated {
                        checked_at,
                        proof_source: None
                    },
                    now
                ),
                whole_days > 30
            );
            let proof_gone = LinkStanding::ProofGone { verdict, checked_at };
            proptest::prop_assert!(!suggests_recheck(&proof_gone, now));
            proptest::prop_assert!(!suggests_recheck(&LinkStanding::NotChecked, now));
            proptest::prop_assert!(!suggests_recheck(&LinkStanding::Contested, now));
        }

        /// Universe: one verified check, and a later failed check dated
        /// before or after `now`. Q-RM-3: a check dated after `now` never
        /// decides; the earlier verified check does, with its own age.
        #[test]
        fn a_check_dated_after_now_never_decides_the_line(
            later_by_seconds in 1i64..=40 * 86_400,
            verdict in proptest::sample::select(vec![
                CheckVerdict::DidMissing,
                CheckVerdict::DifferentDid,
                CheckVerdict::NoBio,
                CheckVerdict::AccountNotFound,
            ]),
        ) {
            let verified_at = instant("2026-10-01T09:00:00Z");
            let now = verified_at + chrono::Duration::days(31);
            let failed_at = now + chrono::Duration::seconds(later_by_seconds);
            let check = |verdict, checked_at| LatestCheck {
                subject_did: DID.to_string(),
                user_id: 1,
                login_seen: "priyaraman".to_string(),
                verdict,
                proof_source: None,
                checked_at,
            };
            let view = link_view(
                &[ReaderLink { link: linked(1), lifecycle: LinkLifecycle::Active }],
                &[check(CheckVerdict::Verified, verified_at), check(verdict, failed_at)],
                now,
            );
            proptest::prop_assert_eq!(
                &view[0].standing,
                &LinkStanding::Associated { checked_at: verified_at, proof_source: None }
            );
            proptest::prop_assert!(suggests_recheck(&view[0].standing, now));
            let only_future = link_view(
                &[ReaderLink { link: linked(1), lifecycle: LinkLifecycle::Active }],
                &[check(CheckVerdict::Verified, failed_at)],
                now,
            );
            proptest::prop_assert_eq!(&only_future[0].standing, &LinkStanding::NotChecked);
        }
    }

    fn shown_link(did: &str, login: &str, user_id: u64) -> ListedLink {
        ListedLink {
            identity: LinkedIdentity {
                link: IdentityLink {
                    did: did.to_string(),
                    login: login.to_string(),
                    user_id,
                },
                standing: LinkStanding::NotChecked,
            },
            record_ids: Vec::new(),
        }
    }

    proptest::proptest! {
        /// Universe: a person row with an optional account id (0 = none)
        /// and a login, and a shown link with its own id and last-seen login
        /// in any letter case. U-6: a row carrying an id owns exactly the
        /// links to that id, whatever their login (a rename keeps the join,
        /// a namesake on another account never joins); a row carrying none
        /// owns exactly the links last seen under its login, ignoring case.
        #[test]
        fn a_link_joins_a_person_by_account_id_else_by_login_ignoring_case(
            row_id in 0u64..=3,
            row_login in proptest::sample::select(vec!["BurntSushi", "burnt-old", "rachelk"]),
            link_id in 1u64..=3,
            link_login in proptest::sample::select(vec!["BurntSushi", "burntsushi", "BURNT-OLD", "rachelk"]),
        ) {
            let person = PersonKey::of(row_login, [row_id]);
            let shown = [shown_link(DID, link_login, link_id)];
            let joined = !links_of_person(&shown, &person).is_empty();
            let expected = if row_id == 0 {
                row_login.eq_ignore_ascii_case(link_login)
            } else {
                row_id == link_id
            };
            proptest::prop_assert_eq!(joined, expected);
        }

        /// Universe: two people on distinct account ids and links to either
        /// account under either login. A link is never joined to the wrong
        /// person: each link joins exactly the one whose id it names.
        #[test]
        fn a_link_is_never_joined_to_the_wrong_person(
            links in proptest::collection::vec(
                (1u64..=2, proptest::sample::select(vec!["alice", "bob"])),
                0..8,
            ),
        ) {
            let alice = PersonKey::of("alice", [1]);
            let bob = PersonKey::of("bob", [2]);
            let shown: Vec<ListedLink> = links
                .iter()
                .map(|(id, login)| shown_link(DID, login, *id))
                .collect();
            let of_alice = links_of_person(&shown, &alice);
            let of_bob = links_of_person(&shown, &bob);
            proptest::prop_assert!(of_alice.iter().all(|l| l.identity.link.user_id == 1));
            proptest::prop_assert!(of_bob.iter().all(|l| l.identity.link.user_id == 2));
            proptest::prop_assert_eq!(of_alice.len() + of_bob.len(), shown.len());
        }
    }

    /// The listing one scope selects, over a world of link records and checks.
    fn listing(scope: &RecheckScope, world: &ListingWorld) -> Vec<ListedLink> {
        listing_in_scope(scope, &world.records, &world.checks, world.now)
    }

    struct ListingWorld {
        records: Vec<LinkRecord>,
        checks: Vec<LatestCheck>,
        now: DateTime<Utc>,
    }

    /// Both DIDs verified for one account: listing either one alone still
    /// reads contested (slice-2 review B1).
    #[test]
    fn listing_one_person_still_reads_their_contested_account_as_contested() {
        let at = instant("2026-10-01T09:00:00Z");
        let link_of = |did: &str| IdentityLink {
            did: did.to_string(),
            login: "jeffbailey".to_string(),
            user_id: 1,
        };
        let world = ListingWorld {
            records: ["did:plc:a", "did:plc:b"]
                .iter()
                .map(|did| LinkRecord {
                    record_id: format!("bafy-{did}"),
                    link: link_of(did),
                })
                .collect(),
            checks: ["did:plc:a", "did:plc:b"]
                .iter()
                .map(|did| LatestCheck {
                    subject_did: did.to_string(),
                    user_id: 1,
                    login_seen: "jeffbailey".to_string(),
                    verdict: CheckVerdict::Verified,
                    proof_source: None,
                    checked_at: at,
                })
                .collect(),
            now: at,
        };
        for did in ["did:plc:a", "did:plc:b"] {
            let shown = listing(&RecheckScope::Person(did.to_string()), &world);
            assert_eq!(shown.len(), 1, "{did}: {shown:?}");
            assert_eq!(shown[0].identity.link.did, did);
            assert_eq!(shown[0].identity.standing, LinkStanding::Contested);
        }
    }

    proptest::proptest! {
        /// Universe: link records over two DIDs, two accounts and two logins,
        /// this reader's checks of any verdict (some dated after `now`), and
        /// every scope kind (a DID bare or with a fragment, a login in any
        /// case). F7 / B1: a scope only selects lines — each line it shows is
        /// the unscoped line for that link, standing and records included;
        /// a person scope shows exactly that DID's unscoped lines.
        #[test]
        fn a_scope_selects_lines_and_never_changes_a_standing(
            records in proptest::collection::vec(
                (
                    proptest::sample::select(vec!["did:plc:a", "did:plc:b"]),
                    proptest::sample::select(vec!["rachelk", "renamed"]),
                    1u64..=2,
                    "bafy[a-c]",
                ),
                0..8,
            ),
            checks in proptest::collection::vec(
                (
                    proptest::sample::select(vec!["did:plc:a", "did:plc:b"]),
                    1u64..=2,
                    proptest::sample::select(vec!["rachelk", "renamed"]),
                    proptest::sample::select(CheckVerdict::ALL.to_vec()),
                    -2i64..=2,
                ),
                0..8,
            ),
            scope in proptest::sample::select(vec![
                RecheckScope::Everyone,
                RecheckScope::Person("did:plc:a".to_string()),
                RecheckScope::Person("did:plc:b#org.openlore.application".to_string()),
                RecheckScope::Account("RACHELK".to_string()),
                RecheckScope::Account("renamed".to_string()),
                RecheckScope::Account("nobody".to_string()),
            ]),
        ) {
            let now = instant("2026-10-10T09:00:00Z");
            let world = ListingWorld {
                records: records
                    .into_iter()
                    .map(|(did, login, user_id, record_id)| LinkRecord {
                        record_id,
                        link: IdentityLink { did: did.to_string(), login: login.to_string(), user_id },
                    })
                    .collect(),
                checks: checks
                    .into_iter()
                    .map(|(did, user_id, login_seen, verdict, days)| LatestCheck {
                        subject_did: did.to_string(),
                        user_id,
                        login_seen: login_seen.to_string(),
                        verdict,
                        proof_source: None,
                        checked_at: now + chrono::Duration::days(days),
                    })
                    .collect(),
                now,
            };
            let everyone = listing(&RecheckScope::Everyone, &world);
            let scoped = listing(&scope, &world);
            for line in &scoped {
                let unscoped = everyone.iter().find(|shown| {
                    shown.identity.link.did == line.identity.link.did
                        && shown.identity.link.user_id == line.identity.link.user_id
                });
                proptest::prop_assert_eq!(Some(line), unscoped);
            }
            if let RecheckScope::Person(did) = &scope {
                let of_person: Vec<&ListedLink> = everyone
                    .iter()
                    .filter(|shown| shown.identity.link.did == bare_did(did))
                    .collect();
                proptest::prop_assert_eq!(scoped.iter().collect::<Vec<_>>(), of_person);
            }
        }
    }

    /// ADR-085 §4: a re-check reads the login last seen on this link's
    /// latest check; with no check of this link (another DID's or another
    /// account's never counts) it reads the signed login.
    #[test]
    fn a_recheck_reads_the_login_last_seen_else_the_signed_one() {
        let link = linked(1);
        let seen = |did: &str, user_id: u64, login: &str, day: &str| LatestCheck {
            subject_did: did.to_string(),
            user_id,
            login_seen: login.to_string(),
            verdict: CheckVerdict::Verified,
            proof_source: None,
            checked_at: instant(&format!("2026-10-{day}T09:00:00Z")),
        };
        assert_eq!(login_to_read(&link, &[]), "priyaraman");
        assert_eq!(
            login_to_read(
                &link,
                &[
                    seen("did:plc:other", 1, "elsewhere", "05"),
                    seen(DID, 2, "otheraccount", "05"),
                ]
            ),
            "priyaraman"
        );
        assert_eq!(
            login_to_read(&link, &[seen(DID, 1, "priya-r", "02")]),
            "priya-r"
        );
        assert_eq!(
            login_to_read(
                &link,
                &[seen(DID, 1, "newest", "09"), seen(DID, 1, "older", "02")]
            ),
            "newest"
        );
    }

    /// U-6: a `github:` person row with no contribution link joins by its
    /// login with the prefix stripped; with one, by the account ids of the
    /// links naming it (subject in any case), never another person's.
    #[test]
    fn a_person_row_keys_on_its_own_account_ids_else_its_stripped_login() {
        assert_eq!(
            PersonKey::of_person("github:BurntSushi", []),
            PersonKey::Login("BurntSushi".to_string())
        );
        assert_eq!(
            PersonKey::of_person(
                "github:BurntSushi",
                [
                    ("GITHUB:burntsushi", 7),
                    ("github:rachelk", 9),
                    ("github:burntsushi", 0)
                ]
            ),
            PersonKey::AccountIds(BTreeSet::from([7]))
        );
        assert_eq!(
            PersonKey::of_person("rachelk", []),
            PersonKey::Login("rachelk".to_string())
        );
    }

    proptest::proptest! {
        /// Universe: a `github:` person subject in any letter case, the
        /// contribution links' (subject, account id) pairs naming it or
        /// another person in any case, and a shown link on account 1..=3
        /// under either person's login in any case. U-6: the case the row
        /// is spelled in never changes which links it owns, and another
        /// person's contribution links never do either.
        #[test]
        fn a_person_rows_case_and_other_peoples_links_never_change_what_it_owns(
            upper in proptest::bool::ANY,
            own_links in proptest::collection::vec(
                (proptest::sample::select(vec!["github:burntsushi", "GITHUB:BURNTSUSHI"]), 0u64..=3),
                0..3,
            ),
            others_links in proptest::collection::vec(
                (proptest::sample::select(vec!["github:rachelk", "GITHUB:RACHELK"]), 0u64..=3),
                0..3,
            ),
            link_id in 1u64..=3,
            link_login in proptest::sample::select(vec!["burntsushi", "BurntSushi", "rachelk"]),
        ) {
            let person = "github:BurntSushi";
            let respelled = if upper { person.to_ascii_uppercase() } else { person.to_ascii_lowercase() };
            let shown = IdentityLink { did: DID.to_string(), login: link_login.to_string(), user_id: link_id };
            let owns = |subject: &str, links: &[(&'static str, u64)]| {
                PersonKey::of_person(subject, links.iter().copied()).owns(&shown)
            };
            let everyone: Vec<(&'static str, u64)> =
                own_links.iter().chain(others_links.iter()).copied().collect();
            proptest::prop_assert_eq!(owns(person, &own_links), owns(&respelled, &own_links));
            proptest::prop_assert_eq!(owns(person, &own_links), owns(person, &everyone));
        }
    }

    /// What one profile read should decide for a link, stated literally.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum Bio {
        NamingTheLinksDid,
        NamingAnotherDid,
        ProseWithoutADid,
        Absent,
    }

    impl Bio {
        fn text(self) -> Option<String> {
            match self {
                Bio::NamingTheLinksDid => Some(format!("I am {DID}.")),
                Bio::NamingAnotherDid => Some("did:plc:someoneelseentirelyxyz".to_string()),
                Bio::ProseWithoutADid => Some("Rust, music and maps".to_string()),
                Bio::Absent => None,
            }
        }
    }

    proptest::proptest! {
        /// Universe: an active link to account 1..=3 and one profile already
        /// read (by the person scrape's resolve) for an account 0..=3, under
        /// a valid or malformed login, with a bio naming the link's DID,
        /// another DID, no DID, or none. U-5, literal expectations: a
        /// profile of another account (account 0 included) decides nothing;
        /// a malformed login decides nothing; the linked account's profile
        /// with a valid login decides Verified (under that login, for that
        /// DID and account) exactly when its bio names the DID — and
        /// decides NOTHING otherwise, because a profile already in hand can
        /// prove a link but can no longer DISPROVE one: the second source,
        /// the profile's social accounts, was not read (ADR-ADR-002, the
        /// narrowed `check_on_profile`), so `scrape github` still asks
        /// GitHub for nothing more and records only proofs.
        #[test]
        fn only_a_profile_of_the_linked_account_decides_a_check(
            link_id in 1u64..=3,
            profile_id in 0u64..=3,
            login in proptest::sample::select(vec!["BurntSushi", "", "-bad-", "a/b"]),
            bio in proptest::sample::select(vec![
                Bio::NamingTheLinksDid,
                Bio::NamingAnotherDid,
                Bio::ProseWithoutADid,
                Bio::Absent,
            ]),
        ) {
            let profile = GithubObservation {
                login: login.to_string(),
                user_id: profile_id,
                bio: bio.text(),
            };
            let decided = check_on_profile(&linked(link_id), &profile);
            let valid_login = login == "BurntSushi";
            match (profile_id == link_id, valid_login, bio) {
                (true, true, Bio::NamingTheLinksDid) => {
                    let Some(ProofCheck::Verified(proven)) = decided else {
                        return Err(proptest::test_runner::TestCaseError::fail(format!(
                            "expected Verified, got {decided:?}"
                        )));
                    };
                    proptest::prop_assert_eq!(proven.login(), "BurntSushi");
                    proptest::prop_assert_eq!(proven.did(), DID);
                    proptest::prop_assert_eq!(proven.user_id(), link_id);
                    proptest::prop_assert_eq!(proven.source(), ProofSource::Bio);
                }
                // Another account, a malformed login, or a bio that does not
                // name the DID: nothing is decided and nothing is recorded.
                _ => proptest::prop_assert_eq!(decided, None),
            }
        }
    }

    /// Literal account rows naming no account (moved from the review app's
    /// ownership proof, U-25): account 0, an empty login, a leading hyphen,
    /// a path.
    const MALFORMED_ACCOUNTS: [(&str, u64); 4] = [
        ("priyaraman", 0),
        ("", 4_210_001),
        ("-priya", 4_210_001),
        ("priya/raman", 4_210_001),
    ];

    /// Literal logins GitHub could name, up to the 39-character limit.
    const ACCEPTED_LOGINS: [&str; 6] = [
        "priyaraman",
        "a",
        "7",
        "Priya-Raman",
        "rachel-k-42",
        "abcdefghijklmnopqrstuvwxyz0123456789abc",
    ];

    /// Literal text that is no login: empty, a leading hyphen, a path,
    /// query, fragment, dot, space or underscore, non-ASCII, or 40
    /// characters long.
    const REFUSED_LOGINS: [&str; 11] = [
        "",
        "-priya",
        "priya/raman",
        "priya?raman",
        "priya#raman",
        "priya.raman",
        "priya raman",
        "priya_raman",
        "pri\u{fc}ya",
        "4210001/../x",
        "abcdefghijklmnopqrstuvwxyz0123456789abcd",
    ];

    proptest::proptest! {
        /// Universe: (DID, surrounding words, recorded id, literal malformed
        /// account). An account numbered 0 or without a GitHub login is
        /// never proven — even when its bio names the DID — and is refused
        /// as unreadable, never as a disproving verdict.
        #[test]
        fn an_account_github_did_not_name_is_never_proven(
            words in "[A-Za-z ,!?()]{0,20}",
            malformed in proptest::sample::select(MALFORMED_ACCOUNTS.to_vec()),
        ) {
            let (login, user_id) = malformed;
            proptest::prop_assert_eq!(account_named_by(user_id, login), Err(MalformedObservation));
            let observation = GithubObservation {
                login: login.to_string(),
                user_id,
                bio: Some(format!("{words} {DID}")),
            };
            proptest::prop_assert_eq!(
                proven_by_bio(&Did(DID.to_string()), &observation),
                Err(MalformedObservation)
            );
            proptest::prop_assert_eq!(
                check_on_profile(&linked(user_id), &observation),
                None
            );
        }

        /// Universe: typed strings, generated valid logins (an alphanumeric
        /// then up to 38 alphanumerics or hyphens) plus the literal login
        /// tables. Only
        /// GitHub-username-shaped text is a login, so a typed login can never
        /// carry a path or query; an account is named exactly by a login.
        #[test]
        fn only_github_username_shaped_text_is_a_login(
            typed in "[A-Za-z0-9/?#. -]{0,45}",
            valid in "[A-Za-z0-9][A-Za-z0-9-]{0,38}",
        ) {
            let shaped = (1..=39).contains(&typed.len())
                && !typed.starts_with('-')
                && typed.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
            proptest::prop_assert_eq!(is_github_login(&typed), shaped);
            proptest::prop_assert!(is_github_login(&valid), "{valid:?}");
            proptest::prop_assert_eq!(
                account_named_by(4_210_001, &valid),
                Ok((NonZeroU64::new(4_210_001).unwrap(), valid.as_str()))
            );
            for login in ACCEPTED_LOGINS {
                proptest::prop_assert!(is_github_login(login), "{login:?}");
                proptest::prop_assert_eq!(
                    account_named_by(4_210_001, login),
                    Ok((NonZeroU64::new(4_210_001).unwrap(), login))
                );
            }
            for text in REFUSED_LOGINS {
                proptest::prop_assert!(!is_github_login(text), "{text:?}");
                proptest::prop_assert_eq!(account_named_by(4_210_001, text), Err(MalformedObservation));
            }
            if is_github_login(&typed) {
                proptest::prop_assert!(!typed.contains(['/', '?', '#', '.', ' ']));
                proptest::prop_assert!((1..=39).contains(&typed.len()) && !typed.starts_with('-'));
            }
            proptest::prop_assert_eq!(
                account_named_by(4_210_001, &typed).is_ok(),
                is_github_login(&typed)
            );
        }
    }

    /// One generated link record: its object, evidence, references, CID and
    /// the link it states.
    struct ShapedLink {
        object: String,
        evidence: Vec<String>,
        references: Vec<crate::ClaimReference>,
        cid: String,
        link: IdentityLink,
    }

    proptest::proptest! {
        /// Universe: one well-formed, self-attested link record per account,
        /// each carrying a reference list drawn from every reference type (to
        /// a foreign CID, so nothing in the stored set is withdrawn). U-39:
        /// a record carrying a `retracts` reference never projects as a link
        /// (another client's retraction may copy the link's fields); every
        /// other record still projects exactly its link.
        #[test]
        fn a_record_carrying_a_retracts_reference_never_projects_as_a_link(
            records in proptest::collection::vec(
                (
                    "[a-z][a-z0-9]{0,11}",
                    1u64..=u64::from(u32::MAX),
                    proptest::collection::vec(
                        proptest::sample::select(vec![
                            crate::ReferenceType::Retracts,
                            crate::ReferenceType::Corrects,
                            crate::ReferenceType::Counters,
                            crate::ReferenceType::Supersedes,
                        ]),
                        0..3,
                    ),
                ),
                0..6,
            ),
        ) {
            let provenance = Provenance::SelfAttested { repo_did: Did(DID.to_string()) };
            let shaped: Vec<ShapedLink> = records
                .iter()
                .enumerate()
                .map(|(index, (login, user_id, types))| {
                    let evidence = vec![
                        format!("{PROFILE_URL_PREFIX}{login}"),
                        format!("{ID_URI_PREFIX}{user_id}"),
                    ];
                    let references = types
                        .iter()
                        .map(|ref_type| crate::ClaimReference {
                            ref_type: *ref_type,
                            cid: crate::Cid("bafyforeign".to_string()),
                        })
                        .collect();
                    let link = IdentityLink { did: DID.to_string(), login: login.clone(), user_id: *user_id };
                    ShapedLink { object: format!("github:{login}"), evidence, references, cid: format!("bafylink{index}"), link }
                })
                .collect();
            let stored: Vec<StoredClaim<'_>> = shaped
                .iter()
                .map(|ShapedLink { object, evidence, references, cid, .. }| StoredClaim {
                    fields: ClaimFields { author: DID, subject: DID, predicate: LINK_PREDICATE, object, evidence },
                    provenance: &provenance,
                    lineage: ClaimLineage { author_did: DID, cid, references },
                })
                .collect();
            let referrers: Vec<ClaimLineage<'_>> = stored.iter().map(|claim| claim.lineage).collect();

            let expected: Vec<LinkRecord> = shaped
                .iter()
                .filter(|ShapedLink { references, .. }| {
                    !references.iter().any(|reference| reference.ref_type == crate::ReferenceType::Retracts)
                })
                .map(|ShapedLink { cid, link, .. }| LinkRecord { record_id: cid.clone(), link: link.clone() })
                .collect();
            proptest::prop_assert_eq!(active_link_records(&stored, &referrers), expected);
        }
    }

    // -----------------------------------------------------------------------
    // The boundaries and identity checks these rules turn on, pinned on BOTH
    // sides so no off-by-one or flipped comparison survives (mutation gate).
    // -----------------------------------------------------------------------

    /// A handle of exactly `bytes` bytes, every label admitted: labels of 63
    /// bytes until the last, which takes the remainder and starts with a
    /// letter.
    fn handle_of(bytes: usize) -> String {
        let mut labels: Vec<String> = Vec::new();
        let mut left = bytes;
        while left > HANDLE_LABEL_MAX_BYTES + 1 {
            labels.push("a".repeat(HANDLE_LABEL_MAX_BYTES));
            // the label and the dot that follows it
            left -= HANDLE_LABEL_MAX_BYTES + 1;
        }
        labels.push("b".repeat(left));
        let handle = labels.join(".");
        assert_eq!(handle.len(), bytes, "the generated handle is {bytes} bytes");
        handle
    }

    /// The handle length rule is `at most 253 bytes`: exactly 253 is
    /// admitted, 254 is not. Both sides are asserted, so neither `>=` nor
    /// `==` can stand in for the `>` the rule uses.
    #[test]
    fn a_handle_of_exactly_the_maximum_length_is_admitted_and_one_byte_more_is_not() {
        let at_the_bound = handle_of(HANDLE_MAX_BYTES);
        let past_the_bound = handle_of(HANDLE_MAX_BYTES + 1);

        assert_eq!(
            bluesky_profile_ref(&bluesky_profile_url(&at_the_bound))
                .as_ref()
                .map(BlueskyProfileRef::subject),
            Some(at_the_bound.as_str()),
            "{HANDLE_MAX_BYTES} bytes is the longest admitted handle"
        );
        assert_eq!(
            bluesky_profile_ref(&bluesky_profile_url(&past_the_bound)),
            None,
            "one byte over the handle bound proves nothing"
        );
    }

    /// The same rule for ONE label, `1 to 63 bytes`: exactly 63 is admitted
    /// and 64 is not, on a handle well inside the overall length bound, so
    /// the two bounds cannot cover for each other. The empty label (0 bytes)
    /// is the other side of the same rule.
    #[test]
    fn a_label_of_exactly_the_maximum_length_is_admitted_and_one_byte_more_is_not() {
        let admitted = format!("{}.example.com", "a".repeat(HANDLE_LABEL_MAX_BYTES));
        let refused = format!("{}.example.com", "a".repeat(HANDLE_LABEL_MAX_BYTES + 1));
        assert!(admitted.len() < HANDLE_MAX_BYTES && refused.len() < HANDLE_MAX_BYTES);

        assert_eq!(
            bluesky_profile_ref(&bluesky_profile_url(&admitted))
                .as_ref()
                .map(BlueskyProfileRef::subject),
            Some(admitted.as_str()),
            "{HANDLE_LABEL_MAX_BYTES} bytes is the longest admitted label"
        );
        assert_eq!(
            bluesky_profile_ref(&bluesky_profile_url(&refused)),
            None,
            "one byte over the label bound proves nothing"
        );
        assert_eq!(
            bluesky_profile_ref(&bluesky_profile_url("jeff..example.com")),
            None,
            "an empty label is under the one-byte minimum"
        );
    }

    /// ADR-085 §4: a re-check decides on the profile of THE LINKED ACCOUNT,
    /// by its stable number, and on no other. The three cases pin every
    /// comparison the walk makes:
    ///
    /// * the login answered the linked account, so it decides and the second
    ///   read is never made (the closure panics if it is);
    /// * the login answered ANOTHER account (the login changed hands), so it
    ///   decides nothing: the account-number read does, under its own login;
    /// * the account-number read answered another account too, so nothing is
    ///   proven and the link reads as not found.
    ///
    /// Each case gives the stranger a bio that does NOT name the DID and the
    /// linked account one that does, so a flipped or forced identity check
    /// shows up as the wrong verdict rather than passing silently.
    #[test]
    fn only_the_linked_accounts_own_profile_decides_a_recheck() {
        let link = linked(4_210_001);
        let proving = |login: &str, user_id: u64| GithubObservation {
            login: login.to_string(),
            user_id,
            bio: Some(format!("me: {DID}")),
        };
        let stranger = |login: &str, user_id: u64| GithubObservation {
            login: login.to_string(),
            user_id,
            bio: Some("Not Jeff.".to_string()),
        };
        let bio_only = |_: &GithubObservation| SocialRead::<()>::Accounts(Vec::new());
        let no_resolution = |handle: &str| panic!("no handle is resolved, asked for {handle}");

        // The login answered the linked account: it decides, and nothing
        // more is read.
        let decided = recheck_link::<()>(
            &link,
            "priyaraman",
            GithubRead::Profile(proving("priyaraman", 4_210_001)),
            |_| panic!("the linked account answered its own login: no second read is made"),
            bio_only,
            no_resolution,
        );
        assert!(
            matches!(decided, Ok(ProofCheck::Verified(_))),
            "the linked account's own profile proves it: {decided:?}"
        );

        // The login now answers ANOTHER account: that profile decides
        // nothing, and the account-number read decides instead.
        let renamed = recheck_link::<()>(
            &link,
            "priyaraman",
            GithubRead::Profile(stranger("priyaraman", 9_999_999)),
            |user_id| {
                assert_eq!(
                    user_id, 4_210_001,
                    "the second read asks for the LINKED number"
                );
                GithubRead::Profile(proving("priya-r", 4_210_001))
            },
            bio_only,
            no_resolution,
        );
        let Ok(ProofCheck::Verified(proven)) = &renamed else {
            panic!("the linked account, read by its number, proves it: {renamed:?}")
        };
        assert_eq!(
            proven.login(),
            "priya-r",
            "it is proven under the login the linked account answers now"
        );

        // Even the account-number read can answer another account: then
        // nothing is proven and the link reads as not found.
        let gone = recheck_link::<()>(
            &link,
            "priyaraman",
            GithubRead::NotFound,
            |_| GithubRead::Profile(proving("someone-else", 9_999_999)),
            bio_only,
            no_resolution,
        );
        assert_eq!(
            gone,
            Ok(ProofCheck::Disproved {
                verdict: CheckVerdict::AccountNotFound,
                login_seen: "priyaraman".to_string(),
                findings: RefusalFindings::default(),
            }),
            "a profile of another account proves nothing, whichever read served it"
        );
    }

    /// The phrase owners are a contract with both renderers and with the
    /// oracle: every verdict and every source says something, no two say the
    /// same thing, and the words the surfaces are pinned on are there.
    #[test]
    fn every_verdict_and_source_says_something_of_its_own() {
        let mut phrases: Vec<&str> = Vec::new();
        for verdict in CheckVerdict::ALL {
            let phrase = verdict.plainly();
            assert!(!phrase.is_empty(), "{} says something", verdict.token());
            assert!(
                !phrases.contains(&phrase),
                "{} says something of its own: {phrase:?}",
                verdict.token()
            );
            phrases.push(phrase);
        }
        assert!(CheckVerdict::LinkAbsent
            .plainly()
            .contains("social accounts"));
        assert!(CheckVerdict::LinkDifferentDid.plainly().contains("Bluesky"));
        assert!(CheckVerdict::HandleUnresolved.plainly().contains("handle"));
        assert!(CheckVerdict::DidMissing.plainly().contains("bio"));

        assert_ne!(
            ProofSource::Bio.plainly(),
            ProofSource::SocialAccounts.plainly()
        );
        assert!(ProofSource::Bio.plainly().contains("bio"));
        assert!(ProofSource::SocialAccounts
            .plainly()
            .contains("social accounts"));
    }

    /// E11: a refusal says what EACH place held. The findings clause names
    /// the DID a link held and the bio's own state, a passing check has
    /// nothing to explain, and a check that read no profile at all says
    /// nothing rather than guessing.
    #[test]
    fn a_refusal_carries_what_each_place_held_and_a_pass_carries_nothing() {
        let world = |bio: Option<&str>, urls: &[String]| {
            let accounts: Vec<SocialAccount> = urls
                .iter()
                .map(|url| SocialAccount {
                    provider: "generic".to_string(),
                    url: url.clone(),
                })
                .collect();
            check_link_with_social::<()>(
                &Did(DID.to_string()),
                &GithubObservation {
                    login: "priyaraman".to_string(),
                    user_id: 4_210_001,
                    bio: bio.map(str::to_string),
                },
                SocialRead::Accounts(accounts),
                |_| HandleResolution::NoAccount,
            )
        };
        let other = "did:plc:stranger-test";

        // A link holding another DID, and a bio holding a third: both named.
        let both = world(
            Some("me: did:plc:somebody-else"),
            &[bluesky_profile_url(other)],
        )
        .expect("the sources were readable");
        let findings = both.findings();
        assert_eq!(findings.link_did(), Some(other));
        let clause = findings.plainly();
        assert!(
            clause.contains(other) && clause.contains("did:plc:somebody-else"),
            "each place is named: {clause:?}"
        );
        assert_eq!(both.verdict(), CheckVerdict::LinkDifferentDid);

        // No link at all, and a bio naming no DID: the bio is still named.
        let absent = world(Some("Builder of small tools."), &[]).expect("readable");
        assert_eq!(absent.verdict(), CheckVerdict::LinkAbsent);
        assert_eq!(absent.findings().link_did(), None);
        assert!(
            absent.findings().plainly().contains("names no DID"),
            "the bio was read, so its finding is never silent: {:?}",
            absent.findings().plainly()
        );

        // No bio at all: said as such, and still as naming no DID.
        let no_bio = world(None, &[]).expect("readable");
        let clause = no_bio.findings().plainly();
        assert!(
            clause.contains("no public bio") && clause.contains("names no DID"),
            "an absent bio is named for what it is: {clause:?}"
        );

        // A passing check, and a check that read no profile, say nothing.
        let proven = world(Some(&format!("me: {DID}")), &[]).expect("readable");
        assert!(matches!(proven, ProofCheck::Verified(_)));
        assert_eq!(proven.findings(), RefusalFindings::default());
        assert_eq!(proven.findings().plainly(), "");
        assert_eq!(RefusalFindings::default().link_did(), None);
        assert_eq!(RefusalFindings::default().plainly(), "");

        // The other side of the same pair: a PASSING check names the source
        // that proved it, which the recorded row carries and both renderers
        // read, while a refusal names none.
        assert_eq!(proven.proof_source(), Some(ProofSource::Bio));
        let by_link = world(None, &[bluesky_profile_url(DID)]).expect("readable");
        assert_eq!(by_link.proof_source(), Some(ProofSource::SocialAccounts));
        assert_eq!(absent.proof_source(), None, "a refusal names no source");
    }

    /// The review app's create-only write composes a record exactly when the
    /// bio proves the link, and the record it writes is the link's own
    /// (ADR-084 §2): a path that never composed one would publish nothing.
    #[test]
    fn a_proving_observation_composes_the_self_attested_record() {
        let record = self_attested_link_record(
            DID,
            &observed("priyaraman", 4_210_001),
            "2026-10-01T09:00:00Z",
        )
        .expect("the bio names the DID, so the record composes");

        assert_eq!(record["subject"], DID);
        assert_eq!(record["predicate"], link_predicate());
        assert_eq!(record["object"], "github:priyaraman");
    }
}

// =========================================================================
// The Bluesky-link proof laws (github-proof-social-accounts, ADR-ADR-002).
// These six laws are the executable cover of the admission and decision
// rules. They carry the human waiver of 2026-11-30 for L2/L3/L4: no formal
// proof of the admission claim is produced, so these properties are what
// stands in its place — they do not replace it and must never be read as
// one.
// =========================================================================
#[cfg(test)]
mod bluesky_proof_laws {
    use super::*;
    use proptest::prelude::*;

    const SIGNER: &str = "did:plc:test-jeff";
    const STRANGER: &str = "did:plc:stranger-test";
    /// A DID the signer's own is a strict prefix of (a prefix collision).
    const LONGER: &str = "did:plc:test-jeffrey";
    const MY_HANDLE: &str = "jeff.openlore.dev";
    const STRANGER_HANDLE: &str = "someoneelse.bsky.social";
    const UNHELD_HANDLE: &str = "nobody.bsky.social";

    fn did(value: &str) -> Did {
        Did(value.to_string())
    }

    fn observation(bio: Option<&str>) -> GithubObservation {
        GithubObservation {
            login: "jeffbailey".to_string(),
            user_id: 1_234_567,
            bio: bio.map(str::to_string),
        }
    }

    fn entry(url: &str) -> SocialAccount {
        SocialAccount {
            provider: "generic".to_string(),
            url: url.to_string(),
        }
    }

    /// The check of one world, with the resolutions it spent.
    fn decide(
        bio: Option<&str>,
        urls: &[String],
        resolver: impl Fn(&str) -> HandleResolution,
    ) -> (
        Result<ProofCheck, RecheckUnreadable<&'static str>>,
        Vec<String>,
    ) {
        let observed = observation(bio);
        let accounts: Vec<SocialAccount> = urls.iter().map(|url| entry(url)).collect();
        let mut asked: Vec<String> = Vec::new();
        let decided = check_link_with_social(
            &did(SIGNER),
            &observed,
            SocialRead::Accounts(accounts),
            |handle| {
                asked.push(handle.to_string());
                resolver(handle)
            },
        );
        (decided, asked)
    }

    /// The world's resolver: my handle and my custom domain answer my DID, a
    /// stranger's answers theirs, and nobody holds the rest.
    fn public_resolver(handle: &str) -> HandleResolution {
        match handle {
            MY_HANDLE | "alice.example.com" => HandleResolution::Did(SIGNER.to_string()),
            STRANGER_HANDLE => HandleResolution::Did(STRANGER.to_string()),
            _ => HandleResolution::NoAccount,
        }
    }

    // ---------------------------------------------------------------------
    // L2 — `bluesky_profile_ref` is canonical, total and idempotent, and
    // the strip is ORDERED.
    // ---------------------------------------------------------------------

    /// The forms a user can paste: every scheme and host letter case the
    /// rule admits × the subject forms × a trailing slash × the query and
    /// fragment shapes a share button and a browser produce — including a
    /// fragment that itself holds a question mark, which is what the
    /// fragment-first order is for, and two hashes.
    fn arb_pasted_link() -> impl Strategy<Value = (String, String)> {
        let scheme = prop::sample::select(vec!["https://", "http://", "HTTPS://", "HtTp://"]);
        let host =
            prop::sample::select(vec!["bsky.app", "www.bsky.app", "BSKY.APP", "WwW.BsKy.ApP"]);
        let subject = prop::sample::select(vec![
            MY_HANDLE,
            "Jeff.OpenLore.dev",
            "alice.example.com",
            SIGNER,
            "did:plc:ABCdef",
        ]);
        let slash = prop::sample::select(vec!["", "/"]);
        let query = prop::sample::select(vec!["", "?", "?ref=share", "?a=1&b=2"]);
        let fragment = prop::sample::select(vec!["", "#bio", "#why?me", "#a#b"]);
        (scheme, host, subject, slash, query, fragment).prop_map(
            |(scheme, host, subject, slash, query, fragment)| {
                (
                    format!("{scheme}{host}/profile/{subject}{slash}{query}{fragment}"),
                    format!("{scheme}{host}/profile/{subject}{slash}"),
                )
            },
        )
    }

    proptest! {
        /// L2. Universe: 2560 pasted forms (4 schemes × 4 host casings × 5
        /// subjects × trailing slash × 4 query shapes × 4 fragment shapes),
        /// 864 sampled. Stripping at the FIRST `#` and then at the first `?`
        /// of what remains yields the same reference as the bare URL;
        /// rendering an admitted reference back canonically and parsing it
        /// again yields that same reference; and parsing is idempotent.
        /// Falsifier: a parser that cut the query before the fragment would
        /// read `#why?me` as a query and refuse, or admit a different
        /// subject.
        #[test]
        fn l2_the_strip_is_ordered_and_the_canonical_form_round_trips(
            (pasted, bare) in arb_pasted_link(),
        ) {
            let from_pasted = bluesky_profile_ref(&pasted);
            let from_bare = bluesky_profile_ref(&bare);

            prop_assert_eq!(&from_pasted, &from_bare,
                "the query and the fragment are stripped, in that order: {} vs {}", pasted, bare);
            let admitted = from_pasted.expect("every pasted form here is admitted");
            let canonical = admitted.canonical_url();
            let reparsed = bluesky_profile_ref(&canonical);
            prop_assert_eq!(reparsed.as_ref(), Some(&admitted),
                "the canonical form parses back to the same reference: {}", canonical);
            prop_assert_eq!(
                reparsed.map(|again| again.canonical_url()),
                Some(canonical.clone()),
                "canonicalising is idempotent");
        }
    }

    /// L2, the must-include cases, by example: the fragment holding a
    /// question mark, two hashes, a bare trailing question mark, and the
    /// query-then-fragment order all strip to the same reference.
    #[test]
    fn l2_the_must_include_forms_all_name_the_same_subject() {
        let plain = format!("https://bsky.app/profile/{MY_HANDLE}");
        let expected = bluesky_profile_ref(&plain).expect("the plain link is admitted");
        for form in [
            format!("{plain}#why?me"),
            format!("{plain}#a#b"),
            format!("{plain}?"),
            format!("{plain}?ref=share#bio"),
            format!("{plain}/?ref=share"),
            format!("HTTPS://BSKY.APP/profile/{MY_HANDLE}"),
            format!("https://www.bsky.app/profile/{MY_HANDLE}"),
        ] {
            assert_eq!(
                bluesky_profile_ref(&form).as_ref(),
                Some(&expected),
                "{form} names the same profile"
            );
        }
        assert_eq!(expected.canonical_url(), plain);
    }

    // ---------------------------------------------------------------------
    // L3 — admission is exact, and in order.
    // ---------------------------------------------------------------------

    // -----------------------------------------------------------------------
    // L3's generator: the declared CROSS PRODUCT of the ways a candidate can
    // be right or wrong, one axis per clause of the rule, so that admission
    // is PREDICTED (both ways) by a reference written from the rule itself
    // and never read back from the parser. Two axes wrong at once is an
    // ordinary case here, not a special one.
    // -----------------------------------------------------------------------

    /// One candidate, by the clause-sized pieces the rule speaks of.
    #[derive(Debug, Clone, PartialEq, Eq)]
    struct Candidate {
        scheme: &'static str,
        userinfo: &'static str,
        host: &'static str,
        port: &'static str,
        path: &'static str,
        segment: Segment,
        suffix: &'static str,
        tail: Tail,
    }

    /// The segment forms, by what the rule says each one IS — never by what
    /// the parser answers for it.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum Segment {
        /// An admitted handle; the reference knows its lowercased form.
        Handle(&'static str),
        /// An admitted DID form (the shape read case-insensitively); the
        /// reference knows it is carried byte for byte, as pasted.
        Did(&'static str),
        /// Admitted by neither rule, with the reason in the name.
        Refused(&'static str),
    }

    /// What follows the path: stripped before admission, or refused by the
    /// measurement of step 1, which happens BEFORE any stripping.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum Tail {
        /// Stripped: nothing, a query, a fragment holding a `?`.
        Stripped(&'static str),
        /// Over the byte cap because of its query alone.
        Oversize,
        /// Carries a non-ASCII byte outside the retained part.
        NonAscii(&'static str),
    }

    impl Segment {
        fn text(self) -> String {
            match self {
                Segment::Handle(text) | Segment::Did(text) | Segment::Refused(text) => {
                    text.to_string()
                }
            }
        }

        /// What an admitted segment NAMES: a DID as pasted, a handle
        /// ASCII-lowercased, nothing when neither rule admits it.
        fn subject(self) -> Option<String> {
            match self {
                Segment::Did(did) => Some(did.to_string()),
                Segment::Handle(handle) => Some(handle.to_ascii_lowercase()),
                Segment::Refused(_) => None,
            }
        }
    }

    impl Tail {
        fn text(self) -> String {
            match self {
                Tail::Stripped(text) | Tail::NonAscii(text) => text.to_string(),
                // A query that alone carries the candidate past the cap.
                Tail::Oversize => format!("?x={}", "a".repeat(2_100)),
            }
        }
    }

    impl Candidate {
        /// The candidate exactly as a user would paste it.
        fn url(&self) -> String {
            format!(
                "{}{}{}{}{}{}{}{}",
                self.scheme,
                self.userinfo,
                self.host,
                self.port,
                self.path,
                self.segment.text(),
                self.suffix,
                self.tail.text()
            )
        }

        /// The REFERENCE: what the three ordered steps admit for these
        /// pieces, stated from the rule and from the pieces' own meaning —
        /// no parsing, and no call into the code under test.
        ///
        /// Step 1 measures the WHOLE candidate as given: over 2048 bytes or
        /// any non-ASCII byte, query and fragment included, refuses before
        /// anything is stripped. Step 2 strips the tail. Step 3 admits only
        /// http/https in any letter case, exactly `bsky.app` or
        /// `www.bsky.app` in any letter case (so userinfo and a port are
        /// excluded by that exactness), exactly `/profile/` WITH its letter
        /// case, one non-empty segment with at most one trailing slash, and
        /// no percent-encoding.
        fn reference_subject(&self) -> Option<String> {
            let measured = !matches!(self.tail, Tail::Oversize | Tail::NonAscii(_));
            let scheme_ok = matches!(
                self.scheme.to_ascii_lowercase().as_str(),
                "https://" | "http://"
            );
            let host_ok = matches!(
                self.host.to_ascii_lowercase().as_str(),
                "bsky.app" | "www.bsky.app"
            );
            let retained_ok = self.userinfo.is_empty()
                && self.port.is_empty()
                && self.path == "/profile/"
                && matches!(self.suffix, "" | "/")
                && !self.segment.text().contains('%');
            (measured && scheme_ok && host_ok && retained_ok)
                .then(|| self.segment.subject())
                .flatten()
        }
    }

    /// The cross product: 3 schemes x 2 userinfo x 4 hosts x 2 ports x
    /// 3 paths x 5 segments x 3 suffixes x 5 tails = 10800 candidates, of
    /// which 2400 are sampled per run (the declared treatment). Every axis
    /// carries at least one right and one wrong value, so cases with two
    /// defects at once arise on their own.
    fn arb_candidate() -> impl Strategy<Value = Candidate> {
        (
            prop::sample::select(vec!["https://", "HTTPS://", "ftp://"]),
            prop::sample::select(vec!["", "someone@"]),
            prop::sample::select(vec![
                "bsky.app",
                "WwW.BsKy.ApP",
                "bsky.app.evil.example",
                "cdn.bsky.app",
            ]),
            prop::sample::select(vec!["", ":8443"]),
            prop::sample::select(vec!["/profile/", "/PROFILE/", "/"]),
            prop::sample::select(vec![
                Segment::Handle("jeff.openlore.dev"),
                Segment::Handle("Jeff.OpenLore.dev"),
                Segment::Did("did:plc:test-jeff"),
                Segment::Did("DID:PLC:TEST-JEFF"),
                Segment::Refused("jeff%2eopenlore%2edev"),
            ]),
            prop::sample::select(vec!["", "/", "/posts"]),
            prop::sample::select(vec![
                Tail::Stripped(""),
                Tail::Stripped("?ref=share"),
                Tail::Stripped("#why?me"),
                Tail::Oversize,
                Tail::NonAscii("?ref=caf\u{e9}"),
            ]),
        )
            .prop_map(
                |(scheme, userinfo, host, port, path, segment, suffix, tail)| Candidate {
                    scheme,
                    userinfo,
                    host,
                    port,
                    path,
                    segment,
                    suffix,
                    tail,
                },
            )
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(2_400))]

        /// L3. Universe: the cross product above (10800 candidates, 2400
        /// sampled), every axis carrying right and wrong values, so admission
        /// is PREDICTED both ways by `Candidate::reference_subject`, written
        /// from the rule and not from the parser.
        ///
        /// Falsifiers it catches: a parser checking only the retained parts
        /// (the oversize-query and non-ASCII-query cases would be admitted);
        /// a case-folded path; a suffix-matched host (`bsky.app.evil.example`
        /// and `cdn.bsky.app` would be admitted); a host matched before
        /// userinfo or a port is excluded; a subject that forgets to
        /// lowercase a handle, or that lowercases a DID.
        #[test]
        fn l3_admission_is_exact_and_measured_before_stripping(candidate in arb_candidate()) {
            let url = candidate.url();
            let expected = candidate.reference_subject();

            let admitted = bluesky_profile_ref(&url);

            prop_assert_eq!(
                admitted.as_ref().map(|link| link.subject().to_string()),
                expected.clone(),
                "{:?} -> {}", candidate, url
            );
            // What the profile offers follows the same rule, entry by entry.
            prop_assert_eq!(
                bluesky_links_of(&[entry(&url)]).len(),
                usize::from(expected.is_some()),
                "a refused URL is no link of the profile: {}", url
            );
        }
    }

    /// L3's must-include cases, by name. The first group is one defect at a
    /// time, including every form the cross product cannot spell (a missing
    /// scheme, a second host inside a path, a hyphenated look-alike, an
    /// empty segment, the handle-label rules, the byte bounds). The second
    /// group is TWO defects at once: neither cancels the other, and the
    /// refusal is not an accident of which clause was checked first.
    #[test]
    fn l3_every_named_defect_and_every_pair_of_defects_proves_nothing() {
        let oversize_query = format!(
            "https://bsky.app/profile/{MY_HANDLE}?x={}",
            "a".repeat(2_100)
        );
        let one_defect: Vec<(&str, String)> = vec![
            (
                "the host inside another host's path",
                format!("https://evil.example/bsky.app/profile/{MY_HANDLE}"),
            ),
            (
                "a hyphenated look-alike host",
                format!("https://bsky-app.com/profile/{MY_HANDLE}"),
            ),
            ("no scheme at all", format!("bsky.app/profile/{MY_HANDLE}")),
            (
                "a scheme-relative URL",
                format!("//bsky.app/profile/{MY_HANDLE}"),
            ),
            ("an empty segment", "https://bsky.app/profile/".to_string()),
            (
                "two trailing slashes",
                format!("https://bsky.app/profile/{MY_HANDLE}//"),
            ),
            (
                "a percent-encoded traversal segment",
                format!("https://bsky.app/profile/..%2f{MY_HANDLE}"),
            ),
            (
                "a one-label handle",
                "https://bsky.app/profile/jeff".to_string(),
            ),
            (
                "a label starting with a hyphen",
                "https://bsky.app/profile/-jeff.example.com".to_string(),
            ),
            (
                "a label ending with a hyphen",
                "https://bsky.app/profile/jeff-.example.com".to_string(),
            ),
            (
                "a final label starting with a digit",
                "https://bsky.app/profile/jeff.example.4com".to_string(),
            ),
            (
                "an empty label",
                "https://bsky.app/profile/jeff..example.com".to_string(),
            ),
            (
                "an underscore in a label",
                "https://bsky.app/profile/jeff_b.example.com".to_string(),
            ),
            (
                "a handle over 253 bytes",
                format!("https://bsky.app/profile/{}.example.com", "a".repeat(250)),
            ),
            (
                "a label over 63 bytes",
                format!("https://bsky.app/profile/{}.example.com", "a".repeat(64)),
            ),
            (
                "a non-ASCII byte in the segment",
                "https://bsky.app/profile/caf\u{e9}.example.com".to_string(),
            ),
            (
                "a non-ASCII byte in the fragment",
                format!("https://bsky.app/profile/{MY_HANDLE}#caf\u{e9}"),
            ),
            ("over 2048 bytes only because of its query", oversize_query),
            (
                "a DID with nothing after its method",
                "https://bsky.app/profile/did:plc:".to_string(),
            ),
        ];
        let two_defects: Vec<(&str, String)> = vec![
            (
                "a look-alike host AND a second path segment",
                format!("https://bsky.app.evil.example/profile/{MY_HANDLE}/posts"),
            ),
            (
                "userinfo AND a port",
                format!("https://someone@bsky.app:8443/profile/{MY_HANDLE}"),
            ),
            (
                "a capitalised path AND percent-encoding",
                "https://bsky.app/PROFILE/jeff%2eopenlore%2edev".to_string(),
            ),
            (
                "another subdomain AND a one-label handle",
                "https://cdn.bsky.app/profile/jeff".to_string(),
            ),
            (
                "another scheme AND an empty segment",
                "ftp://bsky.app/profile/".to_string(),
            ),
            (
                "an oversize query AND a look-alike host",
                format!(
                    "https://bsky-app.com/profile/{MY_HANDLE}?x={}",
                    "a".repeat(2_100)
                ),
            ),
            (
                "a non-ASCII query AND a second segment",
                format!("https://bsky.app/profile/{MY_HANDLE}/posts?ref=caf\u{e9}"),
            ),
            (
                "a port AND a non-admitted segment",
                "https://bsky.app:443/profile/jeff_b.example.com".to_string(),
            ),
        ];
        for (case, url) in one_defect.into_iter().chain(two_defects) {
            assert_eq!(bluesky_profile_ref(&url), None, "[{case}] {url}");
            assert!(
                bluesky_links_of(&[entry(&url)]).is_empty(),
                "[{case}] a refused URL is no link of the profile"
            );
        }
    }

    proptest! {
        /// L3, the size and ASCII measurement, on both sides of the bound:
        /// a candidate of exactly 2048 bytes is admitted, one byte more is
        /// refused, and a single non-ASCII byte anywhere refuses — even
        /// where the retained part would have been fine.
        #[test]
        fn l3_the_candidate_is_measured_as_given(
            over in 1usize..64, under in 1usize..64,
        ) {
            let plain = format!("https://bsky.app/profile/{MY_HANDLE}?x=");
            let at_the_bound = format!("{plain}{}", "a".repeat(2_048 - plain.len()));
            prop_assert_eq!(at_the_bound.len(), 2_048);
            prop_assert!(bluesky_profile_ref(&at_the_bound).is_some(),
                "2048 bytes is admitted, and the query is stripped");
            let past_the_bound = format!("{at_the_bound}{}", "a".repeat(over));
            prop_assert_eq!(bluesky_profile_ref(&past_the_bound), None,
                "{} bytes is over the cap", past_the_bound.len());
            let non_ascii = format!("{plain}{}\u{e9}", "a".repeat(under));
            prop_assert_eq!(bluesky_profile_ref(&non_ascii), None,
                "a non-ASCII byte in the query refuses the whole candidate");
        }
    }

    // ---------------------------------------------------------------------
    // L4 — the DID form never matches by prefix, extension or letter case.
    // ---------------------------------------------------------------------

    /// A DID that is NOT the signer's, each one a near miss.
    fn arb_near_miss_did() -> impl Strategy<Value = String> {
        prop::sample::select(vec![
            format!("{SIGNER}x"),
            SIGNER[..SIGNER.len() - 1].to_string(),
            SIGNER.to_ascii_uppercase(),
            format!("did:plc:{}", "TEST-JEFF"),
            LONGER.to_string(),
            STRANGER.to_string(),
        ])
    }

    proptest! {
        /// L4. Universe: the near-miss DIDs × the pasted forms. A DID-form
        /// link verifies ONLY a byte-equal signer DID: one character more,
        /// one less, another letter case, or a DID the signer's is a prefix
        /// of proves nothing — and proves it at zero cost, because a
        /// DID-form link is compared, never resolved. Falsifier: a
        /// case-folding or prefix comparison would verify every row.
        #[test]
        fn l4_a_did_form_link_verifies_only_a_byte_equal_did(
            near_miss in arb_near_miss_did(),
            slash in prop::sample::select(vec!["", "/"]),
            query in prop::sample::select(vec!["", "?ref=share"]),
        ) {
            let url = format!("https://bsky.app/profile/{near_miss}{slash}{query}");

            let (decided, asked) = decide(None, std::slice::from_ref(&url), public_resolver);

            prop_assert!(asked.is_empty(), "a DID-form link is compared, never resolved: {:?}", asked);
            match decided {
                Ok(ProofCheck::Disproved { verdict, .. }) => {
                    prop_assert_eq!(verdict, CheckVerdict::LinkDifferentDid,
                        "{} names another DID", url);
                }
                other => prop_assert!(false, "{} must prove nothing, got {:?}", url, other),
            }
        }

        /// The other side of L4: the signer's own DID, byte-equal, verifies
        /// from the social accounts in every pasted form, with no
        /// resolution at all.
        #[test]
        fn l4_the_signers_own_did_verifies_in_every_pasted_form(
            slash in prop::sample::select(vec!["", "/"]),
            query in prop::sample::select(vec!["", "?ref=share", "#bio"]),
            host in prop::sample::select(vec!["bsky.app", "www.bsky.app"]),
        ) {
            let url = format!("https://{host}/profile/{SIGNER}{slash}{query}");

            let (decided, asked) = decide(None, std::slice::from_ref(&url), public_resolver);

            prop_assert!(asked.is_empty(), "no handle is resolved: {:?}", asked);
            match decided {
                Ok(ProofCheck::Verified(proven)) => {
                    prop_assert_eq!(proven.source(), ProofSource::SocialAccounts);
                    prop_assert_eq!(proven.did(), SIGNER);
                }
                other => prop_assert!(false, "{} proves the link, got {:?}", url, other),
            }
        }
    }

    // ---------------------------------------------------------------------
    // L1, L6, L7 — over the generated profile world.
    // ---------------------------------------------------------------------

    /// What one generated profile says about the signer: its bio, then the
    /// links of its social accounts in the order GitHub serves them.
    #[derive(Debug, Clone, PartialEq, Eq)]
    struct World {
        bio: Option<String>,
        links: Vec<Link>,
    }

    /// One social-accounts entry, by what it is.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum Link {
        MyDid,
        AnotherDid,
        MyHandle,
        AnotherHandle,
        UnheldHandle,
        NotBluesky,
        LookAlikeHost,
    }

    impl Link {
        fn url(self) -> String {
            match self {
                Link::MyDid => format!("https://bsky.app/profile/{SIGNER}"),
                Link::AnotherDid => format!("https://bsky.app/profile/{STRANGER}"),
                Link::MyHandle => format!("https://bsky.app/profile/{MY_HANDLE}"),
                Link::AnotherHandle => format!("https://bsky.app/profile/{STRANGER_HANDLE}"),
                Link::UnheldHandle => format!("https://bsky.app/profile/{UNHELD_HANDLE}"),
                Link::NotBluesky => "https://mastodon.social/@jeffbailey".to_string(),
                Link::LookAlikeHost => format!("https://bsky.app.evil.example/profile/{MY_HANDLE}"),
            }
        }

        /// Does this link, read on this check, name the signer?
        fn names_the_signer(self) -> bool {
            matches!(self, Link::MyDid | Link::MyHandle)
        }
    }

    fn arb_world() -> impl Strategy<Value = World> {
        let bio = prop::sample::select(vec![
            Some(format!("Builder of small tools. {SIGNER}")),
            Some(format!("Builder of small tools. {STRANGER}")),
            Some("Builder of small tools.".to_string()),
            None,
        ]);
        let link = prop::sample::select(vec![
            Link::MyDid,
            Link::AnotherDid,
            Link::MyHandle,
            Link::AnotherHandle,
            Link::UnheldHandle,
            Link::NotBluesky,
            Link::LookAlikeHost,
        ]);
        (bio, prop::collection::vec(link, 0..=8)).prop_map(|(bio, links)| World { bio, links })
    }

    /// The links one check looks at, as a reader would predict it from the
    /// rule and not from the decision: the profile links, duplicates by
    /// subject counted once, at most the limit.
    fn links_looked_at(world: &World) -> Vec<Link> {
        let mut seen: Vec<String> = Vec::new();
        world
            .links
            .iter()
            .copied()
            .filter(|link| !matches!(link, Link::NotBluesky | Link::LookAlikeHost))
            .filter(|link| {
                let subject = link.url();
                let fresh = !seen.contains(&subject);
                if fresh {
                    seen.push(subject);
                }
                fresh
            })
            .take(BLUESKY_LINK_LIMIT)
            .collect()
    }

    fn urls_of(world: &World) -> Vec<String> {
        world.links.iter().map(|link| link.url()).collect()
    }

    proptest! {
        /// L1 and L6. Universe: four bio states × every multiset of up to
        /// eight social-accounts entries over seven kinds (a DID naming me,
        /// another DID, my handle, a stranger's handle, a handle nobody
        /// holds, another platform, a look-alike host).
        ///
        /// L1: a verified verdict ALWAYS names a source that named the
        /// signer DID on this very check, and the source it names is the
        /// one that did — the bio when the bio names it, else the social
        /// accounts. No source naming it, never Verified.
        ///
        /// L6: at most `BLUESKY_LINK_LIMIT` handle resolutions per check,
        /// never a handle outside the links looked at, and NONE at all when
        /// the bio or a DID-form link already proved it.
        ///
        /// Falsifier: a decider that trusted the provider slug, that looked
        /// past the limit, or that resolved before comparing the DID forms.
        #[test]
        fn l1_and_l6_a_verified_verdict_names_the_source_that_proved_it_within_the_budget(
            world in arb_world(),
        ) {
            let looked_at = links_looked_at(&world);
            let bio_names_signer = world.bio.as_deref()
                .is_some_and(|bio| did_tokens(bio).contains(&SIGNER));
            let a_did_form_names_signer = looked_at.contains(&Link::MyDid);
            let a_source_names_signer = bio_names_signer
                || looked_at.iter().any(|link| link.names_the_signer());

            let (decided, asked) = decide(world.bio.as_deref(), &urls_of(&world), public_resolver);

            // L6: the budget, and nothing outside the plan.
            prop_assert!(asked.len() <= BLUESKY_LINK_LIMIT,
                "at most {} resolutions, saw {:?} for {:?}", BLUESKY_LINK_LIMIT, asked, world);
            let plan = handles_to_resolve(&observation(world.bio.as_deref()),
                &urls_of(&world).iter().map(|url| entry(url)).collect::<Vec<_>>(), SIGNER);
            for handle in &asked {
                prop_assert!(plan.contains(handle),
                    "{} was asked but is not in the plan {:?}", handle, plan);
            }
            if bio_names_signer || a_did_form_names_signer {
                prop_assert!(asked.is_empty(),
                    "nothing is resolved once the bio or a DID-form link proved it: {:?}", asked);
            }

            // L1: verified iff a source read on this check named the signer.
            match decided {
                Ok(ProofCheck::Verified(proven)) => {
                    prop_assert!(a_source_names_signer,
                        "Verified with no source naming the signer, for {:?}", world);
                    prop_assert_eq!(proven.did(), SIGNER);
                    let expected = if bio_names_signer {
                        ProofSource::Bio
                    } else {
                        ProofSource::SocialAccounts
                    };
                    prop_assert_eq!(proven.source(), expected,
                        "the source named is the one that proved it, for {:?}", world);
                }
                Ok(ProofCheck::Disproved { verdict, .. }) => {
                    prop_assert!(!a_source_names_signer,
                        "a source named the signer, yet the check refused with {:?} for {:?}",
                        verdict, world);
                    prop_assert_ne!(verdict, CheckVerdict::Verified);
                }
                Err(unreadable) => prop_assert!(false,
                    "every source was readable here, got {:?} for {:?}", unreadable, world),
            }
        }

        /// L8's precedence, over the same universe: when no source names the
        /// signer, the refusal names what WAS found — a link naming another
        /// DID first, else a handle that resolves to no account, else no
        /// Bluesky profile link at all.
        #[test]
        fn l8_the_refusal_names_what_was_found_by_its_precedence(world in arb_world()) {
            let looked_at = links_looked_at(&world);
            let bio_names_signer = world.bio.as_deref()
                .is_some_and(|bio| did_tokens(bio).contains(&SIGNER));
            prop_assume!(!bio_names_signer && !looked_at.iter().any(|l| l.names_the_signer()));
            let saw_another_did = looked_at.iter()
                .any(|link| matches!(link, Link::AnotherDid | Link::AnotherHandle));
            let saw_unheld = looked_at.contains(&Link::UnheldHandle);
            let expected = if saw_another_did {
                CheckVerdict::LinkDifferentDid
            } else if saw_unheld {
                CheckVerdict::HandleUnresolved
            } else {
                CheckVerdict::LinkAbsent
            };

            let (decided, _) = decide(world.bio.as_deref(), &urls_of(&world), public_resolver);

            prop_assert_eq!(decided.map(|check| check.verdict()), Ok(expected),
                "the refusal names what was found, for {:?}", world);
        }

        /// L7. Fail closed: on the same worlds, an unreadable social read
        /// and an unreachable resolver each record NOTHING — no ProofCheck
        /// at all, so there is nothing to record and no permit to mint —
        /// while a resolver answering that no account holds the handle is a
        /// DECISION and still decides. The one exception is a bio that
        /// already proved the link: the second source is then never read,
        /// so an outage cannot touch it.
        ///
        /// Falsifier: a decider mapping an outage onto `link_absent` would
        /// silently disprove a real link on a transient failure.
        #[test]
        fn l7_an_unreadable_source_records_nothing_while_no_account_decides(
            world in arb_world(),
        ) {
            let bio_names_signer = world.bio.as_deref()
                .is_some_and(|bio| did_tokens(bio).contains(&SIGNER));
            let observed = observation(world.bio.as_deref());
            let urls = urls_of(&world);
            let accounts: Vec<SocialAccount> = urls.iter().map(|url| entry(url)).collect();

            // The GitHub read of the second source failed.
            let unreadable = check_link_with_social(
                &did(SIGNER),
                &observed,
                SocialRead::Unreadable("GitHub could not be read"),
                |_| HandleResolution::NoAccount,
            );
            if bio_names_signer {
                prop_assert!(matches!(unreadable, Ok(ProofCheck::Verified(_))),
                    "a bio that proves it never reads the second source: {:?}", unreadable);
            } else {
                prop_assert_eq!(unreadable, Err(RecheckUnreadable::Failed("GitHub could not be read")),
                    "an unreadable source records nothing, for {:?}", world);
            }

            // The public resolution could not be reached.
            let outage = check_link_with_social::<&str>(
                &did(SIGNER),
                &observed,
                SocialRead::Accounts(accounts.clone()),
                |_| HandleResolution::Unavailable("the directory could not be reached".to_string()),
            );
            let a_handle_had_to_be_resolved = !handles_to_resolve(&observed, &accounts, SIGNER).is_empty();
            if a_handle_had_to_be_resolved {
                prop_assert_eq!(
                    outage,
                    Err(RecheckUnreadable::ResolutionUnavailable(
                        "the directory could not be reached".to_string())),
                    "an unreachable resolver records nothing, for {:?}", world);
            } else {
                prop_assert!(outage.is_ok(),
                    "no handle had to be resolved, so no outage could decide: {:?}", outage);
            }

            // And "no account holds that handle" is a decision, not an outage.
            let decided = check_link_with_social::<&str>(
                &did(SIGNER),
                &observed,
                SocialRead::Accounts(accounts),
                |_| HandleResolution::NoAccount,
            );
            prop_assert!(decided.is_ok(),
                "a resolver answering no account still decides: {:?}", decided);
        }
    }

    /// L7, the second source not offered at all: a profile in hand can
    /// still PROVE a link through its bio, but it can no longer disprove
    /// one — nothing is decided and nothing is recorded.
    #[test]
    fn l7_a_profile_alone_proves_but_never_disproves() {
        let proving = observation(Some(&format!("me: {SIGNER}")));
        let silent = observation(Some("Builder of small tools."));
        let link = IdentityLink {
            did: SIGNER.to_string(),
            login: "jeffbailey".to_string(),
            user_id: 1_234_567,
        };

        assert!(matches!(
            check_on_profile(&link, &proving),
            Some(ProofCheck::Verified(_))
        ));
        assert_eq!(
            check_on_profile(&link, &silent),
            None,
            "a profile alone never disproves a link: the second source was not read"
        );
        assert_eq!(
            check_link_with_social::<&str>(&did(SIGNER), &silent, SocialRead::NotNeeded, |_| {
                HandleResolution::NoAccount
            }),
            Err(RecheckUnreadable::SecondSourceNotRead)
        );
    }

    /// The resolution budget, by example (the L6 must-include cases): eight
    /// distinct unheld handles cost exactly the limit, the same handle eight
    /// times costs ONE, and a DID naming the signer first costs none.
    #[test]
    fn l6_a_crowded_profile_costs_at_most_the_limit() {
        let eight_unheld: Vec<String> = (1..=8)
            .map(|i| format!("https://bsky.app/profile/nobody{i}.bsky.social"))
            .collect();
        let (decided, asked) = decide(None, &eight_unheld, public_resolver);
        assert_eq!(asked.len(), BLUESKY_LINK_LIMIT, "asked: {asked:?}");
        assert_eq!(
            decided.map(|check| check.verdict()),
            Ok(CheckVerdict::HandleUnresolved)
        );

        let same_eight: Vec<String> = (0..8)
            .map(|_| format!("https://bsky.app/profile/{UNHELD_HANDLE}"))
            .collect();
        let (_, asked) = decide(None, &same_eight, public_resolver);
        assert_eq!(
            asked.len(),
            1,
            "one reference listed eight times: {asked:?}"
        );

        let mut did_first = vec![format!("https://bsky.app/profile/{SIGNER}")];
        did_first.extend(eight_unheld);
        let (decided, asked) = decide(None, &did_first, public_resolver);
        assert!(asked.is_empty(), "asked: {asked:?}");
        assert!(matches!(decided, Ok(ProofCheck::Verified(_))));
    }

    /// L9, extended: every recorded verdict round-trips through its stored
    /// token, every RETIRED token still decodes to its verdict, and so does
    /// every proof source — the insert-only history must stay readable.
    #[test]
    fn l9_every_token_and_source_round_trips_and_the_retired_ones_still_decode() {
        for verdict in CheckVerdict::ALL {
            assert_eq!(CheckVerdict::from_token(verdict.token()), Some(verdict));
        }
        for (token, verdict) in [
            ("did_missing", CheckVerdict::DidMissing),
            ("different_did", CheckVerdict::DifferentDid),
            ("no_bio", CheckVerdict::NoBio),
        ] {
            assert_eq!(
                CheckVerdict::from_token(token),
                Some(verdict),
                "a retired token still decodes: the history holds rows saying {token}"
            );
        }
        for (token, verdict) in [
            ("link_absent", CheckVerdict::LinkAbsent),
            ("link_different_did", CheckVerdict::LinkDifferentDid),
            ("handle_unresolved", CheckVerdict::HandleUnresolved),
        ] {
            assert_eq!(CheckVerdict::from_token(token), Some(verdict));
        }
        for source in ProofSource::ALL {
            assert_eq!(ProofSource::from_token(source.token()), Some(source));
        }
        assert_eq!(CheckVerdict::from_token("identity_changed"), None);
        assert_eq!(ProofSource::from_token("repo_authority"), None);
    }
}
