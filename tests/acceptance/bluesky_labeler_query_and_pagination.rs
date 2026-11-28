//! Bluesky Philosophy Labeler — URI pattern filtering, cursor pagination,
//! `sources` filtering, and fail-closed input validation acceptance tests.
//!
//! Drives the real `openlore-labeler` HTTP surface (`/.well-known/did.json` and
//! `/xrpc/com.atproto.label.queryLabels`) against a real temporary `index.duckdb`
//! opened strictly read-only, independently verifying ATProto v1 DAG-CBOR P-256
//! low-S signatures against the advertised `#atproto_label` Multikey.

#![forbid(unsafe_code)]

#[path = "support/bluesky_labeler.rs"]
mod support;

use support::{
    expected_five_active_labels, expected_plc_prefix_labels, expected_s_prefix_labels,
    expected_sam_labels, given_labeler_with_five_active_self_attested_claims,
    then_did_document_advertises_labeler, then_query_returns_exact_verified_positive_labels,
    then_query_returns_http_400_xrpc_error_with_zero_labels, then_query_returns_no_labels,
    then_walked_pages_match_expected_in_order, when_client_fetches_did_document,
    when_client_queries_labels, when_client_sends_raw_query_labels,
    when_client_walks_all_label_pages, QueryLabelsParams, LABELER_DID, OTHER_LABELER_DID, SAM_DID,
    UNCLAIMED_DID,
};

/// URI pattern matching and deduplication (L3): exact DID, trailing prefix
/// wildcards (`did:plc:s*`, `did:plc:*`), global `*`, overlapping repeated
/// patterns (deduplicated to each `(uri, val)` at most once), and a
/// non-matching pattern returning HTTP 200 with empty `labels` and no `cursor`.
#[tokio::test]
async fn filters_and_deduplicates_signed_labels_by_exact_prefix_wildcard_and_overlapping_uri_patterns(
) {
    // Given five active self-attested philosophy claims across four developers
    let labeler = given_labeler_with_five_active_self_attested_claims().await;

    // When a Bluesky client fetches did.json and queries exact, prefix*, *, overlapping, and non-matching uriPatterns
    let did_doc_response = when_client_fetches_did_document(&labeler).await;
    let exact_sam = when_client_queries_labels(
        &labeler,
        &QueryLabelsParams {
            uri_patterns: &[SAM_DID],
            ..Default::default()
        },
    )
    .await;
    let prefix_s = when_client_queries_labels(
        &labeler,
        &QueryLabelsParams {
            uri_patterns: &["did:plc:s*"],
            ..Default::default()
        },
    )
    .await;
    let prefix_plc = when_client_queries_labels(
        &labeler,
        &QueryLabelsParams {
            uri_patterns: &["did:plc:*"],
            ..Default::default()
        },
    )
    .await;
    let wildcard_all = when_client_queries_labels(
        &labeler,
        &QueryLabelsParams {
            uri_patterns: &["*"],
            ..Default::default()
        },
    )
    .await;
    let overlapping = when_client_queries_labels(
        &labeler,
        &QueryLabelsParams {
            uri_patterns: &[SAM_DID, "did:plc:s*", "*"],
            ..Default::default()
        },
    )
    .await;
    let non_matching = when_client_queries_labels(
        &labeler,
        &QueryLabelsParams {
            uri_patterns: &[UNCLAIMED_DID],
            ..Default::default()
        },
    )
    .await;

    // Then each pattern returns the exact matching verified labels in canonical order with zero duplicates
    let advertised = then_did_document_advertises_labeler(&did_doc_response);
    then_query_returns_exact_verified_positive_labels(
        &exact_sam,
        &advertised,
        &expected_sam_labels(),
        "exact DID did:plc:sam",
    );
    then_query_returns_exact_verified_positive_labels(
        &prefix_s,
        &advertised,
        &expected_s_prefix_labels(),
        "prefix wildcard did:plc:s*",
    );
    then_query_returns_exact_verified_positive_labels(
        &prefix_plc,
        &advertised,
        &expected_plc_prefix_labels(),
        "prefix wildcard did:plc:*",
    );
    then_query_returns_exact_verified_positive_labels(
        &wildcard_all,
        &advertised,
        &expected_five_active_labels(),
        "sole wildcard *",
    );
    then_query_returns_exact_verified_positive_labels(
        &overlapping,
        &advertised,
        &expected_five_active_labels(),
        "overlapping repeated uriPatterns",
    );
    then_query_returns_no_labels(&non_matching, "non-matching exact DID did:plc:unclaimed");

    // And the read-only index remains unchanged
    labeler.assert_index_unchanged();
}

