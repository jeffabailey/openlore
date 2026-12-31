//! The private queue and its per-suggestion actions (US-BRA-003/004/006).
//! Every read and write is scoped to the signed-in DID (I-BRA-1): a
//! suggestion named by anyone else's form is simply not found.

use hyper::StatusCode;
use std::collections::BTreeMap;

use ports::claim_domain::authority::{
    may_sign, owner_to_read, refusal_to_explain, OauthProof, OwnerProofRead, PermitBasis, RepoRead,
    SigningPermit, SigningRefusal,
};
use ports::claim_domain::identity_link::{GithubObservation, HandleResolution, SocialAccount};
use ports::{GithubAccountProfile, RepoFacts};
use review_domain::edits::{edit_claim, philosophy_choices};
use review_domain::kpi::ActedOrigin;
use review_domain::lifecycle::{owner_step, tally, LifecycleEvent, OwnerStep, Tally};
use review_domain::plans::{
    plan_expires_at, publish_edited_plan, publish_plan, rfc3339_utc, ClaimDraft, PlanError,
    PublishPlan,
};
use review_domain::public_repo::ClaimRepos;
use review_domain::public_repo::ShowsOnAPage;
use review_domain::repo_scope::{visible, Standing};
use review_domain::selection::{chosen_suggestions, SELECTION_FIELD};
use review_domain::views::{
    self, shown_skips, shown_suggestions, suggestion_repos, AccountChecked, EditView, QueueNotice,
    QueueView, ScanDetails,
};
use review_ports::{
    GithubLink, GithubLinkPort, ImportedReposRead, KpiTally, RepoSource, ReviewStateRead,
    Suggestion, SuggestionKey, SuggestionState, WebSession,
};

use crate::http::{App, PageRequest, Reply};
use crate::limiter::unix_now_secs;
use crate::routes::github::github_step_of;
use crate::routes::repos::page_reads_admitted;
use crate::routes::signin::{
    csrf_token_for, csrf_token_of, current_session, field, fields, signed_in_post, to_landing,
};
use crate::wiring::{emit, observe, Counted, LogEvent};

/// `GET /review`: the signed-in queue.
pub(crate) async fn review(app: &App, request: &PageRequest) -> Reply {
    match current_session(app, request) {
        Some((cookie_value, session)) => {
            queue_page(app, &cookie_value, &session, StatusCode::OK, None).await
        }
        None => to_landing(),
    }
}

/// The owner's queue page; each pending suggestion shows only while its
/// source is listed and verified (D-12, CORE-RRA-7: hidden, never deleted).
pub(crate) async fn queue_page(
    app: &App,
    cookie_value: &str,
    session: &WebSession,
    status: StatusCode,
    notice: Option<QueueNotice<'_>>,
) -> Reply {
    let OwnerQueue {
        link,
        pending,
        tally,
    } = owner_queue(
        app.links.as_ref(),
        app.review_read.as_ref(),
        app.imports_read.as_ref(),
        &session.owner_did,
    );
    let latest_scan = app.scans.latest_scan(&session.owner_did).ok().flatten();
    let skipped = app
        .scan_plans
        .latest_skipped(&session.owner_did)
        .unwrap_or_default();
    let accounts = app
        .links
        .github_accounts(&session.owner_did)
        .unwrap_or_default();
    let checks = app
        .scan_plans
        .latest_account_checks(&session.owner_did)
        .unwrap_or_default();
    let account_checks: Vec<AccountChecked<'_>> = checks
        .iter()
        .filter_map(|check| {
            login_of(&accounts, check.github_user_id).map(|login| AccountChecked {
                login,
                outcome: check.outcome,
            })
        })
        .collect();
    // ADR-016 D3, I-PUB-1: the gate applies to the owner's own queue. One
    // question for every repo this page could name — the suggestions and
    // the skipped-repo lines — and a row it does not confirm is left out
    // with one notice that names nothing.
    let repos: Vec<ClaimRepos> = pending
        .iter()
        .map(suggestion_repos)
        .chain(skipped.iter().map(views::skipped_repos))
        .chain(declined_repos(notice))
        .collect();
    let answer = app
        .public_repos
        .for_claims(app.repo_gate.as_ref(), &repos)
        .await;
    let notice = match declined_repos(notice) {
        Some(declined) if !declined.shows(&answer) => Some(QueueNotice::DeclinedHidden),
        _ => notice,
    };
    let (pending, pending_hidden) = shown_suggestions(&pending, &answer);
    // A repo the scan passed over is always said, nameless when the gate
    // did not confirm its name: it adds nothing to the hidden notice.
    let skipped = shown_skips(&skipped, &answer);
    let sources = sources_of(app.review_read.as_ref(), &session.owner_did, &accounts);
    let card_imported: Vec<SuggestionKey> = pending
        .iter()
        .filter(|suggestion| matches!(sources.get(&suggestion.key), Some(RepoSource::Imported(_))))
        .map(|suggestion| suggestion.key.clone())
        .collect();
    let imports_listed = app
        .imports_read
        .imports(&session.owner_did)
        .is_ok_and(|imports| !imports.is_empty());
    let card_accounts: Vec<(SuggestionKey, &str)> = pending
        .iter()
        .filter_map(|suggestion| {
            let source = sources.get(&suggestion.key)?;
            match source {
                RepoSource::Account(id) => login_of(&accounts, *id),
                RepoSource::Imported(_) => None,
            }
            .map(|login| (suggestion.key.clone(), login))
        })
        .collect();
    let csrf_token = csrf_token_for(cookie_value);
    Reply::page(
        status,
        views::review_page_of_scan(
            &QueueView {
                handle: &session.handle,
                csrf_token: &csrf_token,
                github: github_step_of(link.as_ref()),
                latest_scan,
                pending: &pending,
                tally,
                notice,
            },
            &ScanDetails {
                skipped: &skipped,
                account_checks: &account_checks,
                card_accounts: &card_accounts,
                card_imported: &card_imported,
                imports_listed,
                hidden: pending_hidden,
            },
        ),
    )
}

