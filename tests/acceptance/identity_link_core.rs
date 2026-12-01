//! github-did-identity-link — layer-2 PURE-CORE properties (ADR-007 functional
//! core; Mandate 9: PBT full at layers 1-2).
//!
//! The decisions this feature adds are total pure functions in the NEW module
//! `claim_domain::identity_link` (architecture-design.md "Component
//! boundaries"; brief "Pure seams for property tests") plus the scoring choke
//! point. Their contracts are stated here over generated inputs and checked
//! against ORACLES written from the ADR text — never from an implementation:
//!
//! | ID | Contract | Source |
//! |---|---|---|
//! | CORE-1 | bio proof: exact, case-sensitive DID token; trailing punctuation stripped; several DIDs allowed; no/blank bio = `no_bio` | ADR-076 §4 (hoisted, ADR-085 §1) |
//! | CORE-2 | check decision over ≤ 2 reads: same id → that bio; 404 / other id → the id read's bio or `account_not_found`; rate limit or outage on a consulted read records nothing; closed verdict set (never `identity_changed`) | ADR-085 §4, UC-10 |
//! | CORE-3 | `project`: a link iff provenance passed (app-signed or self-attested from the author's PDS) ∧ predicate `sameAs` ∧ bare author == subject ∧ object `github:<valid login>` ∧ exactly one id URI ∧ profile URL login == object login (case-insensitive) | ADR-084 §3, M-2, N-4 |
//! | CORE-4 | codec: the wire record the production encoder emits (`sut_encode_link`) → real `decode_claim_record` → real canonicalize/compute_cid (deterministic CID) → project returns the same DID, login and id | ADR-084 Earned Trust |
//! | CORE-5 | `link_view` association rule: associated iff Active ∧ this reader's latest non-future check Verified ∧ no other Active DID Verified for the id; Verified pairs ≥ 2 → Contested; NotChecked / Disproved never associate nor contest; retracted / superseded never shown | ADR-085 §5, GDL-D14, H-2 |
//! | CORE-6 | scoring preservation: `score(F ∪ S) == score(F)` for every feed F and every set S of `sameAs` rows (unbounded preservation) | ADR-085 §6, KPI-GDL-2 |
//! | CORE-7 | reserved-predicate guard: reserved iff the predicate is exactly `sameAs` | ADR-084 §4, N-1 |
//!
//! ## Binding seam (Mandate 7)
//!
//! Every property calls a `sut_*` binding that makes ONE call into the
//! production function and maps its ADTs onto the view types here (the view
//! types are the observable contract). CORE-1..5 and CORE-7 bind to
//! `claim_domain::identity_link`, which does not exist yet: their bindings are
//! `todo!()` (RED, not BROKEN — the file compiles today). CORE-6 binds to the
//! REAL `scoring::score`, which today scores a `sameAs` row as a pairing (RED
//! for the right reason). Revised by ADR-086/087 (owner-only-signing): when the
//! drop moves into `scoring::score_attested`, re-point `sut_score` — one line.
//!
//! Tier B (state-machine PBT) is not added: `link_view` is a pure projection of
//! (links, lifecycles, checks, now) — a FORALL property over generated states
//! explores the same space without a command protocol (DD-GDL-6).
//!
//! Mandate 4 (pure function extraction): these are the pure decisions the
//! DESIGN already extracts into `claim-domain`; the layer-3/4 suites only test
//! the thin adapters and wiring around them (review M-12).

#![allow(dead_code)]

use std::collections::{BTreeMap, BTreeSet};

use chrono::{TimeZone, Utc};
use claim_domain::{Cid, Did};
use ports::{AttributedClaim, AuthorRelationship};
use proptest::prelude::*;
use scoring::ScoringConfig;

const SAME_AS: &str = "sameAs";

// =============================================================================
// Observable view types (the contract)
// =============================================================================

/// The eight recorded verdicts (ADR-085 §4, extended by ADR-ADR-002 with the
/// three link outcomes; the three bio outcomes stay decodable for the
/// insert-only history but a person link check no longer produces them).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
enum VerdictView {
    Verified,
    DidMissing,
    DifferentDid,
    NoBio,
    AccountNotFound,
    LinkAbsent,
    LinkDifferentDid,
    HandleUnresolved,
}

/// Which source proved a link, as a reader shows it. Display only (L12).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
enum ProofSourceView {
    Bio,
    SocialAccounts,
}

/// One GitHub read as the adapter reports it.
#[derive(Debug, Clone, PartialEq, Eq)]
enum ReadView {
    Profile {
        id: u64,
        login: String,
        bio: Option<String>,
    },
    NotFound,
    RateLimited,
    Unavailable,
}

/// The link being checked: whose, which account, which login to read first.
#[derive(Debug, Clone, PartialEq, Eq)]
struct LinkedView {
    did: String,
    id: u64,
    last_login: String,
}

/// What a check decides: the recorded verdict + login seen (None = nothing
/// recorded). Which reads were consulted is observed at layer 3 through the
/// GitHub request log (IV-2..IV-4), not here (review M-2).
#[derive(Debug, Clone, PartialEq, Eq)]
struct CheckView {
    recorded: Option<(VerdictView, String)>,
}

/// How a claim was proven on the DID side (ADR-071 provenance verdict).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ProvenanceView {
    AppSigned,
    /// App-signed, but under another DID's application key.
    AppSignedByAnotherDid,
    SelfAttestedFromAuthorPds,
    SelfAttestedFromElsewhere,
    /// Verification refused (ADR-071 `ProvenanceRejection`): there is no
    /// accepted `Provenance` to hand to `project`, so nothing projects.
    Failed,
}

/// The claim fields `project` reads.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ClaimView {
    author: String,
    subject: String,
    predicate: String,
    object: String,
    evidence: Vec<String>,
}

