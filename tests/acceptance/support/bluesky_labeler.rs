//! Acceptance test DSL, fixtures, HTTP client, and independent ATProto v1
//! DAG-CBOR / P-256 Multikey verifier for the Bluesky Philosophy Labeler.
//!
//! Composition-root wiring lives solely in [`LabelerHarness`]; acceptance test
//! bodies call only the domain helpers exported here.

#![forbid(unsafe_code)]
#![allow(dead_code)]

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::sync::Arc;
use std::time::Duration;

use adapter_index_store::IndexStoreAdapter;
use base64::engine::general_purpose::{STANDARD, STANDARD_NO_PAD};
use base64::Engine;
use chrono::{DateTime, TimeZone, Utc};
use ciborium::Value as CborValue;
use claim_domain::{Cid, ClaimReference, Did, KeyId, ReferenceType};
use p256::ecdsa::signature::hazmat::PrehashVerifier;
use p256::ecdsa::{Signature, VerifyingKey};
use ports::{
    AuthorRelationship, IndexStorePort, IndexedClaim, LabelClaimReadPort, PeerClaimProvenance,
};
use serde_json::Value;
use sha2::{Digest, Sha256};
use tempfile::TempDir;

/// Canonical `did:web` identity for the OpenLore Bluesky labeler service.
pub const LABELER_DID: &str = "did:web:labeler.openlore.org";

/// Public HTTPS endpoint advertised under `#atproto_label` in `/.well-known/did.json`.
pub const LABELER_SERVICE_ENDPOINT: &str = "https://labeler.openlore.org";

/// Developer Sam's account DID.
pub const SAM_DID: &str = "did:plc:sam";

/// Developer Alex's account DID (holds only non-self-attested claims).
pub const ALEX_DID: &str = "did:plc:alex";

/// Developer Carol's account DID (holds an active self-attested claim).
pub const CAROL_DID: &str = "did:plc:carol";

/// Third-party reviewer DID authoring a third-party claim about Alex.
pub const REVIEWER_DID: &str = "did:plc:reviewer";

/// Third-party heckler DID attempting to retract Carol's active claim.
pub const HECKLER_DID: &str = "did:plc:heckler";

/// Foreign PDS repo DID that does not match Alex's author DID.
pub const FOREIGN_PDS_DID: &str = "did:plc:foreign-pds";

/// An unclaimed developer DID with zero philosophy claims in the index.
pub const UNCLAIMED_DID: &str = "did:plc:unclaimed";

/// Developer Sara's account DID (shares `did:plc:s*` prefix with Sam).
pub const SARA_DID: &str = "did:plc:sara";

/// Developer using a `did:web:` account DID (excluded by `did:plc:*`, included by `*`).
pub const WEB_DEV_DID: &str = "did:web:dev.example.org";

/// Valid third-party labeler DID used to verify `sources` exclusion filtering.
pub const OTHER_LABELER_DID: &str = "did:web:other-labeler.example.org";

/// OpenLore philosophy URI for `local-first`.
pub const LOCAL_FIRST_PHILOSOPHY_URI: &str = "org.openlore.philosophy.local-first";

/// Expected ATProto label value slug for `local-first`.
pub const LOCAL_FIRST_VAL: &str = "local-first";

/// OpenLore philosophy URI for `memory-safety`.
pub const MEMORY_SAFETY_PHILOSOPHY_URI: &str = "org.openlore.philosophy.memory-safety";

/// Expected ATProto label value slug for `memory-safety`.
pub const MEMORY_SAFETY_VAL: &str = "memory-safety";

/// OpenLore philosophy URI for `type-safety`.
pub const TYPE_SAFETY_PHILOSOPHY_URI: &str = "org.openlore.philosophy.type-safety";

/// Expected ATProto label value slug for `type-safety`.
pub const TYPE_SAFETY_VAL: &str = "type-safety";

/// Deterministic RFC 3339 timestamp (`2024-10-27T01:46:41Z`) for Sam's claim.
pub const SAM_CLAIM_TIMESTAMP_MS: i64 = 1_730_000_001_000;

/// Deterministic RFC 3339 timestamp for Sam's second sibling claim.
pub const SAM_SECOND_CLAIM_TIMESTAMP_MS: i64 = 1_730_000_030_000;

/// Deterministic RFC 3339 timestamp for Sam's same-author soft-retraction.
pub const SAM_RETRACTION_TIMESTAMP_MS: i64 = 1_730_000_060_000;

/// Deterministic RFC 3339 timestamp for Carol's active self-attested claim.
pub const CAROL_CLAIM_TIMESTAMP_MS: i64 = 1_730_000_010_000;

/// Deterministic RFC 3339 timestamp for Sara's active self-attested claim.
pub const SARA_CLAIM_TIMESTAMP_MS: i64 = 1_730_000_020_000;

/// Deterministic RFC 3339 timestamp for the `did:web:` developer's active self-attested claim.
pub const WEB_DEV_CLAIM_TIMESTAMP_MS: i64 = 1_730_000_040_000;

/// Deterministic RFC 3339 timestamp for a third-party retraction attempt.
pub const HECKLER_RETRACTION_TIMESTAMP_MS: i64 = 1_730_000_090_000;

/// Deterministic 32-byte P-256 test signing scalar (non-zero, < curve order).
const TEST_P256_SIGNING_KEY: [u8; 32] = [
    0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88, 0x99, 0xaa, 0xbb, 0xcc, 0xdd, 0xee, 0xff, 0x01,
    0x23, 0x45, 0x67, 0x89, 0xab, 0xcd, 0xef, 0x10, 0x20, 0x30, 0x40, 0x50, 0x60, 0x70, 0x80, 0x90,
];

/// Multicodec varint prefix for compressed P-256 public keys (`0x1200` -> `[0x80, 0x24]`).
const P256_MULTICODEC_PREFIX: [u8; 2] = [0x80, 0x24];

/// Domain seed for one self-attested philosophy claim published by a developer.
#[derive(Debug, Clone)]
pub struct PhilosophyClaimSeed {
    pub cid: String,
    pub developer_did: String,
    pub subject: String,
    pub philosophy_uri: String,
    pub composed_at_ms: i64,
}

/// Raw HTTP/1.1 response captured from the running labeler service.
#[derive(Debug, Clone)]
pub struct HttpResponse {
    pub status: u16,
    pub body: String,
}

impl HttpResponse {
    pub fn json(&self) -> Value {
        serde_json::from_str(&self.body).unwrap_or_else(|err| {
            panic!(
                "WHAT: expected valid JSON HTTP response body\n\
                 WHY: ATProto labeler endpoints must return valid JSON ({err})\n\
                 HOW: ensure handler serializes valid JSON; status={} body={:?}",
                self.status, self.body
            )
        })
    }
}

/// Verified discovery metadata extracted from `GET /.well-known/did.json`.
#[derive(Debug, Clone)]
pub struct AdvertisedLabeler {
    pub did: String,
    pub service_endpoint: String,
    pub public_key_multibase: String,
    pub verifying_key: VerifyingKey,
}

/// Running real `openlore-labeler` HTTP server bound to an ephemeral loopback
/// port over a real temporary `index.duckdb` opened strictly read-only.
pub struct LabelerHarness {
    _temp_dir: TempDir,
    index_path: std::path::PathBuf,
    initial_index_fingerprint: (u64, Vec<u8>),
    addr: SocketAddr,
}

impl LabelerHarness {
    /// Provision a real temporary `index.duckdb` seeded with the given claims,
    /// close the writer handle, open it read-only via `IndexStoreAdapter::open_read_only`,
    /// and start the real `openlore-labeler` hyper 1.x server on `127.0.0.1:0`.
    pub async fn start_with_claims(claims: &[IndexedClaim]) -> Self {
        let temp_dir = TempDir::new().expect("create temp dir for labeler index.duckdb");
        let index_path = temp_dir.path().join("index.duckdb");

        {
            let writer = IndexStoreAdapter::open(&index_path)
                .expect("open temporary index.duckdb for seeding");
            for claim in claims {
                writer
                    .upsert(claim)
                    .expect("seed claim into temporary index.duckdb");
            }
        }

        let initial_bytes =
            std::fs::read(&index_path).expect("read seeded index.duckdb bytes before labeler start");
        let initial_hash = Sha256::digest(&initial_bytes).to_vec();
        let initial_len = initial_bytes.len() as u64;

        let config = openlore_labeler::LabelerConfig::new(LABELER_DID, LABELER_SERVICE_ENDPOINT)
            .expect("construct valid LabelerConfig");
        let signing_key = openlore_labeler::LabelSigningKey::from_bytes(&TEST_P256_SIGNING_KEY)
            .expect("construct valid 32-byte P-256 LabelSigningKey");
        let reads: Arc<dyn LabelClaimReadPort> = Arc::new(
            IndexStoreAdapter::open_read_only(&index_path)
                .expect("open temporary index.duckdb strictly read-only"),
        );

        let bind_addr: SocketAddr = "127.0.0.1:0".parse().expect("loopback socket addr");
        let server = openlore_labeler::http::LabelerServer::bind(
            bind_addr,
            config,
            signing_key,
            reads,
        )
        .expect("bind real LabelerServer");
        let addr = server.local_addr();

        tokio::task::spawn(async move {
            let _ = server.serve().await;
        });

        Self {
            _temp_dir: temp_dir,
            index_path,
            initial_index_fingerprint: (initial_len, initial_hash),
            addr,
        }
    }