/// The repos a just-declined notice names: its Undo form carries the
/// suggestion's key.
fn declined_repos(notice: Option<QueueNotice<'_>>) -> Option<ClaimRepos> {
    match notice {
        Some(QueueNotice::Declined(key)) => {
            Some(ClaimRepos::of(&key.subject, &[key.object.as_str()]))
        }
        _ => None,
    }
}

/// The login the listed account `github_user_id` is shown under.
fn login_of(accounts: &[GithubLink], github_user_id: u64) -> Option<&str> {
    accounts
        .iter()
        .find(|account| account.github_user_id == github_user_id)
        .map(|account| account.github_login.as_str())
}

/// Where each of the owner's pending suggestions came from. One stored
/// without a source came from her first account (the one link a scan read
/// before several accounts).
fn sources_of(
    review_read: &dyn ReviewStateRead,
    owner_did: &str,
    accounts: &[GithubLink],
) -> BTreeMap<SuggestionKey, RepoSource> {
    let mut sources: BTreeMap<SuggestionKey, RepoSource> = review_read
        .pending_sources(owner_did)
        .unwrap_or_default()
        .into_iter()
        .collect();
    if let Some(first) = accounts.first() {
        for suggestion in review_read
            .pending_suggestions(owner_did)
            .unwrap_or_default()
        {
            sources
                .entry(suggestion.key)
                .or_insert(RepoSource::Account(first.github_user_id));
        }
    }
    sources
}

/// The owner's pending suggestions she sees now (CORE-RRA-7): those whose
/// source account is listed and verified, or whose imported repo is listed.
/// The rest are hidden, not deleted.
fn visible_pending(
    review_read: &dyn ReviewStateRead,
    owner_did: &str,
    accounts: &[GithubLink],
    imports: &[u64],
) -> Vec<Suggestion> {
    let pending = review_read
        .pending_suggestions(owner_did)
        .unwrap_or_default();
    let sources = sources_of(review_read, owner_did, accounts);
    let (kept, origins): (Vec<Suggestion>, Vec<RepoSource>) = pending
        .into_iter()
        .filter_map(|suggestion| {
            let source = *sources.get(&suggestion.key)?;
            Some((suggestion, source))
        })
        .unzip();
    let standings: Vec<(u64, Standing)> = accounts
        .iter()
        .map(|account| (account.github_user_id, Standing::of(account.verified)))
        .collect();
    kept.into_iter()
        .zip(visible(&origins, &standings, imports))
        .filter_map(|(suggestion, shown)| shown.then_some(suggestion))
        .collect()
}

/// What the owner's queue page lists: the GitHub link, the pending
/// suggestions (while that link is verified, or she lists imports) and
/// their tally.
pub(crate) struct OwnerQueue {
    pub(crate) link: Option<GithubLink>,
    pub(crate) pending: Vec<Suggestion>,
    pub(crate) tally: Tally,
}

/// The queue composition `queue_page` renders, read from the owner's links
/// and review state.
pub(crate) fn owner_queue(
    links: &dyn GithubLinkPort,
    review_read: &dyn ReviewStateRead,
    imports_read: &dyn ImportedReposRead,
    owner_did: &str,
) -> OwnerQueue {
    let accounts = links.github_accounts(owner_did).unwrap_or_default();
    let imports: Vec<u64> = imports_read
        .imports(owner_did)
        .unwrap_or_default()
        .iter()
        .map(|import| import.repo_id)
        .collect();
    let link = queue_link(&accounts).cloned();
    let shows_queue = link.as_ref().is_some_and(|link| link.verified) || !imports.is_empty();
    let pending = if shows_queue {
        visible_pending(review_read, owner_did, &accounts, &imports)
    } else {
        Vec::new()
    };
    let tally = tally(
        shows_queue
            .then(|| review_read.suggestion_states(owner_did).ok())
            .flatten()
            .unwrap_or_default()
            .into_iter()
            .map(|(_, state)| state),
    );
    OwnerQueue {
        link,
        pending,
        tally,
    }
}

/// `POST /review/approve`: the exact-record preview of one of the owner's
/// visible pending suggestions. Builds and keeps the publish plan (the
/// Plan-value: what is shown is what a confirm writes); writes nothing to
/// any repo.
pub(crate) async fn approve(app: &App, request: &PageRequest) -> Reply {
    let (session, suggestion) = match own_suggestion(app, request, "object") {
        Ok(found) => found,
        Err(refused) => return refused,
    };
    if !confirmed_public(app, &suggestion_repos(&suggestion)).await {
        return not_found();
    }
    let subject = suggestion.key.subject.clone();
    let mut checks = PublishChecks::new(app, &session.owner_did);
    match checks.permit(&subject).await {
        Ok(permit) => {
            let plan = publish_plan(&permit, &draft_of(suggestion), &composed_now());
            keep_and_preview(app, request, &session, plan)
        }
        Err(refusal) => checks.refused(&subject, refusal).await,
    }
}

