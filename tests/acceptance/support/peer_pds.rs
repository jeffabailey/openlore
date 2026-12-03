use super::*;

// =============================================================================
// Slice-03 — peer-PDS double + peer-claim assertion helpers (step 01-05)
// =============================================================================
//
// Symmetric with the `FakePds` wrapper above. The four subprocess slice-03
// acceptance files (`peer_subscribe`, `peer_pull`, `counter_claim`,
// `federated_query`) construct a `PeerPds` per subscribed peer, point the
// `openlore` subprocess at its endpoint, and assert on the observable
// post-pull surface via the helpers below.
//
// Per DD-FED-10, the helpers whose load-bearing body materializes per
// scenario in DELIVER phases 03-05 carry a `todo!()` body with a precise
// contract docstring; the SIGNATURES are correct NOW so every test file
// compiles and reaches its own `todo!()` (RED, not BROKEN). The helpers
// that are cheap + deterministic (DID→filesystem encoding, directory
// removal, output substring scan) are implemented in full now because the
// peer_pull / peer_subscribe / federated_query scaffolds reference them
// directly and they have no dependency on unimplemented production code.

/// A test double for a PEER's `adapter-atproto-pds` (read-only).
///
/// Mirrors [`FakePds`] (the user's-own-PDS wrapper): owns a multi-threaded
/// tokio runtime + an in-process read-only HTTP XRPC server bound to a
/// random `127.0.0.1` port. The server hosts the peer's record set AND a
/// `com.atproto.identity.resolveDid` handler on the SAME base URL (one
/// server per peer keeps wiring simple — open-question #2). Dropping
/// `PeerPds` releases the runtime on a background thread (the same
/// `ManuallyDrop` shutdown pattern `FakePds` uses) so the test thread never
/// blocks on a parked accept().
pub struct PeerPds {
    inner: SharedFakePeerPds,
    http_handle: FakePeerPdsHttpHandle,
    runtime: std::mem::ManuallyDrop<tokio::runtime::Runtime>,
}

impl PeerPds {
    /// Start a peer PDS hosting `records` for `peer_did` and spin up its
    /// in-process HTTP server (records + resolveDid on one base URL).
    pub fn for_peer(peer_did: &str, records: Vec<FakePeerRecord>) -> Self {
        Self::from_fake(SharedFakePeerPds::for_peer(peer_did, records))
    }

    /// Start a peer PDS preconfigured with the tampered-signature posture
    /// (KPI-FED-6). Pair with [`fixture_adversarial_peer_tampered_signature`].
    pub fn with_tampered_signature(peer_did: &str, honest: Vec<FakePeerRecord>) -> Self {
        Self::from_fake(SharedFakePeerPds::with_tampered_signature(peer_did, honest))
    }

    /// Start a peer PDS preconfigured with the CID-mismatch posture.
    /// Pair with [`fixture_adversarial_peer_cid_mismatch`].
    pub fn with_cid_mismatch(peer_did: &str, honest: Vec<FakePeerRecord>) -> Self {
        Self::from_fake(SharedFakePeerPds::with_cid_mismatch(peer_did, honest))
    }

    /// Start a peer PDS preconfigured with the self-attribution posture
    /// (WD-40). Pair with [`fixture_adversarial_peer_self_attribution`].
    pub fn with_self_attribution(
        peer_did: &str,
        victim_did: &str,
        honest: Vec<FakePeerRecord>,
    ) -> Self {
        Self::from_fake(SharedFakePeerPds::with_self_attribution(
            peer_did, victim_did, honest,
        ))
    }

    /// Start a peer PDS preconfigured with the cross-attribution posture
    /// (WD-41). Pair with [`fixture_adversarial_peer_cross_attribution`].
    pub fn with_cross_attribution(
        peer_did: &str,
        claimed_author_did: &str,
        honest: Vec<FakePeerRecord>,
    ) -> Self {
        Self::from_fake(SharedFakePeerPds::with_cross_attribution(
            peer_did,
            claimed_author_did,
            honest,
        ))
    }

    fn from_fake(inner: SharedFakePeerPds) -> Self {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_io()
            .enable_time()
            .thread_name("fake-peer-pds-rt")
            .build()
            .expect("PeerPds: build tokio multi_thread runtime");
        let http_handle = runtime.block_on(inner.serve_http());
        Self {
            inner,
            http_handle,
            runtime: std::mem::ManuallyDrop::new(runtime),
        }
    }

    /// Base URL of the peer's in-process HTTP XRPC server (records +
    /// resolveDid). Thread into the `openlore` subprocess via the per-peer
    /// endpoint env var so the in-binary peer adapter talks to this fake.
    pub fn endpoint_url(&self) -> &str {
        &self.http_handle.base_url
    }

    /// The peer DID this fake hosts records for.
    pub fn peer_did(&self) -> &str {
        self.inner.peer_did()
    }

    /// All records the fake would return on a `listRecords` call (honest +
    /// any one adversarial record). Cross-check the production code stored
    /// only the verified subset.
    pub fn records(&self) -> Vec<FakePeerRecord> {
        self.inner.records()
    }

    /// Engage the "unreachable" failure mode (PP-7): the HTTP server drops
    /// connections without responding.
    pub fn simulate_unreachable(&self) {
        self.inner.simulate_unreachable();
    }

    /// Inverse of [`simulate_unreachable`](Self::simulate_unreachable).
    pub fn restore(&self) {
        self.inner.restore();
    }
}

