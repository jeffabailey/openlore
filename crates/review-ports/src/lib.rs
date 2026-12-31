//! Ports of the hosted review app (bluesky-claim-review-app, ADR-072/073/074).
//!
//! The review app is the THIRD composition root. It reaches the user's PDS
//! only through an OAuth confidential client (`OAuthPort`) and keeps private,
//! owner-scoped state in its own store (`ReviewStorePort`, `SessionPort`,
//! `SecretStorePort`). Each adapter exposes an Earned-Trust `probe()` that the
//! root runs before serving (wire, probe, use).

#![forbid(unsafe_code)]

use async_trait::async_trait;

use ports::claim_domain::authority::OauthProof;
use ports::{ProbeOutcome, ResolvedIdentity};

/// What the user's PDS sent to the sign-in return address after approval.
/// Codes are secrets: this type has no `Debug`, so it cannot be logged.
pub struct PdsCallback {
    pub code: String,
    pub state: String,
    pub issuer: Option<String>,
}

/// A completed code exchange: whom the PDS signed in, next to whom the
/// handle named when authorization began. The sign-in pin decides between
/// them; the adapter decides nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthenticatedIdentity {
    /// The token's subject (`sub`).
    pub token_subject: String,
    /// The identity the handle resolved to before authorization began.
    pub expected: ResolvedIdentity,
}

/// Why authorization could not begin.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum BeginAuthorizationError {
    /// The PDS / authorization server is unreachable or could not identify
    /// the app (e.g. it could not fetch the client metadata).
    #[error("the authorization server is unavailable: {detail}")]
    Unavailable { detail: String },
}

/// Why a return from the PDS signed nobody in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum CompleteAuthorizationError {
    /// The `state` is unknown, expired or already used (replay).
    #[error("the sign-in return is not recognised")]
    NotRecognised,
    /// The authorization server refused or failed the code exchange.
    #[error("the code exchange failed")]
    ExchangeFailed,
    /// The OAuth library panicked during the exchange (SPIKE finding 3);
    /// the panic was contained to the exchange.
    #[error("the code exchange failed inside the OAuth client (contained)")]
    ExchangePanicContained,
}

/// The OAuth confidential client (ADR-073): its public face plus driving
/// the handshake. It writes nothing to any repo here.
#[async_trait]
pub trait OAuthPort: Send + Sync {
    /// Hard arms: the client key signs and its published half verifies;
    /// the JWKS is ES256-only with no private part.
    fn probe(&self) -> ProbeOutcome;

    /// The client metadata document served at the `client_id` URL.
    fn client_metadata(&self) -> serde_json::Value;

    /// The public key set served at `jwks_uri` (never a private part).
    fn public_jwks(&self) -> serde_json::Value;

    /// Push the authorization request for `identity` to its PDS and return
    /// the URL of the consent screen.
    async fn begin_authorization(
        &self,
        identity: &ResolvedIdentity,
    ) -> Result<String, BeginAuthorizationError>;

    /// Exchange an approved return's code. Single-use: the `state` is
    /// consumed whatever the outcome.
    async fn complete_authorization(
        &self,
        callback: PdsCallback,
    ) -> Result<AuthenticatedIdentity, CompleteAuthorizationError>;

    /// Forget a pending authorization the person declined.
    fn abandon_authorization(&self, state: &str);

    /// Forget the OAuth session held for `owner_did` (a refused sign-in).
    fn forget_session(&self, owner_did: &str);

    /// Revoke the grant `owner_did` gave the app at her PDS, then delete the
    /// tokens held for her WHATEVER the PDS answered (SPIKE finding 1): the
    /// outcome is only reported, never a reason to keep a token.
    async fn revoke_grant(&self, owner_did: &str) -> RevokeOutcome;
}

/// How a grant revocation ended. Either way the app holds no token after it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RevokeOutcome {
    /// Her PDS accepted the revocation (200 per RFC 7009, or 204).
    Revoked,
    /// The app held no grant for her: nothing to revoke.
    NothingHeld,
    /// Her PDS could not be reached or refused; tokens were deleted anyway.
    NotConfirmed,
}

impl RevokeOutcome {
    /// The operator-facing label (`disconnect{revoke_outcome}`).
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Revoked => "revoked",
            Self::NothingHeld => "nothing_held",
            Self::NotConfirmed => "not_confirmed",
        }
    }
}

/// A store operation failed (the detail is operator-facing, never a secret).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("review store failure: {0}")]
pub struct ReviewStoreError(pub String);

/// The owner-scoped private store (ADR-074).
pub trait ReviewStorePort: Send + Sync {
    /// Hard arms: schema version, AEAD canary, cross-owner canary.
    fn probe(&self) -> ProbeOutcome;
}

/// AEAD-sealed OAuth state, keyed by `state` id or owner DID (ADR-074).
/// Callers hand over and receive plaintext; sealing is the store's job.
pub trait SecretStorePort: Send + Sync {
    /// Keep a pending authorization (expires on its own after 10 minutes).
    fn put_auth_request(
        &self,
        state: &str,
        issuer: &str,
        expected_did: Option<&str>,
        blob: &[u8],
    ) -> Result<(), ReviewStoreError>;

    /// A live pending authorization, if any.
    fn auth_request(&self, state: &str) -> Result<Option<Vec<u8>>, ReviewStoreError>;

    fn remove_auth_request(&self, state: &str) -> Result<(), ReviewStoreError>;

    /// Keep (or replace) the OAuth session of `owner_did`.
    fn put_oauth_session(
        &self,
        owner_did: &str,
        issuer: &str,
        granted_scopes: &str,
        blob: &[u8],
    ) -> Result<(), ReviewStoreError>;

    fn oauth_session(&self, owner_did: &str) -> Result<Option<Vec<u8>>, ReviewStoreError>;

    fn remove_oauth_session(&self, owner_did: &str) -> Result<(), ReviewStoreError>;
}