/// `POST /review/approve-selected`: the batch preview of every ticked card
/// that names one of the owner's visible pending suggestions (at most
/// `MAX_SELECTED`). One plan is built and kept per suggestion, exactly as a
/// single Approve keeps one; nothing is written to any repo. A selection
/// naming nothing of the owner's goes back to the queue.
pub(crate) async fn approve_selected(app: &App, request: &PageRequest) -> Reply {
    let (_, session) = match signed_in_post(app, request) {
        Ok(signed_in) => signed_in,
        Err(refused) => return refused,
    };
    let pending = owner_pending(app, &session.owner_did);
    let values = fields(&request.form, SELECTION_FIELD);
    let composed_at = composed_now();
    let mut checks = PublishChecks::new(app, &session.owner_did);
    let mut kept: Vec<PublishPlan> = Vec::new();
    for suggestion in chosen_suggestions(pending, &values) {
        if !confirmed_public(app, &suggestion_repos(&suggestion)).await {
            continue;
        }
        let permit = match checks.permit(&suggestion.key.subject).await {
            Ok(permit) => permit,
            Err(refusal) => {
                checks.settle(&refusal).await;
                continue;
            }
        };
        let plan = publish_plan(&permit, &draft_of(suggestion), &composed_at).ok();
        kept.extend(plan.filter(|plan| keep_plan(app, &session, plan)));
    }
    if kept.is_empty() {
        return Reply::redirect("/review");
    }
    Reply::page(
        StatusCode::OK,
        views::batch_preview_page(&kept, &csrf_token_of(request)),
    )
}

/// Keep `plan` until its preview deadline; false if it could not be kept.
fn keep_plan(app: &App, session: &WebSession, plan: &PublishPlan) -> bool {
    app.plans
        .put_publish_plan(
            &session.owner_did,
            &plan.stored(),
            plan_expires_at(unix_now_secs()),
        )
        .is_ok()
}

/// `POST /review/edit`: the edit form of one of the owner's visible pending
/// suggestions, prefilled with the suggestion (US-BRA-005). Writes nothing.
pub(crate) async fn edit(app: &App, request: &PageRequest) -> Reply {
    let (_, suggestion) = match own_suggestion(app, request, "object") {
        Ok(found) => found,
        Err(refused) => return refused,
    };
    if !confirmed_public(app, &suggestion_repos(&suggestion)).await {
        return not_found();
    }
    let typed = views::confidence_text(suggestion.confidence_bp);
    edit_form(
        request,
        &suggestion,
        &suggestion.key.object,
        &typed,
        None,
        StatusCode::OK,
    )
}

/// What an edit that names a hidden repo reads.
const EDIT_NAMES_HIDDEN_REPO: &str =
    "Your edit names a repo that is not public, or that we could not check.";

/// `POST /review/edit/preview`: the exact-record preview of the owner's
/// edit. A refused confidence re-shows the form with guidance and no way to
/// publish; a valid edit becomes a new plan whose record is exactly the
/// edit (its CID is the record key). Writes nothing to any repo.
pub(crate) async fn preview_edit(app: &App, request: &PageRequest) -> Reply {
    let (session, suggestion) = match own_suggestion(app, request, "suggested_object") {
        Ok(found) => found,
        Err(refused) => return refused,
    };
    if !confirmed_public(app, &suggestion_repos(&suggestion)).await {
        return not_found();
    }
    let chosen = field(&request.form, "object");
    let typed = field(&request.form, "confidence").unwrap_or_default();
    // Both are printed back, and the object is published: neither may name a
    // repo GitHub did not just call public, nor may the page repeat it.
    let object = chosen.as_deref().unwrap_or_default();
    if !confirmed_public(app, &ClaimRepos::of("", &[object, &typed])).await {
        return edit_form(
            request,
            &suggestion,
            &suggestion.key.object,
            "",
            Some(EDIT_NAMES_HIDDEN_REPO),
            StatusCode::UNPROCESSABLE_ENTITY,
        );
    }
    match edit_claim(&suggestion.key.object, chosen.as_deref(), &typed) {
        Ok(edit) => {
            let subject = suggestion.key.subject.clone();
            let mut checks = PublishChecks::new(app, &session.owner_did);
            match checks.permit(&subject).await {
                Ok(permit) => {
                    let draft = draft_of(suggestion);
                    let plan = publish_edited_plan(&permit, &draft, &edit, &composed_now());
                    keep_and_preview(app, request, &session, plan)
                }
                Err(refusal) => checks.refused(&subject, refusal).await,
            }
        }
        Err(invalid) => {
            let chosen = chosen.unwrap_or_else(|| suggestion.key.object.clone());
            let guidance = invalid.to_string();
            edit_form(
                request,
                &suggestion,
                &chosen,
                &typed,
                Some(&guidance),
                StatusCode::UNPROCESSABLE_ENTITY,
            )
        }
    }
}

fn edit_form(
    request: &PageRequest,
    suggestion: &Suggestion,
    chosen: &str,
    typed_confidence: &str,
    guidance: Option<&str>,
    status: StatusCode,
) -> Reply {
    let choices = philosophy_choices(&suggestion.key.object);
    Reply::page(
        status,
        views::edit_page(&EditView {
            suggestion,
            csrf_token: &csrf_token_of(request),
            choices: &choices,
            chosen,
            typed_confidence,
            guidance,
        }),
    )
}

