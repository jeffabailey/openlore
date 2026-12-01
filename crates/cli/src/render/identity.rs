//! `openlore identity list` — the reader's linked identities (ADR-085 §5).

use chrono::{DateTime, Utc};
use claim_domain::identity_link::{
    bluesky_profile_url, check_age_days, link_predicate, suggests_recheck, CheckVerdict,
    LinkStanding, LinkedIdentity, ListedLink, ProofSource, RefusalFindings, BLUESKY_LINK_LIMIT,
};
use claim_domain::UnsignedClaim;

/// The empty state of `identity list` (Q-GDL-D1, content-frozen wording).
pub const NO_LINKED_IDENTITIES: &str = "No linked identities";

/// Render `identity list` when no stored claim is a link candidate.
pub fn render_no_linked_identities() -> String {
    format!("{NO_LINKED_IDENTITIES}.\n")
}

/// How long ago a check ran, in whole days (`today`, `1 day ago`, `N days ago`).
fn check_age(checked_at: DateTime<Utc>, now: DateTime<Utc>) -> String {
    match check_age_days(checked_at, now) {
        0 => "today".to_string(),
        1 => "1 day ago".to_string(),
        days => format!("{days} days ago"),
    }
}

/// How a line names the source that proved a link, when the deciding check
/// recorded one. A pre-v10 row recorded none, so its line carries no phrase.
fn source_phrase(proof_source: Option<ProofSource>) -> String {
    proof_source
        .map(|source| format!("; {}", source.plainly()))
        .unwrap_or_default()
}

/// One linked identity, as one line. A verified line carries every fact a
/// reader needs to repeat the proof itself from public data (E14): the DID,
/// the account by login AND by its numeric GitHub id (so a rename cannot
/// mislead), and which source proved it.
fn render_linked_identity(identity: &LinkedIdentity, now: DateTime<Utc>) -> String {
    let did = &identity.link.did;
    let account = format!("github:{}", identity.link.login);
    match &identity.standing {
        LinkStanding::Associated {
            checked_at,
            proof_source,
        } => {
            format!(
                "{did} is {account} (account {}) — verified {}{}",
                identity.link.user_id,
                check_age(*checked_at, now),
                source_phrase(*proof_source)
            )
        }
        LinkStanding::NotChecked => format!("{did} claims {account} — not checked"),
        LinkStanding::ProofGone {
            verdict,
            checked_at,
        } => format!(
            "{did} claims {account} — proof gone ({}), checked {}",
            verdict.token(),
            check_age(*checked_at, now)
        ),
        LinkStanding::Contested => format!("{account} is contested — {did} claims it"),
    }
}

/// The re-check hint a line carries, if any (U-8).
fn render_recheck_hint(identity: &LinkedIdentity, now: DateTime<Utc>) -> &'static str {
    if suggests_recheck(&identity.standing, now) {
        "; re-check with `openlore identity verify`"
    } else {
        ""
    }
}

/// The record IDs a line names: `record <id>` or `records <id>, <id>`.
fn render_record_ids(record_ids: &[String]) -> String {
    match record_ids {
        [] => String::new(),
        [only] => format!(" (record {only})"),
        many => format!(" (records {})", many.join(", ")),
    }
}

/// Render `identity list`: one line per linked identity, naming its records.
pub fn render_linked_identities(listed: &[ListedLink], now: DateTime<Utc>) -> String {
    listed
        .iter()
        .map(|link| {
            format!(
                "{}{}{}\n",
                render_linked_identity(&link.identity, now),
                render_recheck_hint(&link.identity, now),
                render_record_ids(&link.record_ids)
            )
        })
        .collect()
}

/// The ONE phrase a line says about what a recorded check means, or none.
/// Exactly one, never two: a PASSING check means the source that named the
/// DID, which the verdict token alone cannot say, so it is read from the
/// recorded source — and a pre-v10 row recorded none, so such a line says
/// no phrase at all rather than guessing one. Every refusal names what was
/// found, in the pure core's own words ([`CheckVerdict::plainly`]), which
/// the viewer page reads too.
fn check_plainly(verdict: CheckVerdict, proof_source: Option<ProofSource>) -> Option<&'static str> {
    match verdict {
        CheckVerdict::Verified => proof_source.map(ProofSource::plainly),
        refused => Some(refused.plainly()),
    }
}

/// What to do about a refusal, naming the field to edit and, where a
/// resolution is what went wrong, the DID form of the link, which needs no
/// resolver. `did` is the DID the link asserts.
/// How many of a profile's Bluesky links a check reads, said once: every
/// remediation that asks for a link in the social accounts must say it, or
/// an owner with five of them cannot act on the refusal.
fn links_read_clause() -> String {
    format!("only the first {BLUESKY_LINK_LIMIT} Bluesky links there are read")
}

/// The bio offer, said once: the fallback still passes, so a refusal that
/// named only the social-accounts route would hide a way out the check
/// itself would accept (E11).
const BIO_FALLBACK_CLAUSE: &str = "or put your DID in the bio while that fallback stands";

fn remediation_for(verdict: CheckVerdict, did: &str) -> String {
    match verdict {
        // BOTH ways to pass are offered on every refusal, because both still
        // prove the link: the social-accounts link first, since that is the
        // proof going forward, and the bio as the fallback it now is - and
        // both say how many links are read, since both ask for one.
        CheckVerdict::LinkAbsent => format!(
            "; put your Bluesky profile link in the social accounts of your GitHub \
             profile ({}), {BIO_FALLBACK_CLAUSE}",
            links_read_clause()
        ),
        CheckVerdict::LinkDifferentDid | CheckVerdict::HandleUnresolved => format!(
            "; the Bluesky link in your social accounts must name this DID ({}), and \
             the DID form needs no resolver at all: {} - {BIO_FALLBACK_CLAUSE}",
            links_read_clause(),
            bluesky_profile_url(did)
        ),
        _ => String::new(),
    }
}