/// Forget a person (US-BRA-012, ADR-074): delete every row the app holds
/// about `owner_did`, in one transaction, and nothing else. Anonymous
/// `kpi_counters` are not hers and stay; `tally` is added in the same
/// transaction.
pub trait ForgetPort: Send + Sync {
    fn purge_owner(&self, owner_did: &str, tally: KpiTally<'_>) -> Result<(), ReviewStoreError>;
}

/// What a sweep does with one name the store holds (ADR-016 D8). The pure
/// verdict is `review_domain::repo_sweep`'s; this is what the store is asked
/// to carry out.
///
/// Which ROWS each one means is the store's own work: a row is reached only
/// through a repo it really names, and an id decides a row only against the
/// id that row holds itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RepoSweepAction {
    /// Nothing public is served under this name: everything held under it
    /// goes, whatever id a row holds.
    DeleteEverything { full_name: String },
    /// The name serves a public repo with id `keeps`: what belongs to
    /// another id goes, what belongs to `keeps` stays.
    DeleteOtherThan { full_name: String, keeps: u64 },
    /// The same repo under a new name: a row that NAMES the repo with
    /// `repo_id` takes `new_full_name`; what was recorded under the old
    /// name, and anything under it belonging to another id, goes.
    Renamed {
        full_name: String,
        repo_id: u64,
        new_full_name: String,
    },
}

impl RepoSweepAction {
    /// The name the action is about.
    pub fn full_name(&self) -> &str {
        match self {
            Self::DeleteEverything { full_name }
            | Self::DeleteOtherThan { full_name, .. }
            | Self::Renamed { full_name, .. } => full_name,
        }
    }
}

/// How many rows one sweep took out, per kind (ADR-016 D8). A log line
/// carries these and no name.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SweptCounts {
    pub suggestions_deleted: u64,
    pub imports_deleted: u64,
    pub choices_deleted: u64,
    pub scan_rows_deleted: u64,
    pub plans_deleted: u64,
    pub renamed: u64,
}

impl SweptCounts {
    /// Whether the sweep took anything out or moved anything. A sweep that
    /// did neither says nothing (ADR-016 D8).
    pub fn touched_anything(&self) -> bool {
        *self != Self::default()
    }
}

/// Sweep what the store holds about repos GitHub no longer serves publicly
/// under their name (ADR-016 D8, I-PUB-2).
///
/// The one capability besides the forget that works ACROSS owners: a repo
/// made private is not one person's to keep, so every owner's rows under
/// that name go. It reaches no table that names a person alone — accounts,
/// sessions, GitHub accounts, scan runs and the anonymous counters are not
/// about a repo and are never touched (check-arch
/// `review_store_owner_scoped_sql`).
pub trait RepoSweepPort: Send + Sync {
    /// Every repo name any table of the store holds, deduplicated: what a
    /// sweep asks GitHub about.
    fn named_repos(&self) -> Result<Vec<String>, ReviewStoreError>;

    /// Carry out every action, all in ONE transaction: a sweep that fails
    /// part way leaves the store as it was. Every row is read again inside
    /// that transaction, so a row that changed since [`Self::named_repos`]
    /// was read is judged on what it holds NOW.
    fn apply_sweep(&self, actions: &[RepoSweepAction]) -> Result<SweptCounts, ReviewStoreError>;
}

/// The anonymous counters a state change adds in its own transaction
/// (OD-BRA-11), so a crash can never keep the change and lose the count, or
/// the reverse. Added only when the change takes effect.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct KpiTally<'a> {
    /// `YYYY-MM-DD`, UTC.
    pub day: &'a str,
    /// Names from the closed catalogue, one count each.
    pub events: &'a [&'static str],
}

impl KpiTally<'_> {
    /// Count nothing.
    pub const NONE: KpiTally<'static> = KpiTally {
        day: "",
        events: &[],
    };
}

/// One stored counter row: `(day YYYY-MM-DD, event, count)`. No owner.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KpiCounterRow {
    pub day: String,
    pub event: String,
    pub count: i64,
}

/// Aggregate, owner-free KPI counters (OD-BRA-11). An event name is a
/// `&'static str`: it comes from the closed catalogue, never from request data.
pub trait KpiCounterPort: Send + Sync {
    /// Add one to `event` on `day` (`YYYY-MM-DD`, UTC).
    fn count(&self, day: &str, event: &'static str) -> Result<(), ReviewStoreError>;

    /// Every counter row with `from <= day <= to`.
    fn counters_between(
        &self,
        from: &str,
        to: &str,
    ) -> Result<Vec<KpiCounterRow>, ReviewStoreError>;
}

/// A browser session to start: only hashes of the cookie and CSRF token,
/// and the one way it was opened (ADR-003 §1). The two cases carry
/// different facts because they know different things: an ATProto sign-in
/// has just been told her handle and her provider by that provider, and a
/// GitHub sign-in knows only which GitHub account approved it and which DID
/// had connected that account. Neither case can be built with the other's
/// facts, so no session can be started without saying how it was opened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NewWebSession {
    /// She signed in at her own ATProto provider: her handle and endpoint
    /// are what that provider just verified, so the account row is written
    /// from them.
    Atproto {
        session_hash: String,
        csrf_hash: String,
        owner_did: String,
        handle: String,
        pds_endpoint: String,
    },
    /// She signed in with a GitHub account connected to `owner_did`: that
    /// DID is already known to the app, so this case states no handle and
    /// no endpoint and writes no account fact.
    Github {
        session_hash: String,
        csrf_hash: String,
        owner_did: String,
        /// The GitHub account that opened it (`github_user_id`), so
        /// removing that account can end the sessions it opened.
        github_user_id: u64,
    },
}

impl NewWebSession {
    /// The hash of the cookie value this session is named by.
    pub fn session_hash(&self) -> &str {
        match self {
            Self::Atproto { session_hash, .. } | Self::Github { session_hash, .. } => session_hash,
        }
    }