fn draft_of(suggestion: Suggestion) -> ClaimDraft {
    ClaimDraft {
        key: suggestion.key,
        evidence: suggestion.evidence,
        confidence_bp: suggestion.confidence_bp,
    }
}

fn composed_now() -> String {
    rfc3339_utc(unix_now_secs())
}

/// Keep a built plan until its deadline and show its exact-record preview;
/// a plan that cannot be built or kept is not found.
fn keep_and_preview(
    app: &App,
    request: &PageRequest,
    session: &WebSession,
    plan: Result<PublishPlan, PlanError>,
) -> Reply {
    let kept = plan.ok().filter(|plan| keep_plan(app, session, plan));
    match kept {
        Some(plan) => Reply::page(
            StatusCode::OK,
            views::approval_preview_page(&plan, &csrf_token_of(request)),
        ),
        None => not_found(),
    }
}

/// The last verdict stored when a publish found the DID in NEITHER public
/// source of the owner's account (ADR-ADR-002: the two-source proof records
/// `link_absent` where the bio alone used to record `did_missing`).
const PROOF_NO_LONGER_HOLDS_VERDICT: &str = "link_absent";

/// The fresh reads one request makes to mint signing permits (ADR-089 §4):
/// the repo as GitHub serves it now and its owner's bio now. Shared between
/// suggestions of the same repo or owner account within the request; never
/// kept across requests.
pub(crate) struct PublishChecks<'a> {
    app: &'a App,
    owner_did: &'a str,
    accounts: Vec<GithubLink>,
    listed: Vec<u64>,
    repos: BTreeMap<String, RepoAnswer>,
    /// The owner's proof sources per account, read once per request and
    /// shared across a batch of suggestions (ADR-089 §4).
    bios: BTreeMap<u64, ProofAnswer>,
}

#[derive(Clone)]
enum RepoAnswer {
    Found(RepoFacts),
    Gone,
    Unfinished,
}

impl RepoAnswer {
    fn as_read(&self) -> RepoRead<'_> {
        match self {
            Self::Found(facts) => RepoRead::Found(facts),
            Self::Gone => RepoRead::Gone,
            Self::Unfinished => RepoRead::Unfinished,
        }
    }
}

/// What reading the owner's two public proof sources found in THIS request.
#[derive(Clone)]
enum ProofAnswer {
    Proof {
        bio: Option<String>,
        social_accounts: Vec<SocialAccount>,
        /// The GitHub connection the store records for that account
        /// (ADR-002 §1), read with the owner's accounts at the start of
        /// this request: it costs no GitHub request.
        oauth: OauthProof,
        /// The answer the public resolver gave for each handle the pure
        /// plan named — read once per account in this request and shared
        /// across the whole batch (ADR-089 §4), so a 25-suggestion page
        /// resolves each handle once.
        resolutions: Vec<(String, HandleResolution)>,
    },
    Unfinished,
}

impl ProofAnswer {
    fn as_read(&self) -> OwnerProofRead<'_> {
        match self {
            Self::Proof {
                bio,
                social_accounts,
                resolutions,
                oauth,
            } => OwnerProofRead::Proof {
                bio: bio.as_deref(),
                social_accounts,
                resolutions,
                oauth: *oauth,
            },
            Self::Unfinished => OwnerProofRead::Unfinished,
        }
    }
}

/// Whether the owner may sign about one subject NOW: the same fresh reads
/// publish makes (ADR-089 §4, `may_sign`), within the page allowance —
/// and, apart, the audit of a decision as a publish check (KPI-RRA-4), which
/// only a publish makes (U-OOS-D34: a share preview decides, recording
/// nothing).
pub(crate) trait AuthorityNow {
    /// The decision for `subject`, recording nothing.
    async fn decide(&mut self, subject: &str) -> Result<SigningPermit, SigningRefusal>;
    /// Audit a decision as a publish check: passed, or refused and why.
    fn record(&self, checked: &Result<SigningPermit, SigningRefusal>);
}

impl AuthorityNow for PublishChecks<'_> {
    async fn decide(&mut self, subject: &str) -> Result<SigningPermit, SigningRefusal> {
        self.read_and_decide(subject).await
    }

    fn record(&self, checked: &Result<SigningPermit, SigningRefusal>) {
        emit(match checked {
            Ok(_) => LogEvent::PublishCheckPassed,
            Err(refusal) => LogEvent::PublishCheckRefused(refusal.clone()),
        });
    }
}

impl<'a> PublishChecks<'a> {
    pub(crate) fn new(app: &'a App, owner_did: &'a str) -> Self {
        let accounts = app.links.github_accounts(owner_did).unwrap_or_default();
        let listed = accounts
            .iter()
            .map(|account| account.github_user_id)
            .collect();
        Self {
            app,
            owner_did,
            accounts,
            listed,
            repos: BTreeMap::new(),
            bios: BTreeMap::new(),
        }
    }

    /// A permit for `subject` from this request's reads, or why not; each
    /// check is audited before anything can be written (KPI-RRA-4).
    pub(crate) async fn permit(&mut self, subject: &str) -> Result<SigningPermit, SigningRefusal> {
        let checked = self.read_and_decide(subject).await;
        self.record(&checked);
        checked
    }

