//! `adapter-github` — `GithubPort` over the workspace `reqwest`/`rustls`.
//!
//! Step 01-03 BOOTSTRAP (effect shell). This crate implements the slice-02
//! `GithubPort` (a NEW port; ADR-019 §1) against the public GitHub REST/GraphQL
//! API. At this bootstrap step the three harvest methods are bodied `todo!()`
//! (`// SCAFFOLD: true (slice-02)`) — the live HTTP harvest lands per-scenario
//! in Phase 03/04 (SCR-*). The probe skeleton already exercises the five-step
//! Earned-Trust contract shape (ADR-019 §6) via the pure arms in `probe.rs`,
//! with the live network driver filling in around the pinned arm contracts.
//!
//! ## Why a new port (not a `PdsPort` extension) — ADR-019 §1
//!
//! GitHub is a wholly different external system from ATProto: no method shape,
//! auth model, rate-limit semantic, or failure surface is shared. Folding
//! GitHub harvest into `PdsPort` would conflate two unrelated trust boundaries
//! and leave `adapter-github` no place to own its distinct probe.
//!
//! ## HTTP client — ADR-019 §2
//!
//! The adapter uses the SAME workspace `reqwest 0.12` (rustls-tls-webpki-roots,
//! json) that `adapter-atproto-pds` pins (ADR-004) — ZERO new transport dep,
//! ZERO new `cargo deny` surface. `octocrab` was rejected for footprint + a new
//! supply-chain surface (technology-stack.md). REST vs GraphQL per signal is a
//! DELIVER call (Q-DELIVER-2); the client skeleton defaults to REST.
//!
//! ## Public-data-only + the human-gate — ADR-019 §3, I-SCR-1/I-SCR-2
//!
//! `GithubAdapter` holds NO `StoragePort`/`IdentityPort`/`PdsPort` reference —
//! by construction it CANNOT sign or publish. It calls ONLY public GitHub
//! endpoints; private/non-existent targets are refused (`GithubError::NotPublic`
//! / `NotFound`), never silently treated as an empty harvest.
//!
//! ## Optional PAT + test seam — ADR-019 §4, WD-54/WD-63
//!
//! The optional PAT is read from `GITHUB_TOKEN` (env-only) by `client.rs`; it
//! is held ONLY in the effect shell and NEVER logged/echoed/published
//! (US-SCR-004 no-token-leak). The `OPENLORE_GITHUB_API_BASE` test seam lets a
//! FakeGithub in-process server thread its base URL in (mirrors slice-01's
//! `OPENLORE_PDS_ENDPOINT` and slice-03's `OPENLORE_PEER_PDS_ENDPOINT`).

#![allow(dead_code)] // probe arms + client helpers used via probe()/harvest; live paths land Phase 03/04
#![forbid(unsafe_code)]

use async_trait::async_trait;
use ports::{
    AccountRepoListing, AuthorityFile, GithubAccountProfile, GithubError, GithubPort, Harvest,
    ListingExtent, OwnedRepo, PersonProfile, ProbeOutcome, PublicActivitySummary, PublicOrg,
    RateBudget, RawContributor, RepoFacts, RepoObservation, RepoProfile, SocialAccount, TargetKind,
};

pub mod client;
pub mod probe;

use client::AuthMode;

/// The observed auth/rate-budget posture of a harvest (ADR-019 §5). Re-exported
/// at the crate root so the composition root can name it alongside
/// [`take_last_auth_report`] without reaching into the `client` module. Carries
/// only the budget numbers — never a token (no-token-leak; US-SCR-004).
pub use client::AuthReport;

// ACCEPTED SLICE-02 TECH-DEBT (auth-report side channel; revisit in a future
// slice). The `GithubPort` trait (a LOCKED contract; ADR-019 §1) returns
// `Vec<Signal>` from its harvest methods — by design the pure derivation never
// sees auth state. The observed rate budget lives ONLY on the harvest RESPONSE
// (not on the configured `AuthMode`), so it must reach the CLI verb through a
// side channel rather than by widening the port. The verb sees the adapter only
// as `Box<dyn GithubPort>` (cli `Wiring.github`), so an adapter instance method
// is not reachable without concrete-typing the field (which would break the
// port abstraction AND the FakeGithub substitution). The smallest correct
// option that keeps the contract is therefore a side channel; removing it
// entirely is a future-slice concern that needs a contract change.
//
// CONTAINMENT (refactor-02): the slot is THREAD-LOCAL, not process-global. The
// scrape verb drives its harvest on a `new_current_thread` tokio runtime
// (`build_tokio_runtime`), so `record_auth_report` (inside the async harvest)
// and `take_last_auth_report` (after `block_on` returns) run on the SAME OS
// thread. A thread-local slot is strictly safer than the former
// `OnceLock<Mutex<..>>`: no lock (no poisoning, no contention) and two scrapes
// on different threads can never alias one slot. Single-shot take semantics and
// observable behavior are byte-identical to the global version.
//
// This is the effect boundary: the header read (`client::auth_report_of`) and the
// render (cli `render_auth_report`) are PURE and unit-tested; only the
// record/read of this slot is the side effect, and it lives in the effect shell
// where credentials and I/O already live (pure-core/effect-shell; ADR-007 /
// ADR-009).
thread_local! {
    static LAST_AUTH_REPORT: std::cell::Cell<Option<AuthReport>> = const { std::cell::Cell::new(None) };
}

/// Record the auth/rate-budget posture observed on a harvest response into the
/// thread-local side channel (see [`LAST_AUTH_REPORT`]). Called from
/// `send_get_once` on each 200 that carries the rate-limit headers. The token bytes are NEVER
/// stored here — an [`AuthReport`] carries only the budget numbers
/// (no-token-leak; US-SCR-004).
fn record_auth_report(report: AuthReport) {
    LAST_AUTH_REPORT.with(|slot| slot.set(Some(report)));
}

/// Take the auth/rate-budget posture the most recent harvest observed on THIS
/// thread (ADR-019 §5), clearing the slot. Returns [`AuthReport::Anonymous`]
/// when no harvest has run (e.g. a resolve-only refusal). The CLI verb calls
/// this AFTER the harvest to render the "authenticated (N/M rate budget)" line.
/// Never surfaces a token value — an [`AuthReport`] has no token field.
pub fn take_last_auth_report() -> AuthReport {
    LAST_AUTH_REPORT
        .with(|slot| slot.take())
        .unwrap_or(AuthReport::Anonymous)
}

/// The rate budget named by the `x-ratelimit-remaining` / `x-ratelimit-reset`
/// header values, when both parse (pure).
pub fn rate_budget_of(remaining: Option<&str>, reset_at: Option<&str>) -> Option<RateBudget> {
    Some(RateBudget {
        remaining: remaining?.trim().parse().ok()?,
        reset_at: reset_at?.trim().parse().ok()?,
    })
}

/// `GithubPort` adapter over the public GitHub API. One value per process;
/// immutable after construction. Binds the resolved API base (real public API,
/// or the `OPENLORE_GITHUB_API_BASE` test seam) and the auth posture derived
/// from the optional `GITHUB_TOKEN`.
///
/// Holds NO storage/identity/pds reference (I-SCR-1) — it cannot sign or
/// publish. The `auth` field's secret never leaves the adapter except as a
/// reqwest `Authorization` header (US-SCR-004).
pub struct GithubAdapter {
    /// The GitHub API base URL the adapter targets. Either the real public
    /// `https://api.github.com` or the `OPENLORE_GITHUB_API_BASE` test seam.
    /// Stored without a trailing slash so path joins do not double-slash.
    api_base: String,
    /// Auth posture from the optional `GITHUB_TOKEN`. The token bytes (if any)
    /// live here and leave ONLY as a request header — never logged or echoed.
    auth: AuthMode,
    /// The rate budget GitHub reported on the most recent response (ADR-076
    /// §2). Interior mutability only for this observation.
    last_rate_budget: std::sync::Mutex<Option<RateBudget>>,
    /// The `/repos/{owner}/{repo}` body `resolve_target` just read, taken once
    /// by the `harvest_repo` of the same repo so a repo scrape reads it once.
    resolved_repo: std::sync::Mutex<Option<(String, serde_json::Value)>>,
    /// The strict account of the `/users/{user}` body `resolve_target` just
    /// read, keyed by `user`; cleared on every resolve (UC-8, ADR-085 §4).
    resolved_account: std::sync::Mutex<Option<(String, GithubAccountProfile)>>,
}

impl GithubAdapter {
    /// Build the adapter from the environment: resolve the API base (test seam
    /// or real public API) and read the optional `GITHUB_TOKEN` PAT. This is
    /// the composition-root construction path (cli wires it in Phase 03/04+).
    pub fn from_env() -> Self {
        Self {
            api_base: client::resolve_api_base(),
            auth: client::read_auth_mode(),
            last_rate_budget: std::sync::Mutex::new(None),
            resolved_repo: std::sync::Mutex::new(None),
            resolved_account: std::sync::Mutex::new(None),
        }
    }

    /// Build an anonymous adapter pointed at an explicit API base (used by
    /// tests that stand up a FakeGithub without mutating the process-global
    /// env var). Ignores any ambient `GITHUB_TOKEN` so explicit-endpoint
    /// callers stay hermetic; use [`Self::with_token`] for explicit
    /// authentication or [`Self::from_env`] to read `GITHUB_TOKEN`.
    pub fn for_api_base(api_base: impl Into<String>) -> Self {
        Self {
            api_base: client::strip_trailing_slashes(api_base.into()),
            auth: AuthMode::Anonymous,
            last_rate_budget: std::sync::Mutex::new(None),
            resolved_repo: std::sync::Mutex::new(None),
            resolved_account: std::sync::Mutex::new(None),
        }
    }

    /// Build the adapter pointed at `api_base` with an explicit server token
    /// (the review app reads its PAT from a secrets file, not the
    /// environment; ADR-076). The token leaves only as a request header.
    pub fn with_token(api_base: impl Into<String>, token: impl Into<String>) -> Self {
        Self {
            api_base: client::strip_trailing_slashes(api_base.into()),
            auth: AuthMode::Authenticated {
                token: token.into(),
            },
            last_rate_budget: std::sync::Mutex::new(None),
            resolved_repo: std::sync::Mutex::new(None),
            resolved_account: std::sync::Mutex::new(None),
        }
    }

