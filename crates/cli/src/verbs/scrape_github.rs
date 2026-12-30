//! `scrape github <target> [--sign N[,N...]]` — derive candidate claims from
//! a public GitHub target, optionally signing selected candidates through the
//! slice-01 pipeline (slice-02; US-SCR-001..004; ADR-017 / ADR-019).
//!
//! The pipeline:
//!
//! 1. print the public-data banner;
//! 2. `resolve_target` via `GithubPort` (the effect-shell `adapter-github`);
//!    a USER target shows the person view from the local store after that
//!    ONE `/users/{user}` read (US-CPI-005) — nothing of theirs is crawled;
//! 3. a REPO target: `harvest_repo`, record its top-N human contributors as
//!    contribution links (DDD-14), `derive_candidates(signals, mapping)` via
//!    the PURE `scraper-domain`, then one look at the repo and its authority
//!    file (`read_repo_authority`), recorded as a repo observation whoever
//!    asks — nothing when GitHub cannot answer (ADR-087 §6);
//! 4. render the candidate list (each candidate names its source signals —
//!    auditability, KPI-SCR-3) and the contributors block;
//! 5. IF `--sign`: refresh the signer's OWN link to the repo owner's account
//!    (OOS-D7), then the SHARED `sign_batch::sign_selected` validates the raw
//!    index list (duplicates / out-of-range rejected BEFORE any compose),
//!    then walks each selected candidate through the repo gate and its OWN
//!    compose-sign-publish gesture — the single sign/publish path (ADR-003 +
//!    WD-22 / DDD-12); a refused candidate stays listed with the hand-off;
//! 6. the end-of-scrape new-inferred-candidates hint (DDD-14).
//!
//! ## The human-gate at the type level (I-SCR-1 / WD-49)
//!
//! `adapter-github` holds NO storage / identity / PDS reference — by
//! construction it cannot sign or publish. WITHOUT `--sign` this verb
//! performs ZERO writes (derive + render only; the
//! `scraper_never_persists_unsigned` acceptance gate). The ONLY path from a
//! candidate to a persisted claim is the human's `--sign` gesture routed
//! through the slice-01 pipeline.
//!
//! ## Pure-vs-effect split (ADR-009 / ADR-007)
//!
//! Candidate derivation + the candidate-list / banner rendering are pure
//! functions of the harvested signals; the effects — resolve, harvest, store
//! write, PDS publish — live in `run` (and, for `--sign`, in the reused
//! slice-01 verb internals).

use anyhow::{anyhow, Result};
use claim_domain::bare_did;
use claim_domain::identity_link::{check_on_profile, RecheckScope};
use ports::{
    CandidateClaim, CandidateImport, GithubError, ImportedCandidate, LinkFilter, RepoSubjectKey,
    TargetKind,
};
use scraper_domain::{
    contributor_count_for, derive_candidates, load_mapping, new_inferred_candidate_count,
    normalize_target, possible_renames, select_contributors, shared_contributors,
    ContributorSelection, InferenceFilter, InferenceReport, PersonSubject, SharedContributor,
    EMBEDDED_MAPPING_YAML,
};

use crate::render::{
    plural_suffix, render_auth_report, render_candidate_list, render_contributors_block,
    render_contributors_not_recorded, render_github_could_not_be_asked, render_linked_person_view,
    render_new_inferred_candidates_hint, render_no_contributors_requested,
    render_public_data_banner, render_retry_after, render_shared_contributors,
};
use crate::verbs::authority_verify::observe_and_record_repo;
use crate::verbs::claim_publish::build_tokio_runtime;
use crate::verbs::identity_reads::{check_of, links_in_scope, observation_of};
use crate::verbs::identity_verify::refresh_signers_own_link;
use crate::verbs::infer_people::{person_signables, read_inference_report, read_person_link_lines};
use crate::verbs::sign_batch::{self, SignableCandidate, UnansweredRepos};
use crate::wiring::Wiring;

/// Argument struct for the `scrape github` verb (mirrors the clap subcommand).
///
/// `sign` is the RAW, unparsed `--sign N[,N...]` string (or `None`). The
/// shared sign batch turns it into validated 1-based indices — rejecting
/// duplicates / out-of-range BEFORE any compose begins. The clap layer
/// deliberately does NOT parse it, so a malformed list produces a
/// domain-shaped error from the verb (with the candidate count for context),
/// not a generic clap parse error.
#[derive(Debug, Clone)]
pub struct ScrapeGithubArgs {
    /// The public GitHub target: `owner/repo`, a bare `user`, or a GitHub URL.
    pub target: String,
    /// Optional raw `--sign N[,N...]` selection (1-based indices), unparsed.
    pub sign: Option<String>,
    /// Optional `--contributors N` override (validated by the pure
    /// `scraper_domain::contributor_count_for` before any request).
    pub contributors: Option<usize>,
}

