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
use ports::{
    GithubError, GithubPort, Harvest, IndexQueryError, IndexQueryPort, NetworkSearchResultRaw,
    RawContributor, SearchDimension,
};
use review_domain::repo_page::{
    claims_about, contributors_from, contributors_outcome, details_outcome, inferred_from,
    repo_card, repo_named_by, scan_disclosure, scan_key, CompleteScan, Contributors,
    DetailsOutcome, Inferred, RepoClaims, RepoPageState, ScanDisclosure, ScanRefusal,
};
use review_domain::views::{self, NavChrome, RepoPageView};
use scraper_domain::{derive_candidates, SignalPredicateMapping};

use review_domain::public_repo::RepoVerdict;

use crate::http::Reply;
use crate::public_repo_gate::PublicRepoGate;
use crate::public_scans::{PublicRepoScans, ScanAdmission};

/// How long one scan step may take before the page says the scan did not
/// finish (ADR-014 D4). A visitor waits for a page; a slow GitHub must not
/// hold a connection open.
pub(crate) const SCAN_STEP_LIMIT: Duration = Duration::from_secs(15);

/// The only ports the public repo page reads through: public, read-only,
/// plus the in-memory scans. No private store is reachable from here.
#[derive(Clone, Copy)]
pub(crate) struct RepoPagePorts<'a> {
    /// The ONE GitHub question a page may ask before printing a repo's
    /// name (ADR-016 D1), as its own port.
    pub(crate) repo_gate: &'a dyn ports::PublicRepoGatePort,
    pub(crate) github: &'a dyn GithubPort,
    /// The public-repo gate (ADR-016 D1): no name reaches this page
    /// without it, not even one a held card carries.
    pub(crate) gate: &'a PublicRepoGate,
    /// The claim index, when one is configured. Read-only and public: it
    /// serves what anybody may already search at `/search` (ADR-009).
    pub(crate) index: Option<&'a dyn IndexQueryPort>,
    pub(crate) mapping: &'a SignalPredicateMapping,
    pub(crate) scans: &'a PublicRepoScans,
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
    harvest: impl Future<Output = Result<Harvest, GithubError>>,
) -> HarvestRead {
    match tokio::time::timeout(limit, harvest).await {
        Ok(Ok(harvest)) => HarvestRead::Read(
            inferred_from(&derive_candidates(subject, &harvest.signals, mapping)),
            // What the reader is owed about how completely the files were
            // read, and whether this scan may be remembered (ADR-015 D3).
            scan_disclosure(harvest.coverage),
        ),
        // GitHub says the repo is not public: a read of its contents answered
        // `isPrivate`, so the page shows the same nothing as for a repo that
        // is not there (I-SCR-2, ADR-015 D3).
        Ok(Err(GithubError::NotPublic { .. })) => HarvestRead::Gone,
        Ok(Err(_)) | Err(_) => HarvestRead::Read(
            Inferred::Unavailable,
            ScanDisclosure {
                notice: None,
                held_for: None,
            },
        ),
    }
}

/// What the harvest told the page: what it inferred and how completely it
/// read, or that GitHub serves no public repo there at all.
#[derive(Debug, PartialEq, Eq)]
enum HarvestRead {
    Read(Inferred, ScanDisclosure),
    Gone,
}

/// Who GitHub listed within `limit`. GitHub's own refusal to list them is
/// its ANSWER and may be remembered; a read that failed or outran the limit
/// is the same thing to a visitor — unavailable — and never "none"
/// (ADR-014 D4, D6).
async fn contributors_within(
    limit: Duration,
    read: impl Future<Output = Result<Vec<RawContributor>, GithubError>>,
) -> Contributors {
    match tokio::time::timeout(limit, read).await {
        Ok(Ok(rows)) => contributors_from(&rows),
        Ok(Err(error)) => contributors_outcome(&error),
        Err(_elapsed) => Contributors::Unavailable,
    }
}

