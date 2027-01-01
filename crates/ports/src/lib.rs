//! `ports` — core port traits the composition roots wire adapters into.
//!
//! Ports are function-shaped contracts (nw-fp-hexagonal-architecture):
//! each trait method is a port operation; each adapter is an
//! implementation. The pure core (claim-domain, lexicon) does NOT
//! import this crate — adapters and composition roots do.
//!
//! Async exception: network-bound ports carry `async fn` methods via
//! `async-trait` because network I/O is inherently async per ADR-004.
//! Hosted review-app ports live in their own bounded-context crate
//! (`review-ports`).

#![forbid(unsafe_code)]

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use claim_domain::{Cid, Did, ReferenceType, SignatureBlock, SignedClaim};
use serde::{Deserialize, Serialize};
use url::Url;

// -----------------------------------------------------------------------------
// Earned-trust probe contract (every adapter exposes one)
// -----------------------------------------------------------------------------
//
// `ProbeOutcome` + `ProbeRefusalReason` live in the dedicated `probe`
// submodule so the JSON contract (consumed by the tracing layer's
// `health.startup.refused` event) lives next to its tests.

mod probe;
pub use probe::{
    location_names_write_probe_key, write_probe_outcome, ProbeOutcome, ProbeRefusalReason,
    ProbeRefused, RepeatAnswer, WriteProbeSeen, WRITE_PROBE_KEY,
};

// -----------------------------------------------------------------------------
// serverless-philosophy-federation (ADR-062) — the opaque-instance transport.
// The write-capable `PublishPort` and the READ-ONLY `InstanceReadPort` are
// DISTINCT traits (DDD-8 capability split): the read port has no write method.
// -----------------------------------------------------------------------------

mod publish;
pub use publish::{
    InstanceError, InstanceKind, InstanceManifest, InstanceReadPort, ManifestEntry, PublishPort,
    RecordBytes, RoundTripVerdict, REASON_CID_ROUNDTRIP_FAILED, REASON_INSTANCE_UNREACHABLE,
    REASON_NOT_AN_OPENLORE_INSTANCE,
};

// -----------------------------------------------------------------------------
// Slice-03 (federated read) — peer storage port + cross-store row type
// -----------------------------------------------------------------------------
//
// `federated_row` declares the cross-store row type returned by
// `StoragePort::query_federated_by_subject` + the supporting peer
// identity / record types. The non-Option `author_did` field is the
// layer-1 anti-merging defense per WD-30.
//
// `peer_storage` declares the new `PeerStoragePort` trait (sync,
// local-DB only) plus its outcomes + `PeerStorageError`.

mod contribution_link;
mod federated_row;
mod github;
mod graph;
mod peer_storage;
/// public-repo-page (ADR-014 D3): what GitHub says one public repo IS.
mod repo_profile;

pub use federated_row::{
    AuthorRelationship, FederatedRow, PeerInfo, PeerRecordPage, PeerSubscription, SignedRecord,
    SourceTable, VerificationMethod,
};

// -----------------------------------------------------------------------------
// Slice-04 (scoring + graph) — attributed-claim feed + bounded-traversal ADTs
// -----------------------------------------------------------------------------
//
// `graph` declares the slice-04 in-memory value types returned by the four new
// `StoragePort` read methods (`query_by_object`, `query_by_contributor`,
// `query_attributed_for_scoring`, `traverse_graph`). Defined HERE (not in
// `scoring`) because BOTH the pure `scoring` core AND the `cli` composition
// root consume them, and `scoring -> ports` (never the reverse) — the
// non-cyclic home (component-boundaries.md §`crates/ports`; data-models.md
// §"In-memory value types"). `AttributedClaim` is hoisted from `scoring` (step
// 01-01) to here; `scoring` re-exports it. The non-`Option` `author_did` on
// `AttributedClaim` + `GraphEdge`, and the non-`Option` `claim_cid` on
// `GraphEdge`, are the I-GRAPH-2 / I-GRAPH-5 type-level anti-merging defenses.

pub use graph::{
    index_rows_authority, AttributedClaim, FeedAuthority, FeedAuthorityReadPort, GraphEdge,
    GraphNode, ScoringFeedRow, ScoringFilter, TraversalBound, TraversalResult,
};
pub use peer_storage::{
    plan_add_subscription, AddSubscriptionOutcome, AddSubscriptionPlan, HardPurgeOutcome,
    PeerStorageError, PeerStoragePort, SoftRemoveOutcome, WritePeerClaimOutcome,
};

