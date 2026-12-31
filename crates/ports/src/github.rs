//! `github` — the slice-02 GitHub-scraper port surface (WD-61 / ADR-019).
//!
//! `GithubPort` (declared in `lib.rs`) is a NEW driving-shaped port: GitHub
//! is a wholly different external system from ATProto, sharing no method
//! shape, auth model, rate-limit semantic, or failure surface with
//! `PdsPort` (hence a distinct trait, not a `PdsPort` extension). This
//! module owns the value types that flow across that port:
//!
//! - [`TargetKind`] — `owner/repo` (Repo) vs `user` (User) disambiguation.
//! - [`Signal`] + [`SignalKind`] — one harvested public GitHub artifact /
//!   measurable property, carrying enough to name itself in a candidate's
//!   source-signal line and be mapped to a predicate by the SSOT mapping.
//! - [`CandidateClaim`] — a PROPOSAL purely derived from one or more
//!   `Signal`s. In-memory ONLY; never persisted as-is, never signed without
//!   the human's gesture (the human-gate, I-SCR-1).
//! - [`GithubError`] — the railway-oriented failure surface of the port.
//!
//! ## Type placement (Q-DELIVER-3)
//!
//! The DESIGN component-boundaries left `Signal` / `CandidateClaim`
//! placement to DELIVER: `scraper-domain` (default) vs `ports`. DELIVER
//! places them HERE in `ports` because the `GithubPort` trait signatures
//! reference `Signal` and `TargetKind` directly — keeping them in `ports`
//! means `scraper-domain` (the pure derivation crate, step 01-02) depends
//! ON `ports` for the shared shapes rather than `ports` depending on
//! `scraper-domain`. Both directions keep both crates pure; this one adds
//! ZERO new dependency to `ports` (no `serde_yaml`, no `scraper-domain`),
//! so `xtask check-arch`'s pure-`ports` rule stays trivially green. The
//! `scraper-domain::derive_candidates` signature in step 01-02 consumes
//! `ports::Signal` and produces `ports::CandidateClaim`.
//!
//! ## Auditability invariant at the type level (I-SCR-4 / KPI-SCR-3)
//!
//! [`CandidateClaim::source_signals`] is guaranteed NON-EMPTY by the smart
//! constructor [`CandidateClaim::try_new`]: a candidate the user cannot
//! trace back to a public signal is unauditable and must not exist. The
//! field is private; the only construction path validates non-emptiness and
//! returns a [`CandidateClaimError`] on violation. This is the "candidate
//! names its signal" intent (component-boundaries.md) modeled as a
//! validated-construction wrapper (nw-fp-domain-modeling §3) rather than a
//! deeper runtime check.
//
// SCAFFOLD: false  (types are real; the GithubPort trait body is a
// declaration only — implementations land in adapter-github, step 01-03/04)

use thiserror::Error;

// -----------------------------------------------------------------------------
// TargetKind — repo vs user disambiguation (resolve_target output)
// -----------------------------------------------------------------------------

/// Which class of GitHub identifier a `<target>` resolved to.
///
/// `resolve_target` disambiguates `owner/repo` (a public repository) from a
/// bare `user` (a public user / contributor). It REFUSES private /
/// non-existent targets (returning [`GithubError::NotPublic`] /
/// [`GithubError::NotFound`]) — a resolvable `TargetKind` is therefore
/// always a PUBLIC target (WD-51 / I-SCR-2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TargetKind {
    /// `owner/repo` resolved to a public repository.
    Repo { owner: String, repo: String },
    /// `user` resolved to a public user / contributor.
    User { user: String },
}

// -----------------------------------------------------------------------------
// Signal — one harvested public GitHub artifact / measurable property
// -----------------------------------------------------------------------------

/// A public GitHub artifact or measurable property harvested by
/// `adapter-github`.
///
/// Carries exactly enough to (a) name itself in a candidate's source-signal
/// line (auditability; KPI-SCR-3) and (b) be mapped to a predicate by the
/// `signal_predicate_mapping` SSOT (step 01-02). `value` and `source_url`
/// are display + audit metadata — they are NOT canonicalized or signed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Signal {
    /// Typed kind; matches a `signal_predicate_mapping` entry.
    pub kind: SignalKind,
    /// Human-readable detail rendered verbatim in the candidate's
    /// source-signal line ("Cargo.lock committed", "test ratio 0.61").
    pub value: String,
    /// The public GitHub URL evidencing the signal — flows into the
    /// candidate's `evidence` (and thus the signed claim's `evidence[]` if
    /// the human signs).
    pub source_url: String,
}

