//! Bluesky Philosophy Labeler — provenance filtering and soft-retraction acceptance tests.
//!
//! Drives the real `openlore-labeler` HTTP surface (`/.well-known/did.json` and
//! `/xrpc/com.atproto.label.queryLabels`) against a real temporary `index.duckdb`
//! opened strictly read-only, independently verifying ATProto v1 DAG-CBOR P-256
//! low-S signatures against the advertised `#atproto_label` Multikey.

#![forbid(unsafe_code)]

#[path = "support/bluesky_labeler.rs"]
mod support;

use support::{
    given_labeler_with_carols_active_claim_and_third_party_retraction,
    given_labeler_with_non_self_attested_claims_for_alex_and_active_claim_for_carol,
    given_labeler_with_sams_retracted_local_first_claim,
    given_labeler_with_sams_two_claims_and_one_retracted, then_did_document_advertises_labeler,
    then_query_returns_no_labels, then_query_returns_signed_negation_label,
    then_query_returns_signed_positive_label, then_tampered_negation_label_fails_verification,
    then_wildcard_response_excludes_account_and_verifies_remaining,
    when_client_fetches_did_document, when_client_queries_labels_for_pattern, ALEX_DID,
    CAROL_CLAIM_TIMESTAMP_MS, CAROL_DID, HECKLER_DID, LOCAL_FIRST_VAL, SAM_DID,
    SAM_RETRACTION_TIMESTAMP_MS, SAM_SECOND_CLAIM_TIMESTAMP_MS, TYPE_SAFETY_VAL,
};

/// Provenance gate (L1, N1, Y2): a developer holding only third-party, CLI
/// app-signed, foreign-repo, and key-fragment-verified claims (and zero
/// published self-attested claims) receives zero labels on both exact DID and
/// wildcard `*` queries, while an eligible developer in the same index still
/// receives their signed positive badge.
#[tokio::test]
async fn emits_zero_labels_for_account_with_only_third_party_app_signed_and_foreign_repo_claims_when_queried_directly_or_by_wildcard(
) {
    // Given Alex holds only non-self-attested memory-safety claims and Carol holds an active self-attested type-safety claim
    let labeler =
        given_labeler_with_non_self_attested_claims_for_alex_and_active_claim_for_carol().await;

    // When a Bluesky client fetches did.json and queries labels for Alex and wildcard *
    let did_doc_response = when_client_fetches_did_document(&labeler).await;
    let alex_response = when_client_queries_labels_for_pattern(&labeler, ALEX_DID).await;
    let wildcard_response = when_client_queries_labels_for_pattern(&labeler, "*").await;

    // Then Alex receives zero labels on direct query
    then_query_returns_no_labels(&alex_response, "Alex (non-self-attested claims only)");

    // And wildcard * excludes Alex completely while returning Carol's verified positive label
    let advertised = then_did_document_advertises_labeler(&did_doc_response);
    then_wildcard_response_excludes_account_and_verifies_remaining(
        &wildcard_response,
        &advertised,
        ALEX_DID,
        &[(CAROL_DID, TYPE_SAFETY_VAL, false, CAROL_CLAIM_TIMESTAMP_MS)],
    );

    // And the read-only index remains unchanged
    labeler.assert_index_unchanged();
}