/// A projected link: (bare DID, login as signed, numeric id).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct LinkView {
    did: String,
    login: String,
    id: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LifecycleView {
    Active,
    Retracted,
    Superseded,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ProjectedLinkView {
    did: String,
    id: u64,
    login: String,
    lifecycle: LifecycleView,
}

/// One local check; `days_from_now` < 0 is in the past, > 0 in the future.
#[derive(Debug, Clone, PartialEq, Eq)]
struct CheckInputView {
    did: String,
    id: u64,
    verdict: VerdictView,
    /// Which source that check recorded; `None` on a pre-v10 row and on
    /// every check that proved nothing.
    source: Option<ProofSourceView>,
    days_from_now: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum ShownView {
    /// Associated, naming the source the deciding check recorded (`None`: a
    /// pre-v10 row, so the line carries no source phrase).
    Associated(Option<ProofSourceView>),
    NotChecked,
    ProofGone(VerdictView),
    Contested,
}

// =============================================================================
// Binding seam — each binds to ONE production call
// =============================================================================

fn sut_bio_verdict(bio: Option<&str>, did: &str) -> VerdictView {
    match claim_domain::identity_link::bio_verdict(bio, did) {
        claim_domain::identity_link::BioVerdict::Verified => VerdictView::Verified,
        claim_domain::identity_link::BioVerdict::DidMissing => VerdictView::DidMissing,
        claim_domain::identity_link::BioVerdict::DifferentDid(_) => VerdictView::DifferentDid,
        claim_domain::identity_link::BioVerdict::NoBio => VerdictView::NoBio,
    }
}

fn sut_check(link: &LinkedView, login_read: &ReadView, id_read: &ReadView) -> CheckView {
    use claim_domain::identity_link::{
        recheck_link, CheckVerdict, GithubObservation, GithubRead, HandleResolution, SocialRead,
    };
    let answer = |read: &ReadView| match read {
        ReadView::Profile { id, login, bio } => GithubRead::Profile(GithubObservation {
            login: login.clone(),
            user_id: *id,
            bio: bio.clone(),
        }),
        ReadView::NotFound => GithubRead::NotFound,
        ReadView::RateLimited | ReadView::Unavailable => GithubRead::Unreadable(()),
    };
    let linked = claim_domain::identity_link::IdentityLink {
        did: link.did.clone(),
        login: link.last_login.clone(),
        user_id: link.id,
    };
    // The second source IS read here and lists nothing, which is the world
    // this contract is about: the decision over at most two account reads.
    // A profile whose social accounts prove the DID, and the resolver
    // answers, are the subject of the public oracle and of the laws at this
    // module's own locator.
    let decided = recheck_link(
        &linked,
        &link.last_login,
        answer(login_read),
        |_| answer(id_read),
        |_| SocialRead::Accounts(Vec::new()),
        |_| HandleResolution::NoAccount,
    );
    CheckView {
        recorded: decided.ok().map(|check| {
            let verdict = match check.verdict() {
                CheckVerdict::Verified => VerdictView::Verified,
                CheckVerdict::DidMissing => VerdictView::DidMissing,
                CheckVerdict::DifferentDid => VerdictView::DifferentDid,
                CheckVerdict::NoBio => VerdictView::NoBio,
                CheckVerdict::AccountNotFound => VerdictView::AccountNotFound,
                CheckVerdict::LinkAbsent => VerdictView::LinkAbsent,
                CheckVerdict::LinkDifferentDid => VerdictView::LinkDifferentDid,
                CheckVerdict::HandleUnresolved => VerdictView::HandleUnresolved,
            };
            (verdict, check.login_seen().to_string())
        }),
    }
}

fn sut_project(claim: &ClaimView, provenance: ProvenanceView) -> Option<LinkView> {
    // Every ACCEPTED provenance — passed for the author or not — reaches
    // `project`, so `project` itself must refuse one that did not pass for the
    // author. Only `Failed` has no accepted `Provenance` value to pass.
    let bare_author = claim_domain::bare_did(&claim.author);
    let other_did = format!("{bare_author}-elsewhere");
    let accepted = match provenance {
        ProvenanceView::AppSigned => Some(claim_domain::Provenance::AppSigned {
            key_id: format!("{}#org.openlore.application", claim.author),
        }),
        ProvenanceView::AppSignedByAnotherDid => Some(claim_domain::Provenance::AppSigned {
            key_id: format!("{other_did}#org.openlore.application"),
        }),
        ProvenanceView::SelfAttestedFromAuthorPds => Some(claim_domain::Provenance::SelfAttested {
            repo_did: Did(claim.author.clone()),
        }),
        ProvenanceView::SelfAttestedFromElsewhere => Some(claim_domain::Provenance::SelfAttested {
            repo_did: Did(other_did),
        }),
        ProvenanceView::Failed => None,
    };
    let fields = claim_domain::identity_link::ClaimFields {
        author: &claim.author,
        subject: &claim.subject,
        predicate: &claim.predicate,
        object: &claim.object,
        evidence: &claim.evidence,
    };
    accepted
        .and_then(|provenance| claim_domain::identity_link::project(fields, &provenance))
        .map(|link| LinkView {
            did: link.did,
            login: link.login,
            id: link.user_id,
        })
}

/// The production wire form of a proven link: the self-attested
/// `org.openlore.claim` record JSON the `LinkDraft` encoder emits for the
/// review app's create-only write (ADR-084 §2). The app-signed CLI wire form
/// is covered at layer 3 (WS-GDL-1 decodes the real record at the PDS).
fn sut_encode_link(did: &str, login: &str, id: u64) -> serde_json::Value {
    let observation = claim_domain::identity_link::GithubObservation {
        login: login.to_string(),
        user_id: id,
        bio: Some(did.to_string()),
    };
    claim_domain::identity_link::self_attested_link_record(
        did,
        &observation,
        "2026-10-01T09:00:00Z",
    )
    .expect("a bio naming the DID proves the link")
}

/// DESIGN signature: `link_view(links, lineages, checks)`. The view type folds
/// each link's ADR-060 lineage into `ProjectedLinkView::lifecycle` (Active |
/// Retracted | Superseded, same-author markers only); the binding unfolds it
/// into the `lineages` argument when it lands (review M-3).
fn sut_link_view(
    links: &[ProjectedLinkView],
    checks: &[CheckInputView],
) -> BTreeMap<(String, u64), ShownView> {
    use claim_domain::identity_link::{
        link_view, CheckVerdict, IdentityLink, LatestCheck, LinkLifecycle, LinkStanding,
        ProofSource, ReaderLink,
    };
    let now = Utc.with_ymd_and_hms(2026, 10, 15, 12, 0, 0).unwrap();
    let verdict_of = |verdict: VerdictView| match verdict {
        VerdictView::Verified => CheckVerdict::Verified,
        VerdictView::DidMissing => CheckVerdict::DidMissing,
        VerdictView::DifferentDid => CheckVerdict::DifferentDid,
        VerdictView::NoBio => CheckVerdict::NoBio,
        VerdictView::AccountNotFound => CheckVerdict::AccountNotFound,
        VerdictView::LinkAbsent => CheckVerdict::LinkAbsent,
        VerdictView::LinkDifferentDid => CheckVerdict::LinkDifferentDid,
        VerdictView::HandleUnresolved => CheckVerdict::HandleUnresolved,
    };
    let source_of = |source: Option<ProofSourceView>| {
        source.map(|s| match s {
            ProofSourceView::Bio => ProofSource::Bio,
            ProofSourceView::SocialAccounts => ProofSource::SocialAccounts,
        })
    };
    let source_view_of = |source: Option<ProofSource>| {
        source.map(|s| match s {
            ProofSource::Bio => ProofSourceView::Bio,
            ProofSource::SocialAccounts => ProofSourceView::SocialAccounts,
        })
    };
    let view_of = |verdict: CheckVerdict| match verdict {
        CheckVerdict::Verified => VerdictView::Verified,
        CheckVerdict::DidMissing => VerdictView::DidMissing,
        CheckVerdict::DifferentDid => VerdictView::DifferentDid,
        CheckVerdict::NoBio => VerdictView::NoBio,
        CheckVerdict::AccountNotFound => VerdictView::AccountNotFound,
        CheckVerdict::LinkAbsent => VerdictView::LinkAbsent,
        CheckVerdict::LinkDifferentDid => VerdictView::LinkDifferentDid,
        CheckVerdict::HandleUnresolved => VerdictView::HandleUnresolved,
    };
    let reader_links: Vec<ReaderLink> = links
        .iter()
        .map(|link| ReaderLink {
            link: IdentityLink {
                did: link.did.clone(),
                login: link.login.clone(),
                user_id: link.id,
            },
            lifecycle: match link.lifecycle {
                LifecycleView::Active => LinkLifecycle::Active,
                LifecycleView::Retracted => LinkLifecycle::Retracted,
                LifecycleView::Superseded => LinkLifecycle::Superseded,
            },
        })
        .collect();
    let recorded: Vec<LatestCheck> = checks
        .iter()
        .map(|check| LatestCheck {
            subject_did: check.did.clone(),
            user_id: check.id,
            login_seen: format!("login{}", check.id),
            verdict: verdict_of(check.verdict),
            proof_source: source_of(check.source),
            checked_at: now + chrono::Duration::days(check.days_from_now),
        })
        .collect();
    link_view(&reader_links, &recorded, now)
        .into_iter()
        .map(|shown| {
            let view = match shown.standing {
                LinkStanding::Associated { proof_source, .. } => {
                    ShownView::Associated(source_view_of(proof_source))
                }
                LinkStanding::NotChecked => ShownView::NotChecked,
                LinkStanding::ProofGone { verdict, .. } => ShownView::ProofGone(view_of(verdict)),
                LinkStanding::Contested => ShownView::Contested,
            };
            ((shown.link.did, shown.link.user_id), view)
        })
        .collect()
}

fn sut_is_reserved_predicate(predicate: &str) -> bool {
    claim_domain::identity_link::is_reserved_predicate(predicate)
}

/// The scoring choke point (REAL today).
fn sut_score(claims: &[AttributedClaim]) -> scoring::WeightedView {
    let feed: Vec<ports::ScoringFeedRow> = claims
        .iter()
        .map(|claim| ports::ScoringFeedRow {
            claim: claim.clone(),
            reference_types: vec![],
        })
        .collect();
    scoring::score_attested(
        &feed,
        |_| {
            Some(claim_domain::authority::Authority::Attested(
                claim_domain::authority::AttestedTier::RepoListed,
            ))
        },
        &ScoringConfig::DEFAULT,
    )
}

// =============================================================================
// Oracles (from the ADR text)
// =============================================================================

fn is_token_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | ':' | '%' | '-')
}