    /// The API base the adapter is bound to. Exposed for tests + the
    /// composition root's startup banner.
    pub fn api_base(&self) -> &str {
        &self.api_base
    }

    /// Whether a PAT was configured. Safe to surface (a bool, not the token).
    pub fn is_authenticated(&self) -> bool {
        self.auth.is_authenticated()
    }
}

#[async_trait]
impl GithubPort for GithubAdapter {
    /// Walk the five-step Earned-Trust gauntlet (ADR-019 §6) within the 250ms
    /// budget (I-5). The first arm that refuses is surfaced via
    /// `ProbeOutcome::Refused`; all-green returns `ProbeOutcome::Ok`.
    ///
    /// ### Step 01-03 BOOTSTRAP wiring
    ///
    /// The arms in `probe.rs` are pure — they consume the *outcome* of an I/O
    /// step and produce structured refusals. At this bootstrap step the live
    /// network arms (public reachability, private refusal, header presence)
    /// have not landed (Phase 03/04, SCR-*), so this `probe()` does the
    /// non-network work it CAN do safely at startup:
    ///
    /// - a pre-flight guard that an empty API base refuses (no host to probe);
    /// - the auth-mode arm, which does not require a live request to assert the
    ///   no-token-leak invariant on the structured event it would emit.
    ///
    /// The arm contracts are already pinned by `probe.rs` unit tests; the live
    /// I/O driver fills in around them without changing the arm signatures.
    /// This body performs real work (the guard + arm dispatch + the no-leak
    /// assertion) so `cargo xtask check-probes` classifies it `Accept`.
    fn probe(&self) -> ProbeOutcome {
        // Pre-flight: an empty API base cannot be probed. Surface as
        // GithubPublicApiUnreachable so the composition root refuses startup
        // with a clear reason (ADR-019 §6 step 1 class).
        if self.api_base.is_empty() {
            return refuse(
                ports::ProbeRefusalReason::GithubPublicApiUnreachable,
                "GitHub API base is empty; the public API cannot be reached".to_string(),
                serde_json::json!({"api_base": ""}),
            );
        }

        // Auth-mode arm (ADR-019 §6 step 3): at bootstrap we have not yet
        // validated a token against the live API, so `token_rejected` is
        // false (a set token is assumed valid until the live arm lands). The
        // structured event carries ONLY `is_authenticated` (a bool) — never
        // the token bytes (US-SCR-004 no-token-leak). The live driver in
        // Phase 03/04 replaces the `false` with the real 401-validation
        // outcome without changing this lift.
        let token_rejected = false;
        if let probe::ArmOutcome::Refused(r) = probe::check_auth_mode(token_rejected) {
            return ProbeOutcome::Refused {
                reason: r.reason,
                detail: r.detail,
                structured: r.structured,
            };
        }

        // Live network arms (public reachability, private refusal, rate-limit
        // header presence) wire in Phase 03/04. The pure arm contracts in
        // probe.rs are already pinned by unit tests; only the reqwest I/O glue
        // that feeds them moves. Bootstrap returns Ok once the non-network
        // checks pass.
        ProbeOutcome::Ok
    }

    /// Disambiguate `owner/repo` vs `user`; REFUSE private / non-existent
    /// targets with `GithubError::NotPublic` / `GithubError::NotFound`
    /// (public-data-only; WD-51 / I-SCR-2).
    ///
    /// `GET {base}/repos/{owner}/{repo}` for an `owner/repo` target, else
    /// `GET {base}/users/{user}`. Only PUBLIC read paths are ever hit
    /// (allowlist: `/repos/...`, `/users/...`) — there is no private
    /// surface (I-SCR-2). The HTTP status classifies the refusal.
    async fn resolve_target(&self, target: &str) -> Result<TargetKind, GithubError> {
        self.remember_resolved_account(None);
        match split_target(target) {
            ResolvedTarget::Repo { owner, repo } => {
                let path = format!("/repos/{owner}/{repo}");
                let body = self.get_public(&path, target).await?;
                if let Ok(mut resolved) = self.resolved_repo.lock() {
                    *resolved = Some((path, body));
                }
                Ok(TargetKind::Repo { owner, repo })
            }
            ResolvedTarget::User { user } => {
                // The ONE `/users/{user}` read of a person scrape (US-CPI-005 /
                // D-6): the auth/rate posture is taken from THIS response's
                // rate-limit headers, so no second profile read is needed.
                let path = format!("/users/{user}");
                let body = self.get_public(&path, target).await?;
                self.remember_resolved_account(
                    client::parse_account_profile(&body)
                        .ok()
                        .map(|account| (user.clone(), account)),
                );
                Ok(TargetKind::User { user })
            }
        }
    }

    /// Harvest the bounded public-signal set for a repo. Returns
    /// already-fetched `Signal`s ready for `scraper-domain::derive_candidates`.
    ///
    /// `GET {base}/repos/{owner}/{repo}` and reshape the response's
    /// `signals[]` into typed `Signal`s (the derivation is the pure
    /// `scraper-domain`'s job — the adapter only fetches + reshapes).
    async fn harvest_repo(&self, owner: &str, repo: &str) -> Result<Harvest, GithubError> {
        let target = format!("{owner}/{repo}");
        let path = format!("/repos/{owner}/{repo}");
        let body = match self.take_resolved_repo(&path) {
            Some(body) => body,
            None => self.get_public(&path, &target).await?,
        };
        // Public data only (I-SCR-2): the token may read a repo the public
        // cannot, and one may turn private between two reads.
        // A body that does not say is refused, never guessed (ADR-016 D1).
        if client::is_served_private(&body).map_err(GithubError::ApiShape)? {
            return Err(GithubError::NotPublic { target });
        }
        // The returned signals are ENTIRELY the product of REAL detection over
        // the live repo facts (`detect_signals`) — the synthetic `signals[]`
        // bridge is retired (RGSD-6). Each fact the five detectors read is
        // fetched from a public endpoint below, then `detect_signals` fires the
        // matching arm.
        // RGSD-2: probe `contents/Cargo.lock` (a SECOND public endpoint) and set
        // `cargo_lock_url` before detection. 200 => Some(file html_url) (a
        // committed Cargo.lock — the manifest is pinned); 404 => None (absent, a
        // total result, not an error). The pure `detect_signals` then fires the
        // `DependencyManifestPinned` arm iff the probe found the file (design
        // §2/§4). A rate-limit / auth failure on the probe propagates via `?`,
        // never silently read as "absent".
        let mut facts = client::parse_repo_facts(&body);
        // The file list GitHub serves is what the path rules read (ADR-015
        // D2, Place). When GitHub lists no files at all — an empty repo — the
        // ONE single-file probe of the root `Cargo.lock` runs instead; a 200
        // is the same root lockfile a listed `Cargo.lock` would be, and a 404
        // is a total answer, never an error.
        let tree_ref = facts.default_branch.as_deref().unwrap_or("HEAD");
        let listing = self.fetch_git_tree(owner, repo, tree_ref).await?;
        let tree_truncated = listing.as_ref().map(|tree| tree.truncated);
        // The files to read and the version to read them from both come from
        // this one answer (ADR-015 D3).
        let mut wanted = client::WantedFiles::default();
        let mut contents_ref = tree_ref.to_string();
        if let Some(tree) = listing {
            wanted = client::wanted_paths(&tree.wanted);
            // Read from the exact version the list named, so the text a rule
            // reads is the text that was listed. Without a `sha` the branch
            // name is all there is.
            if let Some(sha) = tree.sha {
                contents_ref = sha;
            }
            facts.tree_paths = tree.paths;
            facts.tree_truncated = tree.truncated;
        } else {
            facts.cargo_lock_url = self.content_exists(owner, repo, "Cargo.lock").await?;
        }
        // How much of the code each language is (ADR-015 D2, Share). An empty
        // answer leaves every share rule silent.
        facts.language_bytes = self.fetch_languages(owner, repo).await?;
        // The versions the repo published: half of what semantic-versioning
        // asks for, and read from THIS harvest, never assumed from an earlier
        // one (ADR-015 D2).
        facts.tags = self.fetch_tags(owner, repo).await?;
        // What the wanted files HOLD, in ONE request (ADR-015 D3). The query
        // is built from paths the tree already listed; a tree that lists none
        // of them is asked nothing, and misses nothing.
        let mut contents = if wanted.asked.is_empty() {
            // Nothing to ask for. When the limits are what left the list
            // empty, the scan still read less than the rules wanted, and the
            // page says so (ADR-015 D3).
            client::ContentsAnswer::Read {
                files: std::collections::BTreeMap::new(),
                cut_short: wanted.skipped > 0,
            }
        } else {
            self.fetch_file_contents(owner, repo, &contents_ref, &wanted, &target)
                .await?
        };
        // A shared `tsconfig` the limits left out is missed only when the root
        // one inherits from it; any other decides nothing (ADR-015 D3).
        if let client::ContentsAnswer::Read { files, cut_short } = &mut contents {
            *cut_short |= scraper_domain::a_skipped_base_decides(files, &wanted.skipped_bases);
        }
        // The coverage is read from the answer BEFORE the text moves into the
        // facts: the files are the largest thing a scan holds, and the
        // production container is small, so they are moved, never copied.
        let coverage =
            client::harvest_coverage(tree_truncated, !facts.language_bytes.is_empty(), &contents);
        facts.contents = match contents {
            client::ContentsAnswer::NotRead => scraper_domain::FileContents::NotRead,
            client::ContentsAnswer::Read { files, .. } => scraper_domain::FileContents::Read(files),
        };
        Ok(Harvest {
            signals: scraper_domain::detect_signals(&facts),
            coverage,
        })
    }