    /// The hash of its anti-forgery token.
    pub fn csrf_hash(&self) -> &str {
        match self {
            Self::Atproto { csrf_hash, .. } | Self::Github { csrf_hash, .. } => csrf_hash,
        }
    }

    /// Whose session it is.
    pub fn owner_did(&self) -> &str {
        match self {
            Self::Atproto { owner_did, .. } | Self::Github { owner_did, .. } => owner_did,
        }
    }

    /// The stored authority name of this case: every row says which door it
    /// came through, and says it explicitly (K16).
    pub fn authority(&self) -> &'static str {
        match self {
            Self::Atproto { .. } => ATPROTO_AUTHORITY,
            Self::Github { .. } => GITHUB_AUTHORITY,
        }
    }

    /// The GitHub account that opened it, where GitHub opened it.
    pub fn opened_github_user_id(&self) -> Option<u64> {
        match self {
            Self::Atproto { .. } => None,
            Self::Github { github_user_id, .. } => Some(*github_user_id),
        }
    }
}

/// The stored name of the ATProto door. It is also what a row carrying no
/// name of its own means: before v3 her own sign-in was the only way in
/// (L7), so a null authority is one of these.
pub const ATPROTO_AUTHORITY: &str = "atproto";

/// The stored name of the GitHub door (ADR-005 §1).
pub const GITHUB_AUTHORITY: &str = "github";

/// A live browser session, as its row names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebSession {
    pub owner_did: String,
    pub handle: String,
    pub csrf_hash: String,
    /// The authority it was opened with, as stored. It is read back by
    /// `review_domain::session::SessionAuthority::parse`, which answers
    /// nothing for a name this build never wrote; a row NEVER changes the
    /// authority it was written with (L9).
    pub authority: String,
    /// The GitHub account that opened it, where a GitHub sign-in did.
    pub opened_github_user_id: Option<u64>,
}

/// Browser sessions (create, resolve, end). Time is the caller's: `now` is
/// the app's clock in unix seconds, so a session starts and expires by it.
pub trait SessionPort: Send + Sync {
    /// Start a session at `now`; it expires 30 days later (ADR-073). The
    /// case of `session` decides what is written beside it: an ATProto
    /// sign-in's handle and endpoint, or a GitHub sign-in's opening
    /// account and nothing of hers.
    fn start_session(
        &self,
        session: &NewWebSession,
        now: i64,
        tally: KpiTally<'_>,
    ) -> Result<(), ReviewStoreError>;

    /// The session whose cookie hashes to `session_hash`, if still live at `now`.
    fn resolve_session(
        &self,
        session_hash: &str,
        now: i64,
    ) -> Result<Option<WebSession>, ReviewStoreError>;

    fn end_session(&self, session_hash: &str, owner_did: &str) -> Result<(), ReviewStoreError>;
}

/// A person's GitHub link (ADR-076): the numeric id is what was proven; the
/// login is how it was named at the time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GithubLink {
    pub github_login: String,
    pub github_user_id: u64,
    /// `false` once a re-check failed: verify again before any scan.
    pub verified: bool,
    /// Whether this account was connected to the DID through GitHub OAuth
    /// (ADR-002 §1), as the row records it. The store adapter is the only
    /// producer of the value: it is read, never asserted by a caller.
    pub oauth: OauthProof,
}

/// An account that may join the owner's list (D-RRA-15).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccountAdmitted {
    /// Not listed before: added, verified, last in `added_at` order.
    Added,
    /// Listed but unverified: verified again in its place.
    Reverified,
}

/// Why an account cannot join the owner's list; nothing changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccountRefusal {
    /// Listed and verified already.
    AlreadyListed,
    /// Another DID holds it verified (one owner per GitHub account).
    HeldByAnotherOwner,
    /// The owner already lists the most accounts one sign-in may have.
    AtLimit,
}

/// The decision on adding (or verifying again) one GitHub account.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccountAdmission {
    Admitted(AccountAdmitted),
    Refused(AccountRefusal),
}

/// A DID's GitHub accounts (`github_accounts`, keyed by GitHub's numeric
/// id, ADR-088 §2), oldest first.
pub trait GithubAccountsRead: Send + Sync {
    fn github_accounts(&self, owner_did: &str) -> Result<Vec<GithubLink>, ReviewStoreError>;

    /// Does a DID other than `owner_did` hold `github_user_id` verified?
    /// (Only the answer; never which DID.)
    fn verified_for_another_owner(
        &self,
        owner_did: &str,
        github_user_id: u64,
    ) -> Result<bool, ReviewStoreError>;

    /// Who connected `github_user_id` through GitHub OAuth (ADR-002 §1), as
    /// the rows answer: the GitHub door asks this and opens a session only
    /// for a single answer. A bio-verified row is NOT a connection, so it
    /// opens nothing.
    fn oauth_connected_owner(
        &self,
        github_user_id: u64,
    ) -> Result<ConnectedOwner, ReviewStoreError>;
}

/// Who a GitHub account opens, as the rows answer it. At most one DID may
/// hold a GitHub id (ADR-002 §1, L4); `Several` is that invariant broken,
/// and it is an answer of its own so that no reader can mistake it for the
/// one owner by taking the first row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConnectedOwner {
    /// Exactly one DID connected it: the door opens that DID's session.
    Owner(String),
    /// No DID connected it: there is no account here to open.
    NobodyConnected,
    /// More than one DID answers for the same GitHub id, so which one the
    /// account proves is unknown: the door opens nothing.
    Several,
}

/// A GitHub authorization the app started and is waiting for (ADR-003 §2),
/// keyed by the hash of its state secret: why it was started, for whom, and
/// when it stops being answerable. Single-use: taking it spends it, whatever
/// the return then says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GithubAuthRow {
    /// The stored purpose name, read back by the pure parser
    /// (`review_domain::github_auth::purpose_of`).
    pub purpose: String,
    /// The DID a connect was started for; `None` for a sign-in.
    pub owner_did_expected: Option<String>,
    /// Unix seconds at which it stops being answerable.
    pub expires_at: i64,
}

