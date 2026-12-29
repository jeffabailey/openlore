//! `GET|HEAD /repo/{owner}/{name}`: the public repo page (ADR-014). Reads
//! public GitHub data live, infers philosophies from its public signals with
//! the same pure derivation a scan uses, and renders the pure projection.
//!
//! The handler is given only public read ports, a cache and the signal
//! mapping: it holds no review-store port and no PDS write port, so a
//! private suggestion, a declined one and a draft are structurally out of
//! its reach. That is what makes "inferred from public signals" true by
//! construction (ADR-014 D2) — not a rule a reviewer has to check.

use std::future::Future;
use std::time::Duration;

use hyper::StatusCode;
use ports::claim_domain::authority::{requirement, ClaimShape, Requirement};
use ports::{GithubError, GithubPort, Signal};
use review_domain::repo_page::{
    details_outcome, inferred_from, repo_card, scan_key, CompleteScan, DetailsOutcome, Inferred,
    RepoPageState, ScanRefusal,
};
use review_domain::views::{self, NavChrome};
use scraper_domain::{derive_candidates, SignalPredicateMapping};

use crate::http::Reply;
use crate::public_scans::{PublicRepoScans, ScanAdmission};

/// How long one scan step may take before the page says the scan did not
/// finish (ADR-014 D4). A visitor waits for a page; a slow GitHub must not
/// hold a connection open.
pub(crate) const HARVEST_LIMIT: Duration = Duration::from_secs(15);

/// The relation a repo page asks the authority rules about. It asks only
/// which repo the address names, so any assertion predicate answers the
/// same; this is the one every suggestion carries.
const EMBODIES_PHILOSOPHY: &str = "embodiesPhilosophy";

/// The only ports the public repo page reads through: public, read-only,
/// plus the in-memory scans. No private store is reachable from here.
#[derive(Clone, Copy)]
pub(crate) struct RepoPagePorts<'a> {
    pub(crate) github: &'a dyn GithubPort,
    pub(crate) mapping: &'a SignalPredicateMapping,
    pub(crate) scans: &'a PublicRepoScans,
}

/// The repo `path` (`/repo/{owner}/{name}`) names, by the existing
/// authority parser — no second repo-name parser exists. An address naming
/// anything else (a bare login, an extra segment, a character GitHub does
/// not allow) names no repo, and nothing is asked of GitHub.
fn repo_named_by(path: &str) -> Option<(String, String)> {
    let subject = format!("github:{}", path.strip_prefix("/repo/")?);
    match requirement(ClaimShape {
        subject: &subject,
        predicate: EMBODIES_PHILOSOPHY,
        reference_types: &[],
    }) {
        Requirement::Repo { owner, name } => Some((owner, name)),
        _ => None,
    }
}

/// What the details read answered within `limit`, as the page sees it: the
/// repo, that GitHub serves no public repo there, or that GitHub did not
/// answer. The adapter in use already bounds every single request at 10 s
/// (`adapter_github::client::REQUEST_TIMEOUT`), so this limit is not what
/// normally ends a stalled read; it keeps the page's own promise — an
/// answer within the step limit — true of whichever port is wired, and a
/// read that outruns it is GitHub not answering, never "not found"
/// (ADR-014 D4, D6).
async fn details_within(
    limit: Duration,
    read: impl Future<Output = Result<ports::RepoProfile, GithubError>>,
) -> Result<ports::RepoProfile, DetailsOutcome> {
    match tokio::time::timeout(limit, read).await {
        Ok(Ok(profile)) => Ok(profile),
        Ok(Err(error)) => Err(details_outcome(&error)),
        Err(_elapsed) => Err(DetailsOutcome::Unreachable),
    }
}