    /// ONE public `GET /repos/{o}/{r}/contributors?per_page=100` (DDD-2) —
    /// on the `/repos/...` public allowlist; raw rows, nothing filtered.
    async fn list_contributors(
        &self,
        owner: &str,
        repo: &str,
    ) -> Result<Vec<RawContributor>, GithubError> {
        let target = format!("{owner}/{repo}");
        let path = format!("/repos/{owner}/{repo}/contributors?per_page=100");
        let url = format!("{}{}", self.api_base, path);
        let response = self.send_get(&url).await?;
        let status = response.status().as_u16();
        let rate_budget_exhausted = response
            .headers()
            .get("x-ratelimit-remaining")
            .is_some_and(|remaining| remaining.as_bytes() == b"0");
        let body = response.bytes().await.map_err(|e| {
            GithubError::Network(format!("reading contributors from GitHub failed: {e}"))
        })?;
        classify_contributors(
            &ContributorsReply {
                status,
                rate_budget_exhausted,
                body: &body,
            },
            &target,
        )
    }

    /// `GET {base}/users/{user}` — the person's public profile.
    async fn read_person(&self, user: &str) -> Result<PersonProfile, GithubError> {
        let body = self.get_public(&format!("/users/{user}"), user).await?;
        Ok(client::parse_person_profile(&body, user))
    }

    /// `GET {base}/users/{login}` — the account a login names, strictly
    /// reshaped: no account number or login is `ApiShape` (fail closed).
    async fn read_account(&self, login: &str) -> Result<GithubAccountProfile, GithubError> {
        self.read_account_at(&format!("/users/{login}"), login)
            .await
    }

    /// `GET {base}/users/{login}/social_accounts` — the public social
    /// accounts of the profile, strictly reshaped: a body that is not an
    /// array of `{provider, url}` entries, or one over the decoded bound, is
    /// `ApiShape` (fail closed). One request, the same public allowlist,
    /// redirect policy and rate budget as the account read.
    async fn read_social_accounts(&self, login: &str) -> Result<Vec<SocialAccount>, GithubError> {
        let body = self
            .get_public(&format!("/users/{login}/social_accounts"), login)
            .await?;
        client::parse_social_accounts(&body).map_err(GithubError::ApiShape)
    }

    async fn read_person_orgs(&self, login: &str) -> Result<Vec<PublicOrg>, GithubError> {
        let body = self
            .get_public(&format!("/users/{login}/orgs?per_page=30"), login)
            .await?;
        client::parse_person_orgs(&body).map_err(GithubError::ApiShape)
    }

    async fn read_person_public_events(
        &self,
        login: &str,
    ) -> Result<PublicActivitySummary, GithubError> {
        let body = self
            .get_public(&format!("/users/{login}/events/public?per_page=100"), login)
            .await?;
        client::parse_person_public_events(&body, login).map_err(GithubError::ApiShape)
    }

    /// `GET {base}/user/{id}` — the account's current profile, whatever its
    /// login is now (UC-9). Same strict reshape as
    /// [`read_account`](Self::read_account).
    async fn read_person_by_id(&self, user_id: u64) -> Result<GithubAccountProfile, GithubError> {
        self.read_account_at(&format!("/user/{user_id}"), &user_id.to_string())
            .await
    }

    /// `GET {base}/users/{user}/repos?type=owner&sort=pushed&per_page=100` —
    /// the RAW owned-repo rows (one page; the pure core picks the top few).
    async fn list_owned_repos(&self, user: &str) -> Result<Vec<OwnedRepo>, GithubError> {
        let path = format!("/users/{user}/repos?type=owner&sort=pushed&per_page=100");
        let body = self.get_public(&path, user).await?;
        client::parse_owned_repos(&body).map_err(GithubError::ApiShape)
    }

    /// [`list_owned_repos`](Self::list_owned_repos)'s request, each row with
    /// its numeric repo and owner ids, following `Link: rel="next"` for up to
    /// [`client::LISTING_PAGE_LIMIT`] pages; a further page marks the listing
    /// truncated.
    async fn list_account_repos(&self, user: &str) -> Result<AccountRepoListing, GithubError> {
        let mut url = format!(
            "{}/users/{user}/repos?type=owner&sort=pushed&per_page={}",
            self.api_base,
            client::LISTING_PAGE_SIZE
        );
        let mut repos = Vec::new();
        for page in 1..=client::LISTING_PAGE_LIMIT {
            let (body, link) = self.get_public_page(&url, user).await?;
            repos.extend(client::parse_listed_repos(&body).map_err(GithubError::ApiShape)?);
            match client::next_page_url(&url, link.as_deref()).map_err(GithubError::ApiShape)? {
                None => break,
                Some(_) if page == client::LISTING_PAGE_LIMIT => {
                    return Ok(AccountRepoListing {
                        repos,
                        extent: ListingExtent::Truncated,
                    })
                }
                Some(next) => url = next,
            }
        }
        Ok(AccountRepoListing {
            repos,
            extent: ListingExtent::Complete,
        })
    }

    /// `GET {base}/repos/{owner}/{name}`: one request, at most one same-host
    /// redirect (a renamed or transferred repo, [`Self::send_get`]); the
    /// facts are read from the final body. 404 is `NotFound`, 403 a rate
    /// limit, and a body served as private is `NotPublic` (ADR-016 D1).
    async fn read_repo(&self, owner: &str, name: &str) -> Result<RepoFacts, GithubError> {
        let target = format!("{owner}/{name}");
        let body = self
            .get_public(&format!("/repos/{target}"), &target)
            .await?;
        if client::is_served_private(&body).map_err(GithubError::ApiShape)? {
            return Err(GithubError::NotPublic { target });
        }
        client::parse_repo_read(&body).map_err(GithubError::ApiShape)
    }

    /// `GET {base}/repos/{owner}/{name}` once, as
    /// [`read_repo`](GithubPort::read_repo) does, read for display as well
    /// as identity (ADR-014 D3). A body served as private is
    /// `NotPublic`: the page answers it exactly as it answers a missing
    /// repo, and publishes nothing of it.
    async fn read_repo_profile(&self, owner: &str, name: &str) -> Result<RepoProfile, GithubError> {
        let target = format!("{owner}/{name}");
        let body = self
            .get_public(&format!("/repos/{target}"), &target)
            .await?;
        match client::parse_repo_profile(&body).map_err(GithubError::ApiShape)? {
            client::RepoProfileRead::Public(profile) => Ok(*profile),
            client::RepoProfileRead::Private => Err(GithubError::NotPublic { target }),
        }
    }

    /// [`read_repo`](GithubPort::read_repo), then ALWAYS the authority file
    /// of the repo GitHub named (after any redirect), whatever the owner.
    async fn read_repo_authority(
        &self,
        owner: &str,
        name: &str,
    ) -> Result<RepoObservation, GithubError> {
        let facts = match self.read_repo(owner, name).await {
            Ok(facts) => facts,
            Err(gone) if gone.is_gone() => return Ok(RepoObservation::RepoNotFound),
            Err(unavailable) => return Err(unavailable),
        };
        let authority_file = self.read_authority_file(&facts.full_name).await?;
        Ok(client::observed_repo(facts, authority_file))
    }

    /// ADR-016 D1. Asks about at most [`ports::PUBLIC_REPOS_PER_REQUEST`]
    /// names per request and joins the answers; one failed request fails the
    /// whole answer, so a later batch's silence can never read as "the
    /// earlier names are all that is public".
    async fn public_repos(
        &self,
        names: &[ports::RepoName],
    ) -> Result<ports::PublicRepos, GithubError> {
        let mut joined = ports::PublicRepos::default();
        for batch in names.chunks(ports::PUBLIC_REPOS_PER_REQUEST) {
            let answer = self.public_repos_answer(batch).await?;
            joined.answered.extend(answer.answered);
            joined.public.extend(answer.public);
        }
        Ok(joined)
    }

    fn last_rate_budget(&self) -> Option<RateBudget> {
        self.last_rate_budget.lock().ok().and_then(|slot| *slot)
    }

    /// The strict account of the last resolved user body, when it was
    /// `user`'s and named an account — read from the cache, never fetched.
    fn resolved_account(&self, user: &str) -> Option<GithubAccountProfile> {
        let resolved = self.resolved_account.lock().ok()?;
        resolved
            .as_ref()
            .filter(|(resolved_user, _)| resolved_user == user)
            .map(|(_, account)| account.clone())
    }
}

impl GithubAdapter {
    /// Replace the resolved-user account (`None` clears it).
    fn remember_resolved_account(&self, account: Option<(String, GithubAccountProfile)>) {
        if let Ok(mut resolved) = self.resolved_account.lock() {
            *resolved = account;
        }
    }

    /// The body `resolve_target` read for `path`, if it was the last repo it
    /// resolved; taken, so it serves one harvest only.
    fn take_resolved_repo(&self, path: &str) -> Option<serde_json::Value> {
        let mut resolved = self.resolved_repo.lock().ok()?;
        match resolved.take() {
            Some((resolved_path, body)) if resolved_path == path => Some(body),
            other => {
                *resolved = other;
                None
            }
        }
    }

    /// `GET {base}/repos/{full_name}/contents/.github/openlore-authority`,
    /// no `ref`: the default branch only. 404 is
    /// [`AuthorityFile::Absent`]; any other refusal is classified as
    /// [`Self::get_public`] does, never read as absent.
    async fn read_authority_file(&self, full_name: &str) -> Result<AuthorityFile, GithubError> {
        let url = format!(
            "{}/repos/{full_name}/contents/{}",
            self.api_base,
            client::AUTHORITY_FILE_PATH
        );
        let response = self.send_get(&url).await?;
        let status = response.status();
        if status.is_success() {
            let body = json_body(response).await?;
            return client::parse_authority_file(&body).map_err(GithubError::ApiShape);
        }
        if status.as_u16() == 404 {
            return Ok(AuthorityFile::Absent);
        }
        Err(classify_refusal(response, full_name).await)
    }

    /// One public GET of an account profile, strictly reshaped
    /// ([`client::parse_account_profile`]).
    async fn read_account_at(
        &self,
        path: &str,
        target: &str,
    ) -> Result<GithubAccountProfile, GithubError> {
        let body = self.get_public(path, target).await?;
        client::parse_account_profile(&body).map_err(GithubError::ApiShape)
    }