/// The GitHub authorizations in flight (ADR-003 §2).
pub trait GithubAuthRequestPort: Send + Sync {
    /// Keep a started authorization under `state_hash` until `expires_at`,
    /// and sweep the rows of this owner (and the ownerless sign-in rows)
    /// that `now` has left behind.
    fn start_github_auth(
        &self,
        state_hash: &str,
        purpose: &str,
        owner_did_expected: Option<&str>,
        expires_at: i64,
        now: i64,
    ) -> Result<(), ReviewStoreError>;

    /// Take the authorization `state_hash` names: the row goes whatever the
    /// return says, so a second return for the same approval finds nothing.
    fn take_github_auth(&self, state_hash: &str)
        -> Result<Option<GithubAuthRow>, ReviewStoreError>;
}

/// Adds a proven account to a DID's list, or verifies a listed one again
/// (held by the GitHub step's route only).
pub trait GithubAccountsWrite: Send + Sync {
    /// Add `github_user_id` verified to `owner_did`'s accounts, or verify it
    /// again when it is listed unverified. Both limits are checked again in
    /// the same transaction: at most `max_accounts` per DID, and one
    /// verified DID per GitHub id. A refusal changes nothing; `tally` is
    /// added only when the account was admitted.
    fn add_or_reverify(
        &self,
        owner_did: &str,
        github_login: &str,
        github_user_id: u64,
        max_accounts: usize,
        tally: KpiTally<'_>,
    ) -> Result<AccountAdmission, ReviewStoreError>;

    /// Record that `github_user_id` was connected to `owner_did` at GitHub
    /// (ADR-002 §1): the account joins the DID's list, or keeps its place in
    /// it, and the connection is recorded as the proof it is. The same two
    /// limits hold in the same transaction, counting a recorded connection
    /// as a claim on the account: at most `max_accounts` per DID, and one
    /// DID per GitHub id. A refusal changes nothing.
    fn connect_account(
        &self,
        owner_did: &str,
        github_login: &str,
        github_user_id: u64,
        max_accounts: usize,
        tally: KpiTally<'_>,
    ) -> Result<AccountAdmission, ReviewStoreError>;
}

/// A re-check of one listed account changed its standing (scan, publish,
/// the GitHub step).
pub trait AccountStatusWrite: Send + Sync {
    /// The account stays, marked unverified, with why.
    fn mark_account_unverified(
        &self,
        owner_did: &str,
        github_user_id: u64,
        verdict: &str,
    ) -> Result<(), ReviewStoreError>;

    /// The listed account passed a re-check: verified again under the login
    /// it has now, unless another DID holds it verified (then unchanged).
    fn mark_account_verified(
        &self,
        owner_did: &str,
        github_user_id: u64,
        github_login: &str,
    ) -> Result<(), ReviewStoreError>;
}

/// Notes how many eligible repos a live listing of one account showed
/// (`eligible_count_seen`), the stand-in when no listing is at hand.
pub trait AccountListingNote: Send + Sync {
    fn record_eligible_count(
        &self,
        owner_did: &str,
        github_user_id: u64,
        eligible: usize,
    ) -> Result<(), ReviewStoreError>;
}

/// The one-account view the pages read: a DID's first GitHub account.
pub trait GithubLinkPort: GithubAccountsRead {
    fn github_link(&self, owner_did: &str) -> Result<Option<GithubLink>, ReviewStoreError> {
        Ok(self.github_accounts(owner_did)?.into_iter().next())
    }
}

impl<T: GithubAccountsRead + ?Sized> GithubLinkPort for T {}

/// How a scan run ended (or that it is still running), as `scan_runs.status`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScanStatus {
    Running,
    Completed,
    RateLimited,
    Interrupted,
    OwnershipFailed,
}

impl ScanStatus {
    pub const ALL: [ScanStatus; 5] = [
        Self::Running,
        Self::Completed,
        Self::RateLimited,
        Self::Interrupted,
        Self::OwnershipFailed,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Completed => "completed",
            Self::RateLimited => "rate_limited",
            Self::Interrupted => "interrupted",
            Self::OwnershipFailed => "ownership_failed",
        }
    }

    pub fn parse(stored: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.as_str() == stored)
    }

    /// What a run's status is once the app has restarted: nothing survives
    /// a restart still running, so a `running` run was interrupted; every
    /// finished status stands.
    pub fn after_restart(self) -> Self {
        match self {
            Self::Running => Self::Interrupted,
            finished => finished,
        }
    }
}

/// What one scan found, counted over the keys that scan derived (DWD-11):
/// how many became new pending suggestions, and how many were already
/// published (or retracted) or declined — plus how many waiting suggestions
/// it took out of the queue because nothing supports them any more
/// (ADR-015 D4). The withdrawn count is what the store really removed, never
/// what a decision hoped to remove.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ScanCounts {
    pub new: usize,
    pub already_published: usize,
    pub declined_hidden: usize,
    pub withdrawn: usize,
}

/// A scan run as the owner sees it: how it stands, when a paused run may
/// resume (`resume_after`, Unix seconds), and what it found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScanRun {
    pub status: ScanStatus,
    pub resume_after: Option<i64>,
    pub counts: ScanCounts,
    /// How many of its planned repos were read — `None` for a run that
    /// recorded no plan at all (a run kept by a release before this app
    /// stored scan plans), which has nothing to count. A run that planned
    /// repos and read none of them counts them: `Some(0)`.
    pub repos_read: Option<usize>,
}

/// Owner-scoped scan runs (`scan_runs`).
pub trait ScanRunPort: Send + Sync {
    /// Record that a run started (`running`).
    fn start_scan(&self, owner_did: &str, run_id: &str) -> Result<(), ReviewStoreError>;

    /// Record how a started run ended and what it found, with `tally`.
    fn finish_scan(
        &self,
        owner_did: &str,
        run_id: &str,
        status: ScanStatus,
        resume_after: Option<i64>,
        counts: ScanCounts,
        tally: KpiTally<'_>,
    ) -> Result<(), ReviewStoreError>;