    pub async fn get(&self, path_and_query: &str) -> HttpResponse {
        let addr = self.addr;
        let path = path_and_query.to_string();
        tokio::task::spawn_blocking(move || http_get(addr, &path))
            .await
            .expect("HTTP request task joined")
    }

    pub fn assert_index_unchanged(&self) {
        let current_bytes = std::fs::read(&self.index_path)
            .expect("read index.duckdb bytes after labeler queries");
        let current_hash = Sha256::digest(&current_bytes).to_vec();
        let current_len = current_bytes.len() as u64;
        assert_eq!(
            (current_len, current_hash),
            self.initial_index_fingerprint,
            "WHAT: index.duckdb bytes changed during labeler read-only queries\n\
             WHY: openlore-labeler must open index.duckdb strictly read-only and never mutate it\n\
             HOW: use IndexStoreAdapter::open_read_only without running migrations or writes"
        );
    }
}

/// Build an active, published self-attested philosophy claim (`author_did == verified_against`).
pub fn self_attested_claim_from(seed: &PhilosophyClaimSeed) -> IndexedClaim {
    let composed_at: DateTime<Utc> = Utc
        .timestamp_millis_opt(seed.composed_at_ms)
        .single()
        .expect("valid claim timestamp");
    IndexedClaim {
        author_did: Did(seed.developer_did.clone()),
        cid: Cid(seed.cid.clone()),
        subject: seed.subject.clone(),
        predicate: "practices".to_string(),
        object: seed.philosophy_uri.clone(),
        confidence: 0.95,
        composed_at,
        verified_against: KeyId(seed.developer_did.clone()),
        evidence: vec!["https://github.com/sam/offline-notes".to_string()],
        references: Vec::new(),
        relationship: AuthorRelationship::NetworkUnfollowed,
        provenance: PeerClaimProvenance::SelfAttested,
    }
}

/// Build a CLI app-signed philosophy claim (`AppSigned`, `#org.openlore.application` key).
pub fn app_signed_claim_from(seed: &PhilosophyClaimSeed) -> IndexedClaim {
    let composed_at: DateTime<Utc> = Utc
        .timestamp_millis_opt(seed.composed_at_ms)
        .single()
        .expect("valid claim timestamp");
    IndexedClaim {
        author_did: Did(seed.developer_did.clone()),
        cid: Cid(seed.cid.clone()),
        subject: seed.subject.clone(),
        predicate: "practices".to_string(),
        object: seed.philosophy_uri.clone(),
        confidence: 0.90,
        composed_at,
        verified_against: KeyId(format!("{}#org.openlore.application", seed.developer_did)),
        evidence: vec!["https://github.com/alex/memory-crate".to_string()],
        references: Vec::new(),
        relationship: AuthorRelationship::NetworkUnfollowed,
        provenance: PeerClaimProvenance::AppSigned,
    }
}

/// Build a claim marked `SelfAttested` whose `verified_against` does not match bare `author_did`
/// (e.g. a foreign PDS repo DID or a DID key fragment).
pub fn mismatched_repo_claim_from(
    seed: &PhilosophyClaimSeed,
    verified_against: &str,
) -> IndexedClaim {
    let composed_at: DateTime<Utc> = Utc
        .timestamp_millis_opt(seed.composed_at_ms)
        .single()
        .expect("valid claim timestamp");
    IndexedClaim {
        author_did: Did(seed.developer_did.clone()),
        cid: Cid(seed.cid.clone()),
        subject: seed.subject.clone(),
        predicate: "practices".to_string(),
        object: seed.philosophy_uri.clone(),
        confidence: 0.90,
        composed_at,
        verified_against: KeyId(verified_against.to_string()),
        evidence: vec!["https://github.com/alex/memory-crate".to_string()],
        references: Vec::new(),
        relationship: AuthorRelationship::NetworkUnfollowed,
        provenance: PeerClaimProvenance::SelfAttested,
    }
}

/// Build a published soft-retraction claim (`Retracts` reference to `target_cid`).
pub fn retraction_claim_from(
    cid: &str,
    author_did: &str,
    target_cid: &str,
    philosophy_uri: &str,
    composed_at_ms: i64,
) -> IndexedClaim {
    let composed_at: DateTime<Utc> = Utc
        .timestamp_millis_opt(composed_at_ms)
        .single()
        .expect("valid retraction timestamp");
    IndexedClaim {
        author_did: Did(author_did.to_string()),
        cid: Cid(cid.to_string()),
        subject: "github:sam/offline-notes".to_string(),
        predicate: "retracts".to_string(),
        object: philosophy_uri.to_string(),
        confidence: 1.0,
        composed_at,
        verified_against: KeyId(author_did.to_string()),
        evidence: Vec::new(),
        references: vec![ClaimReference {
            ref_type: ReferenceType::Retracts,
            cid: Cid(target_cid.to_string()),
        }],
        relationship: AuthorRelationship::NetworkUnfollowed,
        provenance: PeerClaimProvenance::SelfAttested,
    }
}

/// Given: Sam has published an active self-attested `local-first` philosophy claim
/// and the OpenLore labeler is running against that index.
pub async fn given_labeler_with_sams_active_local_first_claim() -> LabelerHarness {
    let sam_claim = self_attested_claim_from(&PhilosophyClaimSeed {
        cid: "bafyreisamlabeler000000000000000000000000000000000000000001".to_string(),
        developer_did: SAM_DID.to_string(),
        subject: "github:sam/offline-notes".to_string(),
        philosophy_uri: LOCAL_FIRST_PHILOSOPHY_URI.to_string(),
        composed_at_ms: SAM_CLAIM_TIMESTAMP_MS,
    });
    LabelerHarness::start_with_claims(&[sam_claim]).await
}

/// Given: Alex has only non-self-attested claims (a third-party claim about Alex,
/// a CLI app-signed claim, a foreign-repo claim, and a key-fragment-verified claim
/// for `memory-safety`, plus zero unpublished review-app suggestions in the index),
/// while Carol has an active self-attested `type-safety` claim as population contrast.
pub async fn given_labeler_with_non_self_attested_claims_for_alex_and_active_claim_for_carol(
) -> LabelerHarness {
    let third_party_claim = app_signed_claim_from(&PhilosophyClaimSeed {
        cid: "bafyreialexthirdparty00000000000000000000000000000000000001".to_string(),
        developer_did: REVIEWER_DID.to_string(),
        subject: ALEX_DID.to_string(),
        philosophy_uri: MEMORY_SAFETY_PHILOSOPHY_URI.to_string(),
        composed_at_ms: SAM_CLAIM_TIMESTAMP_MS,
    });
    let cli_app_signed_claim = app_signed_claim_from(&PhilosophyClaimSeed {
        cid: "bafyreialexappsigned000000000000000000000000000000000000002".to_string(),
        developer_did: ALEX_DID.to_string(),
        subject: "github:alex/memory-crate".to_string(),
        philosophy_uri: MEMORY_SAFETY_PHILOSOPHY_URI.to_string(),
        composed_at_ms: SAM_CLAIM_TIMESTAMP_MS + 1_000,
    });
    let foreign_repo_claim = mismatched_repo_claim_from(
        &PhilosophyClaimSeed {
            cid: "bafyreialexforeign0000000000000000000000000000000000000003".to_string(),
            developer_did: ALEX_DID.to_string(),
            subject: "github:alex/memory-crate".to_string(),
            philosophy_uri: MEMORY_SAFETY_PHILOSOPHY_URI.to_string(),
            composed_at_ms: SAM_CLAIM_TIMESTAMP_MS + 2_000,
        },
        FOREIGN_PDS_DID,
    );
    let fragment_verified_claim = mismatched_repo_claim_from(
        &PhilosophyClaimSeed {
            cid: "bafyreialexfragment000000000000000000000000000000000000004".to_string(),
            developer_did: ALEX_DID.to_string(),
            subject: "github:alex/memory-crate".to_string(),
            philosophy_uri: MEMORY_SAFETY_PHILOSOPHY_URI.to_string(),
            composed_at_ms: SAM_CLAIM_TIMESTAMP_MS + 3_000,
        },
        &format!("{ALEX_DID}#atproto"),
    );
    let carol_active_claim = self_attested_claim_from(&PhilosophyClaimSeed {
        cid: "bafyreicarolactive00000000000000000000000000000000000000005".to_string(),
        developer_did: CAROL_DID.to_string(),
        subject: "github:carol/typed-kernel".to_string(),
        philosophy_uri: TYPE_SAFETY_PHILOSOPHY_URI.to_string(),
        composed_at_ms: CAROL_CLAIM_TIMESTAMP_MS,
    });
    LabelerHarness::start_with_claims(&[
        third_party_claim,
        cli_app_signed_claim,
        foreign_repo_claim,
        fragment_verified_claim,
        carol_active_claim,
    ])
    .await
}