/// The bounded set of signal kinds slice-02 recognizes.
///
/// Bounded by the 5-entry `jobs.yaml :: J-004.signal_predicate_mapping`
/// SSOT; `adapter-github` need not harvest signals the mapping cannot use
/// (US-SCR-001 Technical Notes). The mapping each kind resolves to lives in
/// `scraper-domain` (step 01-02), not here.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SignalKind {
    /// Cargo.lock committed / `==` version pins.
    DependencyManifestPinned,
    /// `docs/` present + README > 200 lines + high doc-comment density.
    DocsPresentAndSubstantial,
    /// test/source file ratio > 0.5 OR CI runs a test matrix.
    TestRatioOrCiMatrix,
    /// Tags follow semver + CHANGELOG present.
    SemverAndChangelog,
    /// Primary language Rust OR a memory-safe language + no `unsafe`.
    MemorySafetyLanguage,
    /// Statically type-safe language present in `/languages` (ADR-093).
    StaticTypeSafetyLanguage,
    /// Infrastructure-as-code manifest present in repo tree (ADR-093).
    InfrastructureAsCodeManifest,
    /// Reproducible build or toolchain pin present in repo tree (ADR-093).
    ReproducibleBuildConfig,
    /// Security / supply-chain policy present in repo tree or community profile (ADR-093).
    SecuritySupplyChainConfig,
    /// Contract-first API schema present in repo tree (ADR-093).
    ContractFirstSchema,
    /// BDD feature specifications present in repo tree (ADR-093).
    BddFeatureSpecs,
    /// Repository topic matching a seeded philosophy via `lexicon::philosophy::resolve` (ADR-093).
    DeclaredPhilosophyTopic,
}

// -----------------------------------------------------------------------------
// Harvest — the signals of one repo, and how completely they were read
// -----------------------------------------------------------------------------

/// What a harvest of one repo produced (ADR-015 D3): the signals its public
/// evidence supports, and how completely that evidence was read.
///
/// The coverage travels WITH the signals because what an absent signal means
/// depends on it: a file missing from a complete file list is not there, and
/// a file missing from a list GitHub cut short proves nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Harvest {
    pub signals: Vec<Signal>,
    pub coverage: HarvestCoverage,
}

/// How completely a harvest read the evidence its rules need (ADR-015 D3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HarvestCoverage {
    /// Every read the rules need came back whole.
    Complete,
    /// Only part of the repo's files was read (GitHub says `truncated: true`,
    /// or the list is longer than the reader decodes), so a path that is missing may still be there.
    FileListCutShort,
    /// GitHub listed no files at all (an empty repo); the few single-file
    /// probes ran instead.
    FileListUnavailable,
    /// GitHub gave no languages for a repo whose files it listed: it has no
    /// code, or GitHub has not counted it yet. The two look the same.
    LanguagesNotCounted,
    /// The file CONTENTS could not be read (no token, or the read failed).
    ContentsNotRead,
    /// A wanted file was left unread: too large, binary, or past the count or
    /// total limit of the contents read (ADR-015 D3). The evidence may be in
    /// the part that was not read, so this withdraws nothing — and the next
    /// answer is the same, so it IS remembered.
    ContentsCutShort,
}

impl HarvestCoverage {
    /// Whether the harvest read everything its rules need. Only a complete
    /// harvest may withdraw a suggestion nothing supports any more: every
    /// other coverage is the model's `Partial`, and withdraws nothing
    /// (ADR-015 D4).
    pub fn is_complete(self) -> bool {
        matches!(self, Self::Complete)
    }
}

// -----------------------------------------------------------------------------
// CandidateClaim — a PROPOSAL purely derived from one or more Signals
// -----------------------------------------------------------------------------

/// Failure modes for [`CandidateClaim::try_new`].
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum CandidateClaimError {
    /// A candidate was constructed with zero source signals. A candidate the
    /// user cannot trace to a public signal is unauditable (I-SCR-4 /
    /// KPI-SCR-3) and must not exist — `try_new` rejects it.
    #[error("candidate has no source signals — every candidate must name at least one public signal (I-SCR-4)")]
    NoSourceSignals,
}

