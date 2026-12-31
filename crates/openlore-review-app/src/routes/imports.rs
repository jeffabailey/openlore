//! "Add repo" (US-RRA-005): the owner names a public repo she doesn't own;
//! its suggestions stay private (BR-RRA-1). The shape, the verdict and the
//! import are `review_domain::repo_scope`'s decisions; this module only reads
//! GitHub (public reads, the repo's owner is never contacted) and writes the
//! store. A refusal names its cause and changes nothing. "Remove" deletes
//! an import and its pending suggestions at once (US-RRA-009, D-RRA-17).

use hyper::StatusCode;
use ports::claim_domain::authority::RepoRead;
use ports::{GithubError, RepoFacts, RepoName};
use review_domain::kpi::{import_refusal_event, import_removed_age_event, utc_day, KpiEvent};
use review_domain::public_repo::{shows_path, RepoVerdict};
use review_domain::repo_scope::{
    classify_import, import_shape, shown_import_name, ImportRefusal, ImportVerdict, SCAN_REPO_CAP,
};
use review_domain::views::{self, ImportRow, ReposNotice, IMPORT_REPO_FIELD};
use review_ports::{ImportRemoval, ImportedRepo, KpiTally, RepoSource, WebSession};

use crate::http::{App, PageRequest, Reply};
use crate::routes::repos::{
    import_ids, listed_accounts, listed_imports, owner_scope, pending_from, read_listings,
    repos_page, verified_logins, Listings,
};
use crate::routes::review::not_found;
use crate::routes::signin::{csrf_token_for, csrf_token_of, field, id_field, signed_in_post};
use crate::wiring::ScopeBusy;

/// `POST /repos/imports`: read the named repo publicly and list it under
/// "Repos you don't own", counted as `import.added`; or refuse it, counted
/// as `import.refused.<cause>`. GitHub is read first, once per request (the
/// repo and one listing per verified account, R3), then the scope is held
/// to classify against the store as it is now and write (R2).
pub(crate) async fn add_import(app: &App, request: &PageRequest) -> Reply {
    let (_, session) = match signed_in_post(app, request) {
        Ok(signed_in) => signed_in,
        Err(refused) => return refused,
    };
    let owner_did = session.owner_did.as_str();
    let typed = field(&request.form, IMPORT_REPO_FIELD).unwrap_or_default();
    let csrf_token = csrf_token_of(request);
    let shape = import_shape(&typed);
    let accounts = listed_accounts(app, owner_did);
    let verified = verified_logins(&accounts);
    let Some(listings) =
        read_listings(app, owner_did, &verified, usize::from(shape.is_some())).await
    else {
        let busy = Some(ReposNotice::GithubBusy);
        return repos_page(app, &session, &csrf_token, busy, &Listings::default()).await;
    };
    let answer = match shape {
        Some((owner, name)) => Some(app.github.read_repo(owner, name).await),
        None => None,
    };
    // ADR-016 D3, I-PUB-1: naming a repo to import uses the gate too, so
    // nothing the gate does not confirm is ever listed — and the page that
    // reports the refusal names only what she typed.
    let refused_by_gate = gate_refusal(app, &typed).await;
    let notice = match app.scope_locks.hold(owner_did).await {
        Err(ScopeBusy) => Some(ReposNotice::ScopeBusy),
        Ok(scope_guard) => {
            let settled = settle_import(
                app,
                owner_did,
                &typed,
                answer.as_ref(),
                refused_by_gate,
                &listings,
            );
            drop(scope_guard);
            settled
        }
    };
    repos_page(app, &session, &csrf_token, notice, &listings).await
}

/// Under the scope: the verdict on `typed` (GitHub's `answer`, `None` for a
/// name that is not `owner/name`) against the store as it is now, written
/// or counted as refused.
fn settle_import(
    app: &App,
    owner_did: &str,
    typed: &str,
    answer: Option<&Result<RepoFacts, GithubError>>,
    refused_by_gate: Option<ImportRefusal>,
    listings: &Listings,
) -> Option<ReposNotice> {
    let today = utc_day(crate::limiter::unix_now_secs());
    match import_verdict(app, owner_did, typed, answer, refused_by_gate, listings) {
        ImportVerdict::Admitted(import) => {
            let tally = KpiTally {
                day: &today,
                events: &[KpiEvent::ImportAdded.name()],
            };
            app.imports_write
                .add_import(owner_did, &import, tally)
                .ok()
                .map(|()| ReposNotice::ImportAdded {
                    repo: import.full_name,
                })
        }
        ImportVerdict::Refused(refusal) => {
            if let Some(event) = import_refusal_event(refusal) {
                let _ = app.kpi.count(&today, event.name());
            }
            Some(ReposNotice::ImportRefused {
                refusal,
                repo: shown_import_name(typed),
            })
        }
    }
}

/// The verdict on `typed`: a name that is not `owner/name` was refused
/// before anything was asked of GitHub.
fn import_verdict(
    app: &App,
    owner_did: &str,
    typed: &str,
    answer: Option<&Result<RepoFacts, GithubError>>,
    refused_by_gate: Option<ImportRefusal>,
    listings: &Listings,
) -> ImportVerdict {
    let Some(answer) = answer else {
        return ImportVerdict::Refused(ImportRefusal::Shape);
    };
    if let Some(refusal) = refused_by_gate {
        return ImportVerdict::Refused(refusal);
    }
    let listed: Vec<u64> = listed_accounts(app, owner_did)
        .iter()
        .map(|account| account.github_user_id)
        .collect();
    classify_import(
        typed,
        repo_read(answer),
        &listed,
        &owner_scope(app, owner_did, listings),
        &import_ids(app, owner_did),
        SCAN_REPO_CAP,
    )
}