/// What a harvest produced within `limit`: the philosophies its signals
/// gave, or that the scan did not finish — a harvest that failed and one
/// that ran out of time are the same thing to a visitor, and neither is
/// "none inferred" (ADR-014 D6). The harvest is a future, so the limit is
/// observable without a live GitHub.
async fn inferred_within(
    limit: Duration,
    subject: &str,
    mapping: &SignalPredicateMapping,
    harvest: impl Future<Output = Result<Vec<Signal>, GithubError>>,
) -> Inferred {
    match tokio::time::timeout(limit, harvest).await {
        Ok(Ok(signals)) => inferred_from(&derive_candidates(subject, &signals, mapping)),
        Ok(Err(_)) | Err(_) => Inferred::Unavailable,
    }
}

/// The public page of the repo `path` names, as `nav` frames it.
pub(crate) async fn repo_page(
    ports: RepoPagePorts<'_>,
    path: &str,
    nav: NavChrome<'_>,
    harvest_limit: Duration,
) -> Reply {
    let Some((owner, name)) = repo_named_by(path) else {
        return not_found(nav);
    };
    let requested = format!("{owner}/{name}");
    let budget = ports
        .github
        .last_rate_budget()
        .map(|budget| (budget.remaining, budget.reset_at));
    let key = scan_key(&owner, &name);
    match ports.scans.admit(&key, budget) {
        ScanAdmission::Cached(card) => found(&requested, *card, nav),
        ScanAdmission::Busy => refused(&requested, ScanRefusal::Busy, nav),
        ScanAdmission::Admitted => scan(ports, &owner, &name, key, nav, harvest_limit).await,
    }
}

/// One admitted view: the details first, then the harvest of the repo
/// GitHub named — so a renamed repo is scanned under its current name.
async fn scan(
    ports: RepoPagePorts<'_>,
    owner: &str,
    name: &str,
    key: String,
    nav: NavChrome<'_>,
    harvest_limit: Duration,
) -> Reply {
    let requested = format!("{owner}/{name}");
    let profile =
        match details_within(harvest_limit, ports.github.read_repo_profile(owner, name)).await {
            Ok(profile) => profile,
            Err(DetailsOutcome::Gone) => return not_found(nav),
            Err(DetailsOutcome::Unreachable) => {
                return refused(&requested, ScanRefusal::GithubUnreachable, nav)
            }
        };
    let full_name = profile.facts.full_name.clone();
    let (current_owner, current_name) = full_name.split_once('/').unwrap_or((owner, name));
    let inferred = inferred_within(
        harvest_limit,
        &format!("github:{full_name}"),
        ports.mapping,
        ports.github.harvest_repo(current_owner, current_name),
    )
    .await;
    let card = repo_card(&profile, inferred);
    // Only a finished scan is held; a scan that did not finish is read
    // again on the next visit (ADR-014 D5).
    if let Some(complete) = CompleteScan::of(card.clone()) {
        ports.scans.store(key, complete);
    }
    found(&requested, card, nav)
}

fn found(requested: &str, card: review_domain::repo_page::RepoCard, nav: NavChrome<'_>) -> Reply {
    Reply::page(
        StatusCode::OK,
        views::repo_page_with_nav(requested, &RepoPageState::Found(Box::new(card)), nav),
    )
}

fn refused(requested: &str, refusal: ScanRefusal, nav: NavChrome<'_>) -> Reply {
    Reply::page(
        StatusCode::SERVICE_UNAVAILABLE,
        views::repo_page_with_nav(requested, &RepoPageState::Unavailable(refusal), nav),
    )
}