/// Outcome of one `scrape github` invocation — exit code + stdout chunk.
/// Verbs do not write stdout themselves; the dispatcher prints `stdout`.
pub struct ScrapeGithubOutcome {
    pub exit_code: i32,
    pub stdout: String,
}

/// Run the `scrape github` verb: validate `--contributors`, print the banner,
/// resolve the target, then show the person view (USER target) or scrape the
/// repo (REPO target) — see the module docs for the pipeline.
///
/// WITHOUT `--sign` this verb writes NO claim (the human-gate at the storage
/// layer; `scraper_never_persists_unsigned`, I-SCR-1 / WD-49); a repo scrape
/// only appends its unsigned contribution-link observations.
pub fn run(wiring: &Wiring, args: &ScrapeGithubArgs) -> Result<ScrapeGithubOutcome> {
    // A pasted GitHub URL becomes `owner/repo` / `user` — the SAME pure
    // normalization the viewer's `POST /scrape` applies.
    let args = &ScrapeGithubArgs {
        target: normalize_target(&args.target),
        ..args.clone()
    };
    // (0) Validate `--contributors N` PURELY over the raw target, BEFORE the
    // banner or any GitHub request (OD-CPI-7 bound; UC-3 person refusal).
    let contributor_count = contributor_count_for(&args.target, args.contributors)?;

    // (1) Public-data-only banner — printed BEFORE any harvest (WD-51). It
    // goes to stdout NOW (not into the returned chunk) so the user is
    // reassured BEFORE any network beat even when the resolve / harvest
    // later refuses. A refusal returns `Err(..)` so the dispatcher surfaces
    // the cause on stderr with a non-zero exit and renders NO partial
    // candidate list; the banner has already landed on stdout above.
    print!("{}", render_public_data_banner());

    // The rest of the verb's stdout is accumulated and returned to the
    // dispatcher (which prints it after a successful run).
    let mut out = String::new();

    // (2) Resolve the target (refuses private / non-existent). Every
    // network step runs on one tokio runtime.
    let runtime = build_tokio_runtime();
    let kind = runtime
        .block_on(wiring.github.resolve_target(&args.target))
        .map_err(anyhow::Error::from)?;
    out.push_str(&format!(
        "Resolving target {} ... ok ({})\n",
        args.target,
        target_kind_label(&kind)
    ));

    match kind {
        TargetKind::User { user } => show_person(wiring, &user, args, out),
        TargetKind::Repo { owner, repo } => {
            let target = RepoTarget {
                owner: &owner,
                repo: &repo,
                contributor_count,
            };
            scrape_repo(wiring, &runtime, &target, args, out)
        }
    }
}

/// The repo a scrape targets, with the validated contributors bound.
pub(crate) struct RepoTarget<'a> {
    pub owner: &'a str,
    pub repo: &'a str,
    pub contributor_count: usize,
}

/// The PERSON view of a user target (US-CPI-005 / D-4 / D-6): the resolve
/// response was the ONE `/users/{user}` read — its auth/rate posture is
/// reported, and nothing of theirs is crawled. The view is rendered from the
/// LOCAL store only: their links (repo + rank) and the person-scoped
/// inference report through the SAME read `infer people --person` uses
/// (DDD-13) — so the numbering is identical. The one write: the profile the
/// resolve read refreshes the checks of the links to that login (UC-8).
fn show_person(
    wiring: &Wiring,
    user: &str,
    args: &ScrapeGithubArgs,
    mut out: String,
) -> Result<ScrapeGithubOutcome> {
    out.push_str(&render_auth_report(&adapter_github::take_last_auth_report()));
    refresh_link_checks(wiring, user)?;
    person_view(wiring, user, args.sign.as_deref(), out)
}