/// What the index answered within `limit`. An index that refused, that did
/// not answer, or that outran the limit leaves the claims unavailable —
/// never "nobody has claimed anything" (ADR-014 D6). The page's status is
/// unchanged either way: the claims are one section, not the page.
async fn claims_within(
    limit: Duration,
    search: impl Future<Output = Result<NetworkSearchResultRaw, IndexQueryError>>,
) -> RepoClaims {
    match tokio::time::timeout(limit, search).await {
        // The index adapter withholds rows whose attestation it does not know
        // (ADR-079): with any withheld, finding none proves nothing.
        Ok(Ok(found)) if found.withheld_unknown_provenance > 0 => {
            claims_about(&found.results).possibly_incomplete()
        }
        Ok(Ok(found)) => claims_about(&found.results),
        Ok(Err(_)) | Err(_) => RepoClaims::Unavailable,
    }
}

/// The claims published about `full_name`, read live. An index nobody
/// configured is the same to a visitor as one that did not answer: the
/// claims are unavailable, and the page says so. The subject matches the
/// index exactly, letter case included, so the name read here is the one
/// GitHub serves now (ADR-014 §7).
async fn published_claims_of(
    limit: Duration,
    index: Option<&dyn IndexQueryPort>,
    full_name: &str,
) -> RepoClaims {
    match index {
        None => RepoClaims::Unavailable,
        Some(index) => {
            let subject = format!("github:{full_name}");
            claims_within(
                limit,
                index.search(SearchDimension::Subject, &subject, None),
            )
            .await
        }
    }
}

/// The public page of the repo `path` names, as `nav` frames it.
pub(crate) async fn repo_page(
    ports: RepoPagePorts<'_>,
    path: &str,
    nav: NavChrome<'_>,
    step_limit: Duration,
) -> Reply {
    let Some((owner, name)) = repo_named_by(path) else {
        return not_found(nav);
    };
    let budget = ports
        .github
        .last_rate_budget()
        .map(|budget| (budget.remaining, budget.reset_at));
    match ports.scans.admit(&scan_key(&owner, &name), budget) {
        // The claims are never cached: a page GitHub was already asked for
        // still searches the index live, under the name GitHub served then
        // (ADR-014 D5, D7).
        // ADR-016 D3: the gate is asked before a held card is shown.
        ScanAdmission::Cached(card) => match gated(ports, &owner, &name).await {
            RepoVerdict::Public(shown) => {
                let claims = published_claims_of(step_limit, ports.index, shown.full_name()).await;
                found(Some(shown.full_name()), *card, &claims, nav)
            }
            // GitHub answered, and the repo is not public. That is
            // evidence: the page is the same 404 as a missing repo, and
            // the card may never be shown again (ADR-016 D3, D8).
            RepoVerdict::NotPublic => {
                ports.scans.forget(&scan_key(&owner, &name));
                not_found(nav)
            }
            // GitHub answered NOTHING. Hiding is right, dropping is not:
            // silence is no evidence (ADR-016 D8), so the card stays held
            // and the page says GitHub is not answering, naming no repo.
            RepoVerdict::Unanswered => {
                refused(ports, None, ScanRefusal::GithubUnreachable, nav, step_limit).await
            }
        },
        // Nothing may be asked of GitHub for a SCAN, but the gate still
        // decides whether this name may be printed at all (ADR-016 D3).
        ScanAdmission::Refused(why) => {
            let verdict = gated(ports, &owner, &name).await;
            refused(ports, verdict.public(), why, nav, step_limit).await
        }
        ScanAdmission::Admitted => scan(ports, (&owner, &name), nav, step_limit).await,
    }
}