fn is_did_shaped(token: &str) -> bool {
    let mut parts = token.splitn(3, ':');
    let (scheme, method, rest) = (
        parts.next(),
        parts.next().unwrap_or_default(),
        parts.next().unwrap_or_default(),
    );
    scheme == Some("did")
        && !method.is_empty()
        && method.chars().all(|c| c.is_ascii_lowercase())
        && !rest.is_empty()
}

/// ADR-076 §4: maximal runs of `[A-Za-z0-9._:%-]`, sentence punctuation
/// stripped from the end, DID-shaped, byte-equal to the DID.
fn oracle_bio_verdict(bio: Option<&str>, did: &str) -> VerdictView {
    let Some(bio) = bio.filter(|b| !b.trim().is_empty()) else {
        return VerdictView::NoBio;
    };
    let tokens: Vec<&str> = bio
        .split(|c: char| !is_token_char(c))
        .map(|t| t.trim_end_matches(|c: char| ".,;:!?)]}>".contains(c)))
        .filter(|t| is_did_shaped(t))
        .collect();
    if tokens.contains(&did) {
        VerdictView::Verified
    } else if tokens.is_empty() {
        VerdictView::DidMissing
    } else {
        VerdictView::DifferentDid
    }
}

/// ADR-085 §4.
fn oracle_check(link: &LinkedView, login_read: &ReadView, id_read: &ReadView) -> CheckView {
    // ADR-ADR-002, stated from the rule and independent of production: the
    // bio proves the DID or it does not, and with no Bluesky profile link
    // among the social accounts read on that check nothing else can name it,
    // so the refusal is `link_absent` — the three bio refusals are retired.
    let matched = |bio: &Option<String>, login: &str| {
        let verdict = match oracle_bio_verdict(bio.as_deref(), &link.did) {
            VerdictView::Verified => VerdictView::Verified,
            _ => VerdictView::LinkAbsent,
        };
        Some((verdict, login.to_string()))
    };
    // Review D1: an answer naming no account (number 0, invalid login) is
    // unreadable — it never decides a verdict, never stands in for "gone".
    let names_an_account = |id: u64, login: &str| id != 0 && is_valid_login(login);
    match login_read {
        ReadView::RateLimited | ReadView::Unavailable => CheckView { recorded: None },
        ReadView::Profile { id, login, .. } if !names_an_account(*id, login) => {
            CheckView { recorded: None }
        }
        ReadView::Profile { id, login, bio } if *id == link.id => CheckView {
            recorded: matched(bio, login),
        },
        ReadView::Profile { .. } | ReadView::NotFound => CheckView {
            recorded: match id_read {
                ReadView::Profile { id, login, .. } if !names_an_account(*id, login) => None,
                ReadView::Profile { login, bio, .. } => matched(bio, login),
                ReadView::NotFound => Some((VerdictView::AccountNotFound, link.last_login.clone())),
                ReadView::RateLimited | ReadView::Unavailable => None,
            },
        },
    }
}

/// The characters a GitHub login may use (ADR-085 §4, re-review N8).
const LOGIN_ALPHABET: &str = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789-";

/// ADR-085 §4 (re-review N8), stated from the ADR text and independent of
/// production: a valid login is 1-39 ASCII characters, each a letter, digit
/// or `-`, not starting with `-`. A trailing hyphen and consecutive hyphens
/// are accepted on purpose (older GitHub accounts have them).
fn is_valid_login(login: &str) -> bool {
    let count = login.chars().count();
    let from_alphabet = login.chars().all(|c| LOGIN_ALPHABET.contains(c));
    let first = login.chars().next();
    (1..=39).contains(&count) && from_alphabet && first != Some('-')
}