/// A PROPOSAL derived purely from one or more [`Signal`]s.
///
/// In-memory ONLY; never persisted as-is, never signed without the human's
/// gesture (the human-gate, I-SCR-1). A `CandidateClaim` becomes a persisted
/// artifact ONLY by being pre-filled into the slice-01 `UnsignedClaim` and
/// carried through the slice-01 sign pipeline by the human.
///
/// `source_signals` is PRIVATE and guaranteed NON-EMPTY by [`try_new`] (the
/// auditability invariant at the type level, I-SCR-4); read it via
/// [`source_signals`](CandidateClaim::source_signals). All other fields are
/// public display/pre-fill data.
///
/// `confidence` is LOAD-BEARING: `scraper-domain` always stamps the mapping
/// default `0.25`; it is NEVER auto-inflated (WD-52 / I-SCR-3). Only the
/// human may raise it, at sign time, through the slice-01 pipeline.
///
/// [`try_new`]: CandidateClaim::try_new
#[derive(Debug, Clone, PartialEq)]
pub struct CandidateClaim {
    /// `github:<owner>/<repo>` or `github:<user>` (the github_target).
    pub subject: String,
    /// The relation, e.g. `"embodiesPhilosophy"`.
    pub predicate: String,
    /// The philosophy NSID from the mapping (`org.openlore.philosophy.*`).
    pub object: String,
    /// Public GitHub URL(s) from the contributing signal(s).
    pub evidence: Vec<String>,
    /// LOAD-BEARING: always the mapping default (`0.25`); never
    /// auto-inflated (WD-52 / I-SCR-3).
    pub confidence: f64,
    /// LOAD-BEARING: non-empty (I-SCR-4). Private so the only construction
    /// path is the validating [`try_new`](CandidateClaim::try_new).
    source_signals: Vec<Signal>,
}

impl CandidateClaim {
    /// Smart constructor (nw-fp-domain-modeling §3): builds a
    /// `CandidateClaim` only if `source_signals` is non-empty, returning
    /// [`CandidateClaimError::NoSourceSignals`] otherwise. This makes the
    /// auditability invariant (I-SCR-4) a construction-time guarantee rather
    /// than a deeper runtime check.
    pub fn try_new(
        subject: String,
        predicate: String,
        object: String,
        evidence: Vec<String>,
        confidence: f64,
        source_signals: Vec<Signal>,
    ) -> Result<Self, CandidateClaimError> {
        if source_signals.is_empty() {
            return Err(CandidateClaimError::NoSourceSignals);
        }
        Ok(Self {
            subject,
            predicate,
            object,
            evidence,
            confidence,
            source_signals,
        })
    }

    /// The contributing signals — guaranteed non-empty by [`try_new`]
    /// (I-SCR-4). The renderer names each signal's `value` in the
    /// candidate's source-signal line.
    ///
    /// [`try_new`]: CandidateClaim::try_new
    pub fn source_signals(&self) -> &[Signal] {
        &self.source_signals
    }
}

// -----------------------------------------------------------------------------
// GithubError — railway-oriented failure surface of GithubPort
// -----------------------------------------------------------------------------