/// Given: Sam published an active self-attested `local-first` claim and later
/// published a same-author self-attested soft-retraction for that claim.
pub async fn given_labeler_with_sams_retracted_local_first_claim() -> LabelerHarness {
    let sam_claim_cid = "bafyreisamlabeler000000000000000000000000000000000000000001";
    let sam_claim = self_attested_claim_from(&PhilosophyClaimSeed {
        cid: sam_claim_cid.to_string(),
        developer_did: SAM_DID.to_string(),
        subject: "github:sam/offline-notes".to_string(),
        philosophy_uri: LOCAL_FIRST_PHILOSOPHY_URI.to_string(),
        composed_at_ms: SAM_CLAIM_TIMESTAMP_MS,
    });
    let sam_retraction = retraction_claim_from(
        "bafyreisamretract000000000000000000000000000000000000000002",
        SAM_DID,
        sam_claim_cid,
        LOCAL_FIRST_PHILOSOPHY_URI,
        SAM_RETRACTION_TIMESTAMP_MS,
    );
    LabelerHarness::start_with_claims(&[sam_claim, sam_retraction]).await
}

/// Given: Carol has an active self-attested `type-safety` claim and a third-party
/// heckler publishes a `Retracts` claim targeting Carol's claim CID.
pub async fn given_labeler_with_carols_active_claim_and_third_party_retraction() -> LabelerHarness {
    let carol_claim_cid = "bafyreicarolactive00000000000000000000000000000000000000001";
    let carol_claim = self_attested_claim_from(&PhilosophyClaimSeed {
        cid: carol_claim_cid.to_string(),
        developer_did: CAROL_DID.to_string(),
        subject: "github:carol/typed-kernel".to_string(),
        philosophy_uri: TYPE_SAFETY_PHILOSOPHY_URI.to_string(),
        composed_at_ms: CAROL_CLAIM_TIMESTAMP_MS,
    });
    let heckler_retraction = retraction_claim_from(
        "bafyreihecklerret000000000000000000000000000000000000000002",
        HECKLER_DID,
        carol_claim_cid,
        TYPE_SAFETY_PHILOSOPHY_URI,
        HECKLER_RETRACTION_TIMESTAMP_MS,
    );
    LabelerHarness::start_with_claims(&[carol_claim, heckler_retraction]).await
}

/// Given: Sam has two active self-attested `local-first` claims on separate
/// repositories and publishes a same-author soft-retraction for only the first claim.
pub async fn given_labeler_with_sams_two_claims_and_one_retracted() -> LabelerHarness {
    let first_cid = "bafyreisamsibling000000000000000000000000000000000000000001";
    let first_claim = self_attested_claim_from(&PhilosophyClaimSeed {
        cid: first_cid.to_string(),
        developer_did: SAM_DID.to_string(),
        subject: "github:sam/offline-notes-a".to_string(),
        philosophy_uri: LOCAL_FIRST_PHILOSOPHY_URI.to_string(),
        composed_at_ms: SAM_CLAIM_TIMESTAMP_MS,
    });
    let second_claim = self_attested_claim_from(&PhilosophyClaimSeed {
        cid: "bafyreisamsibling000000000000000000000000000000000000000002".to_string(),
        developer_did: SAM_DID.to_string(),
        subject: "github:sam/offline-notes-b".to_string(),
        philosophy_uri: LOCAL_FIRST_PHILOSOPHY_URI.to_string(),
        composed_at_ms: SAM_SECOND_CLAIM_TIMESTAMP_MS,
    });
    let retract_first = retraction_claim_from(
        "bafyreisamsibling000000000000000000000000000000000000000003",
        SAM_DID,
        first_cid,
        LOCAL_FIRST_PHILOSOPHY_URI,
        SAM_RETRACTION_TIMESTAMP_MS,
    );
    LabelerHarness::start_with_claims(&[first_claim, second_claim, retract_first]).await
}

/// Parameters for a structured `com.atproto.label.queryLabels` HTTP request.
#[derive(Debug, Clone, Default)]
pub struct QueryLabelsParams<'a> {
    pub uri_patterns: &'a [&'a str],
    pub sources: &'a [&'a str],
    pub limit: Option<u32>,
    pub cursor: Option<&'a str>,
}

/// Aggregated result of walking `com.atproto.label.queryLabels` pages until `cursor` is omitted.
#[derive(Debug, Clone)]
pub struct WalkedPages {
    pub page_sizes: Vec<usize>,
    pub labels: Vec<Value>,
}

/// Given: five active self-attested philosophy claims across four developers
/// (`did:plc:carol`, `did:plc:sam` x2, `did:plc:sara`, `did:web:dev.example.org`),
/// seeded in non-canonical insertion order so deterministic `(uri ASC, val ASC)`
/// sorting is genuinely exercised.
pub async fn given_labeler_with_five_active_self_attested_claims() -> LabelerHarness {
    let claims = [
        self_attested_claim_from(&PhilosophyClaimSeed {
            cid: "bafyreiwebdev00000000000000000000000000000000000000000000005".to_string(),
            developer_did: WEB_DEV_DID.to_string(),
            subject: "github:webdev/local-web".to_string(),
            philosophy_uri: LOCAL_FIRST_PHILOSOPHY_URI.to_string(),
            composed_at_ms: WEB_DEV_CLAIM_TIMESTAMP_MS,
        }),
        self_attested_claim_from(&PhilosophyClaimSeed {
            cid: "bafyreisamtype0000000000000000000000000000000000000000000003".to_string(),
            developer_did: SAM_DID.to_string(),
            subject: "github:sam/typed-sync".to_string(),
            philosophy_uri: TYPE_SAFETY_PHILOSOPHY_URI.to_string(),
            composed_at_ms: SAM_SECOND_CLAIM_TIMESTAMP_MS,
        }),
        self_attested_claim_from(&PhilosophyClaimSeed {
            cid: "bafyreisara0000000000000000000000000000000000000000000000004".to_string(),
            developer_did: SARA_DID.to_string(),
            subject: "github:sara/safe-alloc".to_string(),
            philosophy_uri: MEMORY_SAFETY_PHILOSOPHY_URI.to_string(),
            composed_at_ms: SARA_CLAIM_TIMESTAMP_MS,
        }),
        self_attested_claim_from(&PhilosophyClaimSeed {
            cid: "bafyreisamlocal000000000000000000000000000000000000000000002".to_string(),
            developer_did: SAM_DID.to_string(),
            subject: "github:sam/offline-notes".to_string(),
            philosophy_uri: LOCAL_FIRST_PHILOSOPHY_URI.to_string(),
            composed_at_ms: SAM_CLAIM_TIMESTAMP_MS,
        }),
        self_attested_claim_from(&PhilosophyClaimSeed {
            cid: "bafyreicaroltype00000000000000000000000000000000000000000001".to_string(),
            developer_did: CAROL_DID.to_string(),
            subject: "github:carol/typed-kernel".to_string(),
            philosophy_uri: TYPE_SAFETY_PHILOSOPHY_URI.to_string(),
            composed_at_ms: CAROL_CLAIM_TIMESTAMP_MS,
        }),
    ];
    LabelerHarness::start_with_claims(&claims).await
}

/// Canonical `(uri ASC, val ASC)` expected labels for the 5-claim corpus.
pub fn expected_five_active_labels() -> Vec<(&'static str, &'static str, i64)> {
    vec![
        (CAROL_DID, TYPE_SAFETY_VAL, CAROL_CLAIM_TIMESTAMP_MS),
        (SAM_DID, LOCAL_FIRST_VAL, SAM_CLAIM_TIMESTAMP_MS),
        (SAM_DID, TYPE_SAFETY_VAL, SAM_SECOND_CLAIM_TIMESTAMP_MS),
        (SARA_DID, MEMORY_SAFETY_VAL, SARA_CLAIM_TIMESTAMP_MS),
        (WEB_DEV_DID, LOCAL_FIRST_VAL, WEB_DEV_CLAIM_TIMESTAMP_MS),
    ]
}