fn not_found(nav: NavChrome<'_>) -> Reply {
    Reply::page(
        StatusCode::NOT_FOUND,
        views::repo_not_found_page_with_nav(nav),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mapping() -> SignalPredicateMapping {
        scraper_domain::load_mapping(scraper_domain::EMBEDDED_MAPPING_YAML)
            .expect("the embedded SSOT mapping")
    }

    fn cargo_lock_signal() -> Signal {
        Signal {
            kind: ports::SignalKind::DependencyManifestPinned,
            value: "Cargo.lock committed".to_string(),
            source_url: "https://github.com/priyaraman/tidepool/blob/main/Cargo.lock".to_string(),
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

    fn profile_of(full_name: &str) -> ports::RepoProfile {
        ports::RepoProfile {
            facts: ports::RepoFacts {
                repo_id: 913_477_201,
                full_name: full_name.to_string(),
                owner_id: 4_210_001,
                owner_login: full_name.split('/').next().unwrap_or_default().to_string(),
                owner_kind: ports::RepoOwnerKind::User,
                fork: false,
                archived: false,
            },
            description: None,
            homepage: None,
            language: None,
            topics: Vec::new(),
            license: None,
            stars: 0,
            forks: 0,
            pushed_at: None,
            owner_avatar_url: None,
        }
    }

    /// ADR-014 D4/D6: a details read that outruns the step limit is GitHub
    /// not answering — never "not found", which would tell a visitor the
    /// repo is gone. GitHub's own "no public repo there" stays `Gone`.
    #[tokio::test]
    async fn a_details_read_that_outruns_its_limit_is_github_not_answering() {
        let stalled = details_within(Duration::from_millis(20), async {
            tokio::time::sleep(Duration::from_secs(30)).await;
            Ok(profile_of("priyaraman/tidepool"))
        })
        .await;
        assert_eq!(stalled.err(), Some(DetailsOutcome::Unreachable));

        let gone = details_within(HARVEST_LIMIT, async {
            Err(GithubError::NotPublic {
                target: "priyaraman/tidepool".to_string(),
            })
        })
        .await;
        assert_eq!(gone.err(), Some(DetailsOutcome::Gone));

        let read = details_within(HARVEST_LIMIT, async {
            Ok(profile_of("priyaraman/tidewater"))
        })
        .await;
        assert_eq!(
            read.map(|profile| profile.facts.full_name),
            Ok("priyaraman/tidewater".to_string())
        );
    }

    /// ADR-014 D4: a harvest that outruns the limit is the same to a
    /// visitor as one that failed — the scan did not finish — and neither
    /// is "none inferred".
    #[tokio::test]
    async fn a_harvest_that_outruns_its_limit_is_a_scan_that_did_not_finish() {
        let slow = async {
            tokio::time::sleep(Duration::from_secs(30)).await;
            Ok(vec![cargo_lock_signal()])
        };
        let outran = inferred_within(
            Duration::from_millis(20),
            "github:priyaraman/tidepool",
            &mapping(),
            slow,
        )
        .await;
        assert_eq!(outran, Inferred::Unavailable);

        let failed = inferred_within(
            HARVEST_LIMIT,
            "github:priyaraman/tidepool",
            &mapping(),
            async { Err(GithubError::Network("connection refused".to_string())) },
        )
        .await;
        assert_eq!(failed, Inferred::Unavailable);
    }

    /// A harvest that answers within the limit yields exactly what its
    /// signals gave; one that answers nothing yields a finished, empty scan.
    #[tokio::test]
    async fn a_harvest_within_the_limit_yields_what_its_signals_gave() {
        let scanned = inferred_within(
            HARVEST_LIMIT,
            "github:priyaraman/tidepool",
            &mapping(),
            async { Ok(vec![cargo_lock_signal()]) },
        )
        .await;
        let Inferred::Scanned(philosophies) = scanned else {
            panic!("a harvest inside its limit finished");
        };
        assert_eq!(
            philosophies
                .iter()
                .map(|p| p.slug.as_str())
                .collect::<Vec<_>>(),
            ["dependency-pinning"]
        );
        assert_eq!(
            inferred_within(
                HARVEST_LIMIT,
                "github:priyaraman/estuary",
                &mapping(),
                async { Ok(Vec::new()) }
            )
            .await,
            Inferred::Scanned(Vec::new())
        );
    }

    /// The limit the dispatcher uses is the one ADR-014 D4 names.
    #[test]
    fn the_harvest_limit_is_fifteen_seconds() {
        assert_eq!(HARVEST_LIMIT, Duration::from_secs(15));
    }
}