/// Re-check the active links to `user` on the profile the resolve already
/// read — no other GitHub request, no new link (UC-8, GDL-D12). Only that
/// strict account is observed; when the resolve named none, nothing is
/// recorded. Each check is decided by `check_on_profile`: a profile of
/// another account decides nothing (U-5).
fn refresh_link_checks(wiring: &Wiring, user: &str) -> Result<()> {
    let Some(account) = wiring.github.resolved_account(user) else {
        return Ok(());
    };
    let profile = observation_of(account);
    let now = wiring.clock.now_utc();
    let links = links_in_scope(
        wiring.identity_link_checks.as_ref(),
        wiring.link_candidates.as_ref(),
        wiring.link_lineage.as_ref(),
        &RecheckScope::Account(user.to_string()),
        now,
    )?;
    links
        .iter()
        .filter_map(|to_recheck| {
            check_on_profile(&to_recheck.link, &profile)
                .map(|decided| check_of(&to_recheck.link, &decided, now))
        })
        .try_for_each(|check| wiring.identity_link_check_writes.record_check(&check))?;
    Ok(())
}

/// The person view itself (shared with `scrape person`): links, possible
/// renames and the person-scoped inference report, then `--sign`.
pub(crate) fn person_view(
    wiring: &Wiring,
    user: &str,
    sign: Option<&str>,
    mut out: String,
) -> Result<ScrapeGithubOutcome> {
    let person = PersonSubject::parse(&format!("github:{user}"))?;
    let links = wiring
        .contribution_links
        .list_links(&LinkFilter::Person(person.as_str().to_string()))
        .map_err(|e| anyhow!("reading the links of {}: {e}", person.as_str()))?;
    let all_links = wiring
        .contribution_links
        .list_links(&LinkFilter::All)
        .map_err(|e| anyhow!("reading recorded contributors: {e}"))?;
    let renames = possible_renames(person.as_str(), &all_links);
    let report = read_inference_report(
        wiring,
        &InferenceFilter {
            person: Some(person.clone()),
            min_repos: 0,
        },
    )?;
    let identity_links = read_person_link_lines(wiring, [person.as_str()], &all_links)?;
    out.push_str(&render_linked_person_view(
        person.as_str(),
        &links,
        &renames,
        &identity_links,
        &report,
    ));
    // DDD-12 / DDD-13: the SAME builder + sign batch `infer people --person
    // --sign` uses, over the SAME numbering — so the same number signs the
    // identical claim (STRONGER candidates carry their `supersedes`).
    let outcome = sign_batch::list_or_sign(wiring, &person_signables(&report), sign, out)?;
    Ok(ScrapeGithubOutcome {
        exit_code: outcome.exit_code,
        stdout: outcome.stdout,
    })
}

/// Scrape one public repo: harvest -> derive -> contributors -> render ->
/// optional `--sign`, then the new-inferred-candidates hint (DDD-14).
fn scrape_repo(
    wiring: &Wiring,
    runtime: &tokio::runtime::Runtime,
    target: &RepoTarget<'_>,
    args: &ScrapeGithubArgs,
    mut out: String,
) -> Result<ScrapeGithubOutcome> {
    // (3b) The inference BEFORE this run writes anything (DDD-14): the
    // baseline the end-of-scrape hint diffs against.
    let inference_before = read_inference_report(wiring, &InferenceFilter::default())?;
    // (3)-(4) Harvest, record the top-N human contributors, derive.
    let scraped = scrape_repo_into_store(wiring, runtime, target)?;
    // (4a) Keep what this import derived, locally (OOS-D12 B, C-OOS-7):
    // never signed, published or weighed; `candidates list` reads it offline.
    keep_imported_candidates(wiring, &scraped.candidates)?;
    out.push_str(&format!(
        "Harvesting public signals ... {} signal{}\n",
        scraped.signal_count,
        plural_suffix(scraped.signal_count)
    ));

    // (3a) Report the auth-mode + rate budget the harvest observed (ADR-019
    // §5; US-SCR-004; journey step 1). The adapter parsed the budget from the
    // harvest response and recorded it in its effect-shell slot; we take it
    // here and render the PURE auth-line (\"authenticated (N/M rate budget)\" /
    // \"unauthenticated\"). The token value is NEVER part of this — an
    // `AuthReport` carries only the budget numbers (no-token-leak).
    out.push_str(&render_auth_report(&adapter_github::take_last_auth_report()));

    // (5) Render the candidate list (or the no-candidates message).
    if scraped.candidates.is_empty() {
        out.push_str(
            "No candidate claims could be derived from the harvested signals \
             (nothing to propose).\n",
        );
    } else {
        out.push_str(&render_candidate_list(
            &scraped.subject,
            &scraped.candidates,
        ));
    }

    // (5a) The contributors block, below the candidates, then whether GitHub
    // answered the look at the repo's authority.
    out.push_str(&render_contributors_outcome(&scraped.contributors));
    out.push_str(&render_authority_read(
        &scraped.subject,
        &scraped.authority_read,
    ));

    if args.sign.is_some() {
        refresh_own_link_before_signing(wiring, target.owner)?;
    }

    // (6) WITHOUT --sign: derive + render only, ZERO claim writes (the
    // human-gate; scraper_never_persists_unsigned, I-SCR-1 / WD-49).
    // (7) --sign N[,N...]: validate + run the batch of individual human-gates.
    // The candidate-list block already accumulated in `out` is handed to the
    // batch, which emits it to stdout BEFORE composing so the user reviews it.
    let signables: Vec<SignableCandidate> = scraped.candidates.iter().map(repo_signable).collect();
    let mut outcome = sign_batch::list_or_sign_imported(
        wiring,
        &signables,
        args.sign.as_deref(),
        out,
        &unanswered_repos(&scraped.subject, &scraped.authority_read),
    )?;

    // (8) The one-line new-inferred-candidates hint, AFTER `--sign` so repo
    // claims signed in this run count (DDD-14). Silent when nothing changed.
    outcome
        .stdout
        .push_str(&new_inferred_candidates_hint(wiring, &inference_before)?);
    Ok(ScrapeGithubOutcome {
        exit_code: outcome.exit_code,
        stdout: outcome.stdout,
    })
}