/// Canonical `(uri ASC, val ASC)` expected labels matching `did:plc:*` (4 items).
pub fn expected_plc_prefix_labels() -> Vec<(&'static str, &'static str, i64)> {
    vec![
        (CAROL_DID, TYPE_SAFETY_VAL, CAROL_CLAIM_TIMESTAMP_MS),
        (SAM_DID, LOCAL_FIRST_VAL, SAM_CLAIM_TIMESTAMP_MS),
        (SAM_DID, TYPE_SAFETY_VAL, SAM_SECOND_CLAIM_TIMESTAMP_MS),
        (SARA_DID, MEMORY_SAFETY_VAL, SARA_CLAIM_TIMESTAMP_MS),
    ]
}

/// Canonical `(uri ASC, val ASC)` expected labels matching `did:plc:s*` (3 items).
pub fn expected_s_prefix_labels() -> Vec<(&'static str, &'static str, i64)> {
    vec![
        (SAM_DID, LOCAL_FIRST_VAL, SAM_CLAIM_TIMESTAMP_MS),
        (SAM_DID, TYPE_SAFETY_VAL, SAM_SECOND_CLAIM_TIMESTAMP_MS),
        (SARA_DID, MEMORY_SAFETY_VAL, SARA_CLAIM_TIMESTAMP_MS),
    ]
}

/// Canonical `(uri ASC, val ASC)` expected labels matching `did:plc:sam` (2 items).
pub fn expected_sam_labels() -> Vec<(&'static str, &'static str, i64)> {
    vec![
        (SAM_DID, LOCAL_FIRST_VAL, SAM_CLAIM_TIMESTAMP_MS),
        (SAM_DID, TYPE_SAFETY_VAL, SAM_SECOND_CLAIM_TIMESTAMP_MS),
    ]
}

/// When: a Bluesky client fetches `/.well-known/did.json`.
pub async fn when_client_fetches_did_document(labeler: &LabelerHarness) -> HttpResponse {
    labeler.get("/.well-known/did.json").await
}

/// When: a Bluesky client queries `com.atproto.label.queryLabels` for a single `uriPatterns` value.
pub async fn when_client_queries_labels_for_pattern(
    labeler: &LabelerHarness,
    uri_pattern: &str,
) -> HttpResponse {
    let encoded = percent_encode_query_value(uri_pattern);
    labeler
        .get(&format!(
            "/xrpc/com.atproto.label.queryLabels?uriPatterns={encoded}"
        ))
        .await
}

/// When: a Bluesky client queries `com.atproto.label.queryLabels` with structured parameters.
pub async fn when_client_queries_labels(
    labeler: &LabelerHarness,
    params: &QueryLabelsParams<'_>,
) -> HttpResponse {
    let mut parts: Vec<String> = Vec::new();
    for pattern in params.uri_patterns {
        parts.push(format!(
            "uriPatterns={}",
            percent_encode_query_value(pattern)
        ));
    }
    for source in params.sources {
        parts.push(format!("sources={}", percent_encode_query_value(source)));
    }
    if let Some(limit) = params.limit {
        parts.push(format!("limit={limit}"));
    }
    if let Some(cursor) = params.cursor {
        parts.push(format!("cursor={}", percent_encode_query_value(cursor)));
    }
    let path = if parts.is_empty() {
        "/xrpc/com.atproto.label.queryLabels".to_string()
    } else {
        format!("/xrpc/com.atproto.label.queryLabels?{}", parts.join("&"))
    };
    labeler.get(&path).await
}

/// When: a Bluesky client sends a raw query string to `com.atproto.label.queryLabels`.
pub async fn when_client_sends_raw_query_labels(
    labeler: &LabelerHarness,
    raw_query: Option<&str>,
) -> HttpResponse {
    let path = match raw_query {
        Some(q) => format!("/xrpc/com.atproto.label.queryLabels?{q}"),
        None => "/xrpc/com.atproto.label.queryLabels".to_string(),
    };
    labeler.get(&path).await
}

/// When: a Bluesky client walks `com.atproto.label.queryLabels` page by page using
/// each returned `cursor` until the final page omits `cursor`.
pub async fn when_client_walks_all_label_pages(
    labeler: &LabelerHarness,
    uri_patterns: &[&str],
    sources: &[&str],
    limit: u32,
) -> WalkedPages {
    const MAX_PAGES: usize = 32;
    let mut page_sizes: Vec<usize> = Vec::new();
    let mut collected: Vec<Value> = Vec::new();
    let mut next_cursor: Option<String> = None;

    for page_num in 1..=MAX_PAGES {
        let response = when_client_queries_labels(
            labeler,
            &QueryLabelsParams {
                uri_patterns,
                sources,
                limit: Some(limit),
                cursor: next_cursor.as_deref(),
            },
        )
        .await;
        assert_eq!(
            response.status, 200,
            "WHAT: page {page_num} of queryLabels cursor walk returned HTTP {} instead of 200\n\
             WHY: every valid page in a cursor walk must return HTTP 200\n\
             HOW: accept every cursor returned by a previous page; cursor={next_cursor:?} body={:?}",
            response.status, response.body
        );
        let payload = response.json();
        let page_labels = payload["labels"].as_array().unwrap_or_else(|| {
            panic!(
                "WHAT: page {page_num} missing 'labels' array\n\
                 WHY: queryLabels must always return a 'labels' array on HTTP 200\n\
                 HOW: serialize QueryLabelsResponseDto.labels; payload={payload}"
            )
        });
        assert!(
            page_labels.len() <= limit as usize,
            "WHAT: page {page_num} returned {} labels exceeding limit={limit}\n\
             WHY: every page must be strictly bounded by the requested limit\n\
             HOW: slice page to at most limit items; payload={payload}",
            page_labels.len()
        );
        page_sizes.push(page_labels.len());
        collected.extend(page_labels.iter().cloned());

        match payload.get("cursor") {
            None => {
                return WalkedPages {
                    page_sizes,
                    labels: collected,
                };
            }
            Some(cursor_val) => {
                let cursor_str = cursor_val.as_str().unwrap_or_else(|| {
                    panic!(
                        "WHAT: page {page_num} returned non-string cursor {cursor_val:?}\n\
                         WHY: ATProto cursor must be an opaque string when present and omitted when absent\n\
                         HOW: serialize Option<String> with skip_serializing_if = Option::is_none"
                    )
                });
                assert!(
                    !page_labels.is_empty(),
                    "WHAT: page {page_num} returned a cursor {cursor_str:?} with 0 labels\n\
                     WHY: an empty page must never emit a continuation cursor\n\
                     HOW: omit cursor when no further labels remain after this page"
                );
                if next_cursor.as_deref() == Some(cursor_str) {
                    panic!(
                        "WHAT: cursor walk stalled on repeated cursor {cursor_str:?} at page {page_num}\n\
                         WHY: keyset cursor filtering must strictly advance past the previous page's last (uri, val)\n\
                         HOW: filter with strict '>' rather than '>=' on (uri, val)"
                    );
                }
                next_cursor = Some(cursor_str.to_string());
            }
        }
    }

    panic!(
        "WHAT: cursor walk exceeded {MAX_PAGES} pages without omitting cursor\n\
         WHY: bounded dataset pagination must terminate with cursor omitted on the final page\n\
         HOW: check keyset cursor advancement and final-page cursor omission"
    );
}

