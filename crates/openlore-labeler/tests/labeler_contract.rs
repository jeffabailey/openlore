//! Contract test T2 and fail-closed validation law L5 for `openlore-labeler`.
//!
//! - T2: Real `/.well-known/did.json` `#atproto_label` Multikey (`zDn...`)
//!   cryptographically verifies real `com.atproto.label.queryLabels` signed v1
//!   DAG-CBOR labels backed by a real read-only `IndexStoreAdapter::read_claims_snapshot`.
//! - L5: Any malformed `queryLabels` request returns HTTP 400 `XrpcErrorDto`
//!   with zero labels and no cursor WITHOUT reading the store.

#![forbid(unsafe_code)]

use std::sync::atomic::{AtomicUsize, Ordering};

use adapter_index_store::IndexStoreAdapter;
use base64::engine::general_purpose::STANDARD_NO_PAD;
use base64::Engine;
use chrono::{TimeZone, Utc};
use ciborium::Value as CborValue;
use claim_domain::{Cid, Did, KeyId};
use openlore_labeler::http::{dispatch_labeler, LabelerHttpRequest};
use openlore_labeler::{LabelSigningKey, LabelVerifyingKey, LabelerConfig};
use p256::ecdsa::signature::hazmat::PrehashVerifier;
use p256::ecdsa::{Signature, VerifyingKey};
use ports::{
    AuthorRelationship, IndexStoreError, IndexStorePort, IndexedClaim, LabelClaimReadPort,
    PeerClaimProvenance,
};
use proptest::prelude::*;
use serde_json::Value;
use sha2::{Digest, Sha256};
use tempfile::TempDir;

const TEST_KEY: [u8; 32] = [
    0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88, 0x99, 0xaa, 0xbb, 0xcc, 0xdd, 0xee, 0xff, 0x01,
    0x23, 0x45, 0x67, 0x89, 0xab, 0xcd, 0xef, 0x10, 0x20, 0x30, 0x40, 0x50, 0x60, 0x70, 0x80, 0x90,
];

struct CountingPanicReadPort {
    calls: AtomicUsize,
}

impl LabelClaimReadPort for CountingPanicReadPort {
    fn read_claims_snapshot(&self) -> Result<Vec<IndexedClaim>, IndexStoreError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Err(IndexStoreError::QueryFailed {
            message: "store should not be read on invalid request".to_string(),
        })
    }
}

struct FailingReadPort;

impl LabelClaimReadPort for FailingReadPort {
    fn read_claims_snapshot(&self) -> Result<Vec<IndexedClaim>, IndexStoreError> {
        Err(IndexStoreError::QueryFailed {
            message: "simulated duckdb read failure".to_string(),
        })
    }
}

#[test]
fn contract_t2_did_json_multikey_verifies_real_duckdb_query_labels() {
    let temp = TempDir::new().expect("temp dir");
    let db_path = temp.path().join("index.duckdb");

    {
        let writer = IndexStoreAdapter::open(&db_path).expect("open writer");
        writer
            .upsert(&IndexedClaim {
                author_did: Did("did:plc:sam".to_string()),
                cid: Cid("bafyreisamcontract0000000000000000000000000000000000000001".to_string()),
                subject: "github:sam/offline-notes".to_string(),
                predicate: "practices".to_string(),
                object: "org.openlore.philosophy.local-first".to_string(),
                confidence: 0.95,
                composed_at: Utc
                    .timestamp_millis_opt(1_730_000_001_000)
                    .single()
                    .unwrap(),
                verified_against: KeyId("did:plc:sam".to_string()),
                evidence: vec!["https://github.com/sam/offline-notes".to_string()],
                references: Vec::new(),
                relationship: AuthorRelationship::NetworkUnfollowed,
                provenance: PeerClaimProvenance::SelfAttested,
            })
            .expect("seed claim");
    }

    let reader = IndexStoreAdapter::open_read_only(&db_path).expect("open read-only");
    let config = LabelerConfig::new(
        "did:web:labeler.openlore.org",
        "https://labeler.openlore.org",
    )
    .expect("valid config");
    let key = LabelSigningKey::from_bytes(&TEST_KEY).expect("valid key");

    let did_resp = dispatch_labeler(
        LabelerHttpRequest {
            method: "GET",
            path: "/.well-known/did.json",
            query: None,
        },
        &config,
        &key,
        &reader,
    );
    assert_eq!(did_resp.status, 200);
    let did_doc: Value = serde_json::from_slice(&did_resp.body).expect("did.json JSON");
    let multibase_key = did_doc["verificationMethod"][0]["publicKeyMultibase"]
        .as_str()
        .expect("publicKeyMultibase");
    assert!(multibase_key.starts_with("zDn"));
    let _parsed_vk = LabelVerifyingKey::from_multibase(multibase_key).expect("parse Multikey");

    // Independent SEC1 decode
    let (_, raw_vk) = multibase::decode(multibase_key).expect("decode multibase");
    let vk = VerifyingKey::from_sec1_bytes(&raw_vk[2..]).expect("SEC1 verifying key");

    let query_resp = dispatch_labeler(
        LabelerHttpRequest {
            method: "GET",
            path: "/xrpc/com.atproto.label.queryLabels",
            query: Some("uriPatterns=did%3Aplc%3Asam"),
        },
        &config,
        &key,
        &reader,
    );
    assert_eq!(query_resp.status, 200);
    let payload: Value = serde_json::from_slice(&query_resp.body).expect("queryLabels JSON");
    let labels = payload["labels"].as_array().expect("labels array");
    assert_eq!(labels.len(), 1);
    let label = &labels[0];
    assert_eq!(label["ver"].as_i64(), Some(1));
    assert_eq!(label["uri"].as_str(), Some("did:plc:sam"));
    assert_eq!(label["val"].as_str(), Some("local-first"));
    assert!(label.get("neg").is_none());

    let sig_bytes = STANDARD_NO_PAD
        .decode(label["sig"]["$bytes"].as_str().expect("sig.$bytes"))
        .expect("base64 sig");
    assert_eq!(sig_bytes.len(), 64);
    let sig = Signature::from_slice(&sig_bytes).expect("compact sig");
    assert!(sig.normalize_s().is_none(), "must be low-S");

    let entries = vec![
        (
            CborValue::Text("cts".into()),
            CborValue::Text(label["cts"].as_str().unwrap().into()),
        ),
        (
            CborValue::Text("src".into()),
            CborValue::Text(label["src"].as_str().unwrap().into()),
        ),
        (
            CborValue::Text("uri".into()),
            CborValue::Text(label["uri"].as_str().unwrap().into()),
        ),
        (
            CborValue::Text("val".into()),
            CborValue::Text(label["val"].as_str().unwrap().into()),
        ),
        (CborValue::Text("ver".into()), CborValue::Integer(1.into())),
    ];
    let mut cbor = Vec::new();
    ciborium::into_writer(&CborValue::Map(entries), &mut cbor).expect("DAG-CBOR");
    vk.verify_prehash(&Sha256::digest(&cbor), &sig)
        .expect("independent P-256 verification");
}