    /// A permit for `subject` from this request's reads, or why not,
    /// recording nothing.
    async fn read_and_decide(&mut self, subject: &str) -> Result<SigningPermit, SigningRefusal> {
        let repo = self.repo(subject).await;
        let bio = match owner_to_read(&self.listed, repo.as_read()) {
            Some(owner_id) => self.bio(owner_id).await,
            None => ProofAnswer::Unfinished,
        };
        may_sign(
            self.owner_did,
            subject,
            &self.listed,
            repo.as_read(),
            bio.as_read(),
        )
        .map_err(|refusal| refusal_to_explain(refusal, &self.listed, repo.as_read()))
    }

    /// A publish landed under `permit`: its listed owner account's bio, read
    /// in this request, held the DID, so an account stored as unverified is
    /// verified again under the login GitHub serves now (ADR-089 §2: the
    /// fresh read is the verification).
    pub(crate) async fn proven(&self, permit: &SigningPermit) {
        // The review app mints only owner permits (`may_sign`).
        let PermitBasis::Owner(github_user_id) = permit.basis() else {
            return;
        };
        let stored_unverified = self
            .accounts
            .iter()
            .any(|account| account.github_user_id == github_user_id && !account.verified);
        if let (true, Some(RepoAnswer::Found(facts))) =
            (stored_unverified, self.repos.get(permit.subject()))
        {
            self.under_scope(|| {
                let _ = self.app.account_status.mark_account_verified(
                    self.owner_did,
                    github_user_id,
                    &facts.owner_login,
                );
            })
            .await;
        }
    }

    /// A refusal's consequences, nothing written: counted, and a listed
    /// account whose bio no longer holds the DID is marked unverified (an
    /// unfinished check changes no status).
    pub(crate) async fn settle(&self, refusal: &SigningRefusal) {
        observe(self.app, LogEvent::PublishRefused(refusal.clone()));
        if let SigningRefusal::ProofNoLongerHolds(github_user_id) = *refusal {
            self.under_scope(|| {
                let _ = self.app.account_status.mark_account_unverified(
                    self.owner_did,
                    github_user_id,
                    PROOF_NO_LONGER_HOLDS_VERDICT,
                );
            })
            .await;
        }
    }

    /// An account status write, made while the owner's scope is held so it
    /// never interleaves with an account removal (re-review N6); the GitHub
    /// reads came before. A scope still busy past its wait skips the write:
    /// the next publish or scan reads GitHub again.
    async fn under_scope(&self, write: impl FnOnce()) {
        if let Ok(scope_guard) = self.app.scope_locks.hold(self.owner_did).await {
            write();
            drop(scope_guard);
        }
    }

    /// A publish refused for want of a permit, settled, and explained with
    /// its next step; a repo gone (missing or private) is not found.
    pub(crate) async fn refused(&self, subject: &str, refusal: SigningRefusal) -> Reply {
        self.settle(&refusal).await;
        match refusal {
            SigningRefusal::NotOwnedByListedAccount | SigningRefusal::OrgOwned
                if self.imported(subject) =>
            {
                Reply::page(StatusCode::CONFLICT, views::not_yours_page(subject))
            }
            SigningRefusal::NotOwnedByListedAccount | SigningRefusal::OrgOwned => {
                Reply::page(StatusCode::CONFLICT, views::not_owned_page(subject))
            }
            SigningRefusal::Unfinished => Reply::page(
                StatusCode::SERVICE_UNAVAILABLE,
                views::github_unreachable_page(subject),
            ),
            SigningRefusal::ProofNoLongerHolds(github_user_id) => {
                match self.login_of(github_user_id) {
                    Some(login) => Reply::page(
                        StatusCode::CONFLICT,
                        views::proof_no_longer_holds_page(login),
                    ),
                    None => not_found(),
                }
            }
            SigningRefusal::RepoGone => not_found(),
            SigningRefusal::RepoRenamed { now } => Reply::page(
                StatusCode::CONFLICT,
                views::repo_renamed_page(subject, &now),
            ),
        }
    }

    fn login_of(&self, github_user_id: u64) -> Option<&str> {
        login_of(&self.accounts, github_user_id)
    }

    /// Did the owner's pending suggestions about `subject` come from a repo
    /// she imported?
    fn imported(&self, subject: &str) -> bool {
        sources_of(
            self.app.review_read.as_ref(),
            self.owner_did,
            &self.accounts,
        )
        .iter()
        .any(|(key, source)| key.subject == subject && matches!(source, RepoSource::Imported(_)))
    }

    /// One permit read admitted against the owner's page allowance and the
    /// app's (re-review N1): refused, nothing is asked and the check is
    /// unfinished, so nothing is written and a confirmed plan is put back.
    fn github_read_admitted(&self) -> bool {
        page_reads_admitted(self.app, self.owner_did, 1)
    }

    async fn repo(&mut self, subject: &str) -> RepoAnswer {
        if let Some(known) = self.repos.get(subject) {
            return known.clone();
        }
        let named = subject
            .strip_prefix("github:")
            .and_then(|repo| repo.split_once('/'));
        let answer = match named {
            None => RepoAnswer::Gone,
            Some(_) if !self.github_read_admitted() => RepoAnswer::Unfinished,
            Some((owner, name)) => match self.app.github.read_repo(owner, name).await {
                Ok(facts) => RepoAnswer::Found(facts),
                Err(error) if error.is_gone() => RepoAnswer::Gone,
                Err(_) => RepoAnswer::Unfinished,
            },
        };
        self.repos.insert(subject.to_string(), answer.clone());
        answer
    }