impl Drop for PeerPds {
    fn drop(&mut self) {
        // Same background-thread shutdown as `FakePds` — moving the runtime
        // off the test thread avoids blocking on a parked accept() during
        // teardown on macOS.
        let rt = unsafe { std::mem::ManuallyDrop::take(&mut self.runtime) };
        let _ = std::thread::Builder::new()
            .name("fake-peer-pds-shutdown".to_string())
            .spawn(move || drop(rt));
    }
}

/// Encode a DID into the filesystem-safe partition segment used under
/// `peer_claims/<encoded_did>/` (Q-DELIVER-2): colons become underscores.
///
/// `did:plc:rachel-test` → `did_plc_rachel-test`. Round-trippable + safe on
/// macOS APFS, Linux ext4, and WSL2 DrvFs (per data-models.md §"On-disk
/// artifact format"). This is the single source of truth the assertion
/// helpers and DELIVER's production adapter must agree on.
pub fn did_to_fs_segment(did: &str) -> String {
    did.replace(':', "_")
}

/// Absolute path to a peer's on-disk claim partition:
/// `{home}/.local/share/openlore/peer_claims/<encoded_did>/`.
pub fn peer_claims_dir_for(env: &TestEnv, peer_did: &str) -> PathBuf {
    env.home
        .join(".local")
        .join("share")
        .join("openlore")
        .join("peer_claims")
        .join(did_to_fs_segment(peer_did))
}

/// Universe-bound: "the `peer_claims` store holds exactly `count` rows
/// attributed to `peer_did`, and EVERY such row carries `peer_did` as its
/// author — never any other DID (anti-merging, I-FED-1)". Port-exposed
/// name: `peer_storage.claims.row_count_by_author[did]`.
///
/// DD-FED-10: materialized for PP-1 (step 04-01). Opens a raw
/// `duckdb::Connection` to `env.duckdb_path()`, asserts
/// `SELECT count(*) FROM peer_claims WHERE author_did = peer_did == count`
/// AND that the TOTAL `peer_claims` row count equals `count` too — so no
/// stored CID leaked under any OTHER author_did (anti-merging, I-FED-1).
/// Test-support is the only place raw SQL is acceptable; production goes
/// through `PeerStoragePort`.
pub fn assert_peer_claims_attributed_to(env: &TestEnv, peer_did: &str, count: usize) {
    let db_path = env.duckdb_path();
    let conn = duckdb::Connection::open(&db_path).unwrap_or_else(|err| {
        panic!(
            "open DuckDB at {} for peer_claims attribution assertion: {err}",
            db_path.display()
        )
    });

    let attributed: i64 = conn
        .query_row(
            "SELECT count(*) FROM peer_claims WHERE author_did = ?",
            duckdb::params![peer_did],
            |r| r.get(0),
        )
        .unwrap_or_else(|err| panic!("query peer_claims for {peer_did}: {err}"));
    assert_eq!(
        attributed as usize, count,
        "expected exactly {count} peer_claims rows attributed to {peer_did}; got {attributed}"
    );

    // Anti-merging (I-FED-1): the TOTAL row count must equal the
    // attributed count — no stored CID may appear under any OTHER DID.
    let total: i64 = conn
        .query_row("SELECT count(*) FROM peer_claims", [], |r| r.get(0))
        .unwrap_or_else(|err| panic!("query total peer_claims: {err}"));
    assert_eq!(
        total as usize, count,
        "anti-merging (I-FED-1): expected the TOTAL peer_claims row count to equal \
         {count} (every row attributed to {peer_did}); got {total} total rows — \
         a CID leaked under a DIFFERENT author_did"
    );
}

/// Universe-bound: "the `peer_claims` store holds ZERO rows attributed to
/// `did`". Port-exposed name: `peer_storage.claims.row_count_by_author[did]`.
///
/// DD-FED-10 (WD-41 anti-back-door, PP-6): the cross-attributed third party
/// must have ZERO rows — subscribing to Rachel never silently follows a third
/// party Rachel cross-publishes for. Unlike [`assert_peer_claims_attributed_to`]
/// this asserts ONLY the per-author count (NOT the total), so it composes with
/// the honest rows attributed to the subscribed peer. Test-support is the only
/// place raw SQL is acceptable; production goes through `PeerStoragePort`.
pub fn assert_no_peer_claims_attributed_to(env: &TestEnv, did: &str) {
    let db_path = env.duckdb_path();
    let conn = duckdb::Connection::open(&db_path).unwrap_or_else(|err| {
        panic!(
            "open DuckDB at {} for zero-attribution assertion: {err}",
            db_path.display()
        )
    });
    let attributed: i64 = conn
        .query_row(
            "SELECT count(*) FROM peer_claims WHERE author_did = ?",
            duckdb::params![did],
            |r| r.get(0),
        )
        .unwrap_or_else(|err| panic!("query peer_claims for {did}: {err}"));
    assert_eq!(
        attributed, 0,
        "anti-back-door (WD-41): the third party {did} must have ZERO peer_claims \
         rows — subscribing to a peer never silently follows a cross-attributed \
         third party; got {attributed}"
    );
}