/// ADR-084 §3.
fn oracle_project(claim: &ClaimView, provenance: ProvenanceView) -> Option<LinkView> {
    let provenance_ok = matches!(
        provenance,
        ProvenanceView::AppSigned | ProvenanceView::SelfAttestedFromAuthorPds
    );
    let bare_author = claim.author.split('#').next().unwrap_or_default();
    let login = claim.object.strip_prefix("github:")?;
    let ids: Vec<u64> = claim
        .evidence
        .iter()
        .filter_map(|e| e.strip_prefix("https://api.github.com/user/"))
        .map(|digits| {
            if !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit()) {
                digits.parse::<u64>().ok()
            } else {
                None
            }
        })
        .collect::<Option<Vec<u64>>>()?;
    let profile_matches = claim.evidence.iter().any(|e| {
        e.strip_prefix("https://github.com/")
            .is_some_and(|l| l.eq_ignore_ascii_case(login))
    });
    (provenance_ok
        && claim.predicate == SAME_AS
        && bare_author == claim.subject
        && is_valid_login(login)
        && ids.len() == 1
        && ids[0] != 0
        && profile_matches)
        .then(|| LinkView {
            did: claim.subject.clone(),
            login: login.to_string(),
            id: ids[0],
        })
}

/// ADR-085 §5 "Future-dated checks are ignored" (amended 2026-10-15, DELIVER
/// Q-RM-3; DISTILL Q-GDL-D4).
fn oracle_link_view(
    links: &[ProjectedLinkView],
    checks: &[CheckInputView],
) -> BTreeMap<(String, u64), ShownView> {
    let active: BTreeSet<(String, u64)> = links
        .iter()
        .filter(|l| l.lifecycle == LifecycleView::Active)
        .map(|l| (l.did.clone(), l.id))
        .collect();
    let deciding = |key: &(String, u64)| {
        checks
            .iter()
            .enumerate()
            .filter(|(_, c)| c.did == key.0 && c.id == key.1 && c.days_from_now <= 0)
            .max_by_key(|(i, c)| (c.days_from_now, *i))
            .map(|(_, c)| (c.verdict, c.source))
    };
    let latest = |key: &(String, u64)| deciding(key).map(|(verdict, _)| verdict);
    let verified_per_id: BTreeMap<u64, usize> = active
        .iter()
        .filter(|k| latest(k) == Some(VerdictView::Verified))
        .fold(BTreeMap::new(), |mut m, (_, id)| {
            *m.entry(*id).or_insert(0) += 1;
            m
        });
    active
        .iter()
        .map(|key| {
            let shown = match latest(key) {
                None => ShownView::NotChecked,
                Some(VerdictView::Verified) if verified_per_id[&key.1] >= 2 => ShownView::Contested,
                Some(VerdictView::Verified) => {
                    ShownView::Associated(deciding(key).and_then(|(_, source)| source))
                }
                Some(other) => ShownView::ProofGone(other),
            };
            (key.clone(), shown)
        })
        .collect()
}

/// Decode the encoder's own wire record with the REAL claim-domain decoder and
/// re-hash it — no hand-built JSON: the bytes under test are the production
/// encoder's output.
fn wire_round_trip(body: &serde_json::Value) -> (ClaimView, String) {
    let record = claim_domain::decode_claim_record(body, "").expect("the link decodes");
    let unsigned = record.unsigned();
    let canonical = claim_domain::canonicalize(unsigned).expect("canonicalize");
    let cid = claim_domain::compute_cid(&canonical).0;
    assert_eq!(cid, record.cid().0, "decode and re-hash agree on the CID");
    let decoded = ClaimView {
        author: unsigned.author_did.0.clone(),
        subject: unsigned.subject.clone(),
        predicate: unsigned.predicate.clone(),
        object: unsigned.object.clone(),
        evidence: unsigned.evidence.clone(),
    };
    (decoded, cid)
}

// =============================================================================
// Generators
// =============================================================================

fn arb_did() -> impl Strategy<Value = String> {
    "did:plc:[a-z0-9]{6,12}"
}

/// A login GitHub serves: the whole valid space, including the 38-39
/// character edge, a trailing hyphen and consecutive hyphens.
fn arb_login() -> impl Strategy<Value = String> {
    prop_oneof![
        3 => "[A-Za-z0-9][A-Za-z0-9-]{0,20}",
        1 => "[A-Za-z0-9][A-Za-z0-9-]{37,38}",
        1 => "[A-Za-z0-9]{1,8}--[A-Za-z0-9-]{0,8}-",
    ]
}

/// Any username an answer may carry (re-review N8): 1-45 characters, about
/// half of them valid logins, the rest too long (40-45), starting with a
/// hyphen, or holding a character outside the login alphabet.
fn arb_any_login() -> impl Strategy<Value = String> {
    prop_oneof![
        5 => arb_login(),
        2 => "[A-Za-z0-9][A-Za-z0-9-]{39,44}",
        1 => "-[A-Za-z0-9-]{0,38}",
        1 => "[A-Za-z0-9]{0,10}[^A-Za-z0-9-][A-Za-z0-9-]{0,10}",
    ]
}

/// A bio assembled from words, other DIDs and near-misses of `did`.
fn arb_bio_for(did: String) -> impl Strategy<Value = Option<String>> {
    let piece = prop_oneof![
        "[A-Za-z]{1,8}",
        Just(did.clone()),
        Just(format!("{did}x")),
        Just(did.to_ascii_uppercase()),
        Just(format!("({did}).")),
        Just(format!("{did},")),
        arb_did(),
    ];
    let sep = prop_oneof![Just(" "), Just(", "), Just("\n"), Just(" / ")];
    prop_oneof![
        1 => Just(None),
        1 => Just(Some("   ".to_string())),
        8 => prop::collection::vec((piece, sep), 1..8).prop_map(|parts| {
            Some(parts.into_iter().map(|(p, s)| format!("{p}{s}")).collect())
        }),
    ]
}

fn arb_read(linked_id: u64) -> impl Strategy<Value = ReadView> {
    prop_oneof![
        (arb_any_login(), proptest::option::of("[ -~]{0,40}")).prop_map(move |(login, bio)| {
            ReadView::Profile {
                id: linked_id,
                login,
                bio,
            }
        }),
        (arb_any_login(), 1u64..1_000).prop_map(|(login, id)| ReadView::Profile {
            id: 10_000_000_000 + id,
            login,
            bio: None
        }),
        arb_account_naming_nobody(linked_id),
        Just(ReadView::NotFound),
        Just(ReadView::RateLimited),
        Just(ReadView::Unavailable),
    ]
}

/// A `200` answer that names no account (review D1): account number 0, or
/// the linked number with a username GitHub would never serve (blank, a
/// leading hyphen, a path).
fn arb_account_naming_nobody(linked_id: u64) -> impl Strategy<Value = ReadView> {
    let bad_login = prop_oneof![
        Just(String::new()),
        Just("-jeff".to_string()),
        Just("jeff/../admin".to_string()),
    ];
    prop_oneof![
        arb_any_login().prop_map(|login| ReadView::Profile {
            id: 0,
            login,
            bio: None
        }),
        bad_login.prop_map(move |login| ReadView::Profile {
            id: linked_id,
            login,
            bio: None
        }),
    ]
}