    /// The owner's most recent run, if any.
    fn latest_scan(&self, owner_did: &str) -> Result<Option<ScanRun>, ReviewStoreError>;

    /// At startup: every run left `running` by a crash or restart becomes
    /// what [`ScanStatus::after_restart`] says (`interrupted`), so the
    /// one-running-scan-per-owner limit cannot wedge anyone. Returns the
    /// owners whose runs changed (sorted), so their scans can resume.
    fn interrupt_running_scans(&self) -> Result<Vec<String>, ReviewStoreError>;

    /// The owners with a run paused for GitHub's budget (`rate_limited`),
    /// sorted: at startup their scans are scheduled to resume.
    fn owners_with_paused_scans(&self) -> Result<Vec<String>, ReviewStoreError>;

    /// Freeze `run_id`'s plan before its first read (ADR-088 §6): one row
    /// per repo with the status it carries — `planned` for a repo this run
    /// still has to read, `read` for one an earlier run of the same scan
    /// read and this run takes over — its position the order of `rows`.
    fn record_plan(
        &self,
        owner_did: &str,
        run_id: &str,
        rows: &[ScanPlanRow],
    ) -> Result<(), ReviewStoreError>;

    /// The planned repo at `position` of `run_id` was read.
    fn mark_repo_read(
        &self,
        owner_did: &str,
        run_id: &str,
        position: usize,
    ) -> Result<(), ReviewStoreError>;

    /// The planned repo at `position` of `run_id` was passed over for
    /// `reason`: ITS OWN row carries the skip, so the run has one row per
    /// planned repo and a run picking the plan up neither reads it again
    /// nor loses why it was passed over.
    fn mark_repo_skipped(
        &self,
        owner_did: &str,
        run_id: &str,
        position: usize,
        reason: RepoSkipReason,
    ) -> Result<(), ReviewStoreError>;

    /// Record the chosen repos `run_id` skips (`skipped` rows with their
    /// reason), after its plan rows.
    fn record_skipped(
        &self,
        owner_did: &str,
        run_id: &str,
        skipped: &[SkippedScanRepo],
    ) -> Result<(), ReviewStoreError>;

    /// Record how each listed account's bio check ended in run `run_id`
    /// (ids and outcomes only: no login, no bio, no DID).
    fn record_account_checks(
        &self,
        owner_did: &str,
        run_id: &str,
        checks: &[AccountCheckRecord],
    ) -> Result<(), ReviewStoreError>;
}

/// READS of the owner's latest frozen scan plan (design I-13: split from
/// the [`ScanRunPort`] writes).
pub trait ScanPlanRead: Send + Sync {
    /// Every row of the plan of the owner's most recent run, in position
    /// order (empty: none recorded, e.g. a run paused before plans existed).
    fn latest_plan(&self, owner_did: &str) -> Result<Vec<ScanPlanRow>, ReviewStoreError>;

    /// The chosen repos the owner's most recent run skipped, in order.
    fn latest_skipped(&self, owner_did: &str) -> Result<Vec<SkippedScanRepo>, ReviewStoreError>;

    /// How each account's bio check ended in the owner's most recent run,
    /// in account order (empty when it recorded none).
    fn latest_account_checks(
        &self,
        owner_did: &str,
    ) -> Result<Vec<AccountCheckRecord>, ReviewStoreError>;
}

/// Where a repo a scan reads, and so each suggestion it yields, comes from:
/// one of the owner's listed accounts, or a repo she imported.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum RepoSource {
    Account(u64),
    Imported(u64),
}

/// How one listed account's bio check ended in a scan (D-RRA-T1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccountCheckOutcome {
    /// The bio holds the DID: its repos were read.
    Passed,
    /// The bio read failed or the DID is gone: marked unverified, nothing read.
    Failed,
    /// Rate limit or outage: status kept, nothing read (AC-004.8).
    NotReached,
}

impl AccountCheckOutcome {
    pub const ALL: [AccountCheckOutcome; 3] = [Self::Passed, Self::Failed, Self::NotReached];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Passed => "passed",
            Self::Failed => "failed",
            Self::NotReached => "not_reached",
        }
    }

    pub fn parse(stored: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|outcome| outcome.as_str() == stored)
    }
}

/// One listed account's check in a scan, in account order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AccountCheckRecord {
    pub github_user_id: u64,
    pub outcome: AccountCheckOutcome,
}

/// One row of a recorded plan and how far its run got with it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScanPlanRow {
    pub repo: PlannedScanRepo,
    pub status: PlanRowStatus,
}

/// One repo of a scan's frozen plan, read for the source it came from: one
/// of the owner's listed accounts, or her import.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedScanRepo {
    pub repo_id: u64,
    /// `owner/name` as listed when the plan was frozen.
    pub full_name: String,
    pub source: RepoSource,
    /// Why the pre-feature scan would never have read it (KPI-RRA-1), kept
    /// on the row so a resumed run's suggestions carry it too.
    pub outside_default: Option<OutsideDefault>,
}

/// How far a run got with one row of its frozen plan (ADR-088 §6).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlanRowStatus {
    Planned,
    Read,
    Skipped,
}

impl PlanRowStatus {
    pub const ALL: [PlanRowStatus; 3] = [Self::Planned, Self::Read, Self::Skipped];

    /// How a row's status is stored.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Planned => "planned",
            Self::Read => "read",
            Self::Skipped => "skipped",
        }
    }

    /// The status a stored `status` names.
    pub fn parse(stored: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|status| status.as_str() == stored)
    }
}

/// Why a chosen repo is not read (AC-002.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum RepoSkipReason {
    Fork,
    Archived,
    /// Gone from the account's complete listing, or a fresh read found it
    /// missing or owned by someone else.
    MissingOrTransferred,
    /// A resume found its account's bio no longer holds the DID.
    AccountUnverified,
}