    async fn bio(&mut self, owner_id: u64) -> ProofAnswer {
        if let Some(known) = self.bios.get(&owner_id) {
            return known.clone();
        }
        let oauth = self.oauth_of(owner_id);
        // She proved this account at GitHub itself, so NOTHING in its
        // profile has to be read to decide: the connection is the proof
        // (ADR-002 §1), and the gate costs no GitHub request for it.
        if oauth.proves() {
            let answer = ProofAnswer::Proof {
                bio: None,
                social_accounts: Vec::new(),
                resolutions: Vec::new(),
                oauth,
            };
            self.bios.insert(owner_id, answer.clone());
            return answer;
        }
        if !self.github_read_admitted() {
            return ProofAnswer::Unfinished;
        }
        let answer = match self.app.github.read_person_by_id(owner_id).await {
            Ok(profile) => self.proof_sources_of(&profile, oauth).await,
            Err(_) => ProofAnswer::Unfinished,
        };
        self.bios.insert(owner_id, answer.clone());
        answer
    }

    /// The connection recorded for one of the owner's accounts, from the
    /// accounts this request already read.
    fn oauth_of(&self, github_user_id: u64) -> OauthProof {
        self.accounts
            .iter()
            .find(|account| account.github_user_id == github_user_id)
            .map(|account| account.oauth)
            .unwrap_or_default()
    }

    /// BOTH public sources of one owner account, from the body this request
    /// already read: the social accounts are asked for ONLY when that bio
    /// does not hold the signer's DID, so the gate costs one extra GitHub
    /// request at most and none at all when the bio proves it. A
    /// social-accounts read the request could not make decides nothing
    /// either way (`Unfinished`, fail closed).
    async fn proof_sources_of(
        &self,
        profile: &GithubAccountProfile,
        oauth: OauthProof,
    ) -> ProofAnswer {
        let bio = profile.bio.clone();
        let observed = GithubObservation {
            login: profile.login.clone(),
            user_id: profile.id,
            bio: bio.clone(),
        };
        // One owner of what this request reads and resolves
        // (`crate::proof_sources`): a source it could not read decides
        // nothing either way, so the gate finishes nothing.
        match crate::proof_sources::read_in_request(self.app, self.owner_did, &observed)
            .await
            .into_gate_input()
        {
            Some((social_accounts, resolutions)) => ProofAnswer::Proof {
                bio,
                social_accounts,
                resolutions,
                oauth,
            },
            None => ProofAnswer::Unfinished,
        }
    }
}

/// Is `key` one of the owner's own pending suggestions? Only that is read
/// from the store on the publish path: whether she may publish it is the
/// permit's call alone (ADR-089 §2), never a stored verified flag.
pub(crate) fn owner_has_pending(app: &App, owner_did: &str, key: &SuggestionKey) -> bool {
    app.review_read
        .suggestion_states(owner_did)
        .is_ok_and(|states| {
            states
                .iter()
                .any(|(k, state)| k == key && *state == SuggestionState::Pending)
        })
}

/// `POST /review/decline`: "Not me" — the suggestion leaves the queue,
/// declined, and is never offered again. Private app state only: this path
/// holds no repo-write capability (I-BRA-2), and declining twice is the
/// same as declining once.
pub(crate) async fn decline_suggestion(app: &App, request: &PageRequest) -> Reply {
    match with_own_step(app, request, LifecycleEvent::Decline) {
        Ok(step) => {
            queue_page(
                app,
                &step.cookie_value,
                &step.session,
                StatusCode::OK,
                Some(QueueNotice::Declined(&step.key)),
            )
            .await
        }
        Err(refused) => refused,
    }
}

/// `POST /review/undo`: a declined suggestion is pending again.
pub(crate) fn undo_decline(app: &App, request: &PageRequest) -> Reply {
    match with_own_step(app, request, LifecycleEvent::Undo) {
        Ok(_) => Reply::redirect("/review"),
        Err(refused) => refused,
    }
}

/// The owner's suggestion a taken step left behind: who took it, which
/// suggestion, and whether it moved (`false`: it already stood where the
/// event leaves it).
pub(crate) struct TakenStep {
    pub(crate) cookie_value: String,
    pub(crate) session: WebSession,
    pub(crate) key: SuggestionKey,
    #[allow(dead_code)]
    pub(crate) moved: bool,
}

