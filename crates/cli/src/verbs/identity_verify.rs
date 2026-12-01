//! `identity verify` — re-check every active identity link on a fresh GitHub
//! read and append one local check per decided re-check (ADR-085 §4/§7).
//!
//! The verb holds only the check read/write handles, the stored-claim reads
//! the link lineage needs, and GitHub (ADR-085 §7 table) — never the whole
//! wiring, no signing, no publishing (C-GDL-6). It never retracts: a lost
//! proof is a new check, and the published link stays (GDL-D5). A GitHub
//! failure for a link records nothing for it (fail closed, ADR-085 §4).

use anyhow::Result;
use chrono::{DateTime, Utc};
use claim_domain::identity_link::{
    is_github_login, recheck_link, GithubObservation, GithubRead, IdentityLink, RecheckScope,
    RecheckUnreadable, RefusalFindings,
};
use ports::{
    GithubAccountProfile, GithubError, GithubPort, IdentityLinkCheckReadPort,
    IdentityLinkCheckWritePort, IdentityLookupPort, LinkCandidateReadPort, LinkCheck,
    LinkLineageReadPort,
};

use crate::render::{
    render_no_identity_links_to_verify, render_recheck, render_recheck_unreadable,
    render_resolution_unavailable,
};
use crate::verbs::identity_reads::{
    check_of, handle_resolver, links_in_scope, observation_of, signers_links_to_account,
    social_read_of,
};

/// The narrow handles `identity verify` holds.
pub struct IdentityVerifyHandles<'a> {
    pub checks: &'a dyn IdentityLinkCheckReadPort,
    pub check_writes: &'a dyn IdentityLinkCheckWritePort,
    pub claims: &'a dyn LinkCandidateReadPort,
    /// Read-only: the claims referencing a link (its lineage).
    pub lineage: &'a dyn LinkLineageReadPort,
    pub github: &'a dyn GithubPort,
    /// Read-only public handle resolution, for the Bluesky-link source.
    pub lookup: &'a dyn IdentityLookupPort,
}

/// What one `identity verify` run reports: the decided re-checks (stdout)
/// and the links GitHub could not be read for (stderr; exit 1).
#[derive(Debug, Default)]
pub struct VerifyReport {
    pub stdout: String,
    pub unreadable: Vec<String>,
}

/// One GitHub answer as the check consumes it: "no such account" is an
/// answer; any other failure is kept so the caller can report it.
fn answer_of(
    read: std::result::Result<GithubAccountProfile, GithubError>,
) -> GithubRead<GithubError> {
    match read {
        Ok(profile) => GithubRead::Profile(observation_of(profile)),
        Err(GithubError::NotFound { .. }) => GithubRead::NotFound,
        Err(err) => GithubRead::Unreadable(err),
    }
}

/// Why a stored login is never sent to GitHub.
const NOT_A_GITHUB_LOGIN: &str = "the stored login is not a GitHub login; it was not read";

/// Re-check one link: read, decide, append. A GitHub failure, an answer
/// naming no account, or a stored login that is no GitHub login (never
/// sent) records nothing.
fn recheck(
    handles: &IdentityVerifyHandles<'_>,
    runtime: &tokio::runtime::Runtime,
    link: &IdentityLink,
    login: &str,
    now: DateTime<Utc>,
    mut report: VerifyReport,
) -> Result<VerifyReport> {
    if !is_github_login(login) {
        report
            .unreadable
            .push(render_recheck_unreadable(login, NOT_A_GITHUB_LOGIN));
        return Ok(report);
    }
    match recheck_and_record(
        handles.github,
        handles.check_writes,
        handles.lookup,
        runtime,
        link,
        login,
        now,
    )? {
        Ok((check, findings)) => {
            report.stdout += &render_recheck(
                &check.subject_did,
                &check.login_seen,
                check.github_user_id,
                check.verdict,
                check.proof_source,
                &findings,
            );
        }
        // An unreachable handle resolution is not GitHub being unreadable and
        // not a verdict: the re-check ran, decided nothing and recorded
        // nothing, and the next step (the DID form, which needs no resolver)
        // is the user's. It is reported on the run's own channel and does not
        // make the run fail.
        Err(RecheckUnreadable::ResolutionUnavailable(detail)) => {
            report.stdout += &format!(
                "{}\n",
                render_resolution_unavailable(&link.did, login, &detail)
            );
        }
        Err(err) => report
            .unreadable
            .push(render_recheck_unreadable(login, &err.to_string())),
    }
    Ok(report)
}