// -----------------------------------------------------------------------------
// Slice-02 (github scraper) — GitHub port surface + harvested signal /
// candidate value types
// -----------------------------------------------------------------------------
//
// `github` owns the slice-02 value types that flow across `GithubPort`:
// `TargetKind` (repo vs user), `Signal` + `SignalKind` (one harvested public
// artifact), `CandidateClaim` (a purely-derived proposal; non-empty
// source_signals is the I-SCR-4 type-level auditability invariant), and
// `GithubError`. Placed in `ports` (not `scraper-domain`) per Q-DELIVER-3 so
// the trait signatures reference them with zero new `ports` dependency; the
// pure `scraper-domain` derivation crate (step 01-02) consumes these shapes.

pub use github::{
    classify_github_status, AccountRepoListing, CandidateClaim, CandidateClaimError,
    GithubAccountProfile, GithubError, Harvest, HarvestCoverage, ListedRepo, ListingExtent,
    OwnedRepo, PersonProfile, PublicActivitySummary, PublicOrg, PublicRepo, PublicRepos,
    RawContributor, RepoFacts, RepoName, RepoOwnerKind, Signal, SignalKind, SocialAccount,
    TargetKind, LISTING_PAGE_LIMIT, LISTING_PAGE_SIZE, PUBLIC_REPOS_PER_REQUEST,
};

pub use repo_profile::RepoProfile;

// contributor-philosophy-inference (DDD-4 / ADR-063 §3): the NEW append-only
// `ContributionLinkPort` — local, unsigned observation data (who builds a
// scraped repo). No delete / update method exists on the trait.
pub use contribution_link::{
    ContributionLink, ContributionLinkError, ContributionLinkPort, LinkFilter, RankedContributor,
    RecordSnapshotOutcome,
};

// github-did-identity-link (ADR-085 §7): the local, insert-only proof-check
// history, split into read and write ports, plus the link-candidate and
// link-lineage claim reads.
mod identity_link_check;
pub use identity_link_check::{
    CheckFilter, ClaimReferrer, IdentityLinkCheckError, IdentityLinkCheckPurgePort,
    IdentityLinkCheckReadPort, IdentityLinkCheckWritePort, LinkCandidate, LinkCandidateReadPort,
    LinkCheck, LinkLineageReadPort,
};

// owner-only-signing (ADR-087 §5): this reader's local, insert-only repo
// authority observations, split into read and write ports.
mod repo_authority_check;
pub use repo_authority_check::{
    AuthorityFile, FoundRepo, RepoAuthorityCheck, RepoAuthorityCheckError,
    RepoAuthorityCheckReadPort, RepoAuthorityCheckWritePort, RepoObservation, RepoSubjectKey,
};

// owner-only-signing slice 5 (OOS-D12 B, C-OOS-7): the candidates an import
// derived, kept locally (insert only, never federated, never scored or
// inferred from), split into read and write ports.
mod imported_candidate;
pub use imported_candidate::{
    CandidateImport, ImportedCandidate, ImportedCandidateError, ImportedCandidateReadPort,
    ImportedCandidateWritePort, KeptCandidate,
};

// github-did-identity-link slice 4 (D-VL-3): the one lineage read of active
// links over those read ports, shared by `identity list`, the person views and
// the viewer.
mod identity_link_listing;
pub use identity_link_listing::{
    read_latest_checks, read_listed_links, LinkReadError, StoredLinkLineage,
};

// -----------------------------------------------------------------------------
// Slice-05 (appview search) — the indexer subsystem ports + boundary ADTs
// -----------------------------------------------------------------------------
//
// FOUR new ports + the indexed-claim/raw-record boundary value types, each in
// its own submodule (mirroring the federated_row/graph/github/peer_storage
// pattern). The async ports (`IndexQueryPort`/`IngestSourcePort`/
// `IdentityResolvePort`) follow the existing `#[async_trait] pub trait X: Send +
// Sync` pattern (PdsPort/GithubPort); `IndexStorePort` is SYNC (like
// `StoragePort`). `indexed_claim` is the single home for `IndexedClaim` +
// `SearchDimension` + `CounterRef`, hoisted from `appview-domain` (step 01-02)
// so `ports` owns the boundary shapes (`appview-domain -> ports`, never the
// reverse). `RawRecord` lives with its producing port (`ingest_source`).
//
// LOAD-BEARING (WD-120 / I-AV-2): `IndexedClaim.author_did` + every transport
// row in `NetworkSearchResultRaw` carry `author_did: Did` as NON-`Option`;
// `IndexStorePort` exposes NO aggregate-across-authors method (anti-merging at
// the type + surface level). NO new external dependency added to `ports`.