/// Build a verifiable peer record set for the PP-1 happy path.
///
/// The slice-03 peer fixtures (`fixture_other_developer_three_claims`)
/// carry PLACEHOLDER signatures + PLACEHOLDER rkeys — per the
/// `fixtures_peer.rs` docstring, "the real Ed25519 bytes are materialized
/// per-scenario in DELIVER." This helper does that materialization for the
/// honest happy path: it deterministically signs each `(subject, object,
/// confidence)` triple with `peer_seed` and re-keys each record so
/// `rkey == compute_cid(canonical(unsigned))`, mirroring exactly what the
/// production pull pipeline recomputes + verifies.
///
/// Returns `(records, peer_pubkey_hex)`:
///   - `records`: the verifiable wire records to host on `PeerPds::for_peer`.
///   - `peer_pubkey_hex`: the peer's Ed25519 public key as 64-char lowercase
///     hex, wired into the subprocess via [`peer_pubkey_env_var`] so the
///     in-binary resolver surfaces the REAL key for `claim_domain::verify`.
///
/// Test-support is the only place this construction is acceptable; the
/// production populate path is `peer pull` itself.
pub fn build_verifiable_peer_records(
    peer_did: &str,
    peer_seed: [u8; 32],
) -> (Vec<FakePeerRecord>, String) {
    use claim_domain::{canonicalize, compute_cid, sign, SigningKey, VerifyingKey};
    use ed25519_dalek::SigningKey as DalekSigningKey;

    let dalek_sk = DalekSigningKey::from_bytes(&peer_seed);
    let dalek_vk = dalek_sk.verifying_key();
    let signing_key = SigningKey(dalek_sk.to_bytes().to_vec());
    let pubkey_hex = hex_lower(&VerifyingKey(dalek_vk.to_bytes().to_vec()).0);

    // Three distinct (subject shared, object distinct) honest claims —
    // mirrors `fixture_other_developer_three_claims` but with REAL crypto.
    let triples = [
        (
            "github:rust-lang/cargo",
            "org.openlore.philosophy.dependency-pinning",
            0.42,
        ),
        (
            "github:rust-lang/cargo",
            "org.openlore.philosophy.reproducible-builds",
            0.71,
        ),
        (
            "github:rust-lang/cargo",
            "org.openlore.philosophy.workspace-cohesion",
            0.88,
        ),
    ];

    let records = triples
        .iter()
        .map(|(subject, object, confidence)| {
            // Build the unsigned domain claim (Confidence is crate-private,
            // so route through serde — the same trick test-support uses).
            let confidence_wrapper: claim_domain::Confidence =
                serde_json::from_value(serde_json::json!(confidence))
                    .expect("confidence value is well-formed");
            let unsigned = claim_domain::UnsignedClaim {
                subject: (*subject).to_string(),
                predicate: "embodiesPhilosophy".to_string(),
                object: (*object).to_string(),
                evidence: vec!["https://github.com/rust-lang/cargo".to_string()],
                confidence: confidence_wrapper,
                author_did: claim_domain::Did(format!("{peer_did}#org.openlore.application")),
                composed_at: "2026-05-22T09:18:44Z".to_string(),
                references: Vec::new(),
                reason: None,
            };

            let canonical = canonicalize(&unsigned).expect("canonicalize honest claim");
            let cid = compute_cid(&canonical);
            let signature = sign(&cid, &signing_key).expect("sign honest claim");
            let sig_b64 = base64url_no_pad(&signature.signature_bytes);

            // The peer wire shape (lexicon JSON) — what the peer PDS hosts.
            // rkey == the real CID so the pull pipeline's recompute matches.
            let body = serde_json::json!({
                "subject": subject,
                "predicate": "embodiesPhilosophy",
                "object": object,
                "evidence": ["https://github.com/rust-lang/cargo"],
                "confidence": confidence,
                "author": format!("{peer_did}#org.openlore.application"),
                "composedAt": "2026-05-22T09:18:44Z",
                "references": [],
                "signature": {
                    "kid": format!("{peer_did}#org.openlore.application"),
                    "alg": "EdDSA",
                    "sig": sig_b64,
                }
            });
            FakePeerRecord::claim(cid.0, body)
        })
        .collect();

    (records, pubkey_hex)
}

/// Build a verifiable peer record set for a SPECIFIC list of `objects`.
///
/// The multi-peer sibling of [`build_verifiable_peer_records`] (which hardcodes
/// Rachel's three canonical triples). FQ-8's multi-author release gate needs a
/// SECOND distinct peer (Tobias) hosting a DIFFERENT number of records (2), so
/// this helper materializes the same REAL Ed25519 crypto + CID-recompute the
/// pull pipeline verifies, but over a caller-supplied object list. Each object
/// MUST be distinct from the others (so CIDs cannot alias within the peer); a
/// distinct `peer_did` already differentiates CIDs ACROSS peers because
/// `author_did` is part of the canonicalized claim.
///
/// Confidence is derived deterministically per index (`0.30 + i * 0.07`) so the
/// values stay in `[0,1]` and differ per row — keeping the fixture's rows
/// independently identifiable without the caller threading confidences too.
///
/// Returns `(records, peer_pubkey_hex)` exactly like
/// [`build_verifiable_peer_records`]. Test-support is the only place this
/// construction is acceptable; the production populate path is `peer pull`.
pub fn build_verifiable_peer_records_with_objects(
    peer_did: &str,
    peer_seed: [u8; 32],
    objects: &[&str],
) -> (Vec<FakePeerRecord>, String) {
    use claim_domain::{canonicalize, compute_cid, sign, SigningKey, VerifyingKey};
    use ed25519_dalek::SigningKey as DalekSigningKey;

    let dalek_sk = DalekSigningKey::from_bytes(&peer_seed);
    let dalek_vk = dalek_sk.verifying_key();
    let signing_key = SigningKey(dalek_sk.to_bytes().to_vec());
    let pubkey_hex = hex_lower(&VerifyingKey(dalek_vk.to_bytes().to_vec()).0);

    let records = objects
        .iter()
        .enumerate()
        .map(|(i, object)| {
            let confidence = 0.30 + (i as f64) * 0.07;
            let confidence_wrapper: claim_domain::Confidence =
                serde_json::from_value(serde_json::json!(confidence))
                    .expect("confidence value is well-formed");
            let unsigned = claim_domain::UnsignedClaim {
                subject: "github:rust-lang/cargo".to_string(),
                predicate: "embodiesPhilosophy".to_string(),
                object: (*object).to_string(),
                evidence: vec!["https://github.com/rust-lang/cargo".to_string()],
                confidence: confidence_wrapper,
                author_did: claim_domain::Did(format!("{peer_did}#org.openlore.application")),
                composed_at: "2026-05-22T09:18:44Z".to_string(),
                references: Vec::new(),
                reason: None,
            };

            let canonical = canonicalize(&unsigned).expect("canonicalize peer claim");
            let cid = compute_cid(&canonical);
            let signature = sign(&cid, &signing_key).expect("sign peer claim");
            let sig_b64 = base64url_no_pad(&signature.signature_bytes);

            let body = serde_json::json!({
                "subject": "github:rust-lang/cargo",
                "predicate": "embodiesPhilosophy",
                "object": object,
                "evidence": ["https://github.com/rust-lang/cargo"],
                "confidence": confidence,
                "author": format!("{peer_did}#org.openlore.application"),
                "composedAt": "2026-05-22T09:18:44Z",
                "references": [],
                "signature": {
                    "kid": format!("{peer_did}#org.openlore.application"),
                    "alg": "EdDSA",
                    "sig": sig_b64,
                }
            });
            FakePeerRecord::claim(cid.0, body)
        })
        .collect();

    (records, pubkey_hex)
}