impl RepoSkipReason {
    /// The stored `skip_reason`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Fork => "fork",
            Self::Archived => "archived",
            Self::MissingOrTransferred => "missing_or_transferred",
            Self::AccountUnverified => "account_unverified",
        }
    }

    /// The reason a stored `skip_reason` names.
    pub fn parse(stored: &str) -> Option<Self> {
        [
            Self::Fork,
            Self::Archived,
            Self::MissingOrTransferred,
            Self::AccountUnverified,
        ]
        .into_iter()
        .find(|reason| reason.as_str() == stored)
    }
}

/// One chosen repo a scan did not read, named as it was chosen. A repo she
/// imported is skipped exactly like one of an account's: the source says
/// which, and so which way out of her choice it has.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkippedScanRepo {
    pub repo_id: u64,
    /// `owner/name` as saved in the choice.
    pub full_name: String,
    pub source: RepoSource,
    pub reason: RepoSkipReason,
}

/// One repo of a saved choice (ADR-088 §3): every repo shown at Save is
/// kept, ticked or not, keyed by GitHub's numeric repo id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedRepoChoice {
    pub repo_id: u64,
    /// `owner/name` as shown at Save.
    pub full_name: String,
    pub ticked: bool,
}

/// READS of an owner's saved repo choices (the choose page, the scan).
pub trait RepoChoiceRead: Send + Sync {
    /// The saved choice of one of the owner's accounts; empty when none was
    /// ever saved (today's default ticks apply).
    fn saved_choice(
        &self,
        owner_did: &str,
        github_user_id: u64,
    ) -> Result<Vec<SavedRepoChoice>, ReviewStoreError>;
}

/// WRITES of an owner's saved repo choice (the choose page's Save only).
pub trait RepoChoiceWrite: Send + Sync {
    /// Save `rows` as the account's choice: each row's tick replaces the
    /// stored one, and a stored repo not among `rows` is no longer ticked.
    /// `tally` is added in the same transaction. Only while the owner still
    /// lists the account, judged in that transaction (review R1): `false`
    /// when she no longer does, and then nothing is written or counted.
    fn save_choice(
        &self,
        owner_did: &str,
        github_user_id: u64,
        rows: &[SavedRepoChoice],
        tally: KpiTally<'_>,
    ) -> Result<bool, ReviewStoreError>;
}

/// What removing one of the owner's accounts did (ADR-088 §8).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccountRemoval {
    /// The account, its saved choice and its `deleted_pending` pending
    /// suggestions are gone; declined and published keys stay.
    Removed { deleted_pending: usize },
    /// The owner lists no such account: nothing changed.
    NotListed,
}

/// Removes a source from the owner's scope (US-RRA-008, D-RRA-17). Held
/// only by the remove routes (ADR-082 precedent). Only `pending`
/// suggestions are ever deleted; nothing is written to any PDS.
pub trait ScopeRemovalPort: Send + Sync {
    /// Delete the owner's account `github_user_id`, its `repo_choices` rows
    /// and its pending suggestions in ONE transaction, with `tally` when it
    /// was listed.
    fn remove_account(
        &self,
        owner_did: &str,
        github_user_id: u64,
        tally: KpiTally<'_>,
    ) -> Result<AccountRemoval, ReviewStoreError>;

    /// Delete the owner's import `repo_id` and its pending suggestions in
    /// ONE transaction, with `tally` when it was hers (D-RRA-17). Its
    /// declined keys stay; an imported repo has no published keys.
    fn remove_import(
        &self,
        owner_did: &str,
        repo_id: u64,
        tally: KpiTally<'_>,
    ) -> Result<ImportRemoval, ReviewStoreError>;
}

/// What removing one of the owner's imports did (ADR-088 §8).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImportRemoval {
    /// The import `full_name`, held for `held_secs`, and its
    /// `deleted_pending` pending suggestions are gone.
    Removed {
        full_name: String,
        deleted_pending: usize,
        held_secs: u64,
    },
    /// The owner imports no such repo: nothing changed.
    NotImported,
}

/// A public repo the owner named that none of her listed accounts owns
/// (US-RRA-005, ADR-088 §4): read by her scans, its suggestions private.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportedRepo {
    pub repo_id: u64,
    /// `owner/name` as GitHub served it when it was added.
    pub full_name: String,
}

/// READS of the owner's imported repos (the choose page, the scan).
pub trait ImportedReposRead: Send + Sync {
    /// The owner's imports, in the order she added them.
    fn imports(&self, owner_did: &str) -> Result<Vec<ImportedRepo>, ReviewStoreError>;
}

/// WRITES of the owner's imported repos ("Add repo" only).
pub trait ImportedReposWrite: Send + Sync {
    /// List `repo` as the owner's import, with `tally` in the same
    /// transaction; re-adding a listed repo changes nothing.
    fn add_import(
        &self,
        owner_did: &str,
        repo: &ImportedRepo,
        tally: KpiTally<'_>,
    ) -> Result<(), ReviewStoreError>;
}

/// Moves an import to the owned list of the listed account that owns it
/// now (BR-RRA-5, US-RRA-006). Held by the verify route and the scan.
pub trait ScopeMovePort: Send + Sync {
    /// In ONE transaction: the owner's import `moved.repo_id` is deleted;
    /// when the account `github_user_id` has no saved choice,
    /// `choice_if_absent` (its current ticks) is stored as it; `moved`,
    /// named as listed now, is ticked in that choice; and the repo's
    /// suggestions now come from that account. `tally` with it. `false`,
    /// nothing changed, when the repo is not her import.
    fn move_import_to_account(
        &self,
        owner_did: &str,
        moved: &ImportedRepo,
        github_user_id: u64,
        choice_if_absent: &[SavedRepoChoice],
        tally: KpiTally<'_>,
    ) -> Result<bool, ReviewStoreError>;
}

