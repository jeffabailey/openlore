//! `identity link github <login> --yes` — publicly link a GitHub account to
//! the user's DID (ADR-084 §2, ADR-085 §2/§7).
//!
//! The effect shell around the pure decisions in `claim_domain::identity_link`:
//! read the profile fresh (no cache), let `check_link` decide, record the one
//! check, and only for a proven link compose through `LinkDraft`, sign, keep
//! the claim locally and publish it through the single publish path. The
//! shared compose step (`claim add`'s `build_unsigned_claim`) is bypassed by
//! design: this verb never names the link predicate (Q-RM-4).

use std::io::Write;

use anyhow::{anyhow, bail, Result};
use chrono::{DateTime, Utc};
use claim_domain::authority::{exempt_permit, SigningPermit};
use claim_domain::identity_link::{
    check_link_with_social, is_already_linked, is_github_login, CheckVerdict, GithubObservation,
    LinkDraft, ProofCheck, ProvenLink, RecheckUnreadable, RefusalFindings,
};
use claim_domain::{bare_did, SignedClaim};
use ports::{GithubError, LinkCheck, StoredLinkLineage};

use crate::io::prompt_line;
use crate::render::{
    render_already_linked, render_github_unreadable, render_link_declined,
    render_link_kept_locally, render_link_preview, render_link_refused, render_not_a_github_login,
    render_resolution_unavailable,
};
use crate::verbs::claim_publish::{
    build_tokio_runtime, publish_signed_claim, render_publish_error, render_publish_success,
    PublishError,
};
use crate::verbs::identity_reads::{handle_resolver, observation_of, social_read_of};
use crate::verbs::sign_permitted::{reference_types, shape_of, sign_permitted};
use crate::wiring::Wiring;

/// Arguments of `identity link github <login>`.
#[derive(Debug, Clone)]
pub struct IdentityLinkArgs {
    pub login: String,
    /// `--yes`: confirm without the interactive preview.
    pub yes: bool,
}

/// The one check a confirmed, passing link records (ADR-085 §7), naming the
/// source that proved it on that very read (ADR-ADR-002).
fn passing_check(proven: &ProvenLink, checked_at: DateTime<Utc>) -> LinkCheck {
    LinkCheck {
        subject_did: proven.did().to_string(),
        github_user_id: proven.user_id(),
        login_seen: proven.login().to_string(),
        verdict: CheckVerdict::Verified,
        proof_source: Some(proven.source()),
        checked_at,
    }
}

/// Read the account fresh from GitHub (one `GET /users/<login>`). `None` when
/// GitHub says it does not exist; any other failure — an answer naming no
/// account included — fails closed. The error
/// rendering never carries the token (`GithubError` never holds it).
fn read_account(
    wiring: &Wiring,
    runtime: &tokio::runtime::Runtime,
    login: &str,
) -> Result<Option<GithubObservation>> {
    match runtime.block_on(wiring.github.read_account(login)) {
        Ok(profile) => Ok(Some(observation_of(profile))),
        Err(GithubError::NotFound { .. }) => Ok(None),
        Err(err) => bail!("{}", render_github_unreadable(login, &err.to_string())),
    }
}

/// The proven link of a fresh read of BOTH public sources, or the refusal
/// naming what was found. The bio decides first because it arrives free in
/// the account body; the social accounts are read only when it does not
/// prove the link, and a handle is resolved only when no DID-form link
/// already names the DID. Any source that could not be read decides nothing
/// and records nothing (fail closed).
fn prove(wiring: &Wiring, login: &str) -> Result<ProvenLink> {
    let author = wiring.identity.author_did().clone();
    let did = bare_did(&author.0).to_string();
    let runtime = build_tokio_runtime();
    let Some(observation) = read_account(wiring, &runtime, login)? else {
        bail!(
            "{}",
            render_link_refused(
                &did,
                login,
                CheckVerdict::AccountNotFound,
                // No profile was read at all: there was no bio and no link
                // to find anything in.
                &RefusalFindings::default()
            )
        );
    };
    let social = social_read_of(wiring.github.as_ref(), &runtime, &did, &observation);
    let resolve = handle_resolver(wiring.identity_lookup.as_ref(), &runtime);
    match check_link_with_social(&author, &observation, social, resolve) {
        Ok(ProofCheck::Verified(proven)) => Ok(proven),
        Ok(ProofCheck::Disproved {
            verdict, findings, ..
        }) => {
            bail!(
                "{}",
                render_link_refused(&did, login, verdict, &findings)
            )
        }
        Err(RecheckUnreadable::ResolutionUnavailable(detail)) => {
            bail!("{}", render_resolution_unavailable(&did, login, &detail))
        }
        Err(unreadable) => bail!(
            "{}",
            render_github_unreadable(login, &unreadable.to_string())
        ),
    }
}