/// The DuckDB caps the indexer (B9) and the review app (B11) accept.
pub mod duckdb_caps;
/// public-repo gate (ADR-016 D9): the token source the pass reads per pass.
mod github_token;
mod identity_resolve;
/// scale-to-zero-hosting (ADR-090): the published index object + fingerprint.
mod index_object;
mod index_query;
mod index_store;
mod indexed_claim;
mod ingest_source;
/// indexer-per-did-pds-fetch (DD-IPF-5): the shared transport policy.
pub mod net_policy;
/// scale-to-zero-hosting (ADR-090): the DID list source read on every pass.
mod repo_did_list;
/// public-repo gate (ADR-016 D9): the token value itself, redacted everywhere.
mod secret_token;

pub use github_token::{GithubTokenError, GithubTokenSourcePort};
pub use index_object::{
    HeadOutcome, IndexFingerprint, IndexObjectError, IndexObjectReadPort, IndexObjectWritePort,
    LastPass, ObjectVersion, PublishMetadata, PublishOutcome, WriteCondition,
    DELETE_OLDER_VERSIONS_TIMEOUT, PUBLISH_OPERATION_TIMEOUT,
};
pub use repo_did_list::{RepoDidListError, RepoDidListSourcePort};
pub use secret_token::SecretToken;

pub use identity_resolve::{
    IdentityLookupError, IdentityLookupPort, IdentityResolvePort, ResolveError, ResolvedIdentity,
};

// -----------------------------------------------------------------------------
// Slice-06 (htmx viewer) — the READ-ONLY store port + boundary ADTs (ADR-030)
// -----------------------------------------------------------------------------
//
// `store_read` declares the `StoreReadPort` trait the `openlore ui` viewer reads
// through — it exposes NO write/sign method, so a `Box<dyn StoreReadPort>` is
// structurally incapable of mutating the store (I-VIEW-1). The adapter
// (`adapter-duckdb`) implements it over the SAME shared connection the CLI
// writes through (BR-VIEW-4). The boundary ADTs `ClaimRow`/`PageRequest`/
// `Page<T>`/`StoreReadError` are FLAT DTOs the pure `viewer-domain` core
// projects its view-model from.

mod feed_auth;
mod feed_index;
pub mod labeler;
mod store_read;

pub use feed_auth::{FeedAuthError, FeedAuthPort};
pub use feed_index::{
    BskyPostListingPort, FeedIndexReadPort, FeedPostRow, FeedPostStorePort, FeedSnapshot,
};
pub use labeler::LabelClaimReadPort;

pub use index_query::{
    HealthBody, IndexQueryError, IndexQueryPort, NetworkResultRowRaw, NetworkSearchResultRaw,
};
pub use index_store::{
    IndexPurgePort, IndexReadPort, IndexStoreError, IndexStorePort, PurgeReport, RepoRow,
    NEAR_OBJECTS_CAP,
};
pub use indexed_claim::{CounterRef, IndexedClaim, SearchDimension};
pub use ingest_source::{
    IngestError, IngestSourcePort, RawRecord, RepoListing, RepoListingPort, RepoRecord,
};
pub use store_read::{
    ClaimDetail, ClaimRow, CounterClaimRow, Page, PageRequest, PeerClaimProvenance, PeerClaimRow,
    PeerOrigin, PeerSubscriptionSummary, StoreReadError, StoreReadPort, SurveyRow,
};

// -----------------------------------------------------------------------------
// Driven ports — adapters implement these
// -----------------------------------------------------------------------------

#[derive(Debug, thiserror::Error)]
pub enum StorageError {
    #[error("storage probe refused: {detail}")]
    ProbeRefused { detail: String },
    #[error("schema migration failed: {message}")]
    SchemaMigrationFailed { message: String },
    #[error("write failed for cid {cid:?}: {message}")]
    WriteFailed { cid: Cid, message: String },
    #[error("read failed for cid {cid:?}: {message}")]
    ReadFailed { cid: Cid, message: String },
    #[error("query failed: {message}")]
    QueryFailed { message: String },
}