/// Why the gate refuses the repo `typed` names, or `None` when GitHub
/// just called it public (ADR-016 D1, D3). A definite "not public" reads
/// as not found — a missing repo and a private one are one answer — and no
/// answer at all reads as unreachable, which asks her to try again.
async fn gate_refusal(app: &App, typed: &str) -> Option<ImportRefusal> {
    let shape = import_shape(typed);
    let Some(name) = shape
        .map(|(owner, repo)| format!("{owner}/{repo}"))
        .and_then(|path| RepoName::parse_path(&path))
    else {
        return Some(ImportRefusal::Shape);
    };
    let answer = app
        .public_repos
        .public(app.repo_gate.as_ref(), std::slice::from_ref(&name))
        .await;
    match answer.verdict(&name) {
        RepoVerdict::Public(_) => None,
        RepoVerdict::NotPublic => Some(ImportRefusal::NotFound),
        RepoVerdict::Unanswered => Some(ImportRefusal::Unreachable),
    }
}

/// GitHub's answer as the classification reads it: 404 (missing or
/// private) is one meaning, anything else unanswered is unfinished.
fn repo_read(answer: &Result<RepoFacts, GithubError>) -> RepoRead<'_> {
    match answer {
        Ok(facts) => RepoRead::Found(facts),
        Err(error) if error.is_gone() => RepoRead::Gone,
        Err(_) => RepoRead::Unfinished,
    }
}

/// The session owner's import the form names; another owner's, or none,
/// is not found (I-BRA-1).
fn named_import(app: &App, owner_did: &str, request: &PageRequest) -> Option<ImportedRepo> {
    let named = id_field(&request.form, IMPORT_REPO_FIELD)?;
    listed_imports(app, owner_did)
        .into_iter()
        .find(|import| import.repo_id == named)
}

/// `POST /repos/imports/remove`: the confirm naming how many pending
/// suggestions removing the import deletes. Nothing is deleted here.
pub(crate) async fn remove_import_confirm(app: &App, request: &PageRequest) -> Reply {
    let (cookie_value, session) = match signed_in_post(app, request) {
        Ok(signed_in) => signed_in,
        Err(refused) => return refused,
    };
    let Some(import) = named_import(app, &session.owner_did, request) else {
        return not_found();
    };
    let pending = pending_from(
        app,
        &session.owner_did,
        RepoSource::Imported(import.repo_id),
    );
    // ADR-016 D3, I-PUB-1: she may remove what she may not be shown, so the
    // confirm keeps the repo's id and drops its name.
    let answer =
        crate::routes::repos::gate_answer_for(app, std::slice::from_ref(&import.full_name)).await;
    let row = ImportRow::of(&import, shows_path(&answer, &import.full_name));
    Reply::page(
        StatusCode::OK,
        views::remove_import_confirm_page(&row, pending, &csrf_token_for(&cookie_value)),
    )
}

/// `POST /repos/imports/remove/confirm`: delete the import and its pending
/// suggestions at once (ADR-088 §8); its declined keys stay. Counted as
/// `import.removed` with the removal, and by how long it was held.
pub(crate) async fn remove_import(app: &App, request: &PageRequest) -> Reply {
    let (cookie_value, session) = match signed_in_post(app, request) {
        Ok(signed_in) => signed_in,
        Err(refused) => return refused,
    };
    let Ok(scope_guard) = app.scope_locks.hold(&session.owner_did).await else {
        return removal_page(app, &session, &cookie_value, Some(ReposNotice::ScopeBusy)).await;
    };
    let Some(import) = named_import(app, &session.owner_did, request) else {
        return not_found();
    };
    let today = utc_day(crate::limiter::unix_now_secs());
    let tally = KpiTally {
        day: &today,
        events: &[KpiEvent::ImportRemoved.name()],
    };
    let removal = app
        .scope_removal
        .remove_import(&session.owner_did, import.repo_id, tally);
    drop(scope_guard);
    let notice = match removal {
        Ok(ImportRemoval::Removed {
            full_name,
            deleted_pending,
            held_secs,
        }) => {
            let _ = app
                .kpi
                .count(&today, import_removed_age_event(held_secs).name());
            Some(ReposNotice::ImportRemoved {
                repo: Some(full_name),
                deleted_pending,
            })
        }
        _ => None,
    };
    removal_page(app, &session, &cookie_value, notice).await
}

/// The choose page after a removal, its listings read once (R3).
async fn removal_page(
    app: &App,
    session: &WebSession,
    cookie_value: &str,
    notice: Option<ReposNotice>,
) -> Reply {
    let accounts = listed_accounts(app, &session.owner_did);
    let listings = read_listings(app, &session.owner_did, &verified_logins(&accounts), 0)
        .await
        .unwrap_or_default();
    repos_page(
        app,
        session,
        &csrf_token_for(cookie_value),
        notice,
        &listings,
    )
    .await
}