/// Take the owner's `event` on the suggestion the form names, if it is the
/// signed-in owner's and their GitHub link is verified.
/// A decline that moves is logged and counted in the move's transaction.
/// A refused event, or anyone else's suggestion, is not found.
fn with_own_step(
    app: &App,
    request: &PageRequest,
    event: LifecycleEvent,
) -> Result<TakenStep, Reply> {
    let (cookie_value, session) = signed_in_post(app, request)?;
    let Some(key) = key_of(request, "object").filter(|_| queue_shown(app, &session.owner_did))
    else {
        return Err(not_found());
    };
    let current = app
        .review_read
        .suggestion_states(&session.owner_did)
        .ok()
        .and_then(|states| states.into_iter().find(|(k, _)| *k == key))
        .map(|(_, state)| state);
    let logged = (event == LifecycleEvent::Decline).then(|| LogEvent::SuggestionDeclined {
        origin: acted_origin(app.review_read.as_ref(), &session.owner_did, &key),
    });
    let counted = logged.as_ref().map(Counted::of);
    let tally = counted.as_ref().map_or(KpiTally::NONE, Counted::tally);
    let moved = match current.and_then(|state| owner_step(state, event)) {
        Some(OwnerStep::Move { from, to }) => app
            .review_write
            .change_state(&session.owner_did, &key, from, to, tally)
            .ok(),
        Some(OwnerStep::AlreadyDone) => Some(false),
        None => None,
    };
    if let (Some(true), Some(event)) = (moved, logged) {
        emit(event);
    }
    match moved {
        Some(moved) => Ok(TakenStep {
            cookie_value,
            session,
            key,
            moved,
        }),
        None => Err(not_found()),
    }
}

/// Where the owner's suggestion `key` came from, as KPI-RRA-1 counts an
/// action on it: an imported repo, or her accounts' repos inside or outside
/// today's default (an unanswered read counts as the default).
fn acted_origin(
    review_read: &dyn ReviewStateRead,
    owner_did: &str,
    key: &SuggestionKey,
) -> ActedOrigin {
    let imported = review_read
        .pending_sources(owner_did)
        .unwrap_or_default()
        .iter()
        .any(|(pending, source)| pending == key && matches!(source, RepoSource::Imported(_)));
    if imported {
        return ActedOrigin::Imported;
    }
    match review_read.outside_default(owner_did, key).ok().flatten() {
        Some(outside_default) => ActedOrigin::Outside(outside_default),
        None => ActedOrigin::Default,
    }
}

/// The owner's pending suggestions she sees now, exactly as her queue lists
/// them (hidden ones are not hers to act on until their account is
/// verified again).
fn owner_pending(app: &App, owner_did: &str) -> Vec<Suggestion> {
    owner_queue(
        app.links.as_ref(),
        app.review_read.as_ref(),
        app.imports_read.as_ref(),
        owner_did,
    )
    .pending
}

/// Does the owner see a queue: one of her GitHub accounts is verified, or
/// she lists imported repos (whose cards she can still decline)? Which
/// cards show is each card's own source's business (CORE-RRA-7, D12).
fn queue_shown(app: &App, owner_did: &str) -> bool {
    any_account_verified(app, owner_did)
        || app
            .imports_read
            .imports(owner_did)
            .is_ok_and(|imports| !imports.is_empty())
}

/// Is any of the owner's GitHub accounts currently verified?
fn any_account_verified(app: &App, owner_did: &str) -> bool {
    app.links
        .github_accounts(owner_did)
        .is_ok_and(|accounts| accounts.iter().any(|account| account.verified))
}

/// The account the queue's GitHub step names: her first verified one, so
/// one failed account never hides the others' suggestions (D12); with none
/// verified, her first (to re-verify).
fn queue_link(accounts: &[GithubLink]) -> Option<&GithubLink> {
    accounts
        .iter()
        .find(|account| account.verified)
        .or_else(|| accounts.first())
}

/// The signed-in owner's visible pending suggestion the form names (its
/// object in `object_field`); anything else is not found.
fn own_suggestion(
    app: &App,
    request: &PageRequest,
    object_field: &str,
) -> Result<(WebSession, Suggestion), Reply> {
    let (_, session) = signed_in_post(app, request)?;
    let named = key_of(request, object_field);
    let found = named.and_then(|key| {
        owner_pending(app, &session.owner_did)
            .into_iter()
            .find(|suggestion| suggestion.key == key)
    });
    found
        .map(|suggestion| (session, suggestion))
        .ok_or_else(not_found)
}

/// The suggestion key a form names, its object in `object_field`.
fn key_of(request: &PageRequest, object_field: &str) -> Option<SuggestionKey> {
    Some(SuggestionKey {
        subject: field(&request.form, "subject")?,
        predicate: field(&request.form, "predicate")?,
        object: field(&request.form, object_field)?,
    })
}

/// Whether a page may act on, and name, these repos (ADR-016 D3,
/// I-PUB-1). Asked BEFORE a permit is minted, so every refusal page of
/// `PublishChecks::refused` — each of which prints the subject — is
/// reached only for a repo GitHub just called public, and no publish,
/// import or claim about an unconfirmed repo reaches a PDS.
pub(crate) async fn confirmed_public(app: &App, repos: &ClaimRepos) -> bool {
    let answer = app
        .public_repos
        .for_claims(app.repo_gate.as_ref(), std::slice::from_ref(repos))
        .await;
    repos.shows(&answer)
}

pub(crate) fn not_found() -> Reply {
    Reply::page(StatusCode::NOT_FOUND, views::not_found_page())
}

#[cfg(test)]
mod tests {
    //! C-6 (U-37): a stored link plan never appears in the review queue. The
    //! queue is composed by `owner_queue`, the function `queue_page` renders.
    use super::{acted_origin, owner_queue, OwnerQueue};
    use crate::routes::github::github_step_of;
    use adapter_review_store::{DataKey, ReviewStore};
    use ports::claim_domain::identity_link::{link_predicate, GithubObservation};
    use review_domain::kpi::ActedOrigin;
    use review_domain::lifecycle::tally;
    use review_domain::link_plan::link_preview;
    use review_domain::views::{self, QueueView};
    use review_ports::{
        AccountAdmission, AccountAdmitted, GithubAccountsWrite, ImportedRepo, ImportedReposWrite,
        KpiTally, OutsideDefault, PublishPlanPort, ReviewStateWrite, Suggestion, SuggestionKey,
    };