    /// Issue one PUBLIC GET against `{api_base}{path}`, attaching the
    /// optional `Authorization: token <PAT>` header (the ONLY path the PAT
    /// bytes leave the adapter — never logged/echoed; US-SCR-004). The HTTP
    /// status classifies refusals into the railway-oriented [`GithubError`]
    /// surface; a 2xx body is returned as parsed JSON for the caller to
    /// reshape.
    ///
    /// `path` is always on the public allowlist (`/repos/...` or
    /// `/users/...`); there is no private surface (WD-51 / I-SCR-2).
    async fn get_public(&self, path: &str, target: &str) -> Result<serde_json::Value, GithubError> {
        let url = format!("{}{}", self.api_base, path);
        let response = self.send_get(&url).await?;

        let status = response.status();
        if status.is_success() {
            return json_body(response).await;
        }

        // A non-2xx status is a refusal: read its body and classify it. This
        // is still a PUBLIC endpoint (`/repos/...` or `/users/...`); no private
        // surface is ever reached.
        Err(classify_refusal(response, target).await)
    }

    /// [`get_public`](Self::get_public) on a full `url` (one listing page),
    /// with the response's `Link` header.
    async fn get_public_page(
        &self,
        url: &str,
        target: &str,
    ) -> Result<(serde_json::Value, Option<String>), GithubError> {
        let response = self.send_get(url).await?;
        if !response.status().is_success() {
            return Err(classify_refusal(response, target).await);
        }
        let link = response
            .headers()
            .get(reqwest::header::LINK)
            .and_then(|value| value.to_str().ok())
            .map(str::to_string);
        Ok((json_body(response).await?, link))
    }

    /// Issue one PUBLIC GET against `{api_base}{url_path}`, attaching the
    /// optional `Authorization: token <PAT>` header (the ONLY path the PAT
    /// bytes leave the adapter — never logged/echoed; US-SCR-004). Shared by
    /// [`get_public`](Self::get_public) and
    /// [`content_exists`](Self::content_exists) so the client-build + auth-header
    /// wiring lives in ONE place; each caller classifies the RESPONSE per its own
    /// railway rules (a 404 is a refusal for `get_public`, but "absent" for
    /// `content_exists`).
    ///
    /// Follows at most ONE redirect, and only on the same host (N-2): a
    /// redirect to another host, or a second redirect, is refused as
    /// [`GithubError::ApiShape`] so the caller records nothing.
    async fn send_get(&self, url: &str) -> Result<reqwest::Response, GithubError> {
        let client = client::build_client()
            .map_err(|e| GithubError::Network(format!("could not build HTTP client: {e}")))?;
        let response = self.send_get_once(&client, url).await?;
        let Some(location) = redirect_location(&response) else {
            return Ok(response);
        };
        let target = client::redirect_target(url, &location).ok_or_else(|| {
            GithubError::ApiShape(format!(
                "GitHub forwarded {url} to another host; not followed"
            ))
        })?;
        let forwarded = self.send_get_once(&client, &target).await?;
        match redirect_location(&forwarded) {
            None => Ok(forwarded),
            Some(_) => Err(GithubError::ApiShape(format!(
                "GitHub forwarded {url} more than once; not followed"
            ))),
        }
    }

    /// Exactly one GET, no redirect followed.
    async fn send_get_once(
        &self,
        client: &reqwest::Client,
        url: &str,
    ) -> Result<reqwest::Response, GithubError> {
        let mut request = client.get(url);
        if let Some(header) = self.auth.authorization_header() {
            request = request.header(reqwest::header::AUTHORIZATION, header);
        }
        let response = request
            .send()
            .await
            .map_err(|e| GithubError::Network(format!("request to GitHub failed: {e}")))?;
        self.observe_rate_budget(response.headers());
        if response.status() == reqwest::StatusCode::OK {
            self.observe_auth_report(response.headers());
        }
        Ok(response)
    }

    /// Record the auth/rate-budget posture (ADR-019 §5) a 200 reported in its
    /// `x-ratelimit-limit` / `x-ratelimit-remaining` headers. A response
    /// without both headers leaves an earlier report in place: the last 200
    /// carrying both headers wins. The token is NEVER recorded — an AuthReport carries only the budget numbers.
    fn observe_auth_report(&self, headers: &reqwest::header::HeaderMap) {
        let header = |name: &str| headers.get(name).and_then(|v| v.to_str().ok());
        if let (Some(limit), Some(remaining)) =
            (header("x-ratelimit-limit"), header("x-ratelimit-remaining"))
        {
            record_auth_report(client::auth_report_of(
                self.auth.is_authenticated(),
                Some(limit),
                Some(remaining),
            ));
        }
    }

    /// Remember the rate budget a response reported, when it reported one.
    fn observe_rate_budget(&self, headers: &reqwest::header::HeaderMap) {
        let observed = rate_budget_of(
            headers
                .get("x-ratelimit-remaining")
                .and_then(|v| v.to_str().ok()),
            headers
                .get("x-ratelimit-reset")
                .and_then(|v| v.to_str().ok()),
        );
        if let (Some(budget), Ok(mut slot)) = (observed, self.last_rate_budget.lock()) {
            *slot = Some(budget);
        }
    }

    /// Probe whether a public repo commits a file at `path` (RGSD-2). Issues
    /// `GET {api_base}/repos/{owner}/{repo}/contents/{path}` and reads the
    /// SPIKE-verified presence contract:
    ///
    /// - **2xx** => `Ok(Some(html_url))` — the file is present; the committed
    ///   file's public `html_url` (read from the body, or reconstructed) becomes
    ///   the `DependencyManifestPinned` signal's `source_url` (design §3);
    /// - **404** => `Ok(None)` — the file is ABSENT. Absent is NOT an error: a
    ///   repo without the file is a perfectly valid public repo, so the probe is
    ///   a TOTAL, railway-oriented result (the negative guardrail relies on this);
    /// - any OTHER status => the SAME [`GithubError`] classification
    ///   `get_public` uses (403 => `RateLimited`, 401 => `TokenRejected`,
    ///   transport => `Network`) so a rate-limit / auth failure mid-harvest is
    ///   surfaced, never silently read as "absent".
    ///
    /// The path is on the public allowlist (`/repos/...`); no private surface is
    /// reached (WD-51 / I-SCR-2). The token is NEVER logged (US-SCR-004).
    async fn content_exists(
        &self,
        owner: &str,
        repo: &str,
        path: &str,
    ) -> Result<Option<String>, GithubError> {
        let url = format!("{}/repos/{owner}/{repo}/contents/{path}", self.api_base);
        let response = self.send_get(&url).await?;

        let status = response.status();
        if status.is_success() {
            let body = response
                .json::<serde_json::Value>()
                .await
                .map_err(|e| GithubError::ApiShape(format!("contents body was not JSON: {e}")))?;
            return Ok(Some(client::content_html_url(&body, owner, repo, path)));
        }

        // 404 = absent (a total result, NOT an error) — the whole point of the
        // probe. Every other non-2xx is a real failure classified exactly as
        // get_public does (rate-limit / auth / shape), never read as "absent".
        if status.as_u16() == 404 {
            return Ok(None);
        }
        let target = format!("{owner}/{repo}");
        Err(classify_refusal(response, &target).await)
    }

    /// Fetch a repo's recursive git tree (`GET /repos/{o}/{r}/git/trees/{ref}?recursive=1`).
    /// 404 or 409 (empty repo / legacy fake) returns `Ok(None)`. Rate-limit/auth/network errors propagate.
    async fn fetch_git_tree(
        &self,
        owner: &str,
        repo: &str,
        git_ref: &str,
    ) -> Result<Option<client::GitTree>, GithubError> {
        let url = format!(
            "{}/repos/{owner}/{repo}/git/trees/{git_ref}?recursive=1",
            self.api_base
        );
        let response = self.send_get(&url).await?;
        let status = response.status();
        if status.is_success() {
            let body = response
                .json::<serde_json::Value>()
                .await
                .map_err(|e| GithubError::ApiShape(format!("git tree body was not JSON: {e}")))?;
            return Ok(client::parse_git_tree(&body));
        }
        if status == reqwest::StatusCode::NOT_FOUND || status == reqwest::StatusCode::CONFLICT {
            return Ok(None);
        }
        let target = format!("{owner}/{repo}");
        Err(classify_refusal(response, &target).await)
    }

    /// Fetch `/repos/{o}/{r}/tags?per_page=100` — the version tags the repo
    /// published (ADR-015 D2). 404 returns `Ok(Vec::new())`: a repo with no
    /// tags is a valid public repo, and an empty list is silence.
    async fn fetch_tags(&self, owner: &str, repo: &str) -> Result<Vec<String>, GithubError> {
        let url = format!("{}/repos/{owner}/{repo}/tags?per_page=100", self.api_base);
        let response = self.send_get(&url).await?;
        let status = response.status();
        if status.is_success() {
            let body = response
                .json::<serde_json::Value>()
                .await
                .map_err(|e| GithubError::ApiShape(format!("tags body was not JSON: {e}")))?;
            return Ok(client::parse_tags(&body));
        }
        if status == reqwest::StatusCode::NOT_FOUND {
            return Ok(Vec::new());
        }
        let target = format!("{owner}/{repo}");
        Err(classify_refusal(response, &target).await)
    }

    /// The ONE gate read (ADR-016 D1): `POST {base}/graphql` asking, for
    /// each name, whether GitHub serves a public repo under exactly it.
    ///
    /// Every name travels as a GraphQL VARIABLE. Unlike the contents read,
    /// a failure here is an ERROR and never an empty answer: an empty map
    /// means "GitHub answered, and none of these is public", which a caller
    /// would show pages by. Without a token GraphQL answers 401, so no token
    /// is `TokenRejected` — the gate then confirms nothing and every name
    /// stays hidden.
    async fn public_repos_answer(
        &self,
        names: &[ports::RepoName],
    ) -> Result<ports::PublicRepos, GithubError> {
        let Some(authorization) = self.auth.authorization_header() else {
            return Err(GithubError::TokenRejected);
        };
        let request = client::public_repos_query(names);
        let client = client::build_client()
            .map_err(|e| GithubError::Network(format!("could not build HTTP client: {e}")))?;
        let response = client
            .post(format!("{}/graphql", self.api_base))
            .header(reqwest::header::AUTHORIZATION, authorization)
            .json(&serde_json::json!({
                "query": request.query,
                "variables": client::public_repos_variables(names),
            }))
            .send()
            .await
            .map_err(|e| GithubError::Network(format!("public repo gate: {e}")))?;
        // The token never reaches a log: only the answer is read.
        let status = response.status();
        if !status.is_success() {
            let target = format!("{} repo names", names.len());
            return Err(classify_refusal(response, &target).await);
        }
        let body = response.json::<serde_json::Value>().await.map_err(|e| {
            GithubError::ApiShape(format!("public repo gate body was not JSON: {e}"))
        })?;
        client::read_public_repos(&body, &request.aliases)
            .map_err(|why| GithubError::ApiShape(format!("public repo gate: {why}")))
    }