/// A suggestion's identity (BR-1): one per (subject, predicate, object).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SuggestionKey {
    pub subject: String,
    pub predicate: String,
    pub object: String,
}

/// Where a suggestion stands (`suggestions.state`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SuggestionState {
    Pending,
    Declined,
    Published,
    Retracted,
}

impl SuggestionState {
    pub const ALL: [SuggestionState; 4] = [
        Self::Pending,
        Self::Declined,
        Self::Published,
        Self::Retracted,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Declined => "declined",
            Self::Published => "published",
            Self::Retracted => "retracted",
        }
    }

    pub fn parse(stored: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.as_str() == stored)
    }
}

/// A private suggestion: the key, its confidence in basis points, the
/// evidence URLs and the "why" of each producing signal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Suggestion {
    pub key: SuggestionKey,
    pub confidence_bp: u16,
    pub evidence: Vec<String>,
    pub why: Vec<String>,
    /// `owner/repo` the suggestion was derived from.
    pub source_repo: String,
}

/// Why a suggestion's repo is one the pre-feature scan would never have
/// read (`suggestions.outside_default`, KPI-RRA-1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutsideDefault {
    /// An owned repo the owner chose outside today's default top 5.
    OwnedChoice,
    /// A repo of an account other than the owner's first: the pre-feature
    /// scan read only the first (KPI-RRA-1, UC-RRA-7).
    OtherAccount,
}

impl OutsideDefault {
    pub const ALL: [OutsideDefault; 2] = [Self::OwnedChoice, Self::OtherAccount];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::OwnedChoice => "owned_choice",
            Self::OtherAccount => "other_account",
        }
    }

    pub fn parse(stored: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|tag| tag.as_str() == stored)
    }
}

/// Where a batch of suggestions came from: a repo of one of the owner's
/// GitHub accounts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SuggestionSource {
    pub account_id: u64,
    pub repo_id: u64,
    pub outside_default: Option<OutsideDefault>,
}

/// Owner-scoped READS of the suggestion queue (page renders).
pub trait ReviewStateRead: Send + Sync {
    /// The owner's pending suggestions, in a stable order.
    fn pending_suggestions(&self, owner_did: &str) -> Result<Vec<Suggestion>, ReviewStoreError>;

    /// Every key the owner has ever been offered, with its state.
    fn suggestion_states(
        &self,
        owner_did: &str,
    ) -> Result<Vec<(SuggestionKey, SuggestionState)>, ReviewStoreError>;

    /// Where each of the owner's pending suggestions came from (a pending
    /// suggestion stored without a source is absent).
    fn pending_sources(
        &self,
        owner_did: &str,
    ) -> Result<Vec<(SuggestionKey, RepoSource)>, ReviewStoreError>;

    /// Whether the owner's suggestion `key` came from a repo outside
    /// today's default top 5 (`None`: inside it, or not found).
    fn outside_default(
        &self,
        owner_did: &str,
        key: &SuggestionKey,
    ) -> Result<Option<OutsideDefault>, ReviewStoreError>;
}

/// Owner-scoped WRITES to the suggestion queue (transitions).
pub trait ReviewStateWrite: Send + Sync {
    /// Add new pending suggestions from `source` (a key already held is left
    /// untouched), noting the account repo each came from and whether it was
    /// outside today's default. Race-proof against a removal (ADR-088 §7):
    /// each insert, in the same transaction, happens only while the source
    /// account is still listed for the owner, so nothing is ever added for a
    /// removed source whichever commits first.
    fn add_pending_from_listed_source(
        &self,
        owner_did: &str,
        source: &SuggestionSource,
        suggestions: &[Suggestion],
    ) -> Result<(), ReviewStoreError>;

    /// Add new pending suggestions from the owner's import `repo_id`,
    /// stored with source `imported` (never publishable, BR-RRA-1). Like
    /// [`Self::add_pending_from_listed_source`], each insert happens only
    /// while the import is still listed (ADR-088 §7, U-RRA-D9).
    fn add_pending_from_import(
        &self,
        owner_did: &str,
        repo_id: u64,
        suggestions: &[Suggestion],
    ) -> Result<(), ReviewStoreError>;

    /// Take the owner's WAITING suggestions `keys` about `source_repo` out
    /// of the queue, because the repo was read whole and no rule supports
    /// them any anymore (ADR-015 D4). Returns how many actually left.
    ///
    /// Scoped to ONE owner and ONE source repo: another owner's queue, and
    /// another repo of this owner's, are out of reach of the statement. In
    /// one transaction each removal happens only while the row is still
    /// `pending`, so a key the owner published or declined while the scan ran
    /// is left exactly as she left it, whichever commits first. A withdrawn
    /// key is forgotten rather than remembered: should its evidence come
    /// back, a later scan offers it again.
    fn withdraw_pending(
        &self,
        owner_did: &str,
        source_repo: &str,
        keys: &[SuggestionKey],
    ) -> Result<usize, ReviewStoreError>;

    /// Move `key` from `from` to `to`; `false` when it was not in `from`.
    /// `tally` is added only when it moved.
    fn change_state(
        &self,
        owner_did: &str,
        key: &SuggestionKey,
        from: SuggestionState,
        to: SuggestionState,
        tally: KpiTally<'_>,
    ) -> Result<bool, ReviewStoreError>;
}

// -----------------------------------------------------------------------------
// US-BRA-004 — publish plans and the create-only write to the user's own repo
// -----------------------------------------------------------------------------

/// Which confirm a stored plan belongs to (data-models `plans.kind`). The
/// store takes a plan only for the confirm of its own kind, so a share
/// draft can never be executed by the claim publish route, nor a publish
/// plan by `/share`, nor either as a retraction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PlanKind {
    /// "Publish to my repo": create the previewed claim.
    Publish,
    /// "Confirm retraction": create the previewed retraction.
    Retract,
    /// "Post to Bluesky": create the previewed share post.
    Share,
    /// "Publish counter-claim": create the previewed counter-claim (ADR-008).
    Counter,
}