// -----------------------------------------------------------------------------
// Slice-24 (philosophy vocabulary registry) — minted signed-philosophy record
// -----------------------------------------------------------------------------
//
// The self-describing artifact persisted by `StoragePort::write_signed_philosophy`
// and written to `<root>/philosophies/<cid>.json` (ADR-059 §4.5). It EMBEDS the
// `author_did` (like `SignedClaim` embeds its author) so the record is
// self-describing off the DB — the minted-philosophy author survives a store
// rebuild (PA-5). The signing model is REUSED verbatim (ADR-006): the CLI
// derives `signature.signed_cid` via `claim_domain::compute_cid` over the
// record's canonical bytes and signs it via `IdentityPort::sign`; NO new
// signing primitive is introduced. `object_id` is the derived join key
// (`lexicon::object_id(name)`), carried explicitly so the storage layer can
// enforce the `object_id UNIQUE` slot without re-deriving it.

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SignedPhilosophy {
    /// The composed `org.openlore.philosophy` record (name, description,
    /// aliases, seeAlso). Its serde shape mirrors the Lexicon keys verbatim.
    pub philosophy: lexicon::Philosophy,
    /// The derived deterministic object id (`org.openlore.philosophy.<slug>`).
    pub object_id: String,
    /// The minting author's DID — embedded so the artifact is self-describing.
    pub author_did: Did,
    /// RFC3339 UTC compose timestamp (from `ClockPort::now_utc()`).
    pub composed_at: String,
    /// The signature block (reused `claim_domain::SignatureBlock`); its
    /// `signed_cid` is this record's content address + artifact filename stem.
    pub signature: SignatureBlock,
}

pub trait StoragePort {
    fn probe(&self) -> ProbeOutcome;
    fn write_signed_claim(&self, signed: &SignedClaim) -> Result<(), StorageError>;

    /// Persist a locally-minted signed philosophy (ADR-059 §4.5, slice-24).
    ///
    /// Mirrors [`Self::write_signed_claim`]'s atomic contract: write the signed
    /// `<cid>.json` artifact (tmp + fsync + rename, embedding `author_did`) AND
    /// insert the `philosophies` row in one transaction-equivalent. The
    /// `object_id UNIQUE` slot is enforced by the DB — a duplicate object id
    /// surfaces a typed [`StorageError`] (never a panic) so the CLI collision
    /// path (03-02) can render a refusal as defense-in-depth atop its seed
    /// pre-check.
    fn write_signed_philosophy(&self, signed: &SignedPhilosophy) -> Result<(), StorageError>;
    fn read_signed_claim(&self, cid: &Cid) -> Result<Option<SignedClaim>, StorageError>;
    fn query_by_subject(&self, subject: &str) -> Result<Vec<SignedClaim>, StorageError>;
    fn query_referencing(
        &self,
        target_cid: &Cid,
    ) -> Result<Vec<(Cid, ReferenceType)>, StorageError>;
    fn record_publication(
        &self,
        cid: &Cid,
        at_uri: &str,
        published_at: DateTime<Utc>,
    ) -> Result<(), StorageError>;
    /// When this store first recorded `cid` as published (`claims.published_at`);
    /// `None` when it was never published or is not in the store
    /// (owner-only-signing ADR-086 §4: a never-published claim needs a permit).
    fn published_at(&self, cid: &Cid) -> Result<Option<DateTime<Utc>>, StorageError>;

    // -------- slice-03 (federated read) --------
    /// Federated subject query: returns every row across BOTH the
    /// author table (`claims`) and the peer table (`peer_claims`)
    /// matching `subject`, each carrying its `author_did` attribution.
    ///
    /// Per WD-30 (layered anti-merging), the implementation MUST use
    /// SQL `UNION ALL` with explicit `author_did` projection — NOT a
    /// `JOIN` that could elide the column. `xtask check-arch`
    /// enforces this structurally.
    fn query_federated_by_subject(&self, subject: &str) -> Result<Vec<FederatedRow>, StorageError>;

    // -------- slice-04 (scoring + graph) --------
    //
    // Four read methods, all SYNC local reads over the SAME single-file
    // DuckDB store (NO new table; NO store swap — `adapter-duckdb` AUGMENT,
    // WD-8). Each returns PER-CLAIM / PER-EDGE rows carrying a non-`Option`
    // `author_did`: aggregation (the weight) happens later in the pure
    // `scoring` core in Rust, NEVER in SQL (WD-73 anti-merging-in-aggregates).
    // The cross-store SQL uses `UNION ALL` with explicit `author_did`, NEVER a
    // merging `JOIN`/`GROUP BY` — `xtask check-arch`'s extended
    // `no_cross_table_join_elides_author` enforces it structurally. Adapter
    // impls land in step 01-03; these are declarations only.

    /// Which claims assert this `object` (philosophy), across own + peer
    /// stores. Every row carries its non-`Option` `author_did`; the renderer
    /// groups by subject. Two identical-content claims from different authors
    /// stay TWO rows (never merged — I-GRAPH-2).
    fn query_by_object(&self, object: &str) -> Result<Vec<AttributedClaim>, StorageError>;

    /// Every claim authored by this DID, across all subjects, own + peer
    /// stores. Drives `--contributor`: "one developer's reasoning trail, not a
    /// community consensus".
    fn query_by_contributor(&self, author_did: &Did) -> Result<Vec<AttributedClaim>, StorageError>;