/// Failure modes for [`GithubPort`](crate::GithubPort).
///
/// Errors are values (railway-oriented; nw-fp-domain-modeling §8). The
/// `NotFound` / `NotPublic` variants name their target so the CLI can
/// explain zero-candidates. [`GithubError::TokenRejected`] carries NO token
/// value — the rejected PAT is NEVER echoed (US-SCR-004 no-token-leak).
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum GithubError {
    /// HTTP 404 — the target does not exist. Named so zero-candidates is
    /// explainable (US-SCR-001 Ex 3).
    #[error("github target not found: {target}")]
    NotFound { target: String },
    /// Private / inaccessible target. The public-only API refuses it — the
    /// scraper only reads public data (WD-51 / I-SCR-2; US-SCR-001 Ex 4).
    #[error("github target is not public: {target} — the scraper only reads public data")]
    NotPublic { target: String },
    /// HTTP 403 — the rate budget is exhausted. `authenticated`
    /// distinguishes the anon budget from the PAT budget; the CLI surfaces a
    /// "set GITHUB_TOKEN" remediation for the anon case (US-SCR-004 Ex 3).
    #[error("github rate limit exhausted (authenticated: {authenticated}) — set GITHUB_TOKEN for a higher limit")]
    RateLimited { authenticated: bool },
    /// HTTP 401 — a stale / invalid PAT. The token value is NEVER echoed
    /// (US-SCR-004 Ex 4 no-token-leak).
    #[error("github token rejected (401) — the configured GITHUB_TOKEN is stale or invalid")]
    TokenRejected,
    /// Offline / transport failure — scraping requires network access.
    #[error("github network error: {0} — scrape requires network access")]
    Network(String),
    /// Unexpected response shape (contract drift against the public API).
    #[error("github api response shape unexpected: {0}")]
    ApiShape(String),
    /// GitHub answered a server status (5xx): it is there but cannot serve
    /// this target now. Told apart from [`GithubError::ApiShape`] ONLY to
    /// label it in a log as GitHub being unreachable rather than as drift;
    /// every caller treats it exactly as it treats `ApiShape`, and the text
    /// a person reads is unchanged.
    #[error("github api response shape unexpected: unexpected HTTP status {status} for {target}")]
    Unavailable { status: u16, target: String },
    /// GitHub will not list this repo's contributors (the "contributor list
    /// is too large" 403, or the empty-repository 204) — a NAMED, NON-fatal
    /// notice distinct from a rate-limit (contributor-philosophy-inference
    /// DDD-2 / DDD-14 / UC-2). The scrape records no links and exits 0.
    #[error("contributors not recorded for {target}: {reason}")]
    ContributorsUnavailable { target: String, reason: String },
}

impl GithubError {
    /// GitHub answered that no public target is there (missing, or
    /// private: the public API cannot tell them apart). Any other error is
    /// no answer at all.
    pub fn is_gone(&self) -> bool {
        matches!(self, Self::NotFound { .. } | Self::NotPublic { .. })
    }

    /// The fixed label of this failure's KIND, for a log line. The error's
    /// own text names its target (`owner/name`) and a repo's name is logged
    /// nowhere, so a caller that reports a GitHub failure reports this.
    pub fn label(&self) -> &'static str {
        match self {
            Self::NotFound { .. } => "not_found",
            Self::NotPublic { .. } => "not_public",
            Self::RateLimited { .. } => "rate_limited",
            Self::TokenRejected => "token_rejected",
            Self::Network(_) => "network",
            Self::Unavailable { .. } => "unreachable",
            Self::ApiShape(_) => "api_shape",
            Self::ContributorsUnavailable { .. } => "contributors_unavailable",
        }
    }
}

// -----------------------------------------------------------------------------
// RawContributor — one RAW row of GitHub's public contributors list
// -----------------------------------------------------------------------------

/// One RAW row of `GET /repos/{o}/{r}/contributors` exactly as GitHub serves
/// it (contributor-philosophy-inference DDD-2 / ADR-063 §2). The adapter
/// filters NOTHING — bots included, API order untrusted; the bot rule, the
/// re-rank and the top-N cut are the pure core's job
/// (`scraper_domain::select_contributors`, DDD-3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawContributor {
    /// The GitHub login (display form, e.g. `BurntSushi`).
    pub login: String,
    /// The STABLE numeric GitHub user id (rename detection, OD-CPI-1).
    pub user_id: u64,
    /// GitHub's account `type` (`"User"` | `"Bot"` | …) — NOT trusted alone:
    /// the bot rule also checks the `[bot]` login suffix.
    pub account_type: String,
    /// Commit contributions GitHub attributes to this account.
    pub contributions: u64,
}

/// A person's public GitHub profile, as `GET /users/{user}` serves it
/// (`scrape person`). Optional fields are the ones GitHub serves as `null`
/// or `""` when the person left them blank.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PersonProfile {
    pub login: String,
    /// The STABLE numeric GitHub user id (a renamed or re-registered login
    /// keeps / changes it; ADR-076 `IdentityChanged`).
    pub id: u64,
    pub name: Option<String>,
    pub bio: Option<String>,
    pub company: Option<String>,
    pub location: Option<String>,
    pub blog: Option<String>,
    pub followers: u64,
    pub following: u64,
    pub public_repos: u64,
    /// Public avatar URL from `/users/{user}` (ADR-093).
    pub avatar_url: Option<String>,
    /// Public Twitter/X username from `/users/{user}` (ADR-093).
    pub twitter_username: Option<String>,
    /// Public gist count from `/users/{user}` (ADR-093).
    pub public_gists: u64,
    /// RFC 3339 account creation time, verbatim.
    pub created_at: Option<String>,
    pub html_url: String,
}