impl PlanKind {
    pub const ALL: [PlanKind; 4] = [Self::Publish, Self::Retract, Self::Share, Self::Counter];

    /// The `plans.kind` column value.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Publish => "publish",
            Self::Retract => "retract",
            Self::Share => "share",
            Self::Counter => "counter",
        }
    }
}

/// A plan as stored between preview and confirm (Plan-value pattern): the
/// exact record the preview showed, under the confirm it belongs to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredPublishPlan {
    /// The record key = the claim's canonical CID (publish, retract), or a
    /// random id (share).
    pub plan_id: String,
    pub kind: PlanKind,
    pub key: SuggestionKey,
    /// The exact `org.openlore.claim` record JSON to be written.
    pub record_json: String,
}

/// A plan as it left the store: the plan and when it stops being
/// confirmable (`expires_at`, Unix seconds — ADR-074, +30 min).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TakenPublishPlan {
    pub plan: StoredPublishPlan,
    pub expires_at: i64,
}

/// Owner-scoped publish plans. `take` removes the plan as it returns it, so
/// a plan is executed at most once; whether it is still fresh is the
/// caller's (pure) decision over the returned `expires_at`.
pub trait PublishPlanPort: Send + Sync {
    fn put_publish_plan(
        &self,
        owner_did: &str,
        plan: &StoredPublishPlan,
        expires_at: i64,
    ) -> Result<(), ReviewStoreError>;
    /// Take the owner's plan `plan_id` of `kind`; a plan of another kind is
    /// neither returned nor removed.
    fn take_publish_plan(
        &self,
        owner_did: &str,
        plan_id: &str,
        kind: PlanKind,
    ) -> Result<Option<TakenPublishPlan>, ReviewStoreError>;
}

/// The record a create landed (or already held, ADR-073 idempotency).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreatedRecord {
    pub uri: String,
}

/// Why the user's PDS did not take or return a record.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RepoWriteError {
    #[error("no live session for this account")]
    NoSession,
    /// No connection to the PDS was made, so nothing was sent (U-43).
    #[error("the PDS is unreachable: {detail}")]
    Unreachable { detail: String },
    /// The request was sent but no answer came back: the PDS may have
    /// stored it (U-43).
    #[error("the PDS did not answer: {detail}")]
    AnswerLost { detail: String },
    #[error("the PDS session has expired")]
    SessionExpired,
    #[error("the PDS refused the request ({status}): {detail}")]
    Refused { status: u16, detail: String },
}

/// Create-only access to the signed-in user's OWN repo, in exactly two
/// collections — claims and the share post (ADR-073, I-BRA-8): there is no
/// update, put or delete to call.
#[async_trait]
pub trait UserRepoWritePort: Send + Sync {
    /// Create `record` under `rkey` in `owner_did`'s claim collection via
    /// the user's DPoP session. An existing record under the same key is
    /// success (the key is the content's CID).
    async fn create_claim_record(
        &self,
        owner_did: &str,
        rkey: &str,
        record: &serde_json::Value,
    ) -> Result<CreatedRecord, RepoWriteError>;

    /// Create the owner's opt-in share post (`app.bsky.feed.post`,
    /// US-BRA-008) in their own repo; the PDS assigns its record key.
    async fn create_post_record(
        &self,
        owner_did: &str,
        record: &serde_json::Value,
    ) -> Result<CreatedRecord, RepoWriteError>;
}

/// Read a claim record back from the user's own repo (DWD-5 read-back).
#[async_trait]
pub trait UserRepoReadPort: Send + Sync {
    async fn read_claim_record(
        &self,
        owner_did: &str,
        rkey: &str,
    ) -> Result<serde_json::Value, RepoWriteError>;
}

#[cfg(test)]
mod tests {
    //! Universe: the five `scan_runs.status` values. A restart moves
    //! exactly `running` (to `interrupted`) and leaves every other status.
    use super::*;
    use proptest::prelude::*;

    /// ADR-016 D8: a sweep speaks only when it changed something, and an
    /// action says which name GitHub was asked about.
    #[test]
    fn a_sweep_that_changed_nothing_says_nothing_and_an_action_names_its_repo() {
        assert!(!SweptCounts::default().touched_anything());
        let renamed = SweptCounts {
            renamed: 1,
            ..SweptCounts::default()
        };
        assert!(renamed.touched_anything());
        let full_name = "acme/tool".to_string();
        for action in [
            RepoSweepAction::DeleteEverything {
                full_name: full_name.clone(),
            },
            RepoSweepAction::DeleteOtherThan {
                full_name: full_name.clone(),
                keeps: 5,
            },
            RepoSweepAction::Renamed {
                full_name: full_name.clone(),
                repo_id: 5,
                new_full_name: "acme/new".to_string(),
            },
        ] {
            assert_eq!(action.full_name(), "acme/tool");
        }
    }

    /// Mutation pin (Phase 5): each stored plan-row status reads back.
    #[test]
    fn each_stored_plan_row_status_reads_back() {
        let read: Vec<Option<PlanRowStatus>> = ["planned", "read", "skipped", "done"]
            .map(PlanRowStatus::parse)
            .to_vec();
        assert_eq!(
            read,
            [
                Some(PlanRowStatus::Planned),
                Some(PlanRowStatus::Read),
                Some(PlanRowStatus::Skipped),
                None
            ]
        );
    }

    fn any_status() -> impl Strategy<Value = ScanStatus> {
        proptest::sample::select(ScanStatus::ALL.to_vec())
    }

    proptest! {
        #[test]
        fn after_a_restart_nothing_is_running_and_finished_runs_stand(status in any_status()) {
            let after = status.after_restart();
            prop_assert_ne!(after, ScanStatus::Running);
            prop_assert_eq!(after.after_restart(), after, "a second restart changes nothing");
            if status == ScanStatus::Running {
                prop_assert_eq!(after, ScanStatus::Interrupted);
            } else {
                prop_assert_eq!(after, status);
            }
        }
    }
}
