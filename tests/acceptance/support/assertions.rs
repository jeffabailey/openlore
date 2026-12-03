use super::*;

// -----------------------------------------------------------------------------
// Assertion helpers — universe-bound observable checks
// -----------------------------------------------------------------------------

/// Assert that the CLI invocation exited with status 0 and the given
/// substring appears in stdout. Failure prints the full stdout/stderr
/// for debuggability.
pub fn assert_exit_zero_and_stdout_contains(outcome: &CliOutcome, expected_substring: &str) {
    assert_eq!(
        outcome.status, 0,
        "expected exit 0; got {} \n--- stdout ---\n{}\n--- stderr ---\n{}",
        outcome.status, outcome.stdout, outcome.stderr
    );
    assert!(
        outcome.stdout.contains(expected_substring),
        "expected stdout to contain {:?} \n--- stdout ---\n{}\n--- stderr ---\n{}",
        expected_substring,
        outcome.stdout,
        outcome.stderr
    );
}

/// Assert non-zero exit AND the stderr contains the given substring.
pub fn assert_exit_nonzero_and_stderr_contains(outcome: &CliOutcome, expected_substring: &str) {
    assert_ne!(
        outcome.status, 0,
        "expected non-zero exit; got 0 \n--- stdout ---\n{}\n--- stderr ---\n{}",
        outcome.stdout, outcome.stderr
    );
    assert!(
        outcome.stderr.contains(expected_substring),
        "expected stderr to contain {:?} \n--- stdout ---\n{}\n--- stderr ---\n{}",
        expected_substring,
        outcome.stdout,
        outcome.stderr
    );
}

/// Universe-bound: "the compose preview contains the literal text
/// 'not as truth'". Asserts on `outcome.stdout`. Port-exposed name:
/// `cli.compose_preview.literal_not_as_truth_present`.
pub fn assert_compose_preview_contains_not_as_truth(outcome: &CliOutcome) {
    assert!(
        outcome.stdout.contains("not as truth"),
        "expected compose preview to contain literal text \"not as truth\" \
         (WD-6 hard AC); got stdout:\n--- stdout ---\n{}\n--- stderr ---\n{}",
        outcome.stdout,
        outcome.stderr
    );
}

/// Universe-bound: "no file was written under
/// `{home}/.local/share/openlore/claims/`". Port-exposed name:
/// `storage.local_claim_store.file_count`.
pub fn assert_no_local_claim_files_exist(env: &TestEnv) {
    let dir = env.claims_dir();
    if !dir.exists() {
        // Treat absence as zero files — that's the strongest possible
        // form of "no file written".
        return;
    }
    let entries: Vec<_> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("read claims_dir {}: {e}", dir.display()))
        .filter_map(|e| e.ok())
        .collect();
    assert!(
        entries.is_empty(),
        "expected no files under claims_dir {} but found {} entries: {:?}",
        dir.display(),
        entries.len(),
        entries.iter().map(|e| e.file_name()).collect::<Vec<_>>()
    );
}

/// Universe-bound: "a file exists at
/// `{home}/.local/share/openlore/claims/<cid>.json` AND its content
/// canonicalizes to a CBOR sequence whose sha2-256 matches <cid>".
/// Port-exposed name: `storage.local_claim_store.file_for_cid_valid`.
pub fn assert_claim_file_exists_with_cid(env: &TestEnv, cid: &str) {
    todo!("DELIVER: read claims_dir/<cid>.json; canonicalize; re-compute CID; assert equality")
}

/// Universe-bound: "no `create_record` call was made on the fake PDS".
/// Port-exposed name: `pds.create_record.call_count`.
pub fn assert_no_pds_call_was_made(env: &TestEnv) {
    let records = env.pds.records();
    assert!(
        records.is_empty(),
        "expected no PDS create_record calls (KPI-5 local-first invariant); \
         got {} records: {:?}",
        records.len(),
        records
    );
}