/// One admitted view: the details first, then the harvest of the repo
/// GitHub named — so a renamed repo is scanned under its current name.
async fn scan(
    ports: RepoPagePorts<'_>,
    (owner, name): (&str, &str),
    nav: NavChrome<'_>,
    step_limit: Duration,
) -> Reply {
    let asked_at = ports.gate.now();
    let profile =
        match details_within(step_limit, ports.github.read_repo_profile(owner, name)).await {
            Ok(profile) => profile,
            // GitHub serves no public repo there: nothing of the repo is
            // shown, its claims included (ADR-014 D6). The index is not
            // asked at all.
            Err(DetailsOutcome::Gone) => return not_found(nav),
            Err(DetailsOutcome::Unreachable) => {
                let verdict = gated(ports, owner, name).await;
                return refused(
                    ports,
                    verdict.public(),
                    ScanRefusal::GithubUnreachable,
                    nav,
                    step_limit,
                )
                .await;
            }
        };
    let full_name = profile.facts.full_name.clone();
    let (current_owner, current_name) = full_name.split_once('/').unwrap_or((owner, name));
    // The harvest, the contributor read and the index search are
    // independent of each other, so a visitor waits for the slowest, not
    // for their sum (ADR-014 D4). Each carries its own step limit.
    let subject = format!("github:{full_name}");
    let (harvest, contributors, claims) = tokio::join!(
        inferred_within(
            step_limit,
            &subject,
            ports.mapping,
            ports.github.harvest_repo(current_owner, current_name),
        ),
        contributors_within(
            step_limit,
            ports.github.list_contributors(current_owner, current_name),
        ),
        published_claims_of(step_limit, ports.index, &full_name),
    );
    let HarvestRead::Read(inferred, disclosure) = harvest else {
        return not_found(nav);
    };
    // Both reads of this view found the repo public, so the gate need not
    // ask again before the held card is shown (ADR-016 D1).
    ports.gate.hold_served(
        ports::PublicRepo {
            repo_id: profile.facts.repo_id,
            full_name: full_name.clone(),
        },
        asked_at,
    );
    let card = repo_card(&profile, inferred, disclosure.notice, contributors);
    // Only a finished scan is held, and only one whose next answer would be
    // the same: a scan that could not read the file contents must try again
    // on the next visit (ADR-014 D5, ADR-015 D3).
    if let Some(held_for) = disclosure.held_for {
        if let Some(complete) = CompleteScan::of(card.clone()) {
            // Held under the name GitHub served, not the one asked for: a
            // held card may only be shown while the gate confirms its own
            // name (ADR-016 D3), so a renamed repo's old address keeps
            // taking the live path that follows GitHub's redirect.
            ports
                .scans
                .store(scan_key(current_owner, current_name), complete, held_for);
        }
    }
    found(Some(&full_name), card, &claims, nav)
}

fn found(
    requested: Option<&str>,
    card: review_domain::repo_page::RepoCard,
    claims: &RepoClaims,
    nav: NavChrome<'_>,
) -> Reply {
    Reply::page(
        StatusCode::OK,
        views::repo_page_with_nav(
            &RepoPageView {
                requested,
                state: &RepoPageState::Found(Box::new(card)),
                claims,
            },
            nav,
        ),
    )
}

/// What the gate says about `owner/name` right now (ADR-016 D1).
///
/// A name no reader of GitHub's own rules can parse is a definite "not
/// public": nobody can ever confirm it, so waiting for an answer would
/// keep it forever.
async fn gated(ports: RepoPagePorts<'_>, owner: &str, name: &str) -> RepoVerdict {
    let Some(asked) = ports::RepoName::parse(owner, name) else {
        return RepoVerdict::NotPublic;
    };
    ports
        .gate
        .public(ports.repo_gate, std::slice::from_ref(&asked))
        .await
        .verdict(&asked)
}