/// Then: `/.well-known/did.json` returns HTTP 200 advertising `#atproto_label`
/// `AtprotoLabeler` service and `#atproto_label` `Multikey` (`zDn...`), decoded
/// independently into a P-256 [`VerifyingKey`].
pub fn then_did_document_advertises_labeler(response: &HttpResponse) -> AdvertisedLabeler {
    assert_eq!(
        response.status, 200,
        "WHAT: GET /.well-known/did.json returned HTTP {} instead of 200\n\
         WHY: Bluesky AppView discovery requires HTTP 200 on /.well-known/did.json\n\
         HOW: serve LabelerDidDocumentDto with status 200; body={:?}",
        response.status, response.body
    );
    let doc = response.json();
    let did = doc["id"].as_str().unwrap_or_default().to_string();
    assert_eq!(
        did, LABELER_DID,
        "WHAT: did.json id {:?} does not match expected labeler DID {:?}\n\
         WHY: ATProto did:web discovery binds the document id to the labeler DID\n\
         HOW: emit LabelerConfig.did as the DID document id",
        did, LABELER_DID
    );

    let services = doc["service"].as_array().unwrap_or_else(|| {
        panic!(
            "WHAT: did.json missing 'service' array\n\
             WHY: ATProto labeler discovery requires #atproto_label service entry\n\
             HOW: include service array with #atproto_label AtprotoLabeler; doc={doc}"
        )
    });
    let labeler_service = services
        .iter()
        .find(|svc| {
            let id = svc["id"].as_str().unwrap_or_default();
            id == "#atproto_label" || id == format!("{LABELER_DID}#atproto_label")
        })
        .unwrap_or_else(|| {
            panic!(
                "WHAT: did.json missing #atproto_label service entry\n\
                 WHY: Bluesky clients locate the labeler endpoint via #atproto_label\n\
                 HOW: advertise #atproto_label with type AtprotoLabeler; doc={doc}"
            )
        });
    assert_eq!(
        labeler_service["type"].as_str(),
        Some("AtprotoLabeler"),
        "WHAT: #atproto_label service type mismatch\n\
         WHY: ATProto labelers must advertise service type 'AtprotoLabeler'\n\
         HOW: set service.type to 'AtprotoLabeler'; service={labeler_service}"
    );
    let service_endpoint = labeler_service["serviceEndpoint"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    assert_eq!(
        service_endpoint, LABELER_SERVICE_ENDPOINT,
        "WHAT: #atproto_label serviceEndpoint {:?} != expected {:?}\n\
         WHY: clients route queryLabels calls to the advertised serviceEndpoint\n\
         HOW: set serviceEndpoint from LabelerConfig",
        service_endpoint, LABELER_SERVICE_ENDPOINT
    );

    let methods = doc["verificationMethod"].as_array().unwrap_or_else(|| {
        panic!(
            "WHAT: did.json missing 'verificationMethod' array\n\
             WHY: clients verify label signatures using the #atproto_label Multikey\n\
             HOW: include verificationMethod entry with #atproto_label Multikey; doc={doc}"
        )
    });
    let label_key = methods
        .iter()
        .find(|vm| {
            let id = vm["id"].as_str().unwrap_or_default();
            id == "#atproto_label" || id == format!("{LABELER_DID}#atproto_label")
        })
        .unwrap_or_else(|| {
            panic!(
                "WHAT: did.json missing #atproto_label verificationMethod entry\n\
                 WHY: clients cannot verify signed labels without the #atproto_label key\n\
                 HOW: advertise #atproto_label Multikey derived from active signing key; doc={doc}"
            )
        });
    assert_eq!(
        label_key["type"].as_str(),
        Some("Multikey"),
        "WHAT: #atproto_label verificationMethod type mismatch\n\
         WHY: ATProto labeler keys use W3C Multikey format\n\
         HOW: set verificationMethod.type to 'Multikey'; method={label_key}"
    );
    assert_eq!(
        label_key["controller"].as_str(),
        Some(LABELER_DID),
        "WHAT: #atproto_label verificationMethod controller mismatch\n\
         WHY: Multikey controller must match the labeler DID\n\
         HOW: set controller to LabelerConfig.did; method={label_key}"
    );
    let public_key_multibase = label_key["publicKeyMultibase"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    assert!(
        public_key_multibase.starts_with("zDn"),
        "WHAT: publicKeyMultibase {:?} does not have P-256 zDn... prefix\n\
         WHY: compressed P-256 Multikey (multicodec 0x80 0x24 + base58btc) must start with zDn\n\
         HOW: encode [0x80, 0x24] || compressed_sec1_point with multibase Base58Btc",
        public_key_multibase
    );

    let verifying_key = decode_p256_multikey(&public_key_multibase);
    AdvertisedLabeler {
        did,
        service_endpoint,
        public_key_multibase,
        verifying_key,
    }
}

/// Then: `queryLabels` returns HTTP 200 with a single signed positive v1 label
/// for `(expected_uri, expected_val)` whose 64-byte low-S P-256 DAG-CBOR
/// signature independently verifies against the advertised Multikey.
/// Returns the raw label JSON object and decoded 64-byte signature.
pub fn then_query_returns_signed_positive_label(
    response: &HttpResponse,
    advertised: &AdvertisedLabeler,
    expected_uri: &str,
    expected_val: &str,
    expected_timestamp_ms: i64,
) -> (Value, Vec<u8>) {
    assert_eq!(
        response.status, 200,
        "WHAT: queryLabels returned HTTP {} instead of 200\n\
         WHY: valid queryLabels request must succeed with HTTP 200\n\
         HOW: return QueryLabelsResponseDto with status 200; body={:?}",
        response.status, response.body
    );
    let payload = response.json();
    let labels = payload["labels"].as_array().unwrap_or_else(|| {
        panic!(
            "WHAT: queryLabels response missing 'labels' array\n\
             WHY: com.atproto.label.queryLabels must return a 'labels' array\n\
             HOW: serialize QueryLabelsResponseDto.labels; payload={payload}"
        )
    });
    assert_eq!(
        labels.len(),
        1,
        "WHAT: expected exactly 1 label for ({expected_uri}, {expected_val}), got {}\n\
         WHY: one active self-attested philosophy claim must emit one account label\n\
         HOW: materialize exactly one positive label per active (uri, val); payload={payload}",
        labels.len()
    );
    assert!(
        payload.get("cursor").is_none(),
        "WHAT: unexpected cursor on single-page response\n\
         WHY: final page must omit 'cursor'\n\
         HOW: skip serializing cursor when None; payload={payload}"
    );

    let label = labels[0].clone();
    assert_eq!(
        label["ver"].as_i64(),
        Some(1),
        "WHAT: label 'ver' is not 1\n\
         WHY: ATProto signed labels must set ver=1\n\
         HOW: set UnsignedLabel.ver = 1; label={label}"
    );
    assert_eq!(
        label["src"].as_str(),
        Some(advertised.did.as_str()),
        "WHAT: label 'src' does not match advertised labeler DID\n\
         WHY: label src must identify the signing labeler DID\n\
         HOW: set src to LabelerConfig.did; label={label}"
    );
    assert_eq!(
        label["uri"].as_str(),
        Some(expected_uri),
        "WHAT: label 'uri' does not match developer DID\n\
         WHY: account philosophy labels must target the developer's DID\n\
         HOW: set uri to claim author_did; label={label}"
    );
    assert_eq!(
        label["val"].as_str(),
        Some(expected_val),
        "WHAT: label 'val' does not match philosophy slug\n\
         WHY: label val must carry the normalized philosophy slug\n\
         HOW: derive LabelVal from org.openlore.philosophy.<slug>; label={label}"
    );
    assert!(
        label.get("neg").is_none(),
        "WHAT: positive label unexpectedly includes 'neg' field\n\
         WHY: ATProto v1 positive labels must omit 'neg' rather than setting neg:false\n\
         HOW: skip serializing neg when false/None and omit it from DAG-CBOR; label={label}"
    );

    let cts = label["cts"].as_str().unwrap_or_else(|| {
        panic!(
            "WHAT: label missing RFC 3339 'cts' timestamp string\n\
             WHY: ATProto v1 labels require 'cts'\n\
             HOW: populate cts from latest active self-attested claim composed_at; label={label}"
        )
    });
    let parsed_cts = DateTime::parse_from_rfc3339(cts).unwrap_or_else(|err| {
        panic!(
            "WHAT: label 'cts' {cts:?} is not valid RFC 3339 ({err})\n\
             WHY: ATProto timestamps must be RFC 3339 strings\n\
             HOW: format composed_at as RFC 3339 UTC; label={label}"
        )
    });
    assert_eq!(
        parsed_cts.timestamp_millis(),
        expected_timestamp_ms,
        "WHAT: label 'cts' timestamp does not match deterministic claim composed_at\n\
         WHY: label timestamps must be derived deterministically from claim composed_at\n\
         HOW: use latest active claim composed_at instead of wall-clock time; label={label}"
    );

    let sig_bytes = verify_wire_label_signature(&label, &advertised.verifying_key)
        .unwrap_or_else(|err| {
            panic!(
                "WHAT: ATProto v1 DAG-CBOR P-256 low-S signature failed verification ({err})\n\
                 WHY: every served label must cryptographically verify against did.json #atproto_label Multikey\n\
                 HOW: sign SHA-256(RFC 8949 DAG-CBOR(unsigned)) with deterministic P-256 low-S ECDSA; label={label}"
            )
        });

    (label, sig_bytes)
}

/// Then: tampering with a signed label's `val` or flipping a signature bit
/// causes independent verification against the advertised Multikey to fail.
pub fn then_tampered_label_fails_verification(label: &Value, advertised: &AdvertisedLabeler) {
    let mut tampered_val = label.clone();
    tampered_val["val"] = Value::String("tampered-philosophy".to_string());
    assert!(
        verify_wire_label_signature(&tampered_val, &advertised.verifying_key).is_err(),
        "WHAT: tampered label val unexpectedly passed verification\n\
         WHY: signature must cover the label 'val' field in DAG-CBOR\n\
         HOW: include 'val' in the signed DAG-CBOR map"
    );

    let mut tampered_sig = label.clone();
    let mut raw_sig = decode_wire_sig_bytes(label).expect("valid original sig bytes");
    raw_sig[0] ^= 0x01;
    tampered_sig["sig"]["$bytes"] = Value::String(STANDARD_NO_PAD.encode(&raw_sig));
    assert!(
        verify_wire_label_signature(&tampered_sig, &advertised.verifying_key).is_err(),
        "WHAT: 1-bit flipped signature unexpectedly passed verification\n\
         WHY: ECDSA verification must reject any mutated signature byte\n\
         HOW: verify all 64 signature bytes over SHA-256(DAG-CBOR(unsigned))"
    );
}

/// Then: `queryLabels` returns HTTP 200 with a single signed negation v1 label
/// (`neg: true`) for `(expected_uri, expected_val)` whose 64-byte low-S P-256
/// DAG-CBOR signature independently verifies against the advertised Multikey.
/// Returns the raw label JSON object and decoded 64-byte signature.
pub fn then_query_returns_signed_negation_label(
    response: &HttpResponse,
    advertised: &AdvertisedLabeler,
    expected_uri: &str,
    expected_val: &str,
    expected_retraction_timestamp_ms: i64,
) -> (Value, Vec<u8>) {
    assert_eq!(
        response.status, 200,
        "WHAT: queryLabels returned HTTP {} instead of 200\n\
         WHY: valid queryLabels request for a retracted claim must succeed with HTTP 200\n\
         HOW: return QueryLabelsResponseDto with status 200; body={:?}",
        response.status, response.body
    );
    let payload = response.json();
    let labels = payload["labels"].as_array().unwrap_or_else(|| {
        panic!(
            "WHAT: queryLabels response missing 'labels' array\n\
             WHY: com.atproto.label.queryLabels must return a 'labels' array\n\
             HOW: serialize QueryLabelsResponseDto.labels; payload={payload}"
        )
    });
    assert_eq!(
        labels.len(),
        1,
        "WHAT: expected exactly 1 negation label for ({expected_uri}, {expected_val}), got {}\n\
         WHY: soft-retracting all self-attested claims must emit exactly one negation label and never a simultaneous positive label\n\
         HOW: emit one Retracted label per (uri, val) with neg: true; payload={payload}",
        labels.len()
    );
    assert!(
        payload.get("cursor").is_none(),
        "WHAT: unexpected cursor on single-page negation response\n\
         WHY: final page must omit 'cursor'\n\
         HOW: skip serializing cursor when None; payload={payload}"
    );

    let label = labels[0].clone();
    assert_eq!(
        label["ver"].as_i64(),
        Some(1),
        "WHAT: negation label 'ver' is not 1\n\
         WHY: ATProto signed labels must set ver=1\n\
         HOW: set UnsignedLabel.ver = 1; label={label}"
    );
    assert_eq!(
        label["src"].as_str(),
        Some(advertised.did.as_str()),
        "WHAT: negation label 'src' does not match advertised labeler DID\n\
         WHY: label src must identify the signing labeler DID\n\
         HOW: set src to LabelerConfig.did; label={label}"
    );
    assert_eq!(
        label["uri"].as_str(),
        Some(expected_uri),
        "WHAT: negation label 'uri' does not match developer DID\n\
         WHY: account philosophy negation labels must target the developer's DID\n\
         HOW: set uri to claim author_did; label={label}"
    );
    assert_eq!(
        label["val"].as_str(),
        Some(expected_val),
        "WHAT: negation label 'val' does not match philosophy slug\n\
         WHY: negation label val must carry the retracted philosophy slug\n\
         HOW: derive LabelVal from org.openlore.philosophy.<slug>; label={label}"
    );
    assert_eq!(
        label.get("neg").and_then(Value::as_bool),
        Some(true),
        "WHAT: retracted claim label missing 'neg: true'\n\
         WHY: ATProto clients remove a badge only when the label carries neg: true\n\
         HOW: set neg: Some(true) on retracted labels and include neg: true in DAG-CBOR; label={label}"
    );

    let cts = label["cts"].as_str().unwrap_or_else(|| {
        panic!(
            "WHAT: negation label missing RFC 3339 'cts' timestamp string\n\
             WHY: ATProto v1 labels require 'cts'\n\
             HOW: populate cts from latest same-author retraction composed_at; label={label}"
        )
    });
    let parsed_cts = DateTime::parse_from_rfc3339(cts).unwrap_or_else(|err| {
        panic!(
            "WHAT: negation label 'cts' {cts:?} is not valid RFC 3339 ({err})\n\
             WHY: ATProto timestamps must be RFC 3339 strings\n\
             HOW: format retraction composed_at as RFC 3339 UTC; label={label}"
        )
    });
    assert_eq!(
        parsed_cts.timestamp_millis(),
        expected_retraction_timestamp_ms,
        "WHAT: negation label 'cts' does not match deterministic retraction composed_at\n\
         WHY: negation timestamps must be derived deterministically from the latest same-author retraction composed_at\n\
         HOW: use latest own retraction marker composed_at instead of original claim or wall-clock time; label={label}"
    );

    let sig_bytes = verify_wire_label_signature(&label, &advertised.verifying_key)
        .unwrap_or_else(|err| {
            panic!(
                "WHAT: ATProto v1 negation label DAG-CBOR P-256 low-S signature failed verification ({err})\n\
                 WHY: every negation label must cryptographically verify against did.json #atproto_label Multikey with neg: true in DAG-CBOR\n\
                 HOW: include neg: true in RFC 8949 DAG-CBOR map before SHA-256 + P-256 low-S signing; label={label}"
            )
        });

    (label, sig_bytes)
}

/// Then: tampering with a signed negation label (stripping `neg: true`, mutating `val`,
/// or flipping a signature bit) causes independent verification to fail.
pub fn then_tampered_negation_label_fails_verification(
    label: &Value,
    advertised: &AdvertisedLabeler,
) {
    let mut stripped_neg = label.clone();
    if let Some(obj) = stripped_neg.as_object_mut() {
        obj.remove("neg");
    }
    assert!(
        verify_wire_label_signature(&stripped_neg, &advertised.verifying_key).is_err(),
        "WHAT: negation label with 'neg' removed unexpectedly passed verification\n\
         WHY: signature must bind neg: true in DAG-CBOR so a negation cannot be replayed as a positive label\n\
         HOW: include neg: true in the signed DAG-CBOR map"
    );

    then_tampered_label_fails_verification(label, advertised);
}

/// Then: a wildcard `queryLabels` response omits `excluded_uri` completely and returns
/// only the expected `(uri, val, neg, cts_ms)` labels, each cryptographically verified
/// against the advertised Multikey.
pub fn then_wildcard_response_excludes_account_and_verifies_remaining(
    response: &HttpResponse,
    advertised: &AdvertisedLabeler,
    excluded_uri: &str,
    expected_remaining: &[(&str, &str, bool, i64)],
) {
    assert_eq!(
        response.status, 200,
        "WHAT: wildcard queryLabels returned HTTP {} instead of 200\n\
         WHY: valid wildcard query must succeed with HTTP 200\n\
         HOW: return QueryLabelsResponseDto with status 200; body={:?}",
        response.status, response.body
    );
    let payload = response.json();
    let labels = payload["labels"].as_array().unwrap_or_else(|| {
        panic!(
            "WHAT: wildcard queryLabels response missing 'labels' array\n\
             WHY: com.atproto.label.queryLabels must return a 'labels' array\n\
             HOW: serialize QueryLabelsResponseDto.labels; payload={payload}"
        )
    });
    assert!(
        payload.get("cursor").is_none(),
        "WHAT: unexpected cursor on small wildcard response\n\
         WHY: final page must omit 'cursor'\n\
         HOW: skip serializing cursor when None; payload={payload}"
    );
    assert!(
        labels
            .iter()
            .all(|l| l["uri"].as_str() != Some(excluded_uri)),
        "WHAT: wildcard queryLabels unexpectedly emitted a label for excluded account {excluded_uri}\n\
         WHY: accounts without eligible self-attested claims or third-party retraction markers must never emit labels\n\
         HOW: enforce strict self-attested provenance and exclude retraction markers from positive emission; payload={payload}"
    );
    assert_eq!(
        labels.len(),
        expected_remaining.len(),
        "WHAT: wildcard queryLabels returned {} labels instead of expected {}\n\
         WHY: wildcard query must return every eligible label and zero ineligible labels\n\
         HOW: materialize only eligible self-attested claims; payload={payload}",
        labels.len(),
        expected_remaining.len()
    );

    for (label, &(exp_uri, exp_val, exp_neg, exp_ts_ms)) in
        labels.iter().zip(expected_remaining.iter())
    {
        assert_eq!(label["ver"].as_i64(), Some(1), "ver != 1: {label}");
        assert_eq!(
            label["src"].as_str(),
            Some(advertised.did.as_str()),
            "src mismatch: {label}"
        );
        assert_eq!(
            label["uri"].as_str(),
            Some(exp_uri),
            "uri mismatch: {label}"
        );
        assert_eq!(
            label["val"].as_str(),
            Some(exp_val),
            "val mismatch: {label}"
        );
        if exp_neg {
            assert_eq!(
                label.get("neg").and_then(Value::as_bool),
                Some(true),
                "expected neg: true: {label}"
            );
        } else {
            assert!(
                label.get("neg").is_none(),
                "expected neg omitted on positive label: {label}"
            );
        }
        let parsed_cts = DateTime::parse_from_rfc3339(label["cts"].as_str().unwrap_or_default())
            .expect("valid RFC 3339 cts");
        assert_eq!(
            parsed_cts.timestamp_millis(),
            exp_ts_ms,
            "cts mismatch: {label}"
        );
        verify_wire_label_signature(label, &advertised.verifying_key).unwrap_or_else(|err| {
            panic!(
                "WHAT: wildcard label signature failed verification ({err})\n\
                 WHY: every served label must verify against did.json #atproto_label Multikey\n\
                 HOW: sign every materialized label with active P-256 key; label={label}"
            )
        });
    }
}

/// Then: `queryLabels` returns HTTP 200 with zero labels and omitted cursor.
pub fn then_query_returns_no_labels(response: &HttpResponse, subject_desc: &str) {
    assert_eq!(
        response.status, 200,
        "WHAT: queryLabels for {subject_desc} returned HTTP {} instead of 200\n\
         WHY: valid query with no matching labels must return HTTP 200 empty list\n\
         HOW: return empty QueryLabelsResponseDto with status 200; body={:?}",
        response.status, response.body
    );
    let payload = response.json();
    let labels = payload["labels"].as_array().unwrap_or_else(|| {
        panic!(
            "WHAT: queryLabels response missing 'labels' array\n\
             WHY: empty result must still contain labels: []\n\
             HOW: serialize empty Vec in QueryLabelsResponseDto; payload={payload}"
        )
    });
    assert!(
        labels.is_empty(),
        "WHAT: expected 0 labels for {subject_desc}, got {}\n\
         WHY: accounts without matching active self-attested claims must receive no labels\n\
         HOW: filter materialized labels by uriPatterns; payload={payload}",
        labels.len()
    );
    assert!(
        payload.get("cursor").is_none(),
        "WHAT: empty queryLabels response included a cursor\n\
         WHY: empty result set has no next page\n\
         HOW: omit cursor when None; payload={payload}"
    );
}

/// Then: a single-page `queryLabels` HTTP 200 response omits `cursor` and returns
/// the exact expected positive labels in strict `(uri ASC, val ASC)` order with
/// zero duplicates and independently verified P-256 DAG-CBOR signatures.
pub fn then_query_returns_exact_verified_positive_labels(
    response: &HttpResponse,
    advertised: &AdvertisedLabeler,
    expected: &[(&str, &str, i64)],
    case_desc: &str,
) {
    assert_eq!(
        response.status, 200,
        "WHAT: queryLabels ({case_desc}) returned HTTP {} instead of 200\n\
         WHY: valid queryLabels request must succeed with HTTP 200\n\
         HOW: return QueryLabelsResponseDto with status 200; body={:?}",
        response.status, response.body
    );
    let payload = response.json();
    let labels = payload["labels"].as_array().unwrap_or_else(|| {
        panic!(
            "WHAT: queryLabels ({case_desc}) missing 'labels' array\n\
             WHY: com.atproto.label.queryLabels must return a 'labels' array\n\
             HOW: serialize QueryLabelsResponseDto.labels; payload={payload}"
        )
    });
    assert!(
        payload.get("cursor").is_none(),
        "WHAT: single-page queryLabels ({case_desc}) unexpectedly included a cursor\n\
         WHY: final page must omit 'cursor'\n\
         HOW: omit cursor when no further labels remain; payload={payload}"
    );
    assert_verified_positive_label_sequence(labels, advertised, expected, case_desc);
}

/// Then: a multi-page cursor walk produced the expected page sizes and exact
/// canonical `(uri ASC, val ASC)` sequence of verified positive labels with zero
/// duplicates and zero skips.
pub fn then_walked_pages_match_expected_in_order(
    walked: &WalkedPages,
    advertised: &AdvertisedLabeler,
    expected_page_sizes: &[usize],
    expected_labels: &[(&str, &str, i64)],
    case_desc: &str,
) {
    assert_eq!(
        walked.page_sizes.as_slice(),
        expected_page_sizes,
        "WHAT: cursor walk ({case_desc}) page sizes {:?} != expected {:?}\n\
         WHY: pages must respect limit and omit cursor immediately on the final page without trailing empty pages\n\
         HOW: emit cursor iff strictly more matching labels remain after the current page",
        walked.page_sizes,
        expected_page_sizes
    );
    assert_verified_positive_label_sequence(&walked.labels, advertised, expected_labels, case_desc);
}

/// Then: a malformed `queryLabels` request fails closed with HTTP 400 and a
/// structured `XrpcErrorDto` (`error` + `message`) containing zero labels and no cursor.
pub fn then_query_returns_http_400_xrpc_error_with_zero_labels(
    response: &HttpResponse,
    case_desc: &str,
) {
    assert_eq!(
        response.status, 400,
        "WHAT: malformed queryLabels ({case_desc}) returned HTTP {} instead of 400\n\
         WHY: invalid queryLabels parameters must fail closed with HTTP 400 XrpcErrorDto\n\
         HOW: validate uriPatterns, sources, limit, and cursor before reading the store; body={:?}",
        response.status, response.body
    );
    let payload = response.json();
    let error = payload["error"].as_str().unwrap_or_default();
    let message = payload["message"].as_str().unwrap_or_default();
    assert!(
        !error.is_empty(),
        "WHAT: HTTP 400 XrpcErrorDto ({case_desc}) missing non-empty 'error' field\n\
         WHY: ATProto XRPC errors must carry a structured 'error' identifier\n\
         HOW: serialize XrpcErrorDto {{ error, message }}; payload={payload}"
    );
    assert!(
        !message.is_empty(),
        "WHAT: HTTP 400 XrpcErrorDto ({case_desc}) missing non-empty 'message' field\n\
         WHY: ATProto XRPC errors must explain why the request was rejected\n\
         HOW: serialize XrpcErrorDto {{ error, message }}; payload={payload}"
    );
    assert!(
        payload.get("labels").is_none(),
        "WHAT: HTTP 400 XrpcErrorDto ({case_desc}) leaked a 'labels' field\n\
         WHY: fail-closed error responses must contain zero labels\n\
         HOW: return only XrpcErrorDto without any labels; payload={payload}"
    );
    assert!(
        payload.get("cursor").is_none(),
        "WHAT: HTTP 400 XrpcErrorDto ({case_desc}) leaked a 'cursor' field\n\
         WHY: fail-closed error responses must omit cursor\n\
         HOW: return only XrpcErrorDto without cursor; payload={payload}"
    );
}

fn assert_verified_positive_label_sequence(
    labels: &[Value],
    advertised: &AdvertisedLabeler,
    expected: &[(&str, &str, i64)],
    case_desc: &str,
) {
    let mut seen: std::collections::BTreeSet<(String, String)> = std::collections::BTreeSet::new();
    let mut prev_key: Option<(String, String)> = None;

    for label in labels {
        let uri = label["uri"].as_str().unwrap_or_default().to_string();
        let val = label["val"].as_str().unwrap_or_default().to_string();
        let key = (uri, val);
        assert!(
            seen.insert(key.clone()),
            "WHAT: duplicate label {key:?} returned in {case_desc}\n\
             WHY: overlapping uriPatterns and multi-page cursor walks must never emit duplicate (uri, val) labels\n\
             HOW: deduplicate matching labels and filter cursor with strict '>' on (uri, val)"
        );
        if let Some(prev) = &prev_key {
            assert!(
                &key > prev,
                "WHAT: labels out of canonical (uri ASC, val ASC) order in {case_desc}: {prev:?} followed by {key:?}\n\
                 WHY: deterministic pagination requires strict ascending (uri, val) ordering\n\
                 HOW: sort materialized labels by (uri, val) before filtering and paginating"
            );
        }
        prev_key = Some(key);
    }

    let actual_pairs: Vec<(&str, &str)> = labels
        .iter()
        .map(|l| {
            (
                l["uri"].as_str().unwrap_or_default(),
                l["val"].as_str().unwrap_or_default(),
            )
        })
        .collect();
    let expected_pairs: Vec<(&str, &str)> = expected.iter().map(|&(u, v, _)| (u, v)).collect();
    assert_eq!(
        actual_pairs, expected_pairs,
        "WHAT: returned label sequence for {case_desc} did not match expected canonical set\n\
         WHY: queryLabels must return every matching label and zero non-matching labels in (uri ASC, val ASC) order\n\
         HOW: verify uriPatterns/sources filtering and keyset pagination"
    );

    for (label, &(exp_uri, exp_val, exp_ts_ms)) in labels.iter().zip(expected.iter()) {
        assert_eq!(label["ver"].as_i64(), Some(1), "ver != 1: {label}");
        assert_eq!(
            label["src"].as_str(),
            Some(advertised.did.as_str()),
            "src mismatch: {label}"
        );
        assert_eq!(
            label["uri"].as_str(),
            Some(exp_uri),
            "uri mismatch: {label}"
        );
        assert_eq!(
            label["val"].as_str(),
            Some(exp_val),
            "val mismatch: {label}"
        );
        assert!(
            label.get("neg").is_none(),
            "expected neg omitted on positive label: {label}"
        );
        let parsed_cts = DateTime::parse_from_rfc3339(label["cts"].as_str().unwrap_or_default())
            .expect("valid RFC 3339 cts");
        assert_eq!(
            parsed_cts.timestamp_millis(),
            exp_ts_ms,
            "cts mismatch: {label}"
        );
        verify_wire_label_signature(label, &advertised.verifying_key).unwrap_or_else(|err| {
            panic!(
                "WHAT: label signature failed verification in {case_desc} ({err})\n\
                 WHY: every served label must verify against did.json #atproto_label Multikey\n\
                 HOW: sign every materialized label with active P-256 key; label={label}"
            )
        });
    }
}

fn decode_p256_multikey(public_key_multibase: &str) -> VerifyingKey {
    let (base, raw) = multibase::decode(public_key_multibase).unwrap_or_else(|err| {
        panic!(
            "WHAT: failed to decode publicKeyMultibase {public_key_multibase:?}: {err}\n\
             WHY: #atproto_label publicKeyMultibase must be valid base58btc multibase\n\
             HOW: encode with multibase::Base::Base58Btc"
        )
    });
    assert_eq!(
        base,
        multibase::Base::Base58Btc,
        "WHAT: publicKeyMultibase used {:?} instead of Base58Btc ('z')\n\
         WHY: ATProto Multikey uses base58btc ('z' prefix)\n\
         HOW: encode with multibase::Base::Base58Btc",
        base
    );
    assert_eq!(
        raw.len(),
        35,
        "WHAT: decoded P-256 Multikey has {} bytes instead of 35 (2-byte prefix + 33-byte SEC1 key)\n\
         WHY: compressed P-256 Multikey is [0x80, 0x24] followed by 33-byte SEC1 compressed point\n\
         HOW: serialize compressed P-256 point with [0x80, 0x24] prefix",
        raw.len()
    );
    assert_eq!(
        &raw[..2],
        &P256_MULTICODEC_PREFIX,
        "WHAT: Multikey prefix {:?} != P-256 multicodec [0x80, 0x24]\n\
         WHY: P-256 Multikey requires varint multicodec 0x1200 ([0x80, 0x24])\n\
         HOW: prepend [0x80, 0x24] before compressed SEC1 point",
        &raw[..2]
    );
    VerifyingKey::from_sec1_bytes(&raw[2..]).unwrap_or_else(|err| {
        panic!(
            "WHAT: invalid compressed SEC1 P-256 public key bytes ({err})\n\
             WHY: clients must be able to parse the advertised key into a P-256 VerifyingKey\n\
             HOW: use EncodedPoint::to_compressed_bytes()"
        )
    })
}

fn decode_wire_sig_bytes(label: &Value) -> Result<Vec<u8>, String> {
    let b64 = label
        .get("sig")
        .and_then(|s| s.get("$bytes"))
        .and_then(Value::as_str)
        .ok_or_else(|| "missing sig.$bytes base64 string".to_string())?;
    STANDARD_NO_PAD
        .decode(b64)
        .or_else(|_| STANDARD.decode(b64))
        .map_err(|err| format!("invalid base64 in sig.$bytes: {err}"))
}

/// Independent ATProto v1 label cryptographic verification:
/// 1. Extracts 64-byte compact P-256 signature from `sig.$bytes`.
/// 2. Enforces low-S normalization (`sig.normalize_s().is_none()`).
/// 3. Encodes unsigned fields (`cts`, optional `neg`, `src`, `uri`, `val`, `ver`)
///    in RFC 8949 / DAG-CBOR canonical key order.
/// 4. Verifies `SHA-256(DAG-CBOR(unsigned))` against `verifying_key`.
fn verify_wire_label_signature(
    label: &Value,
    verifying_key: &VerifyingKey,
) -> Result<Vec<u8>, String> {
    let sig_bytes = decode_wire_sig_bytes(label)?;
    if sig_bytes.len() != 64 {
        return Err(format!(
            "signature must be 64 bytes compact r||s, got {} bytes",
            sig_bytes.len()
        ));
    }
    let sig = Signature::from_slice(&sig_bytes)
        .map_err(|err| format!("invalid P-256 compact signature: {err}"))?;
    if sig.normalize_s().is_some() {
        return Err("signature is not low-S normalized".to_string());
    }

    let cts = label["cts"]
        .as_str()
        .ok_or_else(|| "missing string cts".to_string())?;
    let src = label["src"]
        .as_str()
        .ok_or_else(|| "missing string src".to_string())?;
    let uri = label["uri"]
        .as_str()
        .ok_or_else(|| "missing string uri".to_string())?;
    let val = label["val"]
        .as_str()
        .ok_or_else(|| "missing string val".to_string())?;
    let ver = label["ver"]
        .as_i64()
        .ok_or_else(|| "missing integer ver".to_string())?;

    // Canonical RFC 8949 / DAG-CBOR map key order (all 3-byte ASCII keys):
    // cts, [neg], src, uri, val, ver
    let mut entries: Vec<(CborValue, CborValue)> = Vec::with_capacity(6);
    entries.push((CborValue::Text("cts".into()), CborValue::Text(cts.into())));
    if let Some(neg) = label.get("neg").and_then(Value::as_bool) {
        if neg {
            entries.push((CborValue::Text("neg".into()), CborValue::Bool(true)));
        }
    }
    entries.push((CborValue::Text("src".into()), CborValue::Text(src.into())));
    entries.push((CborValue::Text("uri".into()), CborValue::Text(uri.into())));
    entries.push((CborValue::Text("val".into()), CborValue::Text(val.into())));
    entries.push((
        CborValue::Text("ver".into()),
        CborValue::Integer(ver.into()),
    ));

    let mut cbor_bytes = Vec::new();
    ciborium::into_writer(&CborValue::Map(entries), &mut cbor_bytes)
        .map_err(|err| format!("failed to encode DAG-CBOR unsigned label: {err}"))?;

    let digest = Sha256::digest(&cbor_bytes);
    verifying_key
        .verify_prehash(&digest, &sig)
        .map_err(|err| format!("P-256 ECDSA verify_prehash failed: {err}"))?;

    Ok(sig_bytes)
}

fn percent_encode_query_value(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        let unreserved = byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~');
        if unreserved {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

fn http_get(addr: SocketAddr, path_and_query: &str) -> HttpResponse {
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_secs(5))
        .expect("connect to loopback LabelerServer");
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .expect("set read timeout");
    stream
        .set_write_timeout(Some(Duration::from_secs(5)))
        .expect("set write timeout");

    let req = format!(
        "GET {path_and_query} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n"
    );
    stream
        .write_all(req.as_bytes())
        .expect("write HTTP GET request");
    stream.flush().expect("flush HTTP GET request");

    let mut raw = Vec::new();
    stream
        .read_to_end(&mut raw)
        .expect("read HTTP response bytes");
    let text = String::from_utf8(raw).expect("HTTP response must be UTF-8");
    let (head, body) = text
        .split_once("\r\n\r\n")
        .expect("HTTP response must contain header/body separator");
    let status_line = head.lines().next().expect("HTTP status line");
    let status: u16 = status_line
        .split_whitespace()
        .nth(1)
        .expect("HTTP status code token")
        .parse()
        .expect("numeric HTTP status code");

    HttpResponse {
        status,
        body: body.to_string(),
    }
}