/// Soft-retraction negation (L1, L2, N2, N3, N4): when Sam soft-retracts their
/// sole self-attested `local-first` claim, `queryLabels` returns exactly one
/// deterministic signed v1 negation label (`neg: true`, timestamped from the
/// retraction) whose 64-byte low-S P-256 DAG-CBOR signature verifies against
/// `did.json` `#atproto_label` Multikey, with no simultaneous positive label
/// and failing verification if `neg` or the signature is tampered.
#[tokio::test]
async fn emits_signed_negation_label_when_developer_soft_retracts_only_self_attested_claim() {
    // Given Sam published a self-attested local-first claim and then soft-retracted it
    let labeler = given_labeler_with_sams_retracted_local_first_claim().await;

    // When a Bluesky client fetches did.json and queries labels for Sam (including repeat and wildcard *)
    let did_doc_response = when_client_fetches_did_document(&labeler).await;
    let sam_response = when_client_queries_labels_for_pattern(&labeler, SAM_DID).await;
    let repeat_response = when_client_queries_labels_for_pattern(&labeler, SAM_DID).await;
    let wildcard_response = when_client_queries_labels_for_pattern(&labeler, "*").await;

    // Then Sam receives a single deterministic signed v1 negation label verifying against did.json
    let advertised = then_did_document_advertises_labeler(&did_doc_response);
    let (negation_label, sig_bytes) = then_query_returns_signed_negation_label(
        &sam_response,
        &advertised,
        SAM_DID,
        LOCAL_FIRST_VAL,
        SAM_RETRACTION_TIMESTAMP_MS,
    );
    let (_, repeat_sig_bytes) = then_query_returns_signed_negation_label(
        &repeat_response,
        &advertised,
        SAM_DID,
        LOCAL_FIRST_VAL,
        SAM_RETRACTION_TIMESTAMP_MS,
    );
    assert_eq!(
        sig_bytes, repeat_sig_bytes,
        "WHAT: repeated negation query returned different signature bytes\n\
         WHY: deterministic P-256 signing over retraction composed_at must be reproducible\n\
         HOW: sign deterministically with latest same-author retraction composed_at"
    );

    // And wildcard * also carries only the single signed negation label (no simultaneous positive)
    then_query_returns_signed_negation_label(
        &wildcard_response,
        &advertised,
        SAM_DID,
        LOCAL_FIRST_VAL,
        SAM_RETRACTION_TIMESTAMP_MS,
    );

    // And stripping neg or tampering with val/signature causes independent verification to fail
    then_tampered_negation_label_fails_verification(&negation_label, &advertised);

    // And the read-only index remains unchanged
    labeler.assert_index_unchanged();
}

/// Third-party retraction immunity (L1, Y2): a different developer's `Retracts`
/// claim targeting Carol's active self-attested `type-safety` claim neither
/// suppresses Carol's positive badge nor emits a negation label or a label for
/// the heckler.
#[tokio::test]
async fn preserves_signed_positive_label_and_emits_no_negation_when_third_party_attempts_retraction(
) {
    // Given Carol has an active self-attested type-safety claim and a third party publishes a Retracts claim against it
    let labeler = given_labeler_with_carols_active_claim_and_third_party_retraction().await;

    // When a Bluesky client fetches did.json and queries labels for Carol and wildcard *
    let did_doc_response = when_client_fetches_did_document(&labeler).await;
    let carol_response = when_client_queries_labels_for_pattern(&labeler, CAROL_DID).await;
    let wildcard_response = when_client_queries_labels_for_pattern(&labeler, "*").await;

    // Then Carol still receives her single signed positive label (neg omitted)
    let advertised = then_did_document_advertises_labeler(&did_doc_response);
    then_query_returns_signed_positive_label(
        &carol_response,
        &advertised,
        CAROL_DID,
        TYPE_SAFETY_VAL,
        CAROL_CLAIM_TIMESTAMP_MS,
    );

    // And wildcard * returns only Carol's positive label with zero labels for the heckler
    then_wildcard_response_excludes_account_and_verifies_remaining(
        &wildcard_response,
        &advertised,
        HECKLER_DID,
        &[(CAROL_DID, TYPE_SAFETY_VAL, false, CAROL_CLAIM_TIMESTAMP_MS)],
    );

    // And the read-only index remains unchanged
    labeler.assert_index_unchanged();
}

/// Active sibling dominance (L1): when Sam holds two active self-attested
/// `local-first` claims and soft-retracts only one of them, Sam keeps a single
/// signed positive v1 label (`neg` omitted, timestamped from the remaining
/// active claim) with no simultaneous negation label.
#[tokio::test]
async fn preserves_signed_positive_label_when_same_author_retracts_one_of_two_active_claims() {
    // Given Sam attested local-first on two repositories and soft-retracted only the first claim
    let labeler = given_labeler_with_sams_two_claims_and_one_retracted().await;

    // When a Bluesky client fetches did.json and queries labels for Sam
    let did_doc_response = when_client_fetches_did_document(&labeler).await;
    let sam_response = when_client_queries_labels_for_pattern(&labeler, SAM_DID).await;

    // Then Sam receives a single signed positive label (neg omitted) with the remaining active claim timestamp
    let advertised = then_did_document_advertises_labeler(&did_doc_response);
    then_query_returns_signed_positive_label(
        &sam_response,
        &advertised,
        SAM_DID,
        LOCAL_FIRST_VAL,
        SAM_SECOND_CLAIM_TIMESTAMP_MS,
    );

    // And the read-only index remains unchanged
    labeler.assert_index_unchanged();
}