/// One public GitHub organization from `GET /users/{login}/orgs` (ADR-093).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublicOrg {
    pub login: String,
    pub html_url: String,
    pub avatar_url: Option<String>,
}

/// Bounded summary of a person's recent public GitHub events from
/// `GET /users/{login}/events/public?per_page=100` (ADR-093, 90-day window).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PublicActivitySummary {
    /// Distinct external `owner/repo` names (excluding repos owned by the user).
    pub external_repos: Vec<String>,
    /// Count of `PullRequestReviewEvent` / `PullRequestReviewCommentEvent` events.
    pub pr_review_count: u64,
    /// Public event window in days (GitHub serves up to 90 days).
    pub window_days: u16,
}

/// A profile that names a GitHub account — a positive numeric `id` and a
/// non-blank `login` — the only shape an identity proof reads (ADR-085 §4).
/// The strict account reads ([`crate::GithubPort::read_account`],
/// [`crate::GithubPort::read_person_by_id`]) return it; a lenient
/// `scrape person` profile cannot pass for one without [`Self::new`]'s check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GithubAccountProfile(PersonProfile);

impl GithubAccountProfile {
    /// The profile, when it names an account; else what it lacks.
    pub fn new(profile: PersonProfile) -> Result<Self, String> {
        if profile.login.trim().is_empty() {
            return Err("the profile has no `login` string".to_string());
        }
        if profile.id == 0 {
            return Err("the profile has no positive numeric `id`".to_string());
        }
        Ok(Self(profile))
    }

    pub fn into_profile(self) -> PersonProfile {
        self.0
    }
}

impl std::ops::Deref for GithubAccountProfile {
    type Target = PersonProfile;

    fn deref(&self) -> &PersonProfile {
        &self.0
    }
}

/// One RAW row of `GET /users/{user}/repos` (`scrape person`). Forks and
/// archived repos are included; choosing which to scrape is the pure core's
/// job (`scraper_domain::select_person_repos`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnedRepo {
    /// `owner/repo`.
    pub full_name: String,
    pub description: Option<String>,
    pub language: Option<String>,
    pub stars: u64,
    pub fork: bool,
    pub archived: bool,
    /// RFC 3339 time of the last push, verbatim.
    pub pushed_at: Option<String>,
}

/// One owned-repo row with GitHub's immutable numeric ids (C-RRA-D3): a
/// choice is keyed by `repo_id`, so a rename keeps it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListedRepo {
    pub repo_id: u64,
    /// The numeric id of the repo's owner (`owner.id`).
    pub owner_id: u64,
    pub repo: OwnedRepo,
}

/// Pages an owned-repo listing reads at most (I-06).
pub const LISTING_PAGE_LIMIT: usize = 3;

/// Rows one owned-repo listing page asks for (GitHub's maximum).
pub const LISTING_PAGE_SIZE: usize = 100;

/// Whether a listing holds every owned repo or stopped at the page cap.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListingExtent {
    Complete,
    /// GitHub had more pages than the listing reads
    /// ([`LISTING_PAGE_LIMIT`] pages of [`LISTING_PAGE_SIZE`]): a repo
    /// absent from it is not proven missing.
    Truncated,
}

/// An account's owned repos, as many pages as the listing reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountRepoListing {
    pub repos: Vec<ListedRepo>,
    pub extent: ListingExtent,
}

impl AccountRepoListing {
    /// The HTTP requests (pages) this listing took (re-review N2): every
    /// page but the last is full, so a complete listing of `n` repos took
    /// `ceil(n / LISTING_PAGE_SIZE)` pages (one when empty), a truncated one
    /// [`LISTING_PAGE_LIMIT`].
    pub fn pages_read(&self) -> usize {
        match self.extent {
            ListingExtent::Truncated => LISTING_PAGE_LIMIT,
            ListingExtent::Complete => self
                .repos
                .len()
                .div_ceil(LISTING_PAGE_SIZE)
                .clamp(1, LISTING_PAGE_LIMIT),
        }
    }
}