/// D-a: refuse, before anything is signed or recorded, a link the local
/// store already holds as active.
fn refuse_if_already_linked(wiring: &Wiring, proven: &ProvenLink) -> Result<()> {
    let stored = StoredLinkLineage::read(
        wiring.link_candidates.as_ref(),
        wiring.link_lineage.as_ref(),
    )?;
    if is_already_linked(proven, &stored.active_links()) {
        bail!("{}", render_already_linked(proven.login()));
    }
    Ok(())
}

/// Sign the proven link and keep it in the local store; the permit it was
/// signed under publishes it.
fn sign_and_keep(wiring: &Wiring, draft: LinkDraft) -> Result<(SigningPermit, SignedClaim)> {
    let unsigned = draft.into_unsigned();
    // An identity link carries no weight, so it needs no authority over its
    // subject (ADR-086 §2): it is signed under an exempt permit.
    let reference_types = reference_types(&unsigned);
    let permit = exempt_permit(
        &wiring.identity.author_did().0,
        shape_of(&unsigned, &reference_types),
    )
    .ok_or_else(|| anyhow!("an identity link needs no signing authority"))?;
    let signed = sign_permitted(wiring.identity.as_ref(), &permit, unsigned)
        .map_err(|e| anyhow!("signing link: {e:#}"))?;
    wiring
        .storage
        .write_signed_claim(&signed)
        .map_err(|e| anyhow!("keeping the signed link locally: {e:#}"))?;
    Ok((permit, signed))
}

/// Show the exact record and ask; only an interactive `y` confirms (Q-GDL-D2).
fn confirmed_after_preview(draft: &LinkDraft) -> Result<bool> {
    let mut stdout = std::io::stdout().lock();
    stdout.write_all(render_link_preview(draft.claim()).as_bytes())?;
    let answer = prompt_line(
        &mut stdout,
        &mut std::io::stdin().lock(),
        "Publish this link? [y/N]: ",
    )?;
    writeln!(stdout)?;
    Ok(answer.as_deref().map(str::trim) == Some("y"))
}

/// Record the one passing check, then publish the signed link.
fn link(wiring: &Wiring, proven: &ProvenLink, draft: LinkDraft) -> Result<String> {
    let (permit, signed) = sign_and_keep(wiring, draft)?;
    wiring
        .identity_link_check_writes
        .record_check(&passing_check(proven, wiring.clock.now_utc()))?;
    let published = publish_signed_claim(wiring, &permit, &signed)
        .map_err(|err| anyhow!("{}", render_link_publish_failure(proven, &err)))?;
    Ok(render_publish_success(&published))
}

/// A failed publish keeps the signed link and its check (ADR-085 §7); an
/// unreachable repo host is said so, with the retry (Q-GDL-D1).
fn render_link_publish_failure(proven: &ProvenLink, err: &PublishError) -> String {
    match err {
        PublishError::PdsFailed { source, cid } => {
            render_link_kept_locally(proven.login(), &cid.0, &source.to_string())
        }
        PublishError::Other(_) => render_publish_error(err).trim_end().to_string(),
    }
}

/// Run `identity link github <login>`; returns the stdout to print. Nothing
/// is written unless the login is valid, a fresh read proves the link and
/// the link is confirmed (ADR-076, ADR-085 §4/§7).
pub fn run(wiring: &Wiring, args: &IdentityLinkArgs) -> Result<String> {
    if !is_github_login(&args.login) {
        bail!("{}", render_not_a_github_login(&args.login));
    }
    let proven = prove(wiring, &args.login)?;
    refuse_if_already_linked(wiring, &proven)?;
    let composed_at = wiring.clock.now_utc().to_rfc3339();
    let draft = LinkDraft::new(&proven, &composed_at);
    if !args.yes && !confirmed_after_preview(&draft)? {
        return Ok(render_link_declined());
    }
    link(wiring, &proven, draft)
}