/// Build a tampered-signature peer record set for the PP-3 sad path
/// (KPI-FED-6).
///
/// Like [`build_verifiable_peer_records`] this materializes REAL crypto so
/// the honest records pass the pull pipeline's verify + CID round-trip. It
/// returns `honest_count` genuinely-signed records PLUS one record whose
/// `rkey == compute_cid(canonical(body))` (so it PASSES the CID round-trip,
/// WD-24) but whose `signature.sig` last byte is flipped (so
/// `claim_domain::verify` REJECTS it). This is the isolating fixture that
/// drives the SIGNATURE-rejection branch specifically — distinct from the
/// `with_cid_mismatch` posture which trips the earlier CID-round-trip gate.
///
/// Returns `(records, peer_pubkey_hex, tampered_rkey)`:
///   - `records`: `honest_count` honest + 1 tampered = `honest_count + 1`
///     wire records to host on `PeerPds::for_peer`.
///   - `peer_pubkey_hex`: the peer's real Ed25519 pubkey hex for the verify
///     seam (same key signs the honest records; the tampered record's sig is
///     a corrupted signature OVER THE SAME key, so it fails to verify).
///   - `tampered_rkey`: the CID/rkey of the tampered record so the caller can
///     assert it was NEVER stored (DD-FED-10 anti-merging at the reject path).
///
/// Test-support is the only place this construction is acceptable; the
/// production populate path is `peer pull` itself.
pub fn build_tampered_signature_peer_records(
    peer_did: &str,
    peer_seed: [u8; 32],
    honest_count: usize,
) -> (Vec<FakePeerRecord>, String, String) {
    use claim_domain::{canonicalize, compute_cid, sign, SigningKey, VerifyingKey};
    use ed25519_dalek::SigningKey as DalekSigningKey;

    let dalek_sk = DalekSigningKey::from_bytes(&peer_seed);
    let dalek_vk = dalek_sk.verifying_key();
    let signing_key = SigningKey(dalek_sk.to_bytes().to_vec());
    let pubkey_hex = hex_lower(&VerifyingKey(dalek_vk.to_bytes().to_vec()).0);

    // One honest claim builder: a distinct object per index so CIDs cannot
    // alias. Returns the wire record AND its CID (so the tampered record can
    // reuse the construction and keep its rkey CID-consistent).
    let build = |object: &str, confidence: f64, flip_sig: bool| -> (FakePeerRecord, String) {
        let confidence_wrapper: claim_domain::Confidence =
            serde_json::from_value(serde_json::json!(confidence))
                .expect("confidence value is well-formed");
        let unsigned = claim_domain::UnsignedClaim {
            subject: "github:rust-lang/cargo".to_string(),
            predicate: "embodiesPhilosophy".to_string(),
            object: object.to_string(),
            evidence: vec!["https://github.com/rust-lang/cargo".to_string()],
            confidence: confidence_wrapper,
            author_did: claim_domain::Did(format!("{peer_did}#org.openlore.application")),
            composed_at: "2026-05-22T09:18:44Z".to_string(),
            references: Vec::new(),
            reason: None,
        };

        let canonical = canonicalize(&unsigned).expect("canonicalize claim");
        let cid = compute_cid(&canonical);
        let signature = sign(&cid, &signing_key).expect("sign claim");
        let mut sig_bytes = signature.signature_bytes.clone();
        if flip_sig {
            // Flip the LAST signature byte AFTER the nominal sign step — the
            // CID/rkey stays valid, only the Ed25519 signature no longer
            // verifies (the tampered-signature posture, KPI-FED-6).
            if let Some(last) = sig_bytes.last_mut() {
                *last ^= 0x01;
            }
        }
        let sig_b64 = base64url_no_pad(&sig_bytes);

        let body = serde_json::json!({
            "subject": "github:rust-lang/cargo",
            "predicate": "embodiesPhilosophy",
            "object": object,
            "evidence": ["https://github.com/rust-lang/cargo"],
            "confidence": confidence,
            "author": format!("{peer_did}#org.openlore.application"),
            "composedAt": "2026-05-22T09:18:44Z",
            "references": [],
            "signature": {
                "kid": format!("{peer_did}#org.openlore.application"),
                "alg": "EdDSA",
                "sig": sig_b64,
            }
        });
        (FakePeerRecord::claim(cid.0.clone(), body), cid.0)
    };

    let mut records: Vec<FakePeerRecord> = (0..honest_count)
        .map(|i| {
            let (record, _cid) = build(
                &format!("org.openlore.philosophy.honest-claim-{i}"),
                0.50 + (i as f64) * 0.05,
                false,
            );
            record
        })
        .collect();

    // The tampered record: CID-consistent rkey, corrupted signature.
    let (tampered_record, tampered_rkey) =
        build("org.openlore.philosophy.tampered-claim", 0.42, true);
    records.push(tampered_record);

    (records, pubkey_hex, tampered_rkey)
}