    const OWNER: &str = "did:plc:priyaraman7777777777777777";
    const LINKED_LOGIN: &str = "priyaraman";
    const LINKED_ID: u64 = 4_210_001;

    fn pending_suggestion() -> Suggestion {
        Suggestion {
            key: SuggestionKey {
                subject: "github:tideworks/tidepool".into(),
                predicate: "embodiesPhilosophy".into(),
                object: "org.openlore.philosophy.memory-safety".into(),
            },
            confidence_bp: 2500,
            evidence: vec![],
            why: vec![],
            source_repo: "tideworks/tidepool".into(),
        }
    }

    #[test]
    fn a_stored_link_plan_never_appears_in_the_review_queue() {
        let store = ReviewStore::open_in_memory(DataKey::generate()).expect("store");
        assert_eq!(
            store
                .add_or_reverify(OWNER, LINKED_LOGIN, LINKED_ID, 3, KpiTally::NONE)
                .expect("linked"),
            AccountAdmission::Admitted(AccountAdmitted::Added)
        );
        store
            .add_pending_from_listed_source(
                OWNER,
                &review_ports::SuggestionSource {
                    account_id: LINKED_ID,
                    repo_id: 1,
                    outside_default: None,
                },
                &[pending_suggestion()],
            )
            .expect("queued");
        let observation = GithubObservation {
            login: LINKED_LOGIN.to_string(),
            user_id: LINKED_ID,
            bio: Some(format!("my DID: {OWNER}")),
        };
        let plan = link_preview::<()>(
            OWNER,
            &observation,
            ports::claim_domain::identity_link::SocialRead::NotNeeded,
            |handle| panic!("a bio that proves the link resolves nothing, asked for {handle}"),
            "2026-10-17T09:30:00Z",
        )
        .expect("proven");

        store
            .put_publish_plan(OWNER, &plan.stored(), 4_102_444_800)
            .expect("kept");

        let OwnerQueue {
            link,
            pending,
            tally: queue_tally,
        } = owner_queue(&store, &store, &store, OWNER);
        assert_eq!(pending, vec![pending_suggestion()]);
        assert_eq!(queue_tally, tally([review_ports::SuggestionState::Pending]));
        let html = views::review_page(&QueueView {
            handle: "priya.example",
            csrf_token: "csrf",
            github: github_step_of(link.as_ref()),
            latest_scan: None,
            pending: &pending,
            tally: queue_tally,
            notice: None,
        });
        assert!(html.contains("tideworks/tidepool"), "{html}");
        for link_part in [plan.claim().object.as_str(), link_predicate(), plan.rkey()] {
            assert!(!html.contains(link_part), "{link_part}: {html}");
        }
    }

    fn suggestion_about(repo: &str) -> Suggestion {
        Suggestion {
            key: SuggestionKey {
                subject: format!("github:{repo}"),
                predicate: "embodiesPhilosophy".into(),
                object: "org.openlore.philosophy.memory-safety".into(),
            },
            confidence_bp: 2500,
            evidence: vec![],
            why: vec![],
            source_repo: repo.into(),
        }
    }

    /// U-RRA-D5: a declined suggestion counts toward KPI-RRA-1 by where it
    /// came from: an import, an owned repo outside the default, or the
    /// default itself.
    #[test]
    fn a_suggestions_origin_is_read_as_kpi_rra_1_counts_it() {
        let store = ReviewStore::open_in_memory(DataKey::generate()).expect("store");
        store
            .add_or_reverify(OWNER, LINKED_LOGIN, LINKED_ID, 3, KpiTally::NONE)
            .expect("linked");
        let listed = [
            ("priyaraman/default", 1, None),
            ("priyaraman/chosen", 2, Some(OutsideDefault::OwnedChoice)),
            ("priyaraman/other", 3, Some(OutsideDefault::OtherAccount)),
        ];
        for (repo, repo_id, outside_default) in listed {
            store
                .add_pending_from_listed_source(
                    OWNER,
                    &review_ports::SuggestionSource {
                        account_id: LINKED_ID,
                        repo_id,
                        outside_default,
                    },
                    &[suggestion_about(repo)],
                )
                .expect("queued");
        }
        let imported = ImportedRepo {
            repo_id: 9,
            full_name: "rust-lang/cargo".into(),
        };
        store
            .add_import(OWNER, &imported, KpiTally::NONE)
            .expect("imported");
        store
            .add_pending_from_import(OWNER, 9, &[suggestion_about("rust-lang/cargo")])
            .expect("queued");

        let origin_of = |repo: &str| acted_origin(&store, OWNER, &suggestion_about(repo).key);
        assert_eq!(origin_of("priyaraman/default"), ActedOrigin::Default);
        assert_eq!(
            origin_of("priyaraman/chosen"),
            ActedOrigin::Outside(OutsideDefault::OwnedChoice)
        );
        assert_eq!(
            origin_of("priyaraman/other"),
            ActedOrigin::Outside(OutsideDefault::OtherAccount)
        );
        assert_eq!(origin_of("rust-lang/cargo"), ActedOrigin::Imported);
    }
}