#[test]
fn stressor_y1_store_failure_returns_500_while_did_json_stays_200() {
    let config = LabelerConfig::new(
        "did:web:labeler.openlore.org",
        "https://labeler.openlore.org",
    )
    .expect("valid config");
    let key = LabelSigningKey::from_bytes(&TEST_KEY).expect("valid key");
    let failing = FailingReadPort;

    let did_resp = dispatch_labeler(
        LabelerHttpRequest {
            method: "GET",
            path: "/.well-known/did.json",
            query: None,
        },
        &config,
        &key,
        &failing,
    );
    assert_eq!(did_resp.status, 200);

    let query_resp = dispatch_labeler(
        LabelerHttpRequest {
            method: "GET",
            path: "/xrpc/com.atproto.label.queryLabels",
            query: Some("uriPatterns=did:plc:sam"),
        },
        &config,
        &key,
        &failing,
    );
    assert_eq!(query_resp.status, 500);
    let err_json: Value = serde_json::from_slice(&query_resp.body).expect("error JSON");
    assert_eq!(err_json["error"].as_str(), Some("IndexUnavailable"));
    assert!(err_json.get("labels").is_none());
    assert!(err_json.get("cursor").is_none());
}

fn arb_malformed_query() -> impl Strategy<Value = Option<String>> {
    prop_oneof![
        Just(None),
        Just(Some(String::new())),
        Just(Some("uriPatterns=".to_string())),
        Just(Some("uriPatterns=did:*:sam".to_string())),
        Just(Some("uriPatterns=did:plc:sam**".to_string())),
        Just(Some(
            "uriPatterns=did:plc:sam&sources=not-a-did".to_string()
        )),
        Just(Some(
            "uriPatterns=did:plc:sam&sources=did:plc:sam%23frag".to_string()
        )),
        Just(Some("uriPatterns=did:plc:sam&limit=0".to_string())),
        Just(Some("uriPatterns=did:plc:sam&limit=251".to_string())),
        Just(Some("uriPatterns=did:plc:sam&limit=-5".to_string())),
        Just(Some("uriPatterns=did:plc:sam&limit=abc".to_string())),
        Just(Some(
            "uriPatterns=did:plc:sam&cursor=missing-separator".to_string()
        )),
        Just(Some(
            "uriPatterns=did:plc:sam&cursor=did:plc:sam::UPPER".to_string()
        )),
        (251u32..10_000u32).prop_map(|n| Some(format!("uriPatterns=*&limit={n}"))),
        "[a-z]{1,12}".prop_map(|bad| Some(format!("uriPatterns=*&cursor={bad}"))),
    ]
}

proptest! {
    #[test]
    fn law_l5_fail_closed_validation_never_reads_store(query in arb_malformed_query()) {
        let config =
            LabelerConfig::new("did:web:labeler.openlore.org", "https://labeler.openlore.org")
                .unwrap();
        let key = LabelSigningKey::from_bytes(&TEST_KEY).unwrap();
        let store = CountingPanicReadPort {
            calls: AtomicUsize::new(0),
        };

        let resp = dispatch_labeler(
            LabelerHttpRequest {
                method: "GET",
                path: "/xrpc/com.atproto.label.queryLabels",
                query: query.as_deref(),
            },
            &config,
            &key,
            &store,
        );

        prop_assert_eq!(resp.status, 400);
        prop_assert_eq!(store.calls.load(Ordering::SeqCst), 0);
        let json: Value = serde_json::from_slice(&resp.body).unwrap();
        prop_assert!(json["error"].as_str().is_some_and(|s| !s.is_empty()));
        prop_assert!(json["message"].as_str().is_some_and(|s| !s.is_empty()));
        prop_assert!(json.get("labels").is_none());
        prop_assert!(json.get("cursor").is_none());
    }
}