/// Build a verifiable cross-attribution peer record set for the PP-6 sad
/// path (WD-41) that exercises the WRITE-TIME `CrossAttribution` guard.
///
/// Like [`build_verifiable_peer_records`] this materializes REAL crypto so
/// EVERY record — honest AND the cross-attributed one — passes the pull
/// pipeline's pure layer-1 pre-check (`evaluate_record`: CID round-trip +
/// signature verify against the SUBSCRIBED peer's key). The cross-attributed
/// record is therefore NOT caught by layer 1; it reaches
/// `PeerStoragePort::write_peer_claim`, which rejects it with
/// `PeerStorageError::CrossAttribution` because its `author` field names
/// `third_party_did` rather than the subscribed `peer_did` (WD-41).
///
/// This is the realistic adversarial vector WD-41 describes: the SUBSCRIBED
/// peer's PDS serves a record signed by the peer's OWN key (so it verifies)
/// but whose `author` field references a DIFFERENT DID. Storing it would be
/// the "follow Rachel → auto-follow whoever Rachel cross-publishes for"
/// back-door the trust model forbids.
///
/// Returns `(records, peer_pubkey_hex, cross_rkey)`:
///   - `records`: three honest peer-attributed claims + one cross-attributed
///     claim = four wire records to host on `PeerPds::for_peer`.
///   - `peer_pubkey_hex`: the subscribed peer's Ed25519 pubkey hex for the
///     verify seam (the SAME key signs every record — the cross-attributed
///     record's signature verifies, isolating the WRITE-TIME guard as the
///     ONLY thing that can reject it).
///   - `cross_rkey`: the CID/rkey of the cross-attributed record so the
///     caller can assert it was NEVER stored (DD-FED-10 anti-merging at the
///     reject path — zero rows under ANY author, including the third party).
///
/// Test-support is the only place this construction is acceptable; the
/// production populate path is `peer pull` itself.
pub fn build_verifiable_cross_attribution_peer_records(
    peer_did: &str,
    third_party_did: &str,
    peer_seed: [u8; 32],
) -> (Vec<FakePeerRecord>, String, String) {
    use claim_domain::{canonicalize, compute_cid, sign, SigningKey, VerifyingKey};
    use ed25519_dalek::SigningKey as DalekSigningKey;

    let dalek_sk = DalekSigningKey::from_bytes(&peer_seed);
    let dalek_vk = dalek_sk.verifying_key();
    let signing_key = SigningKey(dalek_sk.to_bytes().to_vec());
    let pubkey_hex = hex_lower(&VerifyingKey(dalek_vk.to_bytes().to_vec()).0);

    // One verifiable record builder: signs `author`'s body with the
    // SUBSCRIBED peer's key (so it always verifies) and re-keys it so
    // `rkey == compute_cid(canonical(unsigned))` (so it always passes the
    // CID round-trip). The `author` field is what varies — honest records
    // name the peer, the cross-attributed record names the third party.
    let build = |author_did: &str, object: &str, confidence: f64| -> FakePeerRecord {
        let confidence_wrapper: claim_domain::Confidence =
            serde_json::from_value(serde_json::json!(confidence))
                .expect("confidence value is well-formed");
        let unsigned = claim_domain::UnsignedClaim {
            subject: "github:rust-lang/cargo".to_string(),
            predicate: "embodiesPhilosophy".to_string(),
            object: object.to_string(),
            evidence: vec!["https://github.com/rust-lang/cargo".to_string()],
            confidence: confidence_wrapper,
            author_did: claim_domain::Did(format!("{author_did}#org.openlore.application")),
            composed_at: "2026-05-22T09:18:44Z".to_string(),
            references: Vec::new(),
            reason: None,
        };

        let canonical = canonicalize(&unsigned).expect("canonicalize claim");
        let cid = compute_cid(&canonical);
        // Always signed by the SUBSCRIBED peer's key — even the
        // cross-attributed record. This is the WD-41 vector: a peer-signed
        // record whose `author` names someone else. The signature verifies;
        // only the write-time author-vs-peer guard catches it.
        let signature = sign(&cid, &signing_key).expect("sign claim");
        let sig_b64 = base64url_no_pad(&signature.signature_bytes);

        let body = serde_json::json!({
            "subject": "github:rust-lang/cargo",
            "predicate": "embodiesPhilosophy",
            "object": object,
            "evidence": ["https://github.com/rust-lang/cargo"],
            "confidence": confidence,
            "author": format!("{author_did}#org.openlore.application"),
            "composedAt": "2026-05-22T09:18:44Z",
            "references": [],
            "signature": {
                "kid": format!("{peer_did}#org.openlore.application"),
                "alg": "EdDSA",
                "sig": sig_b64,
            }
        });
        FakePeerRecord::claim(cid.0, body)
    };

    // Three honest peer-attributed claims (distinct objects so CIDs cannot
    // alias) + one cross-attributed claim authored by the third party.
    let mut records = vec![
        build(peer_did, "org.openlore.philosophy.dependency-pinning", 0.42),
        build(
            peer_did,
            "org.openlore.philosophy.reproducible-builds",
            0.71,
        ),
        build(peer_did, "org.openlore.philosophy.workspace-cohesion", 0.88),
    ];

    let cross_record = build(
        third_party_did,
        "org.openlore.philosophy.cross-attributed-claim",
        0.55,
    );
    let cross_rkey = cross_record.rkey.clone();
    records.push(cross_record);

    (records, pubkey_hex, cross_rkey)
}