/// The id read never answers with another account (but may name none).
fn arb_id_read(linked_id: u64, did: String) -> impl Strategy<Value = ReadView> {
    prop_oneof![
        (arb_any_login(), arb_bio_for(did)).prop_map(move |(login, bio)| ReadView::Profile {
            id: linked_id,
            login,
            bio
        }),
        arb_account_naming_nobody(linked_id),
        Just(ReadView::NotFound),
        Just(ReadView::RateLimited),
        Just(ReadView::Unavailable),
    ]
}

/// One ADR-084 §3 mutation of a sound link (benign ones keep it a link).
#[derive(Debug, Clone)]
enum Mutation {
    None,
    AuthorAppFragment,
    ObjectLoginCaseChanged,
    SubjectIsAnotherDid(String),
    AuthorIsAnotherDid(String),
    PredicateIs(String),
    ObjectNotALogin,
    ProfileLoginDiffers,
    IdUriMissing,
    IdUriTwice,
    IdUriNotDigits,
    /// The id URI names account 0 (review D1).
    IdUriZero,
}

fn arb_mutation() -> impl Strategy<Value = Mutation> {
    prop_oneof![
        Just(Mutation::None),
        Just(Mutation::AuthorAppFragment),
        Just(Mutation::ObjectLoginCaseChanged),
        arb_did().prop_map(Mutation::SubjectIsAnotherDid),
        arb_did().prop_map(Mutation::AuthorIsAnotherDid),
        "[A-Za-z]{0,10}"
            .prop_filter("not sameAs", |p| p != SAME_AS)
            .prop_map(Mutation::PredicateIs),
        Just(Mutation::ObjectNotALogin),
        Just(Mutation::ProfileLoginDiffers),
        Just(Mutation::IdUriMissing),
        Just(Mutation::IdUriTwice),
        Just(Mutation::IdUriNotDigits),
        Just(Mutation::IdUriZero),
    ]
}

fn sound_link(did: &str, login: &str, id: u64) -> ClaimView {
    ClaimView {
        author: did.to_string(),
        subject: did.to_string(),
        predicate: SAME_AS.to_string(),
        object: format!("github:{login}"),
        evidence: vec![
            format!("https://github.com/{login}"),
            format!("https://api.github.com/user/{id}"),
        ],
    }
}

fn mutate(claim: ClaimView, m: &Mutation) -> ClaimView {
    match m {
        Mutation::None => claim,
        Mutation::AuthorAppFragment => ClaimView {
            author: format!("{}#org.openlore.application", claim.author),
            ..claim
        },
        Mutation::ObjectLoginCaseChanged => ClaimView {
            object: claim
                .object
                .to_ascii_uppercase()
                .replacen("GITHUB:", "github:", 1),
            ..claim
        },
        Mutation::SubjectIsAnotherDid(d) => ClaimView {
            subject: d.clone(),
            ..claim
        },
        Mutation::AuthorIsAnotherDid(d) => ClaimView {
            author: d.clone(),
            ..claim
        },
        Mutation::PredicateIs(p) => ClaimView {
            predicate: p.clone(),
            ..claim
        },
        Mutation::ObjectNotALogin => ClaimView {
            object: format!("{}/repo", claim.object),
            ..claim
        },
        Mutation::ProfileLoginDiffers => ClaimView {
            evidence: vec![
                "https://github.com/zz-someone-else".to_string(),
                claim.evidence[1].clone(),
            ],
            ..claim
        },
        Mutation::IdUriMissing => ClaimView {
            evidence: vec![claim.evidence[0].clone()],
            ..claim
        },
        Mutation::IdUriTwice => ClaimView {
            evidence: vec![
                claim.evidence[0].clone(),
                claim.evidence[1].clone(),
                "https://api.github.com/user/7".to_string(),
            ],
            ..claim
        },
        Mutation::IdUriNotDigits => ClaimView {
            evidence: vec![
                claim.evidence[0].clone(),
                "https://api.github.com/user/12ab".to_string(),
            ],
            ..claim
        },
        Mutation::IdUriZero => ClaimView {
            evidence: vec![
                claim.evidence[0].clone(),
                "https://api.github.com/user/0".to_string(),
            ],
            ..claim
        },
    }
}

fn arb_provenance() -> impl Strategy<Value = ProvenanceView> {
    prop_oneof![
        Just(ProvenanceView::AppSigned),
        Just(ProvenanceView::AppSignedByAnotherDid),
        Just(ProvenanceView::SelfAttestedFromAuthorPds),
        Just(ProvenanceView::SelfAttestedFromElsewhere),
        Just(ProvenanceView::Failed),
    ]
}

/// Random printable predicates practically never hit `sameAs`, so the exact
/// literal and its near-misses (case, surrounding space) are mixed in.
fn arb_predicate() -> impl Strategy<Value = String> {
    prop_oneof![
        2 => Just(SAME_AS.to_string()),
        2 => proptest::sample::select(SAME_AS_NEAR_MISSES).prop_map(str::to_string),
        3 => "[ -~]{0,12}",
    ]
}

/// Predicates that look like `sameAs` but are not it (ADR-084 §4: exact match).
const SAME_AS_NEAR_MISSES: &[&str] = &[
    "SameAs", "sameas", "SAMEAS", "sameAS", " sameAs", "sameAs ", "sameAs\t", "same As", "sameA",
    "sameAss",
];

/// A small universe of DIDs × ids so collisions (contest, duplicates) happen.
fn arb_reader_state() -> impl Strategy<Value = (Vec<ProjectedLinkView>, Vec<CheckInputView>)> {
    let did = prop_oneof![
        Just("did:plc:aa".to_string()),
        Just("did:plc:bb".to_string()),
        Just("did:plc:cc".to_string())
    ];
    let id = prop_oneof![Just(1u64), Just(2u64)];
    let lifecycle = prop_oneof![
        6 => Just(LifecycleView::Active),
        1 => Just(LifecycleView::Retracted),
        1 => Just(LifecycleView::Superseded),
    ];
    // ADR-ADR-002: a verified check records one of the two sources, or none
    // at all when the row predates the source column; a check that proved
    // nothing records no source.
    let decided = prop_oneof![
        2 => Just((VerdictView::Verified, Some(ProofSourceView::Bio))),
        2 => Just((VerdictView::Verified, Some(ProofSourceView::SocialAccounts))),
        2 => Just((VerdictView::Verified, None)),
        1 => Just((VerdictView::LinkAbsent, None)),
        1 => Just((VerdictView::LinkDifferentDid, None)),
        1 => Just((VerdictView::HandleUnresolved, None)),
        1 => Just((VerdictView::NoBio, None)),
        1 => Just((VerdictView::AccountNotFound, None)),
    ];
    let link =
        (did.clone(), id.clone(), lifecycle).prop_map(|(did, id, lifecycle)| ProjectedLinkView {
            did,
            id,
            login: format!("login{id}"),
            lifecycle,
        });
    let check =
        (did, id, decided, -40i64..=5).prop_map(|(did, id, (verdict, source), days_from_now)| {
            CheckInputView {
                did,
                id,
                verdict,
                source,
                days_from_now,
            }
        });
    (
        prop::collection::vec(link, 0..6),
        prop::collection::vec(check, 0..10),
    )
}