/// Signing from an import first refreshes the signer's OWN link to the
/// account `login` names (OOS-D7, ruling R3) — `scrape github` and `scrape
/// person` alike. When GitHub cannot answer, nothing is recorded and the
/// gate decides on the latest local check.
pub(crate) fn refresh_own_link_before_signing(wiring: &Wiring, login: &str) -> Result<()> {
    refresh_signers_own_link(
        &wiring.link_recheck_handles(),
        bare_did(&wiring.identity.author_did().0),
        login,
        wiring.clock.now_utc(),
    )
}

/// Keep every candidate this import derived as one import, stamped now. An
/// import that derived nothing keeps nothing. `scrape github` and `scrape
/// person` alike (OOS-D35): reading records candidates whoever owns the repo.
pub(crate) fn keep_imported_candidates(
    wiring: &Wiring,
    candidates: &[CandidateClaim],
) -> Result<()> {
    if candidates.is_empty() {
        return Ok(());
    }
    let import = CandidateImport {
        imported_at: wiring.clock.now_utc(),
        candidates: candidates.iter().map(ImportedCandidate::from).collect(),
    };
    wiring
        .imported_candidate_writes
        .record_import(&import)
        .map_err(|e| anyhow!("keeping the imported candidates: {e}"))
}

/// What scraping one repo produced, before any rendering or signing.
pub(crate) struct RepoScrape {
    /// `github:<owner>/<repo>`.
    pub subject: String,
    pub signal_count: usize,
    pub candidates: Vec<CandidateClaim>,
    pub contributors: ContributorsOutcome,
    pub authority_read: AuthorityRead,
}

/// Whether GitHub answered this scrape's look at the repo and its authority
/// file (ADR-087 §6).
pub(crate) enum AuthorityRead {
    /// The observation was recorded.
    Recorded,
    /// GitHub could not answer (why, with when to retry when rate-limited):
    /// nothing was recorded.
    Unanswered(String),
}

/// The shared per-repo beats of `scrape github` and `scrape person`: harvest
/// the bounded public signal set, record the top-N human contributors
/// (DDD-14), and derive candidates via the PURE scraper-domain (confidence
/// 0.25; each names its source signal), then one look at the repo and its
/// authority file recorded as a repo observation (ADR-087 §6). Writes ONLY
/// the unsigned contribution links and that observation — never a claim
/// (I-SCR-1).
pub(crate) fn scrape_repo_into_store(
    wiring: &Wiring,
    runtime: &tokio::runtime::Runtime,
    target: &RepoTarget<'_>,
) -> Result<RepoScrape> {
    // The CLI proposes; it keeps no queue to withdraw from, so it reads the
    // harvest's signals and leaves its coverage to the review app (ADR-015
    // D3/D4).
    let signals = runtime
        .block_on(wiring.github.harvest_repo(target.owner, target.repo))
        .map_err(anyhow::Error::from)?
        .signals;
    let subject = format!("github:{}/{}", target.owner, target.repo);
    let contributors = record_repo_contributors(wiring, runtime, target, &subject)?;
    // The mapping is the embedded SSOT snapshot — a parse failure is a
    // build-time-verified impossibility, surfaced as an error rather than a
    // panic for railway discipline.
    let mapping = load_mapping(EMBEDDED_MAPPING_YAML)
        .map_err(|e| anyhow::anyhow!("embedded signal->predicate mapping failed to parse: {e}"))?;
    let candidates = derive_candidates(&subject, &signals, &mapping);
    let authority_read = observe_repo_authority(wiring, runtime, target, &subject)?;
    Ok(RepoScrape {
        subject,
        signal_count: signals.len(),
        candidates,
        contributors,
        authority_read,
    })
}