/// Universe-bound: "the `peer_claims` store holds NO row for `cid`, under
/// ANY author_did, AND no on-disk `<cid>.json` artifact exists for it".
/// Port-exposed name:
/// `peer_storage.claims.row_count_for_cid[cid] == 0 && filesystem.artifact_for_cid.absent`.
///
/// DD-FED-10 (PP-3 reject path): the rejected record's CID must be absent
/// from `peer_claims` (anti-merging holds even on the reject path — no
/// leak under any author) AND must have no artifact file in any peer
/// partition. Opens a raw `duckdb::Connection` (test-support is the only
/// place raw SQL is acceptable) and walks the on-disk `peer_claims/` tree.
pub fn assert_peer_claim_cid_absent(env: &TestEnv, cid: &str) {
    let db_path = env.duckdb_path();
    let conn = duckdb::Connection::open(&db_path).unwrap_or_else(|err| {
        panic!(
            "open DuckDB at {} for cid-absence assertion: {err}",
            db_path.display()
        )
    });
    let rows: i64 = conn
        .query_row(
            "SELECT count(*) FROM peer_claims WHERE cid = ?",
            duckdb::params![cid],
            |r| r.get(0),
        )
        .unwrap_or_else(|err| panic!("query peer_claims for cid {cid}: {err}"));
    assert_eq!(
        rows, 0,
        "anti-merging at the reject path: the rejected CID {cid} must have \
         ZERO peer_claims rows under ANY author_did; got {rows}"
    );

    // No artifact file for the rejected CID under any peer partition.
    let peer_claims_root = env
        .home
        .join(".local")
        .join("share")
        .join("openlore")
        .join("peer_claims");
    if peer_claims_root.exists() {
        let artifact_name = format!("{cid}.json");
        for partition in std::fs::read_dir(&peer_claims_root)
            .unwrap_or_else(|e| panic!("read peer_claims root {}: {e}", peer_claims_root.display()))
            .filter_map(|e| e.ok())
        {
            let candidate = partition.path().join(&artifact_name);
            assert!(
                !candidate.exists(),
                "the rejected CID {cid} must have NO on-disk artifact; found {}",
                candidate.display()
            );
        }
    }
}

/// The per-peer pubkey env-var NAME for a DID, carrying the peer's Ed25519
/// public key as 64-char lowercase hex. The in-binary peer resolver reads
/// this so `claim_domain::verify` has the REAL key (the `FakePeerPds`
/// resolveDid DID-document only carries a placeholder multibase string).
/// Same encoding rule as [`peer_resolver_env_var`].
///
/// `did:plc:rachel-test` → `OPENLORE_PEER_PUBKEY_HEX_DID_PLC_RACHEL_TEST`.
pub fn peer_pubkey_env_var(did: &str) -> String {
    let encoded: String = did
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_uppercase()
            } else {
                '_'
            }
        })
        .collect();
    format!("OPENLORE_PEER_PUBKEY_HEX_{encoded}")
}

/// Run `openlore <args>` with BOTH the per-peer resolver endpoint AND the
/// per-peer pubkey hex wired into the subprocess. Used by `peer pull`
/// (PP-1): the resolver finds the fake PDS via the endpoint seam, and the
/// pull pipeline verifies each record against `peer_pubkey_hex` via the
/// pubkey seam. Mirrors [`run_openlore_with_peer_resolver`].
pub fn run_openlore_pull(
    env: &TestEnv,
    args: &[&str],
    peer_did: &str,
    peer_endpoint: &str,
    peer_pubkey_hex: &str,
) -> CliOutcome {
    let bin = assert_cmd::cargo::cargo_bin("openlore");
    let output = Command::new(&bin)
        .args(args)
        .env_clear()
        .env("OPENLORE_HOME", &env.home)
        .env("OPENLORE_DID", env.identity.author_did())
        .env("OPENLORE_KEY_SEED_HEX", &env.identity.seed_hex)
        .env("OPENLORE_PDS_ENDPOINT", env.pds.endpoint_url())
        .env(peer_resolver_env_var(peer_did), peer_endpoint)
        .env(peer_pubkey_env_var(peer_did), peer_pubkey_hex)
        .env("PATH", std::env::var("PATH").unwrap_or_default())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .unwrap_or_else(|e| panic!("spawn openlore at {bin:?}: {e}"));

    CliOutcome {
        status: output.status.code().unwrap_or(-1),
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
    }
}

/// One peer's resolver + pubkey seam wiring for a multi-peer pull.
///
/// PP-7 fault isolation needs MORE than one subscribed peer in a single
/// `peer pull` invocation, so the per-peer env-var seams ([`peer_resolver_env_var`]
/// + [`peer_pubkey_env_var`]) must be threaded for EACH peer at once.
/// [`run_openlore_pull`] only wires a single peer; this struct is the
/// per-peer tuple [`run_openlore_pull_multi`] consumes.
pub struct PeerSeam<'a> {
    /// The peer DID (e.g. `did:plc:rachel-test`).
    pub peer_did: &'a str,
    /// The peer's in-process `PeerPds` HTTP base URL.
    pub peer_endpoint: &'a str,
    /// The peer's Ed25519 public key as 64-char lowercase hex (the verify
    /// seam). For an unreachable peer this is still wired (resolution +
    /// listRecords drop the connection before the key is ever used).
    pub peer_pubkey_hex: &'a str,
}