    /// The attributed-claim feed for the pure `scoring::score` core. Returns
    /// per-claim rows (the `UNION ALL` of [`Self::query_by_object`]'s shape),
    /// NEVER a SQL aggregate — so the weight the pure core computes always
    /// decomposes into these rows (Gate 1 / I-GRAPH-2).
    fn query_attributed_for_scoring(
        &self,
        filter: &ScoringFilter,
    ) -> Result<Vec<ScoringFeedRow>, StorageError>;

    /// Bounded, cycle-safe traversal of contributor↔project↔philosophy edges
    /// from `start`, capped at `bound.max_depth` (WD-76). Each [`GraphEdge`]
    /// maps to exactly ONE signed claim (`claim_cid` non-`Option`, Gate 5 /
    /// I-GRAPH-5); the recursive CTE selects FROM existing rows only and is
    /// depth-bounded + visited-set-guarded (ADR-021) — it never fabricates an
    /// edge nor loops on a cyclic graph.
    fn traverse_graph(
        &self,
        start: &GraphNode,
        bound: &TraversalBound,
    ) -> Result<TraversalResult, StorageError>;
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AtUri(pub String);

#[derive(Debug, thiserror::Error)]
pub enum PdsError {
    #[error("PDS probe refused: {detail}")]
    ProbeRefused { detail: String },
    #[error("PDS unreachable: {message}")]
    Unreachable { message: String },
    #[error("TLS handshake failed: {message}")]
    TlsHandshakeFailed { message: String },
    #[error("PDS rejected record: {message}")]
    RecordRejected { message: String },
    #[error("PDS idempotency violation: {message}")]
    IdempotencyViolation { message: String },

    // -------- slice-03 (federated read) --------
    /// The requested peer record does not exist on the peer's PDS
    /// (HTTP 404 from `com.atproto.repo.getRecord`).
    #[error("peer record not found: collection={collection} rkey={rkey}")]
    PeerRecordNotFound { collection: String, rkey: String },
    /// The fetched record could not be parsed against the
    /// `org.openlore.claim` lexicon. Wraps the underlying
    /// lexicon/serde error verbatim for diagnostics.
    #[error("peer record schema invalid: {detail}")]
    PeerRecordSchemaInvalid { detail: String },
    /// CID round-trip check failed: the record fetched from the peer's
    /// PDS does not recompute byte-equal to its declared CID locally.
    /// Either a canonicalization regression or a PDS-side mutation.
    #[error("peer record CID round-trip failed: expected={expected:?} actual={actual:?}")]
    PeerCidRoundTripFailed { expected: Cid, actual: Cid },
}

/// Result of one successful `create_record` call.
///
/// `at_uri` is the canonical AT URI of the record (whether freshly
/// inserted or pre-existing). `was_idempotent` distinguishes:
///
/// - `false` — this invocation actually inserted the record (HTTP 2xx
///   from `com.atproto.repo.createRecord`).
/// - `true`  — the rkey already existed on the PDS; the adapter
///   classified the 409/`RecordAlreadyExists` response as success per
///   architecture §6.2 (WS-9 idempotent-republish contract).
///
/// The `claim publish` verb branches its rendered success message on
/// this bit so users re-publishing a CID see "already published"
/// instead of the fresh-publish wording. Keeping idempotency as a
/// caller-observable bit (rather than a sentinel error) preserves
/// railway-oriented composition: the success arm carries everything the
/// caller needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreateRecordOutcome {
    pub at_uri: AtUri,
    pub was_idempotent: bool,
}

#[async_trait]
pub trait PdsPort: Send + Sync {
    fn probe(&self) -> ProbeOutcome;
    async fn create_record(
        &self,
        collection: &str,
        rkey: &str,
        body: serde_json::Value,
    ) -> Result<CreateRecordOutcome, PdsError>;
    async fn get_record(
        &self,
        collection: &str,
        rkey: &str,
    ) -> Result<Option<serde_json::Value>, PdsError>;
    async fn list_records(&self, collection: &str) -> Result<Vec<serde_json::Value>, PdsError>;

    // -------- slice-03 (federated read) --------
    /// Page through `org.openlore.claim` records on a peer's PDS.
    ///
    /// Per ADR-016, `peer_pds_endpoint` is re-resolved fresh from the
    /// peer's DID document on each pull (callers MUST NOT cache it);
    /// the cached `PeerSubscription.peer_pds_endpoint` is advisory only.
    /// `cursor = None` requests the first page; the returned
    /// `next_cursor` is opaque (echoed back verbatim on the next call).
    async fn list_peer_records(
        &self,
        peer_did: &Did,
        peer_pds_endpoint: &Url,
        cursor: Option<String>,
    ) -> Result<PeerRecordPage, PdsError>;