/// Universe-bound: "the fake PDS contains a record at
/// `at://{author_did}/org.openlore.claim/<cid>`". Port-exposed name:
/// `pds.records.contains_at_uri`.
pub fn assert_pds_contains_record_at(env: &TestEnv, at_uri: &str) {
    let found = env.pds.record_at(at_uri);
    assert!(
        found.is_some(),
        "expected fake PDS to contain a record at {at_uri}; \
         actually present at-uris: {:?}",
        env.pds
            .records()
            .into_iter()
            .map(|r| r.at_uri)
            .collect::<Vec<_>>()
    );
}

/// Universe-bound: "the published record's signature verifies against
/// the given test DID's public key". Port-exposed name:
/// `pds.records.signature_verifies_against_did`.
pub fn assert_pds_record_signature_verifies(env: &TestEnv, at_uri: &str, did: &str) {
    todo!("DELIVER: fetch the record from env.pds, run claim_domain::verify against the FakeIdentity public key for `did`")
}

/// Universe-bound: "the graph-query output, parsed line by line,
/// matches the field values of the given fixture claim". Port-exposed
/// name: `cli.graph_query.output_field_for_field_match`.
///
/// The query renderer (WS-11 contract) prints every compose-time field
/// verbatim — subject, predicate, object, each evidence URL, confidence
/// as the original `f64` (NEVER a bucket label per WD-10 / D-12), the
/// author DID, and the claim CID.  This helper asserts each of those
/// values appears as a substring of stdout AND no banned bucket label
/// leaks through.  Mirrors the WS-11 byte-for-byte invariant for the
/// federation-round-trip scenarios.
pub fn assert_graph_query_output_matches_fixture(
    outcome: &CliOutcome,
    fixture: &UnsignedClaimFixture,
    expected_cid: &str,
) {
    assert_eq!(
        outcome.status, 0,
        "graph query must exit 0; got {} \n--- stdout ---\n{}\n--- stderr ---\n{}",
        outcome.status, outcome.stdout, outcome.stderr
    );

    // Author DID column carries only the bare DID (the `#fragment` is a
    // signing-key locator that need not surface in the read-path render).
    let bare_author_did = fixture
        .author_did
        .split('#')
        .next()
        .unwrap_or(&fixture.author_did);

    let mut required: Vec<String> = vec![
        fixture.subject.clone(),
        fixture.predicate.clone(),
        fixture.object.clone(),
        fixture.confidence.to_string(),
        bare_author_did.to_string(),
        expected_cid.to_string(),
    ];
    required.extend(fixture.evidence.iter().cloned());

    for needle in &required {
        assert!(
            outcome.stdout.contains(needle),
            "expected graph query stdout to contain {:?} \
             for fixture subject {:?} (KPI-4 round-trip identity); \
             \n--- stdout ---\n{}\n--- stderr ---\n{}",
            needle,
            fixture.subject,
            outcome.stdout,
            outcome.stderr
        );
    }

    // WD-10 / D-12: bucket labels are compose-time display only — they
    // must NEVER leak into the read-path render.
    for label in &["speculative", "weighted", "well-evidenced", "triangulated"] {
        assert!(
            !outcome.stdout.contains(label),
            "graph query stdout for {:?} must not contain bucket label {:?} \
             (WD-10 / D-12); \n--- stdout ---\n{}\n--- stderr ---\n{}",
            fixture.subject,
            label,
            outcome.stdout,
            outcome.stderr
        );
    }
}

/// Universe-bound: "the persisted JSON file does NOT contain the
/// substring 'speculative', 'weighted', 'well-evidenced', or
/// 'triangulated' in the confidence-bearing area". Port-exposed name:
/// `storage.local_claim_store.no_bucket_label_string`.
pub fn assert_persisted_payload_has_no_bucket_label(env: &TestEnv, cid: &str) {
    todo!(
        "DELIVER: read claims_dir/<cid>.json; assert none of the four bucket-label strings appear"
    )
}