/// The page when no scan may run: why, and — only while the gate confirms
/// the name — the claims found under it.
///
/// ADR-016 D3 changes ADR-014 D6 here. The claims name the repo, so they
/// show only when GitHub has just said the repo is public. When GitHub is
/// down the gate cannot say it, so the page names nothing and shows no
/// claim: it says that the claims are unavailable, which is true.
async fn refused(
    ports: RepoPagePorts<'_>,
    shown: Option<&review_domain::public_repo::ShownRepo>,
    refusal: ScanRefusal,
    nav: NavChrome<'_>,
    step_limit: Duration,
) -> Reply {
    let claims = match shown {
        Some(shown) => published_claims_of(step_limit, ports.index, shown.full_name())
            .await
            .possibly_incomplete(),
        None => RepoClaims::Unavailable,
    };
    Reply::page(
        StatusCode::SERVICE_UNAVAILABLE,
        views::repo_page_with_nav(
            &RepoPageView {
                requested: shown.map(review_domain::public_repo::ShownRepo::full_name),
                state: &RepoPageState::Unavailable(refusal),
                claims: &claims,
            },
            nav,
        ),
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
    use ports::{HarvestCoverage, Signal};

    /// A harvest that did not come back: no inference, no notice, and never
    /// remembered (ADR-014 D4/D6).
    fn unfinished() -> HarvestRead {
        HarvestRead::Read(
            Inferred::Unavailable,
            ScanDisclosure {
                notice: None,
                held_for: None,
            },
        )
    }

    fn mapping() -> SignalPredicateMapping {
        scraper_domain::load_mapping(scraper_domain::EMBEDDED_MAPPING_YAML)
            .expect("the embedded SSOT mapping")
    }

    /// A harvest that read everything, carrying `signals`.
    fn complete_harvest(signals: Vec<Signal>) -> Harvest {
        Harvest {
            signals,
            coverage: HarvestCoverage::Complete,
        }
    }

    fn cargo_lock_signal() -> Signal {
        Signal {
            kind: ports::SignalKind::DependencyManifestPinned,
            value: "Cargo.lock committed".to_string(),
            source_url: "https://github.com/priyaraman/tidepool/blob/main/Cargo.lock".to_string(),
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

        let gone = details_within(SCAN_STEP_LIMIT, async {
            Err(GithubError::NotPublic {
                target: "priyaraman/tidepool".to_string(),
            })
        })
        .await;
        assert_eq!(gone.err(), Some(DetailsOutcome::Gone));

        let read = details_within(SCAN_STEP_LIMIT, async {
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
            Ok(complete_harvest(vec![cargo_lock_signal()]))
        };
        let outran = inferred_within(
            Duration::from_millis(20),
            "github:priyaraman/tidepool",
            &mapping(),
            slow,
        )
        .await;
        assert_eq!(outran, unfinished());

        let failed = inferred_within(
            SCAN_STEP_LIMIT,
            "github:priyaraman/tidepool",
            &mapping(),
            async { Err(GithubError::Network("connection refused".to_string())) },
        )
        .await;
        assert_eq!(failed, unfinished());
        // ADR-015 D3 / I-SCR-2: a harvest that answered PRIVATE is not an
        // unfinished scan — the page shows the same nothing as for a repo
        // that is not there.
        assert_eq!(
            inferred_within(
                SCAN_STEP_LIMIT,
                "github:priyaraman/sealed",
                &mapping(),
                async {
                    Err(GithubError::NotPublic {
                        target: "priyaraman/sealed".to_string(),
                    })
                }
            )
            .await,
            HarvestRead::Gone
        );
    }

    /// A harvest that answers within the limit yields exactly what its
    /// signals gave; one that answers nothing yields a finished, empty scan.
    #[tokio::test]
    async fn a_harvest_within_the_limit_yields_what_its_signals_gave() {
        let HarvestRead::Read(scanned, disclosure) = inferred_within(
            SCAN_STEP_LIMIT,
            "github:priyaraman/tidepool",
            &mapping(),
            async { Ok(complete_harvest(vec![cargo_lock_signal()])) },
        )
        .await
        else {
            panic!("a harvest inside its limit answered");
        };
        assert_eq!(
            disclosure.notice, None,
            "a complete read owes the reader no notice"
        );
        assert_eq!(
            disclosure.held_for,
            Some(review_domain::repo_page::PUBLIC_SCAN_LIFETIME_SECS),
            "a complete scan is remembered for the usual time"
        );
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
                SCAN_STEP_LIMIT,
                "github:priyaraman/estuary",
                &mapping(),
                async { Ok(complete_harvest(Vec::new())) }
            )
            .await,
            HarvestRead::Read(
                Inferred::Scanned(Vec::new()),
                ScanDisclosure {
                    notice: None,
                    held_for: Some(review_domain::repo_page::PUBLIC_SCAN_LIFETIME_SECS),
                }
            )
        );
        // ADR-015 D3: a file list GitHub cut short still infers what it read,
        // the page says that some philosophies may be missing, and the scan
        // IS remembered — GitHub gives the same answer next time.
        let cut_short = inferred_within(
            SCAN_STEP_LIMIT,
            "github:priyaraman/leviathan",
            &mapping(),
            async {
                Ok(Harvest {
                    signals: vec![cargo_lock_signal()],
                    coverage: HarvestCoverage::FileListCutShort,
                })
            },
        )
        .await;
        let HarvestRead::Read(Inferred::Scanned(read), disclosure) = cut_short else {
            panic!("a cut-short list still infers what it read");
        };
        assert_eq!(read.len(), 1, "the lockfile it DID list still counts");
        assert_eq!(
            disclosure,
            ScanDisclosure {
                notice: Some(review_domain::repo_page::FILE_LIST_CUT_SHORT_NOTICE),
                held_for: Some(review_domain::repo_page::PUBLIC_SCAN_LIFETIME_SECS),
            }
        );
    }

    /// ADR-014 D4/D6: a contributor read that outruns the step limit leaves
    /// the contributors unavailable — never "none", and never GitHub's own
    /// "I do not list them", which the page would remember for 15 minutes.
    #[tokio::test]
    async fn a_contributor_read_that_outruns_its_limit_is_unavailable() {
        let outran = contributors_within(Duration::from_millis(20), async {
            tokio::time::sleep(Duration::from_secs(30)).await;
            Ok(vec![RawContributor {
                login: "dvolkov".to_string(),
                user_id: 5_310_002,
                account_type: "User".to_string(),
                contributions: 40,
            }])
        })
        .await;
        assert_eq!(outran, Contributors::Unavailable);

        let refused = contributors_within(SCAN_STEP_LIMIT, async {
            Err(GithubError::ContributorsUnavailable {
                target: "priyaraman/tidepool".to_string(),
                reason: "the contributor list is too large".to_string(),
            })
        })
        .await;
        assert_eq!(refused, Contributors::NotListedByGithub);

        let listed = contributors_within(SCAN_STEP_LIMIT, async {
            Ok(vec![RawContributor {
                login: "dvolkov".to_string(),
                user_id: 5_310_002,
                account_type: "User".to_string(),
                contributions: 40,
            }])
        })
        .await;
        let Contributors::Listed(people) = listed else {
            panic!("a contributor read inside its limit came back");
        };
        assert_eq!(people.len(), 1);
        assert_eq!(people[0].login, "dvolkov");
    }

    /// ADR-014 D6: an index search that outruns the step limit, or that
    /// refused, leaves the claims unavailable — never "nobody has claimed
    /// anything". The page's own status is decided by GitHub, not by this.
    #[tokio::test]
    async fn an_index_search_that_outruns_its_limit_leaves_the_claims_unavailable() {
        let outran = claims_within(Duration::from_millis(20), async {
            tokio::time::sleep(Duration::from_secs(30)).await;
            Ok(empty_answer())
        })
        .await;
        assert_eq!(outran, RepoClaims::Unavailable);

        let refused = claims_within(SCAN_STEP_LIMIT, async {
            Err(IndexQueryError::Unreachable {
                message: "connection refused".to_string(),
            })
        })
        .await;
        assert_eq!(refused, RepoClaims::Unavailable);

        let answered = claims_within(SCAN_STEP_LIMIT, async { Ok(empty_answer()) }).await;
        assert_eq!(answered, RepoClaims::Listed(Vec::new()));
    }

    /// ADR-014 D6: no index is configured, so the claims are unavailable —
    /// and no search is attempted, because there is nothing to ask.
    #[tokio::test]
    async fn an_index_nobody_configured_leaves_the_claims_unavailable() {
        assert_eq!(
            published_claims_of(SCAN_STEP_LIMIT, None, "priyaraman/tidepool").await,
            RepoClaims::Unavailable
        );
    }

    fn empty_answer() -> NetworkSearchResultRaw {
        NetworkSearchResultRaw {
            results: Vec::new(),
            distinct_author_count: 0,
            total_claims: 0,
            suggestion: None,
            withheld_unknown_provenance: 0,
        }
    }

    /// The limit the dispatcher uses is the one ADR-014 D4 names.
    #[test]
    fn the_step_limit_is_the_fifteen_seconds_adr_014_names() {
        assert_eq!(SCAN_STEP_LIMIT, Duration::from_secs(15));
    }
}