/// A scoring feed over a small universe (shape of `scoring_core.rs`).
fn arb_feed() -> impl Strategy<Value = Vec<AttributedClaim>> {
    let subject = prop_oneof![
        Just("github:deno"),
        Just("github:cargo"),
        Just("github:nixpkgs")
    ];
    let object = prop_oneof![Just("dependency-pinning"), Just("immutability")];
    let author = prop_oneof![
        Just("did:plc:tobias"),
        Just("did:plc:maria"),
        Just("did:plc:rachel")
    ];
    let one = (subject, object, author, 0.0_f64..=1.0).prop_map(|(s, o, a, c)| AttributedClaim {
        author_did: Did(a.to_string()),
        cid: Cid(format!("bafy-{s}-{o}-{a}")),
        subject: s.to_string(),
        predicate: "embodiesPhilosophy".to_string(),
        object: o.to_string(),
        confidence: c,
        composed_at: Utc.timestamp_opt(1_700_000_000, 0).unwrap(),
        relationship: AuthorRelationship::SubscribedPeer,
    });
    prop::collection::vec(one, 0..10)
}

/// `sameAs` rows: author's own DID as subject, `github:<login>` as object.
fn arb_same_as_rows() -> impl Strategy<Value = Vec<AttributedClaim>> {
    let author = prop_oneof![
        Just("did:plc:tobias"),
        Just("did:plc:maria"),
        Just("did:plc:rachel")
    ];
    let row = (author, arb_login()).prop_map(|(a, login)| AttributedClaim {
        author_did: Did(a.to_string()),
        cid: Cid(format!("bafy-link-{a}-{login}")),
        subject: a.to_string(),
        predicate: SAME_AS.to_string(),
        object: format!("github:{login}"),
        confidence: 1.0,
        composed_at: Utc.timestamp_opt(1_700_000_000, 0).unwrap(),
        relationship: AuthorRelationship::SubscribedPeer,
    });
    prop::collection::vec(row, 1..4)
}

// =============================================================================
// Properties
// =============================================================================

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    /// CORE-1 (@property @adr-076 @kpi-gdl-1 @contract-shape:pure-function)
    #[test]
    fn core1_the_bio_proves_a_did_only_by_its_exact_token(
        (did, bio) in arb_did().prop_flat_map(|d| (Just(d.clone()), arb_bio_for(d)))
    ) {
        prop_assert_eq!(sut_bio_verdict(bio.as_deref(), &did), oracle_bio_verdict(bio.as_deref(), &did));
    }

    /// CORE-2 (@property @adr-085-4 @uc-10 @contract-shape:pure-function)
    #[test]
    fn core2_a_check_decides_from_its_reads_and_records_nothing_when_github_fails(
        (link, login_read, id_read) in (arb_did(), arb_any_login(), 1u64..10_000_000)
            .prop_flat_map(|(did, last_login, id)| {
                let link = LinkedView { did: did.clone(), id, last_login };
                (Just(link), arb_read(id), arb_id_read(id, did))
            })
    ) {
        let decided = sut_check(&link, &login_read, &id_read);
        prop_assert_eq!(decided, oracle_check(&link, &login_read, &id_read));
    }

    /// CORE-3 (@property @adr-084-3 @m-2 @n-4 @kpi-gdl-1 @contract-shape:pure-function)
    #[test]
    fn core3_only_the_owners_well_formed_record_projects_as_a_link(
        did in arb_did(),
        login in arb_any_login(),
        id in 1u64..10_000_000_000,
        mutation in arb_mutation(),
        provenance in arb_provenance(),
    ) {
        let claim = mutate(sound_link(&did, &login, id), &mutation);
        prop_assert_eq!(sut_project(&claim, provenance), oracle_project(&claim, provenance));
    }

    /// CORE-4 (@property @adr-084-earned-trust @contract-shape:pure-function):
    /// the production encoder's wire record → REAL `decode_claim_record` →
    /// REAL canonicalize / compute_cid (deterministic) → project == the same
    /// DID, login and id.
    #[test]
    fn core4_an_encoded_link_projects_back_to_the_same_person_and_account(
        did in arb_did(),
        login in arb_login(),
        id in 1u64..10_000_000_000,
    ) {
        let (decoded, cid) = wire_round_trip(&sut_encode_link(&did, &login, id));
        let (_, cid_again) = wire_round_trip(&sut_encode_link(&did, &login, id));
        prop_assert_eq!(&cid, &cid_again, "the CID is deterministic");
        prop_assert_eq!(
            sut_project(&decoded, ProvenanceView::SelfAttestedFromAuthorPds),
            Some(LinkView { did, login, id })
        );
    }

    /// CORE-5 (@property @adr-085-5 @gdl-d14 @h-2 @kpi-gdl-1 @contract-shape:pure-function)
    #[test]
    fn core5_only_this_readers_sole_verified_check_associates_an_account(
        (links, checks) in arb_reader_state()
    ) {
        prop_assert_eq!(sut_link_view(&links, &checks), oracle_link_view(&links, &checks));
    }

    /// CORE-5b anti-griefing (metamorphic): adding another DID's link that is
    /// unchecked or disproved never changes any existing row.
    /// (@property @gdl-d14 @h-2 @contract-shape:unbounded-preservation)
    #[test]
    fn core5b_a_squatters_unproven_link_never_changes_anyone_elses_row(
        (links, checks) in arb_reader_state(),
        disproved in proptest::bool::ANY,
    ) {
        let before = sut_link_view(&links, &checks);
        let squatter = ProjectedLinkView {
            did: "did:plc:squatter".to_string(),
            id: 1,
            login: "login1".to_string(),
            lifecycle: LifecycleView::Active,
        };
        let mut more_links = links.clone();
        more_links.push(squatter);
        let mut more_checks = checks.clone();
        if disproved {
            more_checks.push(CheckInputView {
                did: "did:plc:squatter".to_string(),
                id: 1,
                verdict: VerdictView::LinkDifferentDid,
                source: None,
                days_from_now: 0,
            });
        }
        let after = sut_link_view(&more_links, &more_checks);
        for (key, shown) in before {
            prop_assert_eq!(after.get(&key), Some(&shown), "row {:?} changed", key);
        }
    }

    /// L12 (@property @adr-adr-002 @contract-shape:unbounded-preservation)
    /// The proof source is DISPLAY ONLY and complete: erasing every recorded
    /// source leaves which DID is associated, which account reads contested,
    /// which rows show a gone proof and which were never checked exactly as
    /// they were — only the source field printed on an associated line
    /// changes. The permit side of the law is carried by the type: the
    /// person-authority input (`claim_domain::authority::LatestLinkCheck`)
    /// holds no source field at all, so no permit decision can read one.
    #[test]
    fn l12_erasing_every_recorded_proof_source_changes_no_standing(
        (links, checks) in arb_reader_state()
    ) {
        let erased: Vec<CheckInputView> = checks
            .iter()
            .cloned()
            .map(|check| CheckInputView { source: None, ..check })
            .collect();
        let shown = sut_link_view(&links, &checks);
        let shown_erased = sut_link_view(&links, &erased);
        prop_assert_eq!(
            shown.keys().collect::<Vec<_>>(),
            shown_erased.keys().collect::<Vec<_>>(),
            "the same links are shown"
        );
        for (key, standing) in &shown {
            let also = shown_erased.get(key).expect("the same row");
            prop_assert_eq!(
                forget_source(*standing),
                forget_source(*also),
                "row {:?} changed when the sources were erased",
                key
            );
            // The source itself is read back exactly as the deciding check
            // recorded it, and never invented for the erased world.
            if let ShownView::Associated(_) = standing {
                prop_assert_eq!(
                    *also,
                    ShownView::Associated(None),
                    "an erased world must show no source for {:?}",
                    key
                );
            }
        }
    }

    /// L12 (@property @adr-adr-002) Swapping the two sources changes nothing
    /// but the printed source.
    #[test]
    fn l12_swapping_the_proof_sources_changes_no_standing(
        (links, checks) in arb_reader_state()
    ) {
        let swapped: Vec<CheckInputView> = checks
            .iter()
            .cloned()
            .map(|check| CheckInputView {
                source: match check.source {
                    Some(ProofSourceView::Bio) => Some(ProofSourceView::SocialAccounts),
                    Some(ProofSourceView::SocialAccounts) => Some(ProofSourceView::Bio),
                    None => None,
                },
                ..check
            })
            .collect();
        let shown = sut_link_view(&links, &checks);
        let shown_swapped = sut_link_view(&links, &swapped);
        for (key, standing) in &shown {
            let also = shown_swapped.get(key).expect("the same row");
            prop_assert_eq!(
                forget_source(*standing),
                forget_source(*also),
                "row {:?} changed when the sources were swapped",
                key
            );
        }
    }

    /// CORE-6 (@property @adr-085-6 @gdl-d8 @kpi-gdl-2 @contract-shape:unbounded-preservation)
    #[test]
    fn core6_identity_links_never_change_a_weighted_view(
        feed in arb_feed(),
        links in arb_same_as_rows(),
    ) {
        let expected = sut_score(&feed);
        let appended: Vec<AttributedClaim> = feed.iter().chain(links.iter()).cloned().collect();
        let prepended: Vec<AttributedClaim> = links.iter().chain(feed.iter()).cloned().collect();
        prop_assert_eq!(&sut_score(&appended), &expected);
        prop_assert_eq!(&sut_score(&prepended), &expected);
    }

    /// CORE-7 (@property @adr-084-4 @n-1 @kpi-gdl-1 @contract-shape:pure-function)
    #[test]
    fn core7_only_the_exact_same_as_predicate_is_reserved(predicate in arb_predicate()) {
        prop_assert_eq!(sut_is_reserved_predicate(&predicate), predicate == SAME_AS);
    }
}