/// One look at the repo and its authority file (`read_repo_authority`: both
/// reads, always — never the harvest's own repo body), recorded as this
/// reader's observation of `subject` only once GitHub answered both. When
/// GitHub cannot answer, nothing is recorded.
fn observe_repo_authority(
    wiring: &Wiring,
    runtime: &tokio::runtime::Runtime,
    target: &RepoTarget<'_>,
    subject: &str,
) -> Result<AuthorityRead> {
    let observed = observe_and_record_repo(
        wiring.github.as_ref(),
        wiring.repo_authority_check_writes.as_ref(),
        runtime,
        RepoSubjectKey::of(subject),
        (target.owner, target.repo),
        wiring.clock.now_utc(),
    )
    .map_err(|e| anyhow!("recording the authority observation of {subject}: {e}"))?;
    Ok(match observed {
        Ok(()) => AuthorityRead::Recorded,
        Err(unanswered) => AuthorityRead::Unanswered(unanswered_reason(wiring, &unanswered)),
    })
}

/// Why GitHub could not answer, with when to retry once its rate budget is
/// spent (the budget the adapter last observed). Never carries the token.
fn unanswered_reason(wiring: &Wiring, unanswered: &GithubError) -> String {
    match (unanswered, wiring.github.last_rate_budget()) {
        (GithubError::RateLimited { .. }, Some(budget)) => {
            format!("{unanswered}; {}", render_retry_after(budget.reset_at))
        }
        _ => unanswered.to_string(),
    }
}

/// The note a scrape shows when GitHub could not answer about the repo's
/// authority; nothing when the observation was recorded.
fn render_authority_read(subject: &str, read: &AuthorityRead) -> String {
    match read {
        AuthorityRead::Recorded => String::new(),
        AuthorityRead::Unanswered(why) => {
            format!("{}.\n", render_github_could_not_be_asked(subject, why))
        }
    }
}

/// The repos this scrape could not observe, for the sign batch's refusals.
fn unanswered_repos(subject: &str, read: &AuthorityRead) -> UnansweredRepos {
    match read {
        AuthorityRead::Recorded => UnansweredRepos::default(),
        AuthorityRead::Unanswered(why) => UnansweredRepos::default().noting(subject, why.clone()),
    }
}

/// The contributors beat of a repo scrape (contributor-philosophy-inference
/// DDD-14): read the RAW contributors (one request), select the top-N humans
/// PURELY, and record the snapshot as append-only contribution links in ONE
/// tx. `N = 0` is a shell decision taken BEFORE the port: no request, no
/// write. A fatal listing failure aborts BEFORE any link write. Links are
/// unsigned local observations — never claims (the human-gate is untouched).
fn record_repo_contributors(
    wiring: &Wiring,
    runtime: &tokio::runtime::Runtime,
    target: &RepoTarget<'_>,
    repo_subject: &str,
) -> Result<ContributorsOutcome> {
    if target.contributor_count == 0 {
        return Ok(ContributorsOutcome::NoneRequested);
    }
    match runtime.block_on(wiring.github.list_contributors(target.owner, target.repo)) {
        // UC-2: GitHub will not list them (too large / empty) — a named
        // notice, nothing recorded, the scrape carries on.
        Err(GithubError::ContributorsUnavailable { reason, .. }) => {
            Ok(ContributorsOutcome::Unavailable(reason))
        }
        Err(fatal) => Err(anyhow::Error::from(fatal)),
        Ok(rows) => {
            let selection = select_contributors(&rows, target.contributor_count);
            record_contributors(wiring, repo_subject, &selection)?;
            let shared = contributors_shared_with_other_repos(wiring, repo_subject, &selection)?;
            Ok(ContributorsOutcome::Recorded { selection, shared })
        }
    }
}