/// Deterministic duplicate-free cursor pagination (L4, N5): walking pages with
/// `limit=2` over 5 labels returns pages `[2, 2, 1]` in strict `(uri ASC, val ASC)`
/// order with zero duplicates and omitted `cursor` on the final page; an exact
/// multiple (`limit=2` over 4 `did:plc:*` labels) omits `cursor` on page 2 with
/// no trailing empty page; `limit=1` walks all 5 labels one by one; `limit=250`
/// returns all 5 labels in a single page; a cursor past the final item returns
/// empty `labels` with omitted `cursor`.
#[tokio::test]
async fn walks_deterministic_duplicate_free_cursor_pages_within_limit_and_omits_cursor_on_final_page(
) {
    // Given five active self-attested philosophy claims seeded in non-canonical order
    let labeler = given_labeler_with_five_active_self_attested_claims().await;

    // When a Bluesky client walks cursor pages for limit=2 (5 items), limit=2 (4 items), limit=1, limit=250, and a past-end cursor
    let did_doc_response = when_client_fetches_did_document(&labeler).await;
    let walk_five_by_two = when_client_walks_all_label_pages(&labeler, &["*"], &[], 2).await;
    let walk_four_by_two =
        when_client_walks_all_label_pages(&labeler, &["did:plc:*"], &[], 2).await;
    let walk_five_by_one = when_client_walks_all_label_pages(&labeler, &["*"], &[], 1).await;
    let max_limit_page = when_client_queries_labels(
        &labeler,
        &QueryLabelsParams {
            uri_patterns: &["*"],
            limit: Some(250),
            ..Default::default()
        },
    )
    .await;
    let past_end_cursor = when_client_queries_labels(
        &labeler,
        &QueryLabelsParams {
            uri_patterns: &["*"],
            limit: Some(2),
            cursor: Some("did:web:zzzz.example.org::zzz-last"),
            ..Default::default()
        },
    )
    .await;

    // Then every walk yields the exact canonical sequence with zero duplicates and final-page cursor omitted
    let advertised = then_did_document_advertises_labeler(&did_doc_response);
    let all_five = expected_five_active_labels();
    let plc_four = expected_plc_prefix_labels();

    then_walked_pages_match_expected_in_order(
        &walk_five_by_two,
        &advertised,
        &[2, 2, 1],
        &all_five,
        "limit=2 walk across 5 labels",
    );
    then_walked_pages_match_expected_in_order(
        &walk_four_by_two,
        &advertised,
        &[2, 2],
        &plc_four,
        "exact-multiple limit=2 walk across 4 did:plc:* labels",
    );
    then_walked_pages_match_expected_in_order(
        &walk_five_by_one,
        &advertised,
        &[1, 1, 1, 1, 1],
        &all_five,
        "limit=1 walk across 5 labels",
    );
    then_query_returns_exact_verified_positive_labels(
        &max_limit_page,
        &advertised,
        &all_five,
        "upper-bound limit=250 single page",
    );
    then_query_returns_no_labels(&past_end_cursor, "cursor past the final label");

    // And the read-only index remains unchanged
    labeler.assert_index_unchanged();
}