    /// The ONE contents read of a scan (ADR-015 D3): `POST {base}/graphql`
    /// asking for `isPrivate` and the text of every wanted path.
    ///
    /// Owner, name and every path travel as GraphQL VARIABLES, so a file whose
    /// name carries a quote or a brace cannot rewrite the query. GraphQL has
    /// its OWN hourly budget, so this answer's rate headers are deliberately
    /// NOT observed: they must never overwrite the REST budget that gates
    /// public scans (ADR-015 D3).
    ///
    /// A failure of any kind — no token, a refusal, a body that is not the
    /// documented answer, or an answer carrying errors — is `NotRead`, never an
    /// error: the path rules still hold and the content rules stay silent. A
    /// PRIVATE answer is the one refusal (I-SCR-2).
    async fn fetch_file_contents(
        &self,
        owner: &str,
        repo: &str,
        git_ref: &str,
        wanted: &client::WantedFiles,
        target: &str,
    ) -> Result<client::ContentsAnswer, GithubError> {
        let Some(authorization) = self.auth.authorization_header() else {
            // GraphQL needs a token; without one the request is never made.
            return Ok(client::ContentsAnswer::NotRead);
        };
        let request = client::contents_query(git_ref, &wanted.asked);
        let client = client::build_client()
            .map_err(|e| GithubError::Network(format!("could not build HTTP client: {e}")))?;
        let answer = client
            .post(format!("{}/graphql", self.api_base))
            .header(reqwest::header::AUTHORIZATION, authorization)
            .json(&serde_json::json!({
                "query": request.query,
                "variables": client::contents_variables(owner, repo, &request.expressions),
            }))
            .send()
            .await;
        // The token never reaches a log: only the answer is read.
        let Ok(response) = answer else {
            return Ok(client::ContentsAnswer::NotRead);
        };
        if !response.status().is_success() {
            return Ok(client::ContentsAnswer::NotRead);
        }
        // The answer is read through a ceiling: the body is hostile input of
        // unknown length, the container is small, and a body past this length
        // is not the answer to a read bounded by MAX_TOTAL_BYTES (ADR-015 D3).
        let mut body_bytes: Vec<u8> = Vec::new();
        let mut response = response;
        loop {
            match response.chunk().await {
                Err(_) => return Ok(client::ContentsAnswer::NotRead),
                Ok(None) => break,
                Ok(Some(chunk)) => {
                    if body_bytes.len() + chunk.len() > MAX_CONTENTS_BODY_BYTES {
                        return Ok(client::ContentsAnswer::NotRead);
                    }
                    body_bytes.extend_from_slice(&chunk);
                }
            }
        }
        let Ok(body) = serde_json::from_slice::<serde_json::Value>(&body_bytes) else {
            return Ok(client::ContentsAnswer::NotRead);
        };
        client::read_contents(&body, &request.aliases, wanted.skipped > 0).map_err(|()| {
            GithubError::NotPublic {
                target: target.to_string(),
            }
        })
    }

    /// Fetch `/repos/{o}/{r}/languages`. 404 returns `Ok(Vec::new())`.
    async fn fetch_languages(
        &self,
        owner: &str,
        repo: &str,
    ) -> Result<Vec<(String, u64)>, GithubError> {
        let url = format!("{}/repos/{owner}/{repo}/languages", self.api_base);
        let response = self.send_get(&url).await?;
        let status = response.status();
        if status.is_success() {
            let body = response
                .json::<serde_json::Value>()
                .await
                .map_err(|e| GithubError::ApiShape(format!("languages body was not JSON: {e}")))?;
            return Ok(client::parse_languages(&body));
        }
        if status == reqwest::StatusCode::NOT_FOUND {
            return Ok(Vec::new());
        }
        let target = format!("{owner}/{repo}");
        Err(classify_refusal(response, &target).await)
    }
}

/// A `<target>` split into the kind the resolve/harvest paths need.
enum ResolvedTarget {
    Repo { owner: String, repo: String },
    User { user: String },
}

/// Split an `owner/repo` target into [`ResolvedTarget::Repo`]; a bare token
/// (no `/`) into [`ResolvedTarget::User`]. Mirrors `FakeGithub::resolve_kind`
/// so the adapter + the double agree on the disambiguation rule.
fn split_target(target: &str) -> ResolvedTarget {
    match target.split_once('/') {
        Some((owner, repo)) => ResolvedTarget::Repo {
            owner: owner.to_string(),
            repo: repo.to_string(),
        },
        None => ResolvedTarget::User {
            user: target.to_string(),
        },
    }
}

/// Classify a non-2xx HTTP status + its refusal body into the railway-oriented
/// [`GithubError`]. PURE — a value-in / value-out transform of the
/// already-fetched status + body, so the classification is testable without any
/// network.
///
/// A 404 is split by the body discriminator (WD-51 / I-SCR-2; SG-5):
///
/// - 404 + `private: true` => [`GithubError::NotPublic`] — the public API 404s
///   a private repo to avoid leaking its existence; the `private` marker is the
///   only honest signal that the refusal is a private/inaccessible cause, so the
///   CLI can reassure "the scraper only reads public data" rather than the
///   generic not-found message. Public-data-only stays STRUCTURAL: this is a
///   classification of a PUBLIC-endpoint refusal, NOT a private endpoint call.
/// - any other 404 (no `private` marker, or `private: false`) =>
///   [`GithubError::NotFound`] — the conservative not-found cause.
///
/// 403 is rate-budget exhaustion; 401 is a rejected token (the value is NEVER
/// echoed — US-SCR-004).
fn classify_status(status: u16, body: &serde_json::Value, target: &str) -> GithubError {
    match status {
        404 if is_private_refusal(body) => GithubError::NotPublic {
            target: target.to_string(),
        },
        404 => GithubError::NotFound {
            target: target.to_string(),
        },
        403 => GithubError::RateLimited {
            authenticated: false,
        },
        401 => GithubError::TokenRejected,
        // A 5xx is GitHub itself failing to answer, not contract drift. It
        // is a variant of its own only so a log can label it as such; it
        // says exactly what it said before and every caller treats it as
        // the shape error it was.
        server @ 500..=599 => GithubError::Unavailable {
            status: server,
            target: target.to_string(),
        },
        other => GithubError::ApiShape(format!("unexpected HTTP status {other} for {target}")),
    }
}

/// The observed reply to `GET /repos/{o}/{r}/contributors`, read off the wire
/// BEFORE classification so [`classify_contributors`] stays pure.
struct ContributorsReply<'a> {
    status: u16,
    /// `x-ratelimit-remaining: 0` — GitHub's documented rate-limit marker,
    /// the ONLY thing separating a rate-limit 403 from a too-large 403.
    rate_budget_exhausted: bool,
    body: &'a [u8],
}

/// Classify a contributors reply (contributor-philosophy-inference DDD-14 /
/// UC-2 / DDD-15). PURE — status, rate-limit marker and body in; the RAW rows
/// or the railway [`GithubError`] out:
///
/// - **204** => [`GithubError::ContributorsUnavailable`] (`empty`) — GitHub's
///   documented reply for a repository with no commits yet;
/// - **2xx** => the strictly parsed rows (a malformed row / non-array body is
///   [`GithubError::ApiShape`] — no partial list ever leaves the adapter);
/// - **403 carrying GitHub's "too large" message and NOT the rate-limit
///   marker** => [`GithubError::ContributorsUnavailable`] (`too large`);
/// - any other refusal => the shared [`classify_status`] (ADR-019: 403 rate
///   limit, 401 rejected token — the token never echoed).
fn classify_contributors(
    reply: &ContributorsReply<'_>,
    target: &str,
) -> Result<Vec<RawContributor>, GithubError> {
    let unavailable = |reason: &str| GithubError::ContributorsUnavailable {
        target: target.to_string(),
        reason: reason.to_string(),
    };
    let body = serde_json::from_slice::<serde_json::Value>(reply.body);
    match reply.status {
        204 => Err(unavailable(EMPTY_REPOSITORY)),
        200..=299 => {
            let body = body
                .map_err(|e| GithubError::ApiShape(format!("response body was not JSON: {e}")))?;
            client::parse_contributors(&body).map_err(GithubError::ApiShape)
        }
        status => {
            let body = body.unwrap_or_else(|_| serde_json::json!({}));
            if status == 403 && !reply.rate_budget_exhausted && is_too_large_refusal(&body) {
                Err(unavailable(TOO_LARGE_TO_LIST))
            } else {
                Err(classify_status(status, &body, target))
            }
        }
    }
}

/// Bytes one contents answer may carry and still be decoded (ADR-015 D3). The
/// read asks for at most [`client::MAX_TOTAL_BYTES`] of file text; JSON
/// escaping and the answer's own structure cannot plausibly quadruple that, so
/// a body past this length is not the answer to this read.
const MAX_CONTENTS_BODY_BYTES: usize = 4 * 1024 * 1024;

/// The named reason for an empty repository (204) — no contributors yet.
const EMPTY_REPOSITORY: &str = "the repository is empty (no contributors yet)";

/// The named reason for GitHub's "too large to list contributors" 403.
const TOO_LARGE_TO_LIST: &str = "the contributor list is too large for GitHub to list";

/// Whether a 403 body is GitHub's documented "contributor list is too large"
/// refusal (not a rate limit). Pure inspection of the `message` field.
fn is_too_large_refusal(body: &serde_json::Value) -> bool {
    body.get("message")
        .and_then(serde_json::Value::as_str)
        .is_some_and(|message| message.contains("too large"))
}