    /// Fetch one specific peer record by rkey. Used by re-pull paths
    /// where the cli already has the rkey from a previous list and
    /// wants to refresh just one record.
    async fn get_peer_record(
        &self,
        peer_did: &Did,
        peer_pds_endpoint: &Url,
        rkey: &str,
    ) -> Result<SignedRecord, PdsError>;
}

#[derive(Debug, thiserror::Error)]
pub enum IdentityError {
    #[error("identity probe refused: {detail}")]
    ProbeRefused { detail: String },
    #[error("keychain unreachable: {message}")]
    KeychainUnreachable { message: String },
    #[error("DID document mismatch: {message}")]
    DidDocumentMismatch { message: String },
    #[error("signature operation failed: {message}")]
    SignatureFailed { message: String },
    #[error("signature verification failed")]
    VerificationFailed,

    // -------- slice-03 (federated read) --------
    /// `resolve_peer(did)` failed: the PLC directory or `did:web`
    /// endpoint is unreachable, the DID does not exist, or the
    /// returned DID document failed schema validation. `detail`
    /// carries the underlying transport / parse error for diagnostics.
    ///
    /// (Field is named `detail` rather than `source` so thiserror does
    /// not treat it as a wrapped `std::error::Error` — we carry a
    /// pre-formatted String to keep the pure-core crate dependency-free
    /// of the adapter's transport error types.)
    #[error("peer DID resolution failed for {did:?}: {detail}")]
    PeerResolutionFailed { did: Did, detail: String },
}

pub trait IdentityPort {
    fn probe(&self) -> ProbeOutcome;
    fn author_did(&self) -> &Did;
    fn sign(&self, unsigned_cid: &Cid) -> Result<SignatureBlock, IdentityError>;
    fn verify(&self, signed: &SignedClaim) -> Result<(), IdentityError>;

    // -------- slice-03 (federated read) --------
    /// Resolve a peer's DID into the information needed to subscribe
    /// to and pull from them: handle, PDS endpoint, and verification
    /// methods. Used at `peer add` (validate the DID is resolvable
    /// before persisting a subscription) AND at every `peer pull`
    /// (re-resolve fresh per ADR-016).
    fn resolve_peer(&self, peer_did: &Did) -> Result<PeerInfo, IdentityError>;
}

pub trait ClockPort {
    fn probe(&self) -> ProbeOutcome;
    fn now_utc(&self) -> DateTime<Utc>;
}

// -----------------------------------------------------------------------------
// Slice-02 (github scraper) — GithubPort (WD-61 / ADR-019)
// -----------------------------------------------------------------------------

/// The GitHub-scraper driving port.
///
/// A NEW port (NOT a `PdsPort` extension): GitHub is a wholly different
/// external system from ATProto — no method shape, auth model, rate-limit
/// semantic, or failure surface is shared (WD-61). `adapter-github`
/// (step 01-03/04) implements it over the GitHub PUBLIC REST/GraphQL API and
/// holds the optional `GITHUB_TOKEN` PAT as an effect-shell credential. By
/// construction the adapter holds NO `StoragePort` / `IdentityPort` /
/// `PdsPort` reference — it CANNOT sign or publish (the human-gate at the
/// architecture layer, I-SCR-1).
///
/// `async fn` (network I/O) so `#[async_trait]` is permitted exactly as for
/// `PdsPort` (ADR-004 / component-boundaries.md §`crates/ports`). Trait
/// bodies are declarations only here; the probe + harvest logic lives in the
/// adapter.
///
/// Harvest returns already-fetched [`Signal`]s ready for the pure
/// `scraper-domain::derive_candidates` (step 01-02) — no derivation happens
/// in the adapter.
/// GitHub's own sign-in side (ADR-003 §1): the screen a person approves, and
/// the ONE exchange that answers who approved it.
///
/// A port of its own beside [`GithubPort`]: the authorize and token endpoints
/// are served on `github.com`, not on the API base, and the credential is the
/// app's OAuth client secret, not the server PAT. The permission asked for is
/// IDENTITY ONLY: the authorization names no scope, and the user access token
/// the exchange buys is spent on exactly one identity read inside the adapter
/// and dropped — no method here answers a token, so no caller can hold one.
#[async_trait]
pub trait GithubIdentityOAuthPort: Send + Sync {
    /// Where to send the browser to approve an identity-only authorization
    /// bound to `state`, coming back to `redirect_uri`.
    fn authorize_url(&self, state: &str, redirect_uri: &str) -> String;