/// `identity link` refused: the fresh reads did not prove the link.
pub fn render_link_refused(
    did: &str,
    login: &str,
    verdict: CheckVerdict,
    findings: &RefusalFindings,
) -> String {
    // A refusal recorded no source, and every refusal verdict says what was
    // found, so this is always one phrase — followed by what EACH place the
    // check looked in said (E11), which the verdict alone cannot say.
    let found = check_plainly(verdict, None)
        .map(|phrase| format!(": {phrase}{}", findings.plainly()))
        .unwrap_or_default();
    format!(
        "github:{login} is not linked ({}){found}{}; nothing published, nothing recorded",
        verdict.token(),
        remediation_for(verdict, did)
    )
}

/// `identity link` or `identity verify` failed closed: the public Bluesky
/// handle resolution could not be reached while a handle still had to be
/// resolved, so nothing was decided and nothing was recorded. The DID form
/// of the link needs no resolver, so it is offered here.
pub fn render_resolution_unavailable(did: &str, login: &str, reason: &str) -> String {
    format!(
        "Bluesky handle resolution could not be reached for github:{login} ({reason}); \
         nothing recorded, your link is unchanged. The DID form of your profile link \
         needs no resolver: {}",
        bluesky_profile_url(did)
    )
}

/// `identity link` refused before GitHub was asked: the login is malformed.
pub fn render_not_a_github_login(login: &str) -> String {
    format!("{login:?} is not a GitHub username; GitHub was not asked, nothing recorded")
}

/// `identity link` failed closed: GitHub could not be read. `reason` never
/// carries the token (ADR-085 §4).
pub fn render_github_unreadable(login: &str, reason: &str) -> String {
    format!(
        "GitHub could not be read for github:{login} ({reason}); not linked, nothing published, nothing recorded"
    )
}

/// The link preview: the exact public record a confirmation would publish
/// and what retracting it would do (ADR-085 §7).
pub fn render_link_preview(claim: &UnsignedClaim) -> String {
    format!(
        "Link preview (asserted by you, not as truth)\n  \
         record:   {} {} {}\n  \
         evidence: {}\n\
         This link is public: it is published to your repo for anyone to read.\n\
         Retracting it later withdraws it but does not erase it.\n",
        claim.subject,
        claim.predicate,
        claim.object,
        claim.evidence.join(", ")
    )
}

/// A generic composer refused the reserved link predicate (ADR-084 §4).
pub fn render_reserved_predicate_refused() -> String {
    format!(
        "`{}` is reserved for identity links; link a GitHub account with `openlore identity link`. Nothing signed, published or recorded",
        link_predicate()
    )
}

/// `identity link` declined at the confirmation.
pub fn render_link_declined() -> String {
    "Not linked; nothing published, nothing recorded.\n".to_string()
}

/// `identity link` refused: the account is already actively linked (D-a).
pub fn render_already_linked(login: &str) -> String {
    format!(
        "github:{login} is already linked to your DID; to re-check it run `openlore identity verify`. Nothing signed, published or recorded"
    )
}

/// `identity link` signed and verified the link but its repo host could not
/// be reached: the link and its check are kept locally (ADR-085 §7, Q-GDL-D1).
pub fn render_link_kept_locally(login: &str, cid: &str, reason: &str) -> String {
    format!(
        "github:{login} is linked and verified locally, but your repo host could not be reached ({reason}); \
         nothing published. The signed link is kept: retry with `openlore claim publish {cid}` once it is reachable"
    )
}

/// The empty state of `identity verify`.
pub const NO_IDENTITY_LINKS_TO_VERIFY: &str = "No identity links to verify";

/// Render `identity verify` when the store holds no active link.
pub fn render_no_identity_links_to_verify() -> String {
    format!("{NO_IDENTITY_LINKS_TO_VERIFY}; GitHub was not asked.\n")
}

/// One decided re-check, as one line, carrying the same E14 facts a listing
/// line does: the DID, the account by login AND numeric id, and which source
/// proved it. A failed proof says the link stays published: verify never
/// retracts (GDL-D5), and names what to do about it.
pub fn render_recheck(
    did: &str,
    login_seen: &str,
    user_id: u64,
    verdict: CheckVerdict,
    proof_source: Option<ProofSource>,
    findings: &RefusalFindings,
) -> String {
    let consequence = match verdict {
        CheckVerdict::Verified => String::new(),
        _ => format!(
            "; proof gone, the link stays published{}",
            remediation_for(verdict, did)
        ),
    };
    // ONE phrase: the source that proved it, or what was found in each
    // place looked (E11), or — on a pre-v10 row that recorded no source —
    // the verdict token alone.
    let meaning = check_plainly(verdict, proof_source)
        .map(|phrase| format!(" — {phrase}{}", findings.plainly()))
        .unwrap_or_default();
    format!(
        "github:{login_seen} ({did}, account {user_id}): {}{meaning}{consequence}\n",
        verdict.token()
    )
}

/// `identity forget` erased `forgotten` local proof checks of one DID; claims
/// are never changed (C-GDL-5).
pub fn render_forgot(did: &str, forgotten: u64) -> String {
    format!("Forgot {forgotten} proof check(s) of {did}; no claim changed.\n")
}

/// `identity verify` could not read GitHub for one link: nothing recorded
/// for it. `reason` never carries the token (ADR-085 §4).
pub fn render_recheck_unreadable(login: &str, reason: &str) -> String {
    format!("GitHub could not be read for github:{login} ({reason}); nothing recorded")
}