// =============================================================================
// Example-pinned catalogue (closed-world rows beside the generators)
// =============================================================================

/// CORE-7x: only the exact `sameAs` literal is reserved; every case or
/// spacing variant of it is an ordinary predicate.
/// (@adr-084-4 @n-1 @contract-shape:pure-function)
#[test]
fn core7x_only_exact_same_as_is_reserved_not_its_look_alikes() {
    assert!(sut_is_reserved_predicate(SAME_AS), "`sameAs` is reserved");
    for near_miss in SAME_AS_NEAR_MISSES {
        assert!(
            !sut_is_reserved_predicate(near_miss),
            "{near_miss:?} is not the reserved predicate"
        );
    }
}

/// CORE-3x: a stored `sameAs` claim whose id evidence names account 0 is no
/// link, under every provenance — no GitHub account has that number
/// (review D1). (@adr-084-3 @d1 @contract-shape:pure-function)
#[test]
fn core3x_a_link_naming_account_zero_is_no_link() {
    let did = "did:plc:test-jeff";
    for zero in ["0", "00"] {
        let claim = ClaimView {
            evidence: vec![
                "https://github.com/jeffbailey".to_string(),
                format!("https://api.github.com/user/{zero}"),
            ],
            ..sound_link(did, "jeffbailey", 1_234_567)
        };
        for provenance in [
            ProvenanceView::AppSigned,
            ProvenanceView::SelfAttestedFromAuthorPds,
        ] {
            assert_eq!(oracle_project(&claim, provenance), None, "oracle {zero:?}");
            assert_eq!(
                sut_project(&claim, provenance),
                None,
                "user/{zero} under {provenance:?}"
            );
        }
    }
}

/// CORE-2x: a check whose answer names no account records nothing — on the
/// login read or, after the login is gone, on the account-number read; never
/// "the account no longer exists" (review D1).
/// (@adr-085-4 @d1 @contract-shape:pure-function)
#[test]
fn core2x_an_answer_naming_no_account_records_nothing() {
    let link = LinkedView {
        did: "did:plc:test-jeff".to_string(),
        id: 1_234_567,
        last_login: "jeffbailey".to_string(),
    };
    let sound_id_read = ReadView::Profile {
        id: link.id,
        login: "jeff-b".to_string(),
        bio: Some(link.did.clone()),
    };
    let naming_nobody = |id: u64, login: &str| ReadView::Profile {
        id,
        login: login.to_string(),
        bio: Some(link.did.clone()),
    };
    let rows = [
        (
            "login read: account 0",
            naming_nobody(0, "jeffbailey"),
            sound_id_read.clone(),
        ),
        (
            "login read: blank login",
            naming_nobody(link.id, ""),
            sound_id_read.clone(),
        ),
        (
            "login read: path login",
            naming_nobody(link.id, "jeff/../admin"),
            sound_id_read.clone(),
        ),
        (
            "id read: account 0",
            ReadView::NotFound,
            naming_nobody(0, "jeff-b"),
        ),
        (
            "id read: blank login",
            ReadView::NotFound,
            naming_nobody(link.id, ""),
        ),
    ];
    for (row, login_read, id_read) in rows {
        let expected = CheckView { recorded: None };
        assert_eq!(
            oracle_check(&link, &login_read, &id_read),
            expected,
            "oracle {row}"
        );
        assert_eq!(sut_check(&link, &login_read, &id_read), expected, "{row}");
    }
}

