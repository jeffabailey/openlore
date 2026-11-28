//! Bluesky Philosophy Labeler — walking skeleton acceptance tests.
//!
//! Drives the real `openlore-labeler` HTTP surface (`/.well-known/did.json` and
//! `/xrpc/com.atproto.label.queryLabels`) against a real temporary `index.duckdb`
//! opened strictly read-only, independently verifying ATProto v1 DAG-CBOR P-256
//! low-S signatures against the advertised `#atproto_label` Multikey.

#![forbid(unsafe_code)]

#[path = "support/bluesky_labeler.rs"]
mod support;

use support::{
    given_labeler_with_sams_active_local_first_claim, then_did_document_advertises_labeler,
    then_query_returns_no_labels, then_query_returns_signed_positive_label,
    then_tampered_label_fails_verification, when_client_fetches_did_document,
    when_client_queries_labels_for_pattern, LOCAL_FIRST_VAL, SAM_CLAIM_TIMESTAMP_MS, SAM_DID,
    UNCLAIMED_DID,
};

/// Walking skeleton: a Bluesky client discovers the OpenLore labeler via
/// `/.well-known/did.json` and queries `com.atproto.label.queryLabels` for Sam,
/// receiving a deterministic, signed v1 account label for `local-first` whose
/// 64-byte low-S P-256 DAG-CBOR signature verifies against the advertised
/// `#atproto_label` Multikey (L2, N4), while the read-only index stays untouched.
#[tokio::test]
async fn advertises_labeler_discovery_and_returns_signed_positive_label_when_developer_has_active_self_attested_claim(
) {
    // Given Sam has published an active self-attested local-first philosophy claim
    let labeler = given_labeler_with_sams_active_local_first_claim().await;

    // When a Bluesky client fetches /.well-known/did.json and queries labels for Sam
    let did_doc_response = when_client_fetches_did_document(&labeler).await;
    let query_response = when_client_queries_labels_for_pattern(&labeler, SAM_DID).await;
    let repeat_query_response = when_client_queries_labels_for_pattern(&labeler, SAM_DID).await;

    // Then the DID document advertises the #atproto_label service and zDn... Multikey
    let advertised = then_did_document_advertises_labeler(&did_doc_response);

    // And queryLabels returns a deterministic signed v1 positive label verifying against that key
    let (label, sig_bytes) = then_query_returns_signed_positive_label(
        &query_response,
        &advertised,
        SAM_DID,
        LOCAL_FIRST_VAL,
        SAM_CLAIM_TIMESTAMP_MS,
    );
    let (_, repeat_sig_bytes) = then_query_returns_signed_positive_label(
        &repeat_query_response,
        &advertised,
        SAM_DID,
        LOCAL_FIRST_VAL,
        SAM_CLAIM_TIMESTAMP_MS,
    );
    assert_eq!(
        sig_bytes, repeat_sig_bytes,
        "WHAT: repeated queryLabels returned different signature bytes\n\
         WHY: RFC 6979 P-256 signing over deterministic composed_at must be reproducible\n\
         HOW: sign deterministically with claim composed_at and zero wall-clock jitter"
    );

    // And tampering with the label or signature fails verification against the advertised key
    then_tampered_label_fails_verification(&label, &advertised);

    // And the labeler never mutates index.duckdb
    labeler.assert_index_unchanged();
}

/// Companion contrast on the populated walking skeleton: querying for an account
/// that holds zero claims returns HTTP 200 with an empty label list and no cursor,
/// while the same labeler still returns Sam's signed label for Sam's DID.
#[tokio::test]
async fn returns_empty_labels_when_queried_account_has_no_claims_given_populated_labeler() {
    // Given Sam has an active self-attested local-first claim in the labeler index
    let labeler = given_labeler_with_sams_active_local_first_claim().await;

    // When a client queries for an unclaimed developer account
    let unclaimed_response = when_client_queries_labels_for_pattern(&labeler, UNCLAIMED_DID).await;

    // Then zero labels and no cursor are returned
    then_query_returns_no_labels(&unclaimed_response, "unclaimed developer account");
}