    /// Who approved the authorization `code` was issued for: exactly one
    /// code-for-token exchange, then exactly one read of that token's own
    /// account, strictly reshaped as every other account read is. A body
    /// carrying no positive numeric id or no login is
    /// [`GithubError::ApiShape`]; a refused exchange or identity read is the
    /// error GitHub gave — no identity, no link, no session.
    async fn identity_of_code(
        &self,
        code: &str,
        redirect_uri: &str,
    ) -> Result<GithubAccountProfile, GithubError>;
}

/// The ONE question the public-repo gate asks GitHub (ADR-016 D1, D9):
/// whether a public repo is served under exactly a given name, and which
/// `repo_id` it is.
///
/// It is a port of its own, and not a method of [`GithubPort`], because the
/// two index programs may ask THIS and nothing else (C-OOS-8 as amended
/// 2026-12-31): a holder of this port can read no contents, no contributor
/// and no authority marker, and judges no ownership. `adapter-github`
/// answers it for the web app through the same implementation
/// (`adapter-github-visibility`), so there is one gate and no copy.
#[async_trait]
pub trait PublicRepoGatePort: Send + Sync {
    /// What GitHub says about `names`, in bounded batches each carrying the
    /// control repo of ADR-016 D8. A failed request is [`GithubError`],
    /// never an empty answer: nothing may be hidden-then-deleted because
    /// GitHub said nothing.
    async fn public_repos(&self, names: &[RepoName]) -> Result<PublicRepos, GithubError>;
}

#[async_trait]
pub trait GithubPort: Send + Sync {
    /// Earned-Trust probe — see ADR-009 + `probe.rs`. The `adapter-github`
    /// implementation exercises (within the 250ms budget, I-5): public
    /// reachability; private-target refusal (the load-bearing KPI-SCR-4
    /// check); optional-PAT auth mode + rate-budget reporting; rate-limit
    /// header parsing; and the no-token-leak invariant.
    fn probe(&self) -> ProbeOutcome;

    /// Disambiguate `owner/repo` ([`TargetKind::Repo`]) vs `user`
    /// ([`TargetKind::User`]); REFUSE private / non-existent targets with
    /// [`GithubError::NotPublic`] / [`GithubError::NotFound`].
    /// Public-data-only (WD-51 / I-SCR-2).
    async fn resolve_target(&self, target: &str) -> Result<TargetKind, GithubError>;

    /// Harvest the bounded public-signal set for a repo: the
    /// already-fetched [`Signal`]s ready for `derive_candidates`, and how
    /// completely their evidence was read (ADR-015 D3).
    async fn harvest_repo(&self, owner: &str, repo: &str) -> Result<Harvest, GithubError>;

    /// Read a repo's public contributors list: exactly ONE
    /// `GET /repos/{o}/{r}/contributors?per_page=100` (anonymous contributors
    /// not requested), returning the RAW rows incl. bots in API order
    /// (contributor-philosophy-inference DDD-2). Nothing is filtered, sorted
    /// or cut here — that is the pure core's job (DDD-3).
    async fn list_contributors(
        &self,
        owner: &str,
        repo: &str,
    ) -> Result<Vec<RawContributor>, GithubError>;

    /// Read a person's public profile: exactly ONE `GET /users/{user}`
    /// (`scrape person`). Refuses a missing user with
    /// [`GithubError::NotFound`].
    async fn read_person(&self, user: &str) -> Result<PersonProfile, GithubError>;

    /// Read the account a login names, as an identity proof reads it:
    /// exactly ONE `GET /users/{login}` (ADR-076 §4, ADR-085 §4). A missing
    /// account is [`GithubError::NotFound`]; a profile without a positive
    /// numeric `id` or a `login` string is [`GithubError::ApiShape`] — an
    /// identity decision never runs on an account GitHub did not name.
    async fn read_account(&self, login: &str) -> Result<GithubAccountProfile, GithubError>;

    /// Read the public social accounts a login's profile lists: exactly ONE
    /// `GET /users/{login}/social_accounts` on the same public `/users/...`
    /// allowlist, with the same strict reshape, redirect policy and rate
    /// budget as [`read_account`](Self::read_account) (ADR-087 §4). A body
    /// that is not an array of `{provider, url}` entries, or that carries
    /// more entries than are decoded, is [`GithubError::ApiShape`]: a proof
    /// never runs on a body GitHub did not serve as that shape. The provider
    /// slug is carried verbatim and decides nothing.
    async fn read_social_accounts(&self, login: &str) -> Result<Vec<SocialAccount>, GithubError>;