/// CORE-1x: the ADR-085 GitHub lie catalogue, by name.
/// (@adr-085-earned-trust @contract-shape:pure-function)
#[test]
fn core1x_the_bio_lie_catalogue() {
    let did = "did:plc:test-jeff";
    let rows: [(Option<&str>, VerdictView); 9] = [
        (None, VerdictView::NoBio),
        (Some(" \n "), VerdictView::NoBio),
        (Some("I like Rust."), VerdictView::DidMissing),
        (Some("did:plc:test-jeffrey"), VerdictView::DifferentDid),
        (Some("DID:PLC:TEST-JEFF"), VerdictView::DidMissing),
        (Some("did:plc:TEST-JEFF"), VerdictView::DifferentDid),
        (Some("(did:plc:test-jeff)."), VerdictView::Verified),
        (
            Some("did:plc:other did:plc:test-jeff"),
            VerdictView::Verified,
        ),
        (Some("did:plc:test-jeff/x"), VerdictView::Verified),
    ];
    for (bio, expected) in rows {
        assert_eq!(oracle_bio_verdict(bio, did), expected, "oracle row {bio:?}");
        assert_eq!(sut_bio_verdict(bio, did), expected, "{bio:?}");
    }
}

/// CORE-6x: the worked example — one feed, one link; the link's pairing never
/// appears and every other pairing is untouched.
/// (@adr-085-6 @kpi-gdl-2 @contract-shape:unbounded-preservation)
#[test]
fn core6x_a_link_beside_a_claim_adds_no_pairing() {
    let at = Utc.timestamp_opt(1_700_000_000, 0).unwrap();
    let claim = AttributedClaim {
        author_did: Did("did:plc:rachel".to_string()),
        cid: Cid("bafy-claim".to_string()),
        subject: "github:rust-lang/regex".to_string(),
        predicate: "embodiesPhilosophy".to_string(),
        object: "memory-safety".to_string(),
        confidence: 0.6,
        composed_at: at,
        relationship: AuthorRelationship::SubscribedPeer,
    };
    let link = AttributedClaim {
        cid: Cid("bafy-link".to_string()),
        subject: "did:plc:rachel".to_string(),
        predicate: SAME_AS.to_string(),
        object: "github:rachelk".to_string(),
        confidence: 1.0,
        ..claim.clone()
    };
    let view = sut_score(&[claim.clone(), link]);
    assert_eq!(view, sut_score(&[claim]));
    assert!(view.ranked.iter().all(|p| p.subject != "did:plc:rachel"));
}

/// A standing with its printed source dropped: what every authority and
/// contest decision may read (L12).
fn forget_source(standing: ShownView) -> ShownView {
    match standing {
        ShownView::Associated(_) => ShownView::Associated(None),
        other => other,
    }
}

/// L12 must-include worlds (@adr-adr-002): the three cases the law names, as
/// explicit cases beside the generated ones.
#[test]
fn l12_the_named_source_worlds_read_as_the_law_says() {
    let link = |did: &str, id: u64| ProjectedLinkView {
        did: did.to_string(),
        id,
        login: format!("login{id}"),
        lifecycle: LifecycleView::Active,
    };
    let check = |did: &str, id: u64, source: Option<ProofSourceView>| CheckInputView {
        did: did.to_string(),
        id,
        verdict: VerdictView::Verified,
        source,
        days_from_now: -1,
    };

    // A row written before the source was recorded: associated, with no
    // source, never defaulting to the bio.
    let pre_v10 = sut_link_view(&[link("did:plc:aa", 1)], &[check("did:plc:aa", 1, None)]);
    assert_eq!(
        pre_v10.get(&("did:plc:aa".to_string(), 1)),
        Some(&ShownView::Associated(None)),
        "a verified row with no recorded source is associated and names none"
    );

    // Two DIDs verified for one account, one by each source: both contested,
    // whatever the sources say.
    let contested = sut_link_view(
        &[link("did:plc:aa", 1), link("did:plc:bb", 1)],
        &[
            check("did:plc:aa", 1, Some(ProofSourceView::Bio)),
            check("did:plc:bb", 1, Some(ProofSourceView::SocialAccounts)),
        ],
    );
    for did in ["did:plc:aa", "did:plc:bb"] {
        assert_eq!(
            contested.get(&(did.to_string(), 1)),
            Some(&ShownView::Contested),
            "two verified DIDs on one account contest it whatever proved them"
        );
    }

    // A third DID verified with no source at all joins the same contest.
    let contested_with_none = sut_link_view(
        &[
            link("did:plc:aa", 1),
            link("did:plc:bb", 1),
            link("did:plc:cc", 1),
        ],
        &[
            check("did:plc:aa", 1, Some(ProofSourceView::Bio)),
            check("did:plc:bb", 1, Some(ProofSourceView::SocialAccounts)),
            check("did:plc:cc", 1, None),
        ],
    );
    for did in ["did:plc:aa", "did:plc:bb", "did:plc:cc"] {
        assert_eq!(
            contested_with_none.get(&(did.to_string(), 1)),
            Some(&ShownView::Contested),
            "a source-less verified row contests exactly like the others"
        );
    }

    // The same world with the two sources swapped: identical standings apart
    // from the printed source.
    let one = sut_link_view(
        &[link("did:plc:aa", 1), link("did:plc:bb", 2)],
        &[
            check("did:plc:aa", 1, Some(ProofSourceView::Bio)),
            check("did:plc:bb", 2, Some(ProofSourceView::SocialAccounts)),
        ],
    );
    let swapped = sut_link_view(
        &[link("did:plc:aa", 1), link("did:plc:bb", 2)],
        &[
            check("did:plc:aa", 1, Some(ProofSourceView::SocialAccounts)),
            check("did:plc:bb", 2, Some(ProofSourceView::Bio)),
        ],
    );
    assert_eq!(
        one.iter()
            .map(|(k, v)| (k.clone(), forget_source(*v)))
            .collect::<BTreeMap<_, _>>(),
        swapped
            .iter()
            .map(|(k, v)| (k.clone(), forget_source(*v)))
            .collect::<BTreeMap<_, _>>(),
        "swapping the sources changes no standing"
    );
    assert_eq!(
        one.get(&("did:plc:aa".to_string(), 1)),
        Some(&ShownView::Associated(Some(ProofSourceView::Bio))),
        "each line names the source its own deciding check recorded"
    );
    assert_eq!(
        swapped.get(&("did:plc:aa".to_string(), 1)),
        Some(&ShownView::Associated(Some(
            ProofSourceView::SocialAccounts
        ))),
        "and names the other one once that check recorded the other"
    );
}