/// GitHub's own sign-in side (ADR-003 §1), as its own adapter beside
/// [`GithubAdapter`]: it holds the app's OAuth client secret and NO server
/// PAT, so by construction no request it makes can carry the PAT, and the
/// user access token it buys is spent on ONE identity read inside
/// [`Self::identity_of_code`] and dropped there — no field holds it and no
/// method answers it.
pub struct GithubIdentityOAuth {
    /// Where the authorize screen and the exchange live (`https://github.com`
    /// or the test seam). No trailing slash.
    oauth_base: String,
    /// Where the one identity read goes: the API base, not the sign-in side.
    api_base: String,
    /// The app's public client id.
    client_id: String,
    /// The app's client secret: sent ONLY in the exchange's request body,
    /// never logged (no accessor renders it).
    client_secret: String,
}

impl GithubIdentityOAuth {
    /// The sign-in side bound to these bases and this app.
    pub fn new(
        oauth_base: impl Into<String>,
        api_base: impl Into<String>,
        client_id: impl Into<String>,
        client_secret: impl Into<String>,
    ) -> Self {
        Self {
            oauth_base: client::strip_trailing_slashes(oauth_base.into()),
            api_base: client::strip_trailing_slashes(api_base.into()),
            client_id: client_id.into(),
            client_secret: client_secret.into(),
        }
    }

    /// The ONE exchange: this code, named with the app's id and secret, buys
    /// one user access token. `Accept: application/json` is what makes the
    /// endpoint answer JSON rather than a form body.
    async fn user_token(
        &self,
        http: &reqwest::Client,
        code: &str,
        redirect_uri: &str,
    ) -> Result<String, GithubError> {
        let response = http
            .post(format!("{}/login/oauth/access_token", self.oauth_base))
            .header(reqwest::header::ACCEPT, "application/json")
            .form(&[
                ("client_id", self.client_id.as_str()),
                ("client_secret", self.client_secret.as_str()),
                ("code", code),
                ("redirect_uri", redirect_uri),
            ])
            .send()
            .await
            .map_err(|e| GithubError::Network(format!("the exchange with GitHub failed: {e}")))?;
        if !response.status().is_success() {
            return Err(GithubError::Network(format!(
                "GitHub answered the exchange with {}",
                response.status().as_u16()
            )));
        }
        let body = json_body(response).await?;
        client::parse_access_token(&body).map_err(GithubError::ApiShape)
    }
}

#[async_trait]
impl ports::GithubIdentityOAuthPort for GithubIdentityOAuth {
    fn authorize_url(&self, state: &str, redirect_uri: &str) -> String {
        client::authorize_url(&self.oauth_base, &self.client_id, state, redirect_uri)
    }

    async fn identity_of_code(
        &self,
        code: &str,
        redirect_uri: &str,
    ) -> Result<GithubAccountProfile, GithubError> {
        let http = client::build_client()
            .map_err(|e| GithubError::Network(format!("could not build HTTP client: {e}")))?;
        // The token lives for these few lines only: one read of the account
        // it belongs to, then it is dropped with this scope (ADR-003 §1).
        let token = self.user_token(&http, code, redirect_uri).await?;
        let url = format!("{}/user", self.api_base);
        let response = http
            .get(&url)
            .header(reqwest::header::ACCEPT, "application/vnd.github+json")
            .header(reqwest::header::AUTHORIZATION, format!("token {token}"))
            .send()
            .await
            .map_err(|e| GithubError::Network(format!("request to GitHub failed: {e}")))?;
        if !response.status().is_success() {
            return Err(classify_refusal(response, "the approving account").await);
        }
        let body = json_body(response).await?;
        client::parse_account_profile(&body).map_err(GithubError::ApiShape)
    }
}

/// A 2xx body as JSON; anything else is a response-shape change.
async fn json_body(response: reqwest::Response) -> Result<serde_json::Value, GithubError> {
    response
        .json::<serde_json::Value>()
        .await
        .map_err(|e| GithubError::ApiShape(format!("response body was not JSON: {e}")))
}

/// Read a non-2xx refusal body, then classify it into the railway-oriented
/// [`GithubError`]. Shared by [`GithubAdapter::get_public`] and
/// [`GithubAdapter::content_exists`] so the "read the refusal body, then
/// classify" tail lives in ONE place (each caller already peeled off its own
/// success / 404-absent arm before delegating here).
///
/// The body carries the 404 discriminator [`classify_status`] uses to tell a
/// private target (404 + `private: true`) from a plain not-found — the public
/// API serves the SAME 404 status for both, so the body is the only honest
/// signal (WD-51 / I-SCR-2). A body that fails to parse degrades to an empty
/// object, so an unrecognized refusal stays on the conservative `NotFound` arm
/// (never silently treated as a successful empty harvest). The token is NEVER
/// echoed (US-SCR-004).
async fn classify_refusal(response: reqwest::Response, target: &str) -> GithubError {
    let status_code = response.status().as_u16();
    let body = response
        .json::<serde_json::Value>()
        .await
        .unwrap_or_else(|_| serde_json::json!({}));
    classify_status(status_code, &body, target)
}

/// The `Location` of a redirect response; `None` for any other response.
fn redirect_location(response: &reqwest::Response) -> Option<String> {
    if !response.status().is_redirection() {
        return None;
    }
    Some(
        response
            .headers()
            .get(reqwest::header::LOCATION)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string(),
    )
}

/// Whether a refusal body marks a PRIVATE/inaccessible target — the `private`
/// discriminator the public API surfaces alongside its existence-hiding 404
/// (WD-51 / I-SCR-2). `true` only when the body carries `private: true`; a
/// missing marker or `private: false` is NOT a private refusal (it stays on the
/// conservative `NotFound` arm). Reading a body field is a pure inspection — no
/// private endpoint is ever called to obtain it.
fn is_private_refusal(body: &serde_json::Value) -> bool {
    body.get("private").and_then(serde_json::Value::as_bool) == Some(true)
}

/// Lift a refusal-arm shape into a `ProbeOutcome::Refused`. Pulled out so the
/// `probe()` body's refusal paths are a single intention-revealing call.
fn refuse(
    reason: ports::ProbeRefusalReason,
    detail: String,
    structured: serde_json::Value,
) -> ProbeOutcome {
    ProbeOutcome::Refused {
        reason,
        detail,
        structured,
    }
}