/// Who owns a repo and one repo's facts now (ADR-089 §1): defined by the
/// authority gate that decides from them, re-exported for the port.
pub use claim_domain::authority::{RepoFacts, RepoOwnerKind};

/// One GitHub repository named the way the gate compares it (ADR-016 D1):
/// defined by the naming rules the authority gate already owns.
pub use claim_domain::repo_name::RepoName;

/// What GitHub said about one repo the gate asked about (ADR-016 D1).
///
/// Only a repo GitHub serves as `visibility: PUBLIC` **and** `isPrivate:
/// false`, under the very name that was asked for, is answered with one of
/// these. Every other answer — a null, an absent field, another name,
/// another value, an error for that alias — is the absence of a
/// `PublicRepo`, which is why the gate's answer is a map and not a list of
/// verdicts: a name that is missing from it is not known to be public.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublicRepo {
    /// GitHub's immutable numeric id (`databaseId`): a rename keeps it.
    pub repo_id: u64,
    /// `nameWithOwner` exactly as GitHub spells it — the only spelling a
    /// page may print.
    pub full_name: String,
}

/// What GitHub said about the names the gate asked about (ADR-016 D1).
///
/// `answered` holds each name GitHub gave a DEFINITE answer for: public,
/// or outright not (private, not found, renamed). A name in neither set got
/// no answer (an error for that name alone, a field left out), and nothing
/// may be dropped or deleted because of it (ADR-016 D8).
/// `elsewhere` holds the third fact a sweep needs (ADR-016 D8): the name was
/// answered with a PUBLIC repo serving under ANOTHER name — a rename or a
/// move. Such a name is `answered` and absent from `public`, so no page
/// changes: for the gate it is not public under the name that was asked for.
/// A repo that is not public under another name is a plain negative and is
/// not here: nothing new may be learnt from a repo nobody may read.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PublicRepos {
    pub answered: std::collections::BTreeSet<RepoName>,
    /// The names that are public; each is in `answered` too.
    pub public: std::collections::BTreeMap<RepoName, PublicRepo>,
    /// The names GitHub answered with a public repo under another name; each
    /// is in `answered` too and in `public` never.
    pub elsewhere: std::collections::BTreeMap<RepoName, PublicRepo>,
}

impl PublicRepos {
    /// This answer and `more`, as one: the answers of several requests about
    /// different names.
    ///
    /// Every field is taken apart by name, so a fact added to the answer
    /// cannot be left out here without a compile error. Losing `elsewhere`
    /// turns a rename into a deletion (ADR-016 D8).
    #[must_use]
    pub fn joined(mut self, more: Self) -> Self {
        let Self {
            answered,
            public,
            elsewhere,
        } = more;
        self.answered.extend(answered);
        self.public.extend(public);
        self.elsewhere.extend(elsewhere);
        self
    }
}

/// Repos one gate request asks GitHub about (ADR-016 D1).
pub const PUBLIC_REPOS_PER_REQUEST: usize = 100;