/// Source DID filtering and validation (L3, L5): omitted `sources`, matching
/// labeler DID, and repeated `sources` containing the labeler DID all return
/// matching signed labels; a valid non-matching bare DID returns HTTP 200 with
/// empty `labels` and omitted `cursor`; malformed `sources` DIDs fail closed
/// with HTTP 400 `XrpcErrorDto` and zero labels.
#[tokio::test]
async fn filters_labels_by_sources_did_and_rejects_malformed_sources_with_http_400() {
    // Given five active self-attested philosophy claims served by OpenLore's labeler DID
    let labeler = given_labeler_with_five_active_self_attested_claims().await;

    // When a Bluesky client queries with omitted, matching, repeated, non-matching, and malformed sources
    let did_doc_response = when_client_fetches_did_document(&labeler).await;
    let omitted_sources = when_client_queries_labels(
        &labeler,
        &QueryLabelsParams {
            uri_patterns: &[SAM_DID],
            ..Default::default()
        },
    )
    .await;
    let matching_source = when_client_queries_labels(
        &labeler,
        &QueryLabelsParams {
            uri_patterns: &[SAM_DID],
            sources: &[LABELER_DID],
            ..Default::default()
        },
    )
    .await;
    let repeated_including_labeler = when_client_queries_labels(
        &labeler,
        &QueryLabelsParams {
            uri_patterns: &[SAM_DID],
            sources: &[OTHER_LABELER_DID, LABELER_DID],
            ..Default::default()
        },
    )
    .await;
    let valid_non_matching_source = when_client_queries_labels(
        &labeler,
        &QueryLabelsParams {
            uri_patterns: &["*"],
            sources: &[OTHER_LABELER_DID],
            ..Default::default()
        },
    )
    .await;

    let malformed_sources_cases = [
        (
            "sources with #fragment",
            "uriPatterns=*&sources=did%3Aweb%3Alabeler.openlore.org%23atproto_label",
        ),
        (
            "sources missing did: prefix",
            "uriPatterns=*&sources=not-a-did",
        ),
        ("empty sources parameter", "uriPatterns=*&sources="),
        (
            "sources containing whitespace",
            "uriPatterns=*&sources=did%3Aweb%3Alabeler.openlore.org%20bad",
        ),
    ];

    // Then omitted and matching sources return verified labels, non-matching returns 200 empty, and malformed returns HTTP 400
    let advertised = then_did_document_advertises_labeler(&did_doc_response);
    let sam_expected = expected_sam_labels();

    then_query_returns_exact_verified_positive_labels(
        &omitted_sources,
        &advertised,
        &sam_expected,
        "omitted sources",
    );
    then_query_returns_exact_verified_positive_labels(
        &matching_source,
        &advertised,
        &sam_expected,
        "sources matching labeler DID",
    );
    then_query_returns_exact_verified_positive_labels(
        &repeated_including_labeler,
        &advertised,
        &sam_expected,
        "repeated sources including labeler DID",
    );
    then_query_returns_no_labels(&valid_non_matching_source, "valid non-matching sources DID");

    for (desc, raw_query) in malformed_sources_cases {
        let response = when_client_sends_raw_query_labels(&labeler, Some(raw_query)).await;
        then_query_returns_http_400_xrpc_error_with_zero_labels(&response, desc);
    }

    // And the read-only index remains unchanged
    labeler.assert_index_unchanged();
}

/// Fail-closed query validation (L5, N6): against a populated index, missing or
/// empty `uriPatterns`, whitespace in `uriPatterns`, invalid wildcard positions,
/// malformed `cursor`, and out-of-range, non-numeric, or duplicate `limit`
/// parameters all return HTTP 400 `XrpcErrorDto` (`error` + `message`) with
/// zero labels and omitted cursor.
#[tokio::test]
async fn rejects_malformed_query_labels_inputs_with_http_400_xrpc_error_and_zero_labels() {
    // Given a running labeler over a populated index containing five eligible claims
    let labeler = given_labeler_with_five_active_self_attested_claims().await;

    // When a Bluesky client sends each malformed queryLabels request
    let invalid_cases: [(&str, Option<&str>); 14] = [
        ("missing query string / missing uriPatterns", None),
        ("query string without uriPatterns", Some("limit=2")),
        ("empty uriPatterns value", Some("uriPatterns=")),
        (
            "whitespace inside uriPatterns",
            Some("uriPatterns=did%3Aplc%3Asam%20extra"),
        ),
        ("leading wildcard *foo", Some("uriPatterns=*foo")),
        (
            "mid-string wildcard did:*:sam",
            Some("uriPatterns=did%3A*%3Asam"),
        ),
        (
            "double wildcard did:plc:**",
            Some("uriPatterns=did%3Aplc%3A**"),
        ),
        (
            "malformed cursor without :: separator",
            Some("uriPatterns=*&cursor=not-a-cursor"),
        ),
        (
            "malformed cursor with invalid DID",
            Some("uriPatterns=*&cursor=not-a-did%3A%3Alocal-first"),
        ),
        (
            "malformed cursor with invalid label val",
            Some("uriPatterns=*&cursor=did%3Aplc%3Asam%3A%3AINVALID_VAL"),
        ),
        ("limit=0 below minimum 1", Some("uriPatterns=*&limit=0")),
        (
            "limit=251 above maximum 250",
            Some("uriPatterns=*&limit=251"),
        ),
        ("negative limit=-1", Some("uriPatterns=*&limit=-1")),
        ("non-numeric limit=abc", Some("uriPatterns=*&limit=abc")),
    ];

    // Then every malformed request fails closed with HTTP 400 XrpcErrorDto and zero labels
    for (desc, raw_query) in invalid_cases {
        let response = when_client_sends_raw_query_labels(&labeler, raw_query).await;
        then_query_returns_http_400_xrpc_error_with_zero_labels(&response, desc);
    }

    let duplicate_limit =
        when_client_sends_raw_query_labels(&labeler, Some("uriPatterns=*&limit=2&limit=3")).await;
    then_query_returns_http_400_xrpc_error_with_zero_labels(
        &duplicate_limit,
        "duplicate limit query parameter",
    );

    // And the read-only index remains unchanged
    labeler.assert_index_unchanged();
}