/// Re-check one link on a fresh GitHub read (at most two: its login, then
/// its account number) and append the decided check — the read-decide-append
/// `identity verify` and the sign-time refresh of the signer's own link
/// ([`refresh_signers_own_link`], OOS-D7) and `authority verify` share. A
/// GitHub failure, or an answer naming no account, appends nothing: the
/// reason is returned instead. The recorded check is returned beside what
/// the check FOUND in each place it looked, which the row cannot carry (it
/// stores a verdict token) and the line must say (E11).
pub(crate) fn recheck_and_record(
    github: &dyn GithubPort,
    check_writes: &dyn IdentityLinkCheckWritePort,
    lookup: &dyn IdentityLookupPort,
    runtime: &tokio::runtime::Runtime,
    link: &IdentityLink,
    login: &str,
    now: DateTime<Utc>,
) -> Result<std::result::Result<(LinkCheck, RefusalFindings), RecheckUnreadable<GithubError>>> {
    let login_answer = answer_of(runtime.block_on(github.read_account(login)));
    let read_by_account_number =
        |user_id: u64| answer_of(runtime.block_on(github.read_person_by_id(user_id)));
    let read_social =
        |observed: &GithubObservation| social_read_of(github, runtime, &link.did, observed);
    let resolve = handle_resolver(lookup, runtime);
    match recheck_link(
        link,
        login,
        login_answer,
        read_by_account_number,
        read_social,
        resolve,
    ) {
        Ok(decided) => {
            let check = check_of(link, &decided, now);
            let findings = decided.findings();
            check_writes.record_check(&check)?;
            Ok(Ok((check, findings)))
        }
        Err(unreadable) => Ok(Err(unreadable)),
    }
}

/// Run `identity verify` as of `now`, re-checking the active links (own and
/// followed peers') within `scope`.
pub fn run(
    handles: &IdentityVerifyHandles<'_>,
    scope: &RecheckScope,
    now: DateTime<Utc>,
) -> Result<VerifyReport> {
    let links = links_in_scope(handles.checks, handles.claims, handles.lineage, scope, now)?;
    if links.is_empty() {
        return Ok(VerifyReport {
            stdout: render_no_identity_links_to_verify(),
            unreadable: Vec::new(),
        });
    }
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_io()
        .enable_time()
        .build()?;
    links
        .iter()
        .try_fold(VerifyReport::default(), |report, to_recheck| {
            recheck(
                handles,
                &runtime,
                &to_recheck.link,
                &to_recheck.login,
                now,
                report,
            )
        })
}

/// Refresh the signer's OWN link to the account `login` names, in the same
/// invocation that signs from an import (OOS-D7, ruling R3): one fresh read
/// per own link, the decided check appended (insert-only) for the gate to
/// use. Only `signer_did`'s links are re-checked — never another DID's link
/// to that account. When GitHub cannot answer (too busy, unreachable)
/// nothing is recorded, and the gate decides on the latest local check,
/// exactly as offline. No own link to the account: GitHub is not asked.
pub fn refresh_signers_own_link(
    handles: &IdentityVerifyHandles<'_>,
    signer_did: &str,
    login: &str,
    now: DateTime<Utc>,
) -> Result<()> {
    let active = links_in_scope(
        handles.checks,
        handles.claims,
        handles.lineage,
        &RecheckScope::Person(signer_did.to_string()),
        now,
    )?;
    let own = signers_links_to_account(signer_did, login, active);
    if own.is_empty() {
        return Ok(());
    }
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_io()
        .enable_time()
        .build()?;
    own.iter().try_for_each(|to_recheck| {
        // An unreadable answer records nothing: the latest local check decides.
        recheck_and_record(
            handles.github,
            handles.check_writes,
            handles.lookup,
            &runtime,
            &to_recheck.link,
            &to_recheck.login,
            now,
        )
        .map(|_decided_or_unreadable| ())
    })
}