    /// Read a person's public GitHub organizations: at most one page of
    /// `GET /users/{login}/orgs?per_page=30` on the `/users/...` public
    /// allowlist (ADR-093).
    async fn read_person_orgs(&self, _login: &str) -> Result<Vec<PublicOrg>, GithubError> {
        Ok(Vec::new())
    }

    /// Read a bounded 1-page summary of a person's recent public GitHub
    /// activity: `GET /users/{login}/events/public?per_page=100` (90-day
    /// public window, ADR-093).
    async fn read_person_public_events(
        &self,
        _login: &str,
    ) -> Result<PublicActivitySummary, GithubError> {
        Ok(PublicActivitySummary::default())
    }

    /// Read an account's current public profile by its stable numeric id:
    /// exactly ONE `GET /user/{id}` (UC-9, ADR-085 §4). A renamed account
    /// answers under its new login; a deleted one is [`GithubError::NotFound`];
    /// a profile without a positive numeric `id` or a `login` string is
    /// [`GithubError::ApiShape`].
    async fn read_person_by_id(&self, user_id: u64) -> Result<GithubAccountProfile, GithubError>;

    /// List the repos a person owns: exactly ONE
    /// `GET /users/{user}/repos?type=owner&sort=pushed&per_page=100`, the RAW
    /// rows (forks and archived repos included).
    async fn list_owned_repos(&self, user: &str) -> Result<Vec<OwnedRepo>, GithubError>;

    /// The owned repos with GitHub's numeric repo and owner ids on each row
    /// (the choose page and the scan key choices by them); rows without both
    /// ids are left out. Follows `Link: rel="next"` for up to 3 pages and
    /// says whether the listing was complete.
    async fn list_account_repos(&self, user: &str) -> Result<AccountRepoListing, GithubError>;

    /// One repo as GitHub serves it now (ADR-089 §1): exactly one
    /// `GET /repos/{owner}/{name}`, following at most one same-host redirect
    /// (a renamed or transferred repo); the facts come from the final body.
    /// 404 (missing or private, one meaning) is [`GithubError::NotFound`].
    async fn read_repo(&self, owner: &str, name: &str) -> Result<RepoFacts, GithubError>;

    /// One public repo as GitHub serves it NOW, facts and display fields
    /// together (ADR-014 D3): exactly one `GET /repos/{owner}/{name}`,
    /// following at most one same-host redirect, as
    /// [`read_repo`](Self::read_repo) does. A 200 body saying `private:
    /// true` is [`GithubError::NotPublic`] — the server's token may read
    /// repos the public cannot, and a public page must never publish one. A
    /// body whose `private` is missing or not a boolean is
    /// [`GithubError::ApiShape`]: the page never guesses that a repo is
    /// public.
    async fn read_repo_profile(&self, owner: &str, name: &str) -> Result<RepoProfile, GithubError>;

    /// One repo authority observation (ADR-087 §4): [`read_repo`](Self::read_repo)
    /// plus ALWAYS one `GET /repos/{full_name}/contents/.github/openlore-authority`
    /// on the default branch, so the observation never depends on who asked
    /// (H-2). A repo GitHub does not serve is [`RepoObservation::RepoNotFound`]
    /// and no file is read; a rate limit, outage or shape error on either read
    /// is an error, so the caller records nothing.
    async fn read_repo_authority(
        &self,
        owner: &str,
        name: &str,
    ) -> Result<RepoObservation, GithubError>;

    /// The repos GitHub says are PUBLIC, by the name asked for (ADR-016 D1).
    /// The rate budget GitHub reported on the most recent response, if any
    /// (ADR-076 §2: a scan reads it before each repo).
    fn last_rate_budget(&self) -> Option<RateBudget> {
        None
    }

    /// The account the last [`resolve_target`](Self::resolve_target) of
    /// `user` read, strictly: never a request (UC-8, ADR-085 §4). `None`
    /// when the last resolve was not of `user`, failed, or its body named no
    /// account (no positive numeric `id` or no `login`). The default
    /// observes nothing, so an adapter without it records no check.
    fn resolved_account(&self, user: &str) -> Option<GithubAccountProfile> {
        let _ = user;
        None
    }
}

/// GitHub's `x-ratelimit-remaining` / `x-ratelimit-reset` on one response.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RateBudget {
    pub remaining: u64,
    /// Unix seconds when the budget refills.
    pub reset_at: i64,
}

// -----------------------------------------------------------------------------
// Re-exports for adapter ergonomics
// -----------------------------------------------------------------------------

pub use claim_domain;
pub use lexicon;