/// Classify a refused GitHub response into the error its callers read
/// (ADR-019). PURE and total: status and body in, cause out.
///
/// It lives here, beside [`GithubError`], because two adapters refuse by the
/// same table — `adapter-github` for every REST and GraphQL read, and
/// `adapter-github-visibility` for the public-repo gate (ADR-016 D9). Two
/// tables would let one of them call a refused token a rate limit.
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
#[must_use]
pub fn classify_github_status(status: u16, body: &serde_json::Value, target: &str) -> GithubError {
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

/// Whether a refusal body marks a PRIVATE/inaccessible target — the `private`
/// discriminator the public API surfaces alongside its existence-hiding 404
/// (WD-51 / I-SCR-2). `true` only when the body carries `private: true`; a
/// missing marker or `private: false` is NOT a private refusal (it stays on the
/// conservative `NotFound` arm). Reading a body field is a pure inspection — no
/// private endpoint is ever called to obtain it.
fn is_private_refusal(body: &serde_json::Value) -> bool {
    body.get("private").and_then(serde_json::Value::as_bool) == Some(true)
}

/// One entry of a profile's social accounts (ADR-ADR-002), as
/// [`crate::GithubPort::read_social_accounts`] serves it: defined by the
/// proof rules that decide from it, re-exported for the port.
pub use claim_domain::identity_link::SocialAccount;

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    /// ADR-016 D8: joining two answers keeps all three facts of each. The
    /// one that was lost is `elsewhere`, and losing it turns a rename into
    /// a deletion.
    #[test]
    fn joining_two_answers_keeps_every_fact_of_both() {
        let repo = |full: &str, id: u64| PublicRepo {
            repo_id: id,
            full_name: full.to_string(),
        };
        let name = |full: &str| RepoName::parse_path(full).expect("a repo name");
        let first = PublicRepos {
            answered: [name("a/public"), name("a/private")].into(),
            public: [(name("a/public"), repo("a/public", 1))].into(),
            elsewhere: [(name("a/moved"), repo("a/moved-now", 2))].into(),
        };
        let second = PublicRepos {
            answered: [name("b/public"), name("b/gone")].into(),
            public: [(name("b/public"), repo("b/public", 3))].into(),
            elsewhere: [(name("b/moved"), repo("b/moved-now", 4))].into(),
        };

        let both = first.clone().joined(second.clone());

        assert_eq!(both.answered.len(), 4, "every answered name of both");
        assert_eq!(both.public.len(), 2, "every public repo of both");
        assert_eq!(
            both.elsewhere.len(),
            2,
            "every repo of both that is public under another name"
        );
        assert_eq!(
            both.elsewhere.get(&name("a/moved")).map(|r| &r.full_name),
            Some(&"a/moved-now".to_string())
        );
        // Joining is the same answer whichever way round, and joining
        // nothing changes nothing.
        assert_eq!(second.clone().joined(first.clone()), both);
        assert_eq!(first.clone().joined(PublicRepos::default()), first);
    }

    /// Every kind of GitHub failure, each with the fixed label a log line
    /// carries for it. One label per kind, so two failures are never
    /// reported as the same thing, and no label carries the target: the
    /// target is a repo or a person, and a log line names neither
    /// (ADR-016 I-PUB-1).
    #[test]
    fn every_github_failure_has_its_own_label_and_names_no_target() {
        let target = "tidal-labs/streamline";
        let table = [
            (
                GithubError::NotFound {
                    target: target.to_string(),
                },
                "not_found",
            ),
            (
                GithubError::NotPublic {
                    target: target.to_string(),
                },
                "not_public",
            ),
            (
                GithubError::RateLimited {
                    authenticated: true,
                },
                "rate_limited",
            ),
            (GithubError::TokenRejected, "token_rejected"),
            (
                GithubError::Network(format!("dns failure reading {target}")),
                "network",
            ),
            (
                GithubError::Unavailable {
                    status: 503,
                    target: target.to_string(),
                },
                "unreachable",
            ),
            (
                GithubError::ApiShape(format!("unexpected body for {target}")),
                "api_shape",
            ),
            (
                GithubError::ContributorsUnavailable {
                    target: target.to_string(),
                    reason: "too large".to_string(),
                },
                "contributors_unavailable",
            ),
        ];
        let mut seen: std::collections::BTreeSet<&str> = std::collections::BTreeSet::new();
        for (error, label) in &table {
            assert_eq!(error.label(), *label, "the label of {error:?}");
            assert!(
                !error.label().contains("tidal-labs") && !error.label().contains("streamline"),
                "a label names no target: {:?}",
                error.label()
            );
            assert!(seen.insert(label), "{label:?} labels two kinds of failure");
        }
        // Every variant is in the table: a new kind of failure gets a label
        // of its own rather than inheriting a neighbour's.
        assert_eq!(seen.len(), table.len());
    }

    fn arb_signal() -> impl Strategy<Value = Signal> {
        (
            prop_oneof![
                Just(SignalKind::DependencyManifestPinned),
                Just(SignalKind::DocsPresentAndSubstantial),
                Just(SignalKind::TestRatioOrCiMatrix),
                Just(SignalKind::SemverAndChangelog),
                Just(SignalKind::MemorySafetyLanguage),
            ],
            "[ -~]{0,64}",
            "https://github\\.com/[a-z0-9-]{1,16}/[a-z0-9-]{1,16}",
        )
            .prop_map(|(kind, value, source_url)| Signal {
                kind,
                value,
                source_url,
            })
    }

    fn listing_of(rows: usize, extent: ListingExtent) -> AccountRepoListing {
        let row = |i: usize| ListedRepo {
            repo_id: i as u64 + 1,
            owner_id: 7,
            repo: OwnedRepo {
                full_name: format!("owner/repo{i}"),
                description: None,
                language: None,
                stars: 0,
                fork: false,
                archived: false,
                pushed_at: None,
            },
        };
        AccountRepoListing {
            repos: (0..rows).map(row).collect(),
            extent,
        }
    }

    proptest! {
        /// Re-review N2. Universe: (rows read, extent). A complete listing
        /// took one page per started 100 rows (at least one); a truncated
        /// one took the page limit; never fewer than 1 nor more than 3.
        #[test]
        fn a_listing_counts_the_pages_it_took(rows in 0usize..=300, truncated: bool) {
            let extent = if truncated { ListingExtent::Truncated } else { ListingExtent::Complete };
            let pages = listing_of(rows, extent).pages_read();
            let expected = if truncated { 3 } else { rows.div_ceil(100).max(1) };
            prop_assert_eq!(pages, expected);
            prop_assert!((1..=LISTING_PAGE_LIMIT).contains(&pages));
        }
    }

    proptest! {
        #[test]
        fn candidate_claim_try_new_guarantees_non_empty_source_signals(
            signals in proptest::collection::vec(arb_signal(), 1..6),
        ) {
            let candidate = CandidateClaim::try_new(
                "github:rust-lang/cargo".to_string(),
                "embodiesPhilosophy".to_string(),
                "org.openlore.philosophy.memory-safety".to_string(),
                signals.iter().map(|s| s.source_url.clone()).collect(),
                0.25,
                signals.clone(),
            )
            .expect("non-empty source_signals must construct a CandidateClaim");

            prop_assert!(!candidate.source_signals().is_empty());
            prop_assert_eq!(candidate.source_signals().len(), signals.len());
        }
    }

    #[test]
    fn candidate_claim_try_new_rejects_empty_source_signals() {
        let result = CandidateClaim::try_new(
            "github:rust-lang/cargo".to_string(),
            "embodiesPhilosophy".to_string(),
            "org.openlore.philosophy.memory-safety".to_string(),
            Vec::new(),
            0.25,
            Vec::new(),
        );
        assert!(
            matches!(result, Err(CandidateClaimError::NoSourceSignals)),
            "a candidate with zero source signals is unauditable (I-SCR-4); try_new must reject it"
        );
    }

    #[test]
    fn target_kind_carries_owner_and_repo_or_user() {
        let repo = TargetKind::Repo {
            owner: "rust-lang".to_string(),
            repo: "cargo".to_string(),
        };
        match repo {
            TargetKind::Repo { owner, repo } => {
                assert_eq!(owner, "rust-lang");
                assert_eq!(repo, "cargo");
            }
            TargetKind::User { .. } => panic!("expected Repo"),
        }

        let user = TargetKind::User {
            user: "torvalds".to_string(),
        };
        match user {
            TargetKind::User { user } => assert_eq!(user, "torvalds"),
            TargetKind::Repo { .. } => panic!("expected User"),
        }
    }

    #[test]
    fn github_error_not_found_and_not_public_name_their_target() {
        let not_found = GithubError::NotFound {
            target: "rust-lang/does-not-exist".to_string(),
        };
        assert!(
            not_found.to_string().contains("rust-lang/does-not-exist"),
            "NotFound must name the target so zero-candidates is explainable"
        );

        let not_public = GithubError::NotPublic {
            target: "acme/private".to_string(),
        };
        assert!(
            not_public.to_string().contains("acme/private"),
            "NotPublic must name the target (WD-51 / I-SCR-2)"
        );
        assert!(
            not_public.to_string().contains("public"),
            "NotPublic must mention public-data-only remediation"
        );
    }

    #[test]
    fn github_error_token_rejected_never_echoes_a_token_value() {
        let err = GithubError::TokenRejected;
        let rendered = err.to_string();
        assert!(
            !rendered.contains("ghp_"),
            "TokenRejected must NEVER echo a token value (US-SCR-004 no-token-leak); got: {rendered}"
        );
    }
}