/// Run `openlore <args>` with the resolver + pubkey seams wired for EVERY
/// supplied peer at once. The multi-peer sibling of [`run_openlore_pull`]:
/// PP-7 subscribes to ≥2 peers and pulls them in ONE invocation so the
/// per-peer fault-isolation loop (WD-37, sequential per ADR-016) is
/// exercised end-to-end. Each `PeerSeam` contributes its
/// `OPENLORE_PEER_PDS_ENDPOINT_<did>` + `OPENLORE_PEER_PUBKEY_HEX_<did>`
/// env vars; an unreachable peer simply has its `PeerPds` toggled to
/// `simulate_unreachable()` by the caller BEFORE this runs, so its
/// resolveDid / listRecords HTTP calls drop the connection and the
/// in-binary pull records the peer as a skip.
pub fn run_openlore_pull_multi(env: &TestEnv, args: &[&str], peers: &[PeerSeam<'_>]) -> CliOutcome {
    let bin = assert_cmd::cargo::cargo_bin("openlore");
    let mut cmd = Command::new(&bin);
    cmd.args(args)
        .env_clear()
        .env("OPENLORE_HOME", &env.home)
        .env("OPENLORE_DID", env.identity.author_did())
        .env("OPENLORE_KEY_SEED_HEX", &env.identity.seed_hex)
        .env("OPENLORE_PDS_ENDPOINT", env.pds.endpoint_url())
        .env("PATH", std::env::var("PATH").unwrap_or_default());

    for peer in peers {
        cmd.env(peer_resolver_env_var(peer.peer_did), peer.peer_endpoint);
        cmd.env(peer_pubkey_env_var(peer.peer_did), peer.peer_pubkey_hex);
    }

    let output = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .unwrap_or_else(|e| panic!("spawn openlore at {bin:?}: {e}"));

    CliOutcome {
        status: output.status.code().unwrap_or(-1),
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
    }
}

/// base64url-no-pad encode raw bytes (the lexicon `signature.sig` wire
/// encoding per ADR-006). Hand-rolled to avoid pulling a base64 crate into
/// the acceptance-support dev-deps; the production decoder in
/// `adapter-atproto-pds::peer_read` must agree byte-for-byte.
pub(crate) fn base64url_no_pad(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = chunk.get(1).copied().unwrap_or(0) as u32;
        let b2 = chunk.get(2).copied().unwrap_or(0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(ALPHABET[((n >> 18) & 0x3f) as usize] as char);
        out.push(ALPHABET[((n >> 12) & 0x3f) as usize] as char);
        if chunk.len() > 1 {
            out.push(ALPHABET[((n >> 6) & 0x3f) as usize] as char);
        }
        if chunk.len() > 2 {
            out.push(ALPHABET[(n & 0x3f) as usize] as char);
        }
    }
    out
}

/// Lowercase-hex encode raw bytes (the peer-pubkey env-seam wire shape).
pub fn hex_lower(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

/// Universe-bound: "the `graph query --federated` stdout contains NO merged
/// / consensus / aggregate row — every output row is attributed to exactly
/// one author DID (KPI-FED-2 zero-merge release gate)". Port-exposed name:
/// `cli.graph_query.merged_row_count == 0`.
///
/// The banned-substring half is cheap + final NOW (no production dependency)
/// so the federated_query scaffolds can call it directly. The
/// distinct-(author,cid)-tuple half (counting rows, matching against the
/// expected per-author sum) materializes per scenario in DELIVER's FQ-2 /
/// FQ-8 once the renderer exists.
pub fn assert_no_merged_rows_in_federated_output(outcome: &CliOutcome) {
    // The ADR-013 no-merge FOOTER guarantee legitimately contains the word
    // "merged" ("...No claims are merged."). That sentence is the
    // anti-merging promise itself, not a merged ROW — exclude it before the
    // banned-substring scan so the footer text does not trip its own gate.
    // (Any other occurrence of these substrings would be a real merged-row
    // label, which is what KPI-FED-2 forbids.)
    const NO_MERGE_FOOTER: &str = "No claims are merged.";
    let scanned = outcome.stdout.replace(NO_MERGE_FOOTER, "");
    for banned in &["merged", "consensus", "aggregate"] {
        assert!(
            !scanned.to_lowercase().contains(banned),
            "graph query --federated stdout must contain NO {:?} row \
             (KPI-FED-2 zero-merge gate); \n--- stdout ---\n{}\n--- stderr ---\n{}",
            banned,
            outcome.stdout,
            outcome.stderr
        );
    }
}

/// Seed `count` cached `peer_claims` rows attributed to `peer_did` directly
/// in DuckDB. Used as a PS-5 precondition: the production path that
/// populates `peer_claims` is `peer pull` (Phase 04), so until it lands the
/// soft-remove scenario seeds the cache via raw SQL. Test-support is the
/// only place raw SQL is acceptable (production goes through
/// `PeerStoragePort`). The rows satisfy the migration-v3 CHECK constraints
/// (`author_did <> ''`, `cid <> ''`, `confidence` in [0,1]).
pub fn seed_cached_peer_claims(env: &TestEnv, peer_did: &str, count: usize) {
    let db_path = env.duckdb_path();
    let conn = duckdb::Connection::open(&db_path).unwrap_or_else(|err| {
        panic!(
            "open DuckDB at {} to seed peer_claims: {err}",
            db_path.display()
        )
    });
    for i in 0..count {
        let cid = format!("bafyseed{peer_did}{i}").replace(':', "_");
        conn.execute(
            "INSERT INTO peer_claims \
                (cid, author_did, subject, predicate, object, confidence, \
                 composed_at, fetched_at, fetched_from_pds, signed_record_path) \
             VALUES (?, ?, ?, ?, ?, ?, now(), now(), ?, ?)",
            duckdb::params![
                cid,
                peer_did,
                format!("subject-{i}"),
                "endorses",
                format!("object-{i}"),
                0.8_f64,
                "https://peer.example/pds",
                format!("peer_claims/{}/{cid}.json", did_to_fs_segment(peer_did)),
            ],
        )
        .unwrap_or_else(|err| panic!("seed peer_claims row {i} for {peer_did}: {err}"));
    }
}

/// Universe-bound: "the `peer_subscriptions` row for `peer_did` is
/// soft-removed — `removed_at IS NOT NULL`". Port-exposed name:
/// `peer_storage.subscriptions.removed_at_set[did]`. The defining
/// observable of soft-remove (WD-25). Sibling of
/// `assert_one_active_subscription_for`.
pub fn assert_subscription_soft_removed_for(env: &TestEnv, peer_did: &str) {
    let db_path = env.duckdb_path();
    let conn = duckdb::Connection::open(&db_path).unwrap_or_else(|err| {
        panic!(
            "open DuckDB at {} for soft-remove assertion: {err}",
            db_path.display()
        )
    });

    let (total, removed): (i64, i64) = conn
        .query_row(
            "SELECT \
                count(*), \
                count(*) FILTER (WHERE removed_at IS NOT NULL) \
             FROM peer_subscriptions WHERE peer_did = ?",
            duckdb::params![peer_did],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap_or_else(|err| panic!("query peer_subscriptions for {peer_did}: {err}"));

    assert_eq!(
        total, 1,
        "expected the subscription row for {peer_did} to still EXIST after \
         soft-remove (soft-remove does NOT delete the row); got {total} rows"
    );
    assert_eq!(
        removed, 1,
        "expected the subscription row for {peer_did} to be soft-removed \
         (removed_at IS NOT NULL) after `peer remove`; got {removed} \
         soft-removed rows"
    );
}

/// Universe-bound: "the `peer_claims` store holds exactly `count` rows
/// attributed to `peer_did`". Port-exposed name:
/// `peer_storage.claims.row_count[did]`. PS-5 uses it to assert soft-remove
/// RETAINS every cached peer claim (count unchanged). Test-support is the
/// only place raw SQL is acceptable; production goes through
/// `PeerStoragePort`.
pub fn assert_peer_claims_row_count_for(env: &TestEnv, peer_did: &str, count: usize) {
    let db_path = env.duckdb_path();
    let conn = duckdb::Connection::open(&db_path).unwrap_or_else(|err| {
        panic!(
            "open DuckDB at {} for peer_claims count assertion: {err}",
            db_path.display()
        )
    });

    let total: i64 = conn
        .query_row(
            "SELECT count(*) FROM peer_claims WHERE author_did = ?",
            duckdb::params![peer_did],
            |r| r.get(0),
        )
        .unwrap_or_else(|err| panic!("query peer_claims for {peer_did}: {err}"));

    assert_eq!(
        total as usize, count,
        "expected exactly {count} peer_claims rows for {peer_did}; got {total} \
         (soft-remove must RETAIN cached peer claims — WD-25)"
    );
}

/// Universe-bound: "the on-disk partition `peer_claims/<encoded_did>/` does
/// NOT exist (hard-purge removed it)". Port-exposed name:
/// `storage.peer_claims_fs.dir_exists_for[did] == false`.
///
/// Implemented in full NOW: directory absence is observable without any
/// unimplemented production code (the purge scenario writes the directory
/// via the real adapter, then this helper asserts its removal). Uses the
/// DID→fs encoding (`did_to_fs_segment`) as the single source of truth.
pub fn assert_peer_claims_dir_removed_for(env: &TestEnv, peer_did: &str) {
    let dir = peer_claims_dir_for(env, peer_did);
    assert!(
        !dir.exists(),
        "expected peer_claims partition for {peer_did} to be removed after \
         hard-purge, but it still exists at {} (KPI-FED-4 zero purge residue)",
        dir.display()
    );
}

/// Universe-bound: "the one-time orientation/framing block (named by
/// `marker`) appears EXACTLY ONCE across the two supplied invocation
/// outputs — present in `first`, absent in `second`". Port-exposed name:
/// `cli.orientation.emitted_count[marker] == 1`.
///
/// Covers the WD-39 (first federated query), WD-43 (first counter-claim),
/// and the once-per-user orientation gates. The body is final NOW: it scans
/// observable stdout for `marker` across the two outcomes — no dependency on
/// unimplemented production code beyond the orientation text itself, which
/// each scenario passes in as `marker`.
pub fn assert_orientation_emitted_exactly_once(
    first: &CliOutcome,
    second: &CliOutcome,
    marker: &str,
) {
    assert!(
        first.stdout.contains(marker),
        "expected the one-time orientation marker {marker:?} on the FIRST \
         invocation; \n--- first stdout ---\n{}\n--- first stderr ---\n{}",
        first.stdout,
        first.stderr
    );
    assert!(
        !second.stdout.contains(marker),
        "expected the one-time orientation marker {marker:?} to be ABSENT on \
         the SECOND invocation (once-per-user gate; WD-39 / WD-43); \
         \n--- second stdout ---\n{}\n--- second stderr ---\n{}",
        second.stdout,
        second.stderr
    );
}