/// Universe-bound: "the DuckDB row for the given CID has `published_at`
/// non-null AND its `at_uri` equals
/// `at://{author_did}/org.openlore.claim/<cid>`". Port-exposed name:
/// `storage.duckdb.publication_metadata_consistent`.
///
/// Opens a raw `duckdb::Connection` for the assertion (rather than going
/// through `DuckDbStorageAdapter`) because slice-01's StoragePort does
/// not expose a `read_publication_metadata` arm — that surface arrives
/// with the graph-query verb later in phase 05. Test-support code is
/// the only place a raw-SQL query is acceptable; production code MUST
/// go through StoragePort.
pub fn assert_duckdb_publication_metadata_for_cid(env: &TestEnv, cid: &str, expected_at_uri: &str) {
    let db_path = env.duckdb_path();
    assert!(
        db_path.exists(),
        "expected DuckDB to exist at {} after publish; file missing",
        db_path.display()
    );

    let conn = duckdb::Connection::open(&db_path).unwrap_or_else(|err| {
        panic!(
            "open DuckDB at {} for publication-metadata assertion: {err}",
            db_path.display()
        )
    });

    let row: Option<(Option<chrono::DateTime<chrono::Utc>>, Option<String>)> = conn
        .query_row(
            "SELECT published_at, at_uri FROM claims WHERE cid = ?",
            duckdb::params![cid],
            |r| Ok((r.get::<_, Option<_>>(0)?, r.get::<_, Option<_>>(1)?)),
        )
        .ok();

    let (published_at, at_uri) =
        row.unwrap_or_else(|| panic!("no claim row in DuckDB for cid {cid}"));
    assert!(
        published_at.is_some(),
        "expected published_at to be non-null for cid {cid} after publish; got NULL"
    );
    assert_eq!(
        at_uri.as_deref(),
        Some(expected_at_uri),
        "expected at_uri column to equal {expected_at_uri} for cid {cid}; got {at_uri:?}"
    );
}

/// Universe-bound: "the retraction's `references` field includes
/// `{type: \"retracts\", cid: <original_cid>}`". Port-exposed name:
/// `claim.references.contains_retracts_target`.
///
/// Reads the on-disk `<retract_cid>.json` artefact under the test
/// env's claims_dir, deserialises into the canonical
/// `claim_domain::SignedClaim`, and asserts the `references[]` array
/// contains at least one entry with `ref_type == Retracts` AND
/// `cid == original_cid`. Reading through the domain type (rather
/// than ad-hoc JSON-poking) pins the contract to whatever serde shape
/// `SignedClaim` actually serializes — refactoring stays GREEN.
pub fn assert_claim_references_retract(env: &TestEnv, retract_cid: &str, original_cid: &str) {
    let artifact_path = env.claims_dir().join(format!("{retract_cid}.json"));
    let json_bytes = std::fs::read(&artifact_path).unwrap_or_else(|e| {
        panic!(
            "expected retraction claim file at {}; got {e}",
            artifact_path.display()
        )
    });
    let signed: claim_domain::SignedClaim =
        serde_json::from_slice(&json_bytes).unwrap_or_else(|e| {
            panic!(
                "could not deserialize retraction claim at {}: {e}\n--- file ---\n{}",
                artifact_path.display(),
                String::from_utf8_lossy(&json_bytes)
            )
        });

    let has_retracts_pointer = signed.unsigned.references.iter().any(|r| {
        matches!(r.ref_type, claim_domain::ReferenceType::Retracts) && r.cid.0 == original_cid
    });
    assert!(
        has_retracts_pointer,
        "expected retraction claim at {} to contain references[] entry with \
         {{type=Retracts, cid={original_cid}}}; actual references={:?}",
        artifact_path.display(),
        signed.unsigned.references,
    );
}