// -----------------------------------------------------------------------------
// Inner-TDD unit tests — constructor + seam wiring + probe lift + scaffold pins.
//
// The live harvest paths (real resolve_target / harvest over reqwest) are
// integration territory and land per the SCR-* scenarios in Phase 03/04. The
// tests below cover the adapter's bootstrap-observable surface: API-base seam
// resolution, the probe()'s non-network lift behavior + no-token-leak, and the
// `// SCAFFOLD: true` panic pins that prove the harvest bodies are deferred.
// -----------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    /// A local GitHub that answers every request with `status` and `body`,
    /// after it has read the whole request.
    fn answering(status: u16, body: Vec<u8>) -> String {
        use std::io::{BufRead, BufReader, Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        let base = format!("http://{}", listener.local_addr().expect("addr"));
        std::thread::spawn(move || {
            for mut stream in listener.incoming().flatten() {
                let mut reader = BufReader::new(stream.try_clone().expect("clone"));
                let (mut line, mut length) = (String::new(), 0_u64);
                while reader.read_line(&mut line).is_ok_and(|n| n > 2) {
                    if let Some(value) = line.to_lowercase().strip_prefix("content-length:") {
                        length = value.trim().parse().unwrap_or(0);
                    }
                    line.clear();
                }
                let _ = std::io::copy(&mut reader.take(length), &mut std::io::sink());
                let head = format!(
                    "HTTP/1.1 {status} X\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(head.as_bytes());
                let _ = stream.write_all(&body);
            }
        });
        base
    }

    /// ADR-015 D3: the contents answer is read through a ceiling. An answer of
    /// exactly 4 MiB is read; one byte more is "not read", which claims and
    /// withdraws nothing.
    #[tokio::test]
    async fn a_contents_answer_past_four_mebibytes_is_not_read() {
        for (length, skipped, is_read) in [
            (4_194_304, 0, true),
            (4_194_305, 0, false),
            (4_194_304, 1, true),
        ] {
            let wanted = client::WantedFiles {
                asked: vec!["README.md".to_string()],
                skipped,
                ..Default::default()
            };
            let mut body = br#"{"data":{"repository":{"isPrivate":false,"nameWithOwner":"o/r","f0":{"text":"hi","isTruncated":false,"isBinary":false,"byteSize":2}}}}"#.to_vec();
            body.resize(length, b' ');
            let answer = GithubAdapter::with_token(answering(200, body), "t")
                .fetch_file_contents("o", "r", "HEAD", &wanted, "o/r")
                .await
                .expect("a public answer");
            // A file the limits left out makes the answer a partial one.
            let expected = |cut_short| client::ContentsAnswer::Read {
                files: [("README.md".to_string(), "hi".to_string())].into(),
                cut_short,
            };
            let expected = match is_read {
                true => expected(skipped > 0),
                false => client::ContentsAnswer::NotRead,
            };
            assert_eq!(answer, expected, "{length} bytes, {skipped} skipped");
        }
    }

    /// ADR-015 D2: a repo GitHub lists no tags for has none, and any other
    /// refusal is an error, never "no tags".
    #[tokio::test]
    async fn only_a_missing_tag_list_is_an_empty_one() {
        let tags = |status| async move {
            GithubAdapter::for_api_base(answering(status, b"{}".to_vec()))
                .fetch_tags("o", "r")
                .await
        };
        assert_eq!(tags(404).await, Ok(Vec::new()));
        assert!(tags(500).await.is_err());
    }

    /// `for_api_base` strips trailing slashes so path joins do not
    /// double-slash (mirrors the PDS adapter's `normalize_endpoint`).
    #[test]
    fn for_api_base_strips_trailing_slashes() {
        let adapter = GithubAdapter::for_api_base("https://fake.test/");
        assert_eq!(adapter.api_base(), "https://fake.test");
    }

    /// A non-empty API base + no rejected token returns `ProbeOutcome::Ok` at
    /// the bootstrap step (live network arms land Phase 03/04). The arm
    /// contracts themselves are pinned by probe.rs unit tests.
    #[test]
    fn probe_returns_ok_when_api_base_present_bootstrap() {
        let adapter = GithubAdapter::for_api_base("https://fake.test");
        assert!(matches!(adapter.probe(), ProbeOutcome::Ok));
    }

    /// Pre-flight: an empty API base refuses the probe with
    /// `GithubPublicApiUnreachable` (no host to reach).
    #[test]
    fn probe_refuses_when_api_base_is_empty() {
        let adapter = GithubAdapter::for_api_base("");
        match adapter.probe() {
            ProbeOutcome::Refused {
                reason, structured, ..
            } => {
                assert_eq!(
                    reason,
                    ports::ProbeRefusalReason::GithubPublicApiUnreachable
                );
                // No-token-leak: the refusal payload never carries a token.
                let rendered = structured.to_string();
                assert!(
                    !rendered.contains("ghp_"),
                    "probe event must not leak a token: {rendered}"
                );
            }
            ProbeOutcome::Ok => panic!("expected refusal for empty API base"),
        }
    }

    /// `split_target` disambiguates `owner/repo` (Repo) from a bare token
    /// (User), mirroring `FakeGithub::resolve_kind` so the adapter + double
    /// agree on the resolve path. Pure decomposition of `resolve_target`'s
    /// GREEN body — the live HTTP disambiguation in SG-1 / SG-3 relies on it.
    #[test]
    fn split_target_disambiguates_repo_from_user() {
        match split_target("rust-lang/cargo") {
            ResolvedTarget::Repo { owner, repo } => {
                assert_eq!(owner, "rust-lang");
                assert_eq!(repo, "cargo");
            }
            ResolvedTarget::User { .. } => panic!("owner/repo must resolve as Repo"),
        }
        match split_target("torvalds") {
            ResolvedTarget::User { user } => assert_eq!(user, "torvalds"),
            ResolvedTarget::Repo { .. } => panic!("a bare token must resolve as User"),
        }
    }
    /// `classify_status` maps HTTP refusal statuses onto the railway-oriented
    /// `GithubError` surface; the 401 path NEVER echoes a token value
    /// (US-SCR-004 no-token-leak).
    #[test]
    fn classify_status_maps_refusals_without_leaking_a_token() {
        let empty = serde_json::json!({});
        assert!(matches!(
            classify_status(404, &empty, "ghost-org/ghost-repo"),
            GithubError::NotFound { .. }
        ));
        assert!(matches!(
            classify_status(403, &empty, "torvalds"),
            GithubError::RateLimited {
                authenticated: false
            }
        ));
        let rejected = classify_status(401, &empty, "rust-lang/cargo");
        assert!(matches!(rejected, GithubError::TokenRejected));
        assert!(
            !rejected.to_string().contains("ghp_"),
            "TokenRejected must never echo a token value"
        );
    }

    /// SG-5 / 03-05: a 404 whose body carries the `private: true`
    /// discriminator is the private/inaccessible cause — classified
    /// `GithubError::NotPublic` (not `NotFound`) so the CLI reassures "the
    /// scraper only reads public data" (WD-51 / I-SCR-2). A BARE 404 (no
    /// `private` marker) stays `NotFound`: the two refusals are distinguished
    /// ONLY by the body discriminator, never by a private endpoint call
    /// (public-data-only is structural; KPI-SCR-4).
    #[test]
    fn classify_status_distinguishes_private_target_from_not_found() {
        // A private repo: 404 + `private: true` body => NotPublic, target named.
        let private_body = serde_json::json!({ "message": "Not Found", "private": true });
        match classify_status(404, &private_body, "acme-corp/secret-repo") {
            GithubError::NotPublic { target } => {
                assert_eq!(
                    target, "acme-corp/secret-repo",
                    "NotPublic must name the refused target (WD-51)"
                );
            }
            other => panic!("a 404 with private:true must classify NotPublic, got {other:?}"),
        }
        assert!(
            classify_status(404, &private_body, "acme-corp/secret-repo")
                .to_string()
                .contains("only reads public data"),
            "the NotPublic Display must carry the public-data-only reassurance"
        );

        // A bare 404 (no `private` marker) is the not-found cause => NotFound.
        let plain_404 = serde_json::json!({ "message": "Not Found" });
        assert!(
            matches!(
                classify_status(404, &plain_404, "ghost-org/ghost-repo"),
                GithubError::NotFound { .. }
            ),
            "a bare 404 (no private discriminator) must stay NotFound"
        );

        // A `private: false` marker is NOT a private refusal => NotFound.
        let not_private = serde_json::json!({ "message": "Not Found", "private": false });
        assert!(
            matches!(
                classify_status(404, &not_private, "ghost-org/ghost-repo"),
                GithubError::NotFound { .. }
            ),
            "private:false must not be misread as a private refusal"
        );
    }

    /// The `/contributors` reply classification (DDD-14 / UC-2 / DDD-15):
    /// the two NON-fatal notices (too-large 403, empty 204) are told apart
    /// from the FATAL refusals (rate-limit 403, 401, shape drift) that must
    /// abort the scrape before any link write.
    fn contributors_reply(
        status: u16,
        rate_budget_exhausted: bool,
        body: &[u8],
    ) -> ContributorsReply<'_> {
        ContributorsReply {
            status,
            rate_budget_exhausted,
            body,
        }
    }

    const TOO_LARGE_BODY: &[u8] = br#"{"message":"The history or contributor list is too large to list contributors for this repository via the API.","documentation_url":"https://docs.github.com/rest/repos/repos#list-repository-contributors"}"#;

    #[test]
    fn a_too_large_403_is_a_named_contributors_notice() {
        match classify_contributors(
            &contributors_reply(403, false, TOO_LARGE_BODY),
            "torvalds/linux",
        ) {
            Err(GithubError::ContributorsUnavailable { target, reason }) => {
                assert_eq!(target, "torvalds/linux");
                assert!(reason.contains("too large"), "{reason}");
            }
            other => panic!("a too-large 403 must be ContributorsUnavailable, got {other:?}"),
        }
    }

    #[test]
    fn a_rate_limited_403_stays_a_rate_limit_whatever_its_message() {
        for body in [
            &br#"{"message":"API rate limit exceeded"}"#[..],
            TOO_LARGE_BODY,
        ] {
            assert!(matches!(
                classify_contributors(&contributors_reply(403, true, body), "BurntSushi/ripgrep"),
                Err(GithubError::RateLimited { .. })
            ));
        }
        // A bare 403 without the too-large message stays the conservative rate limit.
        assert!(matches!(
            classify_contributors(&contributors_reply(403, false, b"{}"), "BurntSushi/ripgrep"),
            Err(GithubError::RateLimited { .. })
        ));
    }

    #[test]
    fn an_empty_repository_204_is_a_named_contributors_notice() {
        match classify_contributors(&contributors_reply(204, false, b""), "some-org/empty-repo") {
            Err(GithubError::ContributorsUnavailable { target, reason }) => {
                assert_eq!(target, "some-org/empty-repo");
                assert!(reason.contains("empty"), "{reason}");
            }
            other => panic!("a 204 must be ContributorsUnavailable, got {other:?}"),
        }
    }

    #[test]
    fn fatal_contributor_replies_stay_fatal() {
        assert!(matches!(
            classify_contributors(
                &contributors_reply(401, false, br#"{"message":"Bad credentials"}"#),
                "a/b"
            ),
            Err(GithubError::TokenRejected)
        ));
        assert!(matches!(
            classify_contributors(
                &contributors_reply(200, false, br#"[{"type":"User","contributions":1}]"#),
                "a/b"
            ),
            Err(GithubError::ApiShape(_))
        ));
        let rows = classify_contributors(
            &contributors_reply(
                200,
                false,
                br#"[{"login":"BurntSushi","id":456,"type":"User","contributions":2000}]"#,
            ),
            "a/b",
        )
        .expect("a well-formed list parses");
        assert_eq!(rows.len(), 1);
    }

    /// One route the stub answers: request `path` gets `status`, `headers`
    /// (zero or more `Name: value\r\n` lines) and `body`.
    struct StubRoute {
        path: &'static str,
        status: u16,
        headers: &'static str,
        body: &'static str,
    }

    /// Captured `Authorization` header value with redacted `Debug` so a failed
    /// test assertion never echoes a token into stdout or stderr.
    #[derive(Clone, PartialEq, Eq)]
    struct ObservedAuthorization(Option<String>);

    impl ObservedAuthorization {
        fn none() -> Self {
            Self(None)
        }

        fn some(value: impl Into<String>) -> Self {
            Self(Some(value.into()))
        }
    }

    impl std::fmt::Debug for ObservedAuthorization {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            match self.0 {
                Some(_) => f.write_str("Some(\"<redacted>\")"),
                None => f.write_str("None"),
            }
        }
    }

    /// One request the stub served, as it arrived on the wire.
    #[derive(Debug, Clone, PartialEq)]
    struct SeenRequest {
        path: String,
        authorization: ObservedAuthorization,
    }

    /// A path-routed HTTP stub on `127.0.0.1` (`Connection: close`). An
    /// unrouted path is answered 404 with no headers. Records every request
    /// it served — its path and `Authorization` header — in arrival order.
    fn serve_routes(
        routes: Vec<StubRoute>,
    ) -> (String, std::sync::Arc<std::sync::Mutex<Vec<SeenRequest>>>) {
        use std::io::{BufReader, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind stub");
        let base = format!("http://{}", listener.local_addr().expect("stub addr"));
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let log = seen.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let request = read_request_head(&mut BufReader::new(
                    stream.try_clone().expect("clone stream"),
                ));
                let route = routes.iter().find(|route| route.path == request.path);
                let (status, headers, body) =
                    route.map_or((404, "", ""), |r| (r.status, r.headers, r.body));
                log.lock().expect("stub log").push(request);
                let mut stream = stream;
                let _ = write!(
                    stream,
                    "HTTP/1.1 {status} STUB\r\nContent-Type: application/json\r\n{headers}\
                     Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
            }
        });
        (base, seen)
    }

    /// Read a request line + headers, keeping the path and `Authorization`.
    fn read_request_head(reader: &mut impl std::io::BufRead) -> SeenRequest {
        let mut line = String::new();
        let _ = reader.read_line(&mut line);
        let path = line
            .split_whitespace()
            .nth(1)
            .unwrap_or_default()
            .to_string();
        let mut authorization = None;
        line.clear();
        while reader.read_line(&mut line).is_ok_and(|n| n > 2) {
            if let Some((name, value)) = line.split_once(':') {
                if name.trim().eq_ignore_ascii_case("authorization") {
                    authorization = Some(value.trim().to_string());
                }
            }
            line.clear();
        }
        SeenRequest {
            path,
            authorization: ObservedAuthorization(authorization),
        }
    }

    /// GitHub's real `/users/{u}` body: no `auth` key; the budget lives in
    /// the rate-limit headers.
    const REAL_USER_BODY: &str = r#"{"login":"torvalds","id":1024025,"type":"User"}"#;
    const RATE_LIMIT_HEADERS: &str = "X-RateLimit-Limit: 5000\r\nX-RateLimit-Remaining: 4982\r\n";
    const LATER_RATE_LIMIT_HEADERS: &str =
        "X-RateLimit-Limit: 5000\r\nX-RateLimit-Remaining: 4000\r\n";
    const DUMMY_TOKEN: &str = "ghp_DUMMYtoken0000000000000000000000000000";
    const AUTHENTICATED_4982: AuthReport = AuthReport::Authenticated {
        remaining: 4982,
        limit: 5000,
    };

    /// A `/users/{login}` route answering `status` with `headers`.
    fn user_route(path: &'static str, status: u16, headers: &'static str) -> StubRoute {
        StubRoute {
            path,
            status,
            headers,
            body: REAL_USER_BODY,
        }
    }

    /// Resolve each of `targets` in order with ONE adapter against a stub
    /// serving `routes`; return the recorded report and the requests seen.
    async fn auth_report_after_resolving(
        token: Option<&str>,
        routes: Vec<StubRoute>,
        targets: &[&str],
    ) -> (AuthReport, Vec<SeenRequest>) {
        let (base, seen) = serve_routes(routes);
        let adapter = match token {
            Some(token) => GithubAdapter::with_token(base, token),
            None => GithubAdapter::for_api_base(base),
        };
        let _ = take_last_auth_report();
        for target in targets {
            let _ = adapter.resolve_target(target).await;
        }
        let requests = seen.lock().expect("stub log").clone();
        (take_last_auth_report(), requests)
    }

    /// Resolve `torvalds` once against a stub and take the recorded report,
    /// plus the `Authorization` header that request carried.
    async fn auth_report_after_resolving_a_user(
        token: Option<&str>,
        headers: &'static str,
    ) -> (AuthReport, ObservedAuthorization) {
        let (base, seen) = serve_routes(vec![user_route("/users/torvalds", 200, headers)]);
        let adapter = match token {
            Some(token) => GithubAdapter::with_token(base, token),
            None => GithubAdapter::for_api_base(base),
        };
        let _ = take_last_auth_report();

        let kind = adapter.resolve_target("torvalds").await;

        assert_eq!(
            kind,
            Ok(TargetKind::User {
                user: "torvalds".to_string()
            })
        );
        let requests = seen.lock().expect("stub log").clone();
        assert_eq!(requests.len(), 1, "one /users read: {requests:?}");
        (take_last_auth_report(), requests[0].authorization.clone())
    }

    /// US-CPI-005 / D-6 single fetch: resolving a USER target is the ONE
    /// `/users/{user}` read, and its rate-limit headers carry the auth report:
    /// authenticated only with a token configured and both headers present.
    /// The token reaches the wire as `Authorization: token <PAT>`, and only
    /// when one is configured.
    #[tokio::test]
    async fn resolving_a_user_reports_auth_from_its_rate_limit_headers() {
        let expected_header = format!("token {DUMMY_TOKEN}");
        assert_eq!(
            auth_report_after_resolving_a_user(Some(DUMMY_TOKEN), RATE_LIMIT_HEADERS).await,
            (
                AUTHENTICATED_4982,
                ObservedAuthorization::some(expected_header.clone())
            )
        );
        assert_eq!(
            auth_report_after_resolving_a_user(None, RATE_LIMIT_HEADERS).await,
            (AuthReport::Anonymous, ObservedAuthorization::none())
        );
        assert_eq!(
            auth_report_after_resolving_a_user(Some(DUMMY_TOKEN), "").await,
            (
                AuthReport::Anonymous,
                ObservedAuthorization::some(expected_header)
            )
        );
    }

    /// A later 200 WITHOUT both rate-limit headers leaves the earlier 200's
    /// report in place (the both-headers guard).
    #[tokio::test]
    async fn a_later_200_without_rate_limit_headers_keeps_the_earlier_report() {
        let (report, requests) = auth_report_after_resolving(
            Some(DUMMY_TOKEN),
            vec![
                user_route("/users/torvalds", 200, RATE_LIMIT_HEADERS),
                user_route("/users/linus", 200, "X-RateLimit-Limit: 5000\r\n"),
            ],
            &["torvalds", "linus"],
        )
        .await;

        assert_eq!(requests.len(), 2, "two reads: {requests:?}");
        assert_eq!(report, AUTHENTICATED_4982);
    }

    /// A non-200 response carrying the rate-limit headers records nothing:
    /// only a 200 reports the auth posture.
    #[tokio::test]
    async fn a_non_200_carrying_rate_limit_headers_does_not_record() {
        let (report, requests) = auth_report_after_resolving(
            Some(DUMMY_TOKEN),
            vec![
                user_route("/users/torvalds", 200, RATE_LIMIT_HEADERS),
                user_route("/users/ghost", 404, LATER_RATE_LIMIT_HEADERS),
            ],
            &["torvalds", "ghost"],
        )
        .await;

        assert_eq!(requests.len(), 2, "two reads: {requests:?}");
        assert_eq!(report, AUTHENTICATED_4982);
    }

    /// The last 200 carrying both headers wins.
    #[tokio::test]
    async fn the_last_200_carrying_both_headers_wins() {
        let (report, _) = auth_report_after_resolving(
            Some(DUMMY_TOKEN),
            vec![
                user_route("/users/torvalds", 200, RATE_LIMIT_HEADERS),
                user_route("/users/linus", 200, LATER_RATE_LIMIT_HEADERS),
            ],
            &["torvalds", "linus"],
        )
        .await;

        assert_eq!(
            report,
            AuthReport::Authenticated {
                remaining: 4000,
                limit: 5000
            }
        );
    }

    mod auth_report {
        use super::super::{client::auth_report_of, AuthReport};
        use proptest::prelude::*;

        /// Header values as GitHub (or a proxy) might send them: digits,
        /// whitespace-padded digits, or junk.
        fn header_value() -> impl Strategy<Value = String> {
            prop_oneof![
                any::<u32>().prop_map(|n| n.to_string()),
                (any::<u32>(), "[ \t]{1,3}", "[ \t]{0,3}")
                    .prop_map(|(n, before, after)| format!("{before}{n}{after}")),
                "[a-z ]{0,6}",
            ]
        }

        /// Explicit examples the generator might miss: plain, padded,
        /// non-numeric, negative, and one past `u32::MAX`.
        #[test]
        fn header_values_parse_as_trimmed_u32_budgets() {
            let report = |value: &str| auth_report_of(true, Some(value), Some(value));
            let budget = |n: u32| AuthReport::Authenticated {
                remaining: n,
                limit: n,
            };
            assert_eq!(report("4982"), budget(4982));
            assert_eq!(report(" 5000 "), budget(5000));
            assert_eq!(report("abc"), AuthReport::Anonymous);
            assert_eq!(report("-1"), AuthReport::Anonymous);
            assert_eq!(report("4294967296"), AuthReport::Anonymous);
            assert_eq!(
                auth_report_of(true, Some(" 5000 "), Some("\t4982")),
                super::AUTHENTICATED_4982
            );
        }

        proptest! {
            /// Universe: every (token configured, limit, remaining) triple,
            /// header values valid, padded, or junk. Authenticated iff a token
            /// was configured and both values parse, and then with those numbers.
            #[test]
            fn authenticated_exactly_when_a_token_was_configured_and_both_headers_parse(
                token_configured in any::<bool>(),
                limit in proptest::option::of(header_value()),
                remaining in proptest::option::of(header_value()),
            ) {
                let parsed = (
                    limit.as_deref().and_then(|l| l.trim().parse::<u32>().ok()),
                    remaining.as_deref().and_then(|r| r.trim().parse::<u32>().ok()),
                );
                let expected = match (token_configured, parsed) {
                    (true, (Some(limit), Some(remaining))) => {
                        AuthReport::Authenticated { remaining, limit }
                    }
                    _ => AuthReport::Anonymous,
                };
                prop_assert_eq!(
                    auth_report_of(token_configured, limit.as_deref(), remaining.as_deref()),
                    expected
                );
            }
        }
    }

    mod rate_budget {
        use super::super::{rate_budget_of, RateBudget};
        use proptest::prelude::*;

        proptest! {
            /// Universe: every (remaining, reset) header pair, valid or not. A
            /// budget is observed iff both values parse, and then verbatim.
            #[test]
            fn a_rate_budget_is_observed_exactly_when_both_headers_parse(
                remaining in proptest::option::of(prop_oneof![
                    any::<u64>().prop_map(|n| n.to_string()),
                    "[a-z ]{0,6}",
                ]),
                reset in proptest::option::of(prop_oneof![
                    any::<i64>().prop_map(|n| n.to_string()),
                    "[a-z ]{0,6}",
                ]),
            ) {
                let parsed = (
                    remaining.as_deref().and_then(|r| r.trim().parse::<u64>().ok()),
                    reset.as_deref().and_then(|r| r.trim().parse::<i64>().ok()),
                );
                let expected = match parsed {
                    (Some(remaining), Some(reset_at)) => Some(RateBudget { remaining, reset_at }),
                    _ => None,
                };
                prop_assert_eq!(rate_budget_of(remaining.as_deref(), reset.as_deref()), expected);
            }
        }
    }
}