/// Diff the inference before this run against the store now (PURE change
/// summary) and render the hint — empty when the run added no candidate.
fn new_inferred_candidates_hint(wiring: &Wiring, before: &InferenceReport) -> Result<String> {
    let after = read_inference_report(wiring, &InferenceFilter::default())?;
    Ok(render_new_inferred_candidates_hint(
        new_inferred_candidate_count(before, &after),
    ))
}

/// What the contributors beat of a scrape came to (DDD-14 / UC-1 / UC-2).
pub(crate) enum ContributorsOutcome {
    /// `--contributors 0`: GitHub was not asked.
    NoneRequested,
    /// GitHub will not list them (too large / empty): a named notice.
    Unavailable(String),
    /// The snapshot was recorded; `shared` is the cross-repo overlap.
    Recorded {
        selection: ContributorSelection,
        shared: Vec<SharedContributor>,
    },
}

/// The contributors block below the candidate list. Pure.
fn render_contributors_outcome(outcome: &ContributorsOutcome) -> String {
    match outcome {
        ContributorsOutcome::NoneRequested => render_no_contributors_requested(),
        ContributorsOutcome::Unavailable(reason) => render_contributors_not_recorded(reason),
        ContributorsOutcome::Recorded { selection, shared } => {
            render_contributors_block(selection) + &render_shared_contributors(shared)
        }
    }
}

/// Pre-fill the shared compose editor from one repo candidate. A repo
/// candidate carries no references, and its `derived-from` line stays
/// DISPLAY-ONLY (WD-62 / I-SCR-7), so the signed CID is byte-identical to a
/// hand-authored claim's. (Person candidates have their own builder,
/// `infer_people::person_signables` — a different shape; both feed the ONE
/// sign path, `sign_batch::sign_selected`.)
fn repo_signable(candidate: &CandidateClaim) -> SignableCandidate {
    SignableCandidate {
        subject: candidate.subject.clone(),
        predicate: candidate.predicate.clone(),
        object: candidate.object.clone(),
        evidence: candidate.evidence.clone(),
        confidence: candidate.confidence,
        references: Vec::new(),
        derived_from: render_derived_from_line(candidate),
    }
}

/// Render the DISPLAY-ONLY `derived-from` provenance line (WD-62 / I-SCR-7).
/// Names the scraper tool + the candidate's source signal(s). This line
/// appears in the compose/publish output but is NEVER part of the signed
/// payload — the signed claim is byte-identical to a hand-authored one, so the
/// CID is unchanged. Pure function of the candidate.
fn render_derived_from_line(candidate: &CandidateClaim) -> String {
    let signals = candidate
        .source_signals()
        .iter()
        .map(|s| s.value.as_str())
        .collect::<Vec<_>>()
        .join("; ");
    format!("  derived-from: openlore-github-scraper (signal: {signals})\n")
}

/// Record a repo's selected contributors as append-only links in ONE
/// transaction, observed at the clock port's `now` (DDD-5 / DDD-14).
fn record_contributors(
    wiring: &Wiring,
    repo_subject: &str,
    selection: &ContributorSelection,
) -> Result<()> {
    wiring
        .contribution_links
        .record_snapshot(repo_subject, wiring.clock.now_utc(), &selection.people)
        .map(|_| ())
        .map_err(|e| anyhow!("recording contributors of {repo_subject}: {e}"))
}

/// The recorded people of this repo who are also linked to OTHER repos the
/// user scraped (US-CPI-001 AC4): reads every recorded link through the port
/// and lets the PURE overlap exclude this repo (case-folded keys, DDD-5).
fn contributors_shared_with_other_repos(
    wiring: &Wiring,
    repo_subject: &str,
    selection: &ContributorSelection,
) -> Result<Vec<SharedContributor>> {
    let recorded_links = wiring
        .contribution_links
        .list_links(&LinkFilter::All)
        .map_err(|e| anyhow!("reading recorded contributors: {e}"))?;
    Ok(shared_contributors(
        repo_subject,
        &selection.people,
        &recorded_links,
    ))
}

/// The human-readable resolution label for the "Resolving target ... ok"
/// line (journey step 1: "ok (repository)" / "ok (user)").
fn target_kind_label(kind: &TargetKind) -> &'static str {
    match kind {
        TargetKind::Repo { .. } => "repository",
        TargetKind::User { .. } => "user",
    }
}
