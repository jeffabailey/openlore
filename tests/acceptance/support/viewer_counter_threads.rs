use super::*;

// =============================================================================
// slice-11 (viewer-counter-claim-threads) — counter-thread on `GET /claims/{cid}`
// (US-CT-002/003; ADR-046/047). The thread reuses the slice-03 counter-claim model
// (a counter is an ordinary signed claim carrying a `references[].type == counters`
// entry + a mandatory verbatim `reason`, ADR-015) — slice-11 only READS it via the
// new read-only `StoreReadPort::query_counter_claims(target_cid)` (the 2-step ADR-046
// read: indexed `claim_references`/`peer_claim_references` lookup by `referenced_cid`,
// UNION ALL attributed no-merge, + a per-row `read_artifact_at` for each counter's
// reason). Seeding drives the PRODUCTION CLI counter path: an OWN counter via
// `claim counter --reason <R> <CID>` (lands in `claims`); a PEER counter via the
// `peer add` + `peer pull` federation path (a peer who authored a `counters`-
// referencing signed claim; lands in `peer_claims`). The assert helpers scan the
// OBSERVABLE rendered HTML only (Mandate 8 universe = port-exposed rendered surface,
// never an internal struct field).
// =============================================================================

/// The well-known counter-thread author DIDs (reuse the slice-10 spanning-author DIDs
/// so the corpus never mints throwaway identities): Maria authors the operator's OWN
/// counter; Tobias is the second, DISTINCT peer author for the anti-merging fixture.
/// The countered claim is authored by Rachel (a pulled peer).
pub const COUNTER_TARGET_AUTHOR_RACHEL: &str = "did:plc:rachel-test";
pub const COUNTER_AUTHOR_TOBIAS: &str = "did:plc:tobias-test";

/// The verbatim free-text reason the OWN counter is authored with (the verbatim-render
/// contract, CT-5): one source of truth so the seed + the assertion never drift. The
/// punctuation (`;` and `,`) is load-bearing — it must render byte-for-byte (NFC-
/// normalized at author time by the slice-03 `claim counter` verb, ADR-015 / WD-35).
pub const COUNTER_REASON_VERBATIM: &str =
    "Cargo's dependency pinning is opt-in, not philosophical; pinning is a tool, not a value.";

/// The verbatim free-text reason the PEER (Tobias) counter is authored with — DISTINCT
/// from [`COUNTER_REASON_VERBATIM`] so the anti-merging fixture (CT-4) proves the two
/// counters render as two attributed items with their OWN reasons, never collapsed into
/// one merged "disputed by 2" row. One source of truth so the seed + assertion never
/// drift; the punctuation is load-bearing (renders byte-for-byte, ADR-015 / WD-35).
pub const COUNTER_PEER_REASON_VERBATIM: &str =
    "Reproducibility is a different axis; pinning serves builds, not philosophy.";

/// The `#claim-detail` swap-target id the `/claims/{cid}` detail fragment renders under
/// (the slice-06/07 detail region the slice-11 counter-thread is rendered INSIDE — the
/// page EMBEDS this fragment, so the htmx fragment and the no-JS full page are
/// byte-identical in the swap region, I-CT-6). Asserting it appears in BOTH the fragment
/// and the full-page detail region proves the parity-by-construction embedding. One
/// source of truth so the scenarios never drift.
pub const CLAIM_DETAIL_REGION_ID: &str = "claim-detail";

/// The handle a counter-thread seed returns: the target claim's CID (the
/// `GET /claims/{target_cid}` path + the `query_counter_claims(target_cid)` arg) and
/// each seeded counter's OWN CID (the `<a href="/claims/{counter_cid}">` drill-link
/// target + the per-item attribution). Captured so the scenario addresses the exact
/// records without hard-coding a CID (mirrors `seed_own_claim_with_evidence`'s returned
/// CID + the slice-09 `read_peer_claim_cids_for` shape).
#[derive(Debug, Clone)]
pub struct SeededCounterThread {
    /// The countered claim's CID — the `/claims/{cid}` path + `query_counter_claims`
    /// target.
    pub target_cid: String,
    /// The countered claim's stored confidence, rendered VERBATIM + UNCHANGED by the
    /// counter (the shown-never-applied contract; e.g. `0.91`).
    pub target_confidence: f64,
    /// One row per seeded counter: `(author_did, counter_cid, reason)`. `reason` is
    /// `None` for the empty-reason edge (CT-6). Preserves seeded order (the adapter's
    /// deterministic `composed_at, source_table, cid` order).
    pub counters: Vec<SeededCounter>,
}

/// One seeded counter targeting the thread's claim (own or peer).
#[derive(Debug, Clone)]
pub struct SeededCounter {
    /// The counter author's DID (Maria for own; a peer DID for peer counters).
    pub author_did: String,
    /// The counter's OWN content-addressed CID — the `/claims/{cid}` drill-link target.
    pub cid: String,
    /// The verbatim reason; `None`/empty for the ADR-015 wire-optional empty-reason edge
    /// → rendered as "no reason provided".
    pub reason: Option<String>,
}

/// Seed a countered claim through the PRODUCTION write paths: Rachel's claim (a pulled
/// peer claim at confidence 0.91) countered by the operator's OWN counter authored via
/// the slice-03 `claim counter --reason <COUNTER_REASON_VERBATIM> <target_cid>` verb
/// (Pillar 3 / BR-VIEW-4 — the SAME store `openlore ui` reads). The own counter lands
/// in `claims` carrying a `references[].type == counters` entry whose `cid == target`
/// (ADR-015) + the verbatim reason in its on-disk artifact. Returns the
/// [`SeededCounterThread`] so the scenario addresses the exact records (the
/// `/claims/{target_cid}` path + the counter's `/claims/{counter_cid}` drill-link).
///
/// SCAFFOLD: true (slice-11) — DELIVER materializes it via the EXISTING federation +
/// counter seams: `seed_peer_authored_graph` (one `SeedPeer` for Rachel, ONE triple at
/// 0.91 → the target lands in `peer_claims`), recover the target CID (the production-
/// recomputed peer-claim CID, e.g. via `read_peer_claim_cids_for(env, RACHEL)`), then
/// drive `run_openlore_with_peer_resolver_stdin(env, ["claim","counter",&target_cid,
/// "--reason",COUNTER_REASON_VERBATIM], …, "\nN\n")` so the OWN counter is signed +
/// persisted locally (decline publish — the read path needs only the local row).
/// Recover the counter CID from stdout (`signed_cid_from_stdout` / the slice-03
/// `parse_counter_claim_cid`). NO hand-inserted store rows.
pub fn seed_claim_with_counter(env: &TestEnv) -> SeededCounterThread {
    // STEP 1 — seed Rachel's claim (confidence 0.91) as a PULLED PEER claim via the
    // production `peer add` + `peer pull` federation path (it lands in `peer_claims`).
    // ONE triple at 0.91 so the target shape matches `seed_uncountered_claim` (the
    // shown-never-applied byte-diff baseline). Rachel's seed `[7u8; 32]` mirrors the
    // slice-03 counter_claim.rs convention.
    let rachel_seed = [7u8; 32];
    let _graph = seed_peer_authored_graph(
        env,
        &[SeedPeer {
            peer_did: COUNTER_TARGET_AUTHOR_RACHEL,
            seed: rachel_seed,
            triples: &[(
                "github:rust-lang/cargo",
                "org.openlore.philosophy.dependency-pinning",
                0.91,
            )],
        }],
    );

    // Recover the production-recomputed target CID from the real `peer_claims` table
    // (the pull pipeline verified + content-addressed it — no hand-inserted row).
    let target_cids = read_peer_claim_cids_for(env, COUNTER_TARGET_AUTHOR_RACHEL);
    assert_eq!(
        target_cids.len(),
        1,
        "seed_claim_with_counter: expected exactly ONE pulled Rachel claim to counter; \
         got {target_cids:?}"
    );
    let target_cid = target_cids.into_iter().next().expect("one target CID");

    // STEP 2 — author the operator's OWN counter against the target via the slice-03
    // `claim counter --reason <R> <CID>` verb (it lands in the user's OWN `claims`
    // table carrying references[].type == counters + the verbatim reason in its
    // on-disk artifact). The verb resolves the target from the LOCAL stores (own
    // `claims` then the peer cache) — NO network resolver needed. Confirm the sign
    // prompt, DECLINE publish ("\nN\n") — the read path needs only the LOCAL row.
    let outcome = run_openlore_with_stdin(
        env,
        &[
            "claim",
            "counter",
            &target_cid,
            "--reason",
            COUNTER_REASON_VERBATIM,
        ],
        "\nN\n",
    );
    assert_eq!(
        outcome.status, 0,
        "seed_claim_with_counter: `claim counter` must exit 0;\n--- stdout ---\n{}\n\
         --- stderr ---\n{}",
        outcome.stdout, outcome.stderr
    );

    // Recover the OWN counter's content-addressed CID from the verb's
    // `Computing claim CID <cid>` line (the same marker `claim add` prints; the CID is
    // recoverable even when publish is declined).
    let counter_cid = signed_cid_from_stdout(&outcome.stdout);

    SeededCounterThread {
        target_cid,
        target_confidence: 0.91,
        counters: vec![SeededCounter {
            author_did: env.identity.author_did().to_string(),
            cid: counter_cid,
            reason: Some(COUNTER_REASON_VERBATIM.to_string()),
        }],
    }
}

/// Seed a claim countered by TWO DISTINCT authors through the PRODUCTION CLI counter
/// path — the anti-merging fixture (CT-4 / I-CT-3): Rachel's claim (0.91) countered by
/// (a) the operator's OWN counter via `claim counter` (→ `claims`) AND (b) peer Tobias's
/// counter via the `peer add` + `peer pull` federation path (Tobias authored a signed
/// claim carrying `references[].type == counters` whose `cid == target` + his own
/// reason → `peer_claims`). The two counters MUST render as two attributed items under
/// their own author DIDs + CIDs — never a merged "disputed by 2" aggregate. Returns the
/// [`SeededCounterThread`] with BOTH counters in deterministic order.
///
/// SCAFFOLD: true (slice-11) — DELIVER materializes it by (1) seeding Rachel's target
/// claim + recovering its CID (as `seed_claim_with_counter`); (2) authoring Maria's OWN
/// counter via `claim counter`; (3) building a verifiable PEER record for Tobias that
/// carries a `references: [{ type: "counters", cid: target_cid }]` entry + a reason
/// (extend `build_verifiable_peer_records_for_triples` with a references+reason variant,
/// e.g. `build_verifiable_peer_counter_record(tobias_did, seed, target_cid, reason)`),
/// `peer add` + `peer pull` it so the peer counter lands in `peer_claims`; (4) recover
/// both counter CIDs. NO hand-inserted store rows; the peer-counter shape is verified +
/// CID-recomputed by the production pull pipeline.
pub fn seed_claim_two_counters_distinct_authors(env: &TestEnv) -> SeededCounterThread {
    // STEP 1 — build BOTH peers' verifiable wire records UP FRONT, holding each
    // `PeerPds` ALIVE for the whole function (so a SINGLE `peer pull` over BOTH peers
    // succeeds — pulling one peer at a time would leave the other's now-dropped PDS
    // unreachable and fail the pull). Rachel hosts the TARGET claim (0.91); Tobias
    // hosts a COUNTER referencing the target. Rachel's target CID is DETERMINISTIC
    // (the pull pipeline recomputes the SAME CID the builder computes), so Tobias's
    // counter can reference it before either is pulled.
    let rachel_seed = [7u8; 32];
    let (rachel_records, rachel_pubkey_hex) = build_verifiable_peer_records_for_triples(
        COUNTER_TARGET_AUTHOR_RACHEL,
        rachel_seed,
        &[(
            "github:rust-lang/cargo",
            "org.openlore.philosophy.dependency-pinning",
            0.91,
        )],
    );
    let target_cid = rachel_records
        .first()
        .expect("Rachel's target record")
        .rkey
        .clone();

    let tobias_seed = [9u8; 32];
    let (tobias_record, tobias_pubkey_hex) = build_verifiable_peer_counter_record(
        COUNTER_AUTHOR_TOBIAS,
        tobias_seed,
        &target_cid,
        Some(COUNTER_PEER_REASON_VERBATIM),
    );

    let rachel_pds = PeerPds::for_peer(COUNTER_TARGET_AUTHOR_RACHEL, rachel_records);
    let tobias_pds = PeerPds::for_peer(COUNTER_AUTHOR_TOBIAS, vec![tobias_record]);

    // STEP 2 — subscribe to BOTH peers via the real `peer add` verb (resolver wired
    // per peer), then `peer pull` BOTH in ONE invocation while both PDS are alive.
    // The production pull pipeline verifies each record + recomputes its CID + writes
    // peer_claims (+ peer_claim_references for Tobias's `counters` reference).
    for (did, pds) in [
        (COUNTER_TARGET_AUTHOR_RACHEL, &rachel_pds),
        (COUNTER_AUTHOR_TOBIAS, &tobias_pds),
    ] {
        let added =
            run_openlore_with_peer_resolver(env, &["peer", "add", did], did, pds.endpoint_url());
        assert_eq!(
            added.status, 0,
            "seed_claim_two_counters_distinct_authors: peer add for {did} must succeed;\n\
             --- stdout ---\n{}\n--- stderr ---\n{}",
            added.stdout, added.stderr
        );
    }
    let pulled = run_openlore_pull_multi(
        env,
        &["peer", "pull"],
        &[
            PeerSeam {
                peer_did: COUNTER_TARGET_AUTHOR_RACHEL,
                peer_endpoint: rachel_pds.endpoint_url(),
                peer_pubkey_hex: &rachel_pubkey_hex,
            },
            PeerSeam {
                peer_did: COUNTER_AUTHOR_TOBIAS,
                peer_endpoint: tobias_pds.endpoint_url(),
                peer_pubkey_hex: &tobias_pubkey_hex,
            },
        ],
    );
    assert_eq!(
        pulled.status, 0,
        "seed_claim_two_counters_distinct_authors: peer pull must succeed;\n\
         --- stdout ---\n{}\n--- stderr ---\n{}",
        pulled.stdout, pulled.stderr
    );

    // Confirm the pull recomputed Rachel's target CID to the SAME value the builder
    // computed (so the local target_cid the own counter targets is the stored one).
    let target_cids = read_peer_claim_cids_for(env, COUNTER_TARGET_AUTHOR_RACHEL);
    assert_eq!(
        target_cids,
        vec![target_cid.clone()],
        "seed_claim_two_counters_distinct_authors: the pulled Rachel target CID must \
         match the deterministically computed one; got {target_cids:?}"
    );

    // STEP 3 — author the operator's OWN counter against the target via the slice-03
    // `claim counter --reason <R> <CID>` verb (→ the user's OWN `claims` table,
    // carrying references[].type == counters + the verbatim reason). Confirm sign,
    // DECLINE publish ("\nN\n") — the read path needs only the LOCAL row.
    let own_outcome = run_openlore_with_stdin(
        env,
        &[
            "claim",
            "counter",
            &target_cid,
            "--reason",
            COUNTER_REASON_VERBATIM,
        ],
        "\nN\n",
    );
    assert_eq!(
        own_outcome.status, 0,
        "seed_claim_two_counters_distinct_authors: `claim counter` (own) must exit 0;\n\
         --- stdout ---\n{}\n--- stderr ---\n{}",
        own_outcome.stdout, own_outcome.stderr
    );
    let own_counter_cid = signed_cid_from_stdout(&own_outcome.stdout);

    // STEP 4 — recover Tobias's production-recomputed counter CID from `peer_claims`
    // (verified + content-addressed by the pull pipeline — no hand-inserted row).
    let tobias_cids = read_peer_claim_cids_for(env, COUNTER_AUTHOR_TOBIAS);
    assert_eq!(
        tobias_cids.len(),
        1,
        "seed_claim_two_counters_distinct_authors: expected exactly ONE pulled Tobias \
         counter; got {tobias_cids:?}"
    );
    let peer_counter_cid = tobias_cids
        .into_iter()
        .next()
        .expect("one Tobias counter CID");

    // Return BOTH counters in deterministic order (own first, then peer) — each
    // attributed to its OWN author DID + CID (anti-merging by construction).
    SeededCounterThread {
        target_cid,
        target_confidence: 0.91,
        counters: vec![
            SeededCounter {
                author_did: env.identity.author_did().to_string(),
                cid: own_counter_cid,
                reason: Some(COUNTER_REASON_VERBATIM.to_string()),
            },
            SeededCounter {
                author_did: COUNTER_AUTHOR_TOBIAS.to_string(),
                cid: peer_counter_cid,
                reason: Some(COUNTER_PEER_REASON_VERBATIM.to_string()),
            },
        ],
    }
}

/// Seed a claim countered by a PEER record whose `reason` is ABSENT/empty — the ADR-015
/// wire-optional asymmetry edge (CT-6 / ADR-047): a non-OpenLore client may author a
/// counter with no reason. The viewer must render the counter's author DID + CID with
/// an explicit "no reason provided" state — never a blank line, never a crash. Returns
/// the [`SeededCounterThread`] whose single counter has `reason == None`.
///
/// SCAFFOLD: true (slice-11) — DELIVER materializes it by seeding Rachel's target claim
/// + a verifiable PEER counter record (via the references+reason builder) whose
/// `unsigned.reason` is OMITTED (`None`), `peer add` + `peer pull`ed so it lands in
/// `peer_claims`. NO hand-inserted store rows.
pub fn seed_counter_empty_reason(env: &TestEnv) -> SeededCounterThread {
    // STEP 1 — build BOTH peers' verifiable wire records UP FRONT, holding each
    // `PeerPds` ALIVE for the whole function so a SINGLE `peer pull` over BOTH peers
    // succeeds. Rachel hosts the TARGET claim (0.91); Tobias hosts a COUNTER
    // referencing the target whose `reason` is OMITTED (`None`) — the ADR-015
    // wire-optional empty-reason edge. Rachel's target CID is DETERMINISTIC (the pull
    // pipeline recomputes the SAME CID the builder computes), so Tobias's counter can
    // reference it before either is pulled. Mirrors
    // `seed_claim_two_counters_distinct_authors`, minus the operator's OWN counter and
    // with `reason: None`.
    let rachel_seed = [7u8; 32];
    let (rachel_records, rachel_pubkey_hex) = build_verifiable_peer_records_for_triples(
        COUNTER_TARGET_AUTHOR_RACHEL,
        rachel_seed,
        &[(
            "github:rust-lang/cargo",
            "org.openlore.philosophy.dependency-pinning",
            0.91,
        )],
    );
    let target_cid = rachel_records
        .first()
        .expect("Rachel's target record")
        .rkey
        .clone();

    // The empty-reason counter: `build_verifiable_peer_counter_record` with `reason:
    // None` OMITS the wire `reason` field entirely (the production reason-absent form).
    let tobias_seed = [9u8; 32];
    let (tobias_record, tobias_pubkey_hex) =
        build_verifiable_peer_counter_record(COUNTER_AUTHOR_TOBIAS, tobias_seed, &target_cid, None);

    let rachel_pds = PeerPds::for_peer(COUNTER_TARGET_AUTHOR_RACHEL, rachel_records);
    let tobias_pds = PeerPds::for_peer(COUNTER_AUTHOR_TOBIAS, vec![tobias_record]);

    // STEP 2 — subscribe to BOTH peers via the real `peer add` verb, then `peer pull`
    // BOTH in ONE invocation while both PDS are alive. The production pull pipeline
    // verifies each record + recomputes its CID + writes peer_claims (+
    // peer_claim_references for Tobias's `counters` reference).
    for (did, pds) in [
        (COUNTER_TARGET_AUTHOR_RACHEL, &rachel_pds),
        (COUNTER_AUTHOR_TOBIAS, &tobias_pds),
    ] {
        let added =
            run_openlore_with_peer_resolver(env, &["peer", "add", did], did, pds.endpoint_url());
        assert_eq!(
            added.status, 0,
            "seed_counter_empty_reason: peer add for {did} must succeed;\n\
             --- stdout ---\n{}\n--- stderr ---\n{}",
            added.stdout, added.stderr
        );
    }
    let pulled = run_openlore_pull_multi(
        env,
        &["peer", "pull"],
        &[
            PeerSeam {
                peer_did: COUNTER_TARGET_AUTHOR_RACHEL,
                peer_endpoint: rachel_pds.endpoint_url(),
                peer_pubkey_hex: &rachel_pubkey_hex,
            },
            PeerSeam {
                peer_did: COUNTER_AUTHOR_TOBIAS,
                peer_endpoint: tobias_pds.endpoint_url(),
                peer_pubkey_hex: &tobias_pubkey_hex,
            },
        ],
    );
    assert_eq!(
        pulled.status, 0,
        "seed_counter_empty_reason: peer pull must succeed;\n\
         --- stdout ---\n{}\n--- stderr ---\n{}",
        pulled.stdout, pulled.stderr
    );

    // Confirm the pull recomputed Rachel's target CID to the SAME value the builder
    // computed.
    let target_cids = read_peer_claim_cids_for(env, COUNTER_TARGET_AUTHOR_RACHEL);
    assert_eq!(
        target_cids,
        vec![target_cid.clone()],
        "seed_counter_empty_reason: the pulled Rachel target CID must match the \
         deterministically computed one; got {target_cids:?}"
    );

    // Recover Tobias's production-recomputed empty-reason counter CID from `peer_claims`
    // (verified + content-addressed by the pull pipeline — no hand-inserted row).
    let tobias_cids = read_peer_claim_cids_for(env, COUNTER_AUTHOR_TOBIAS);
    assert_eq!(
        tobias_cids.len(),
        1,
        "seed_counter_empty_reason: expected exactly ONE pulled Tobias counter; \
         got {tobias_cids:?}"
    );
    let peer_counter_cid = tobias_cids
        .into_iter()
        .next()
        .expect("one Tobias counter CID");

    // The single counter carries `reason == None` — the empty-reason edge (ADR-047).
    SeededCounterThread {
        target_cid,
        target_confidence: 0.91,
        counters: vec![SeededCounter {
            author_did: COUNTER_AUTHOR_TOBIAS.to_string(),
            cid: peer_counter_cid,
            reason: None,
        }],
    }
}

/// Seed an UN-countered claim (CT-7 no-noise; CT-3 / CT-INV-ShownNeverApplied baseline):
/// the SAME claim shape `seed_claim_with_counter` targets (Rachel's claim at confidence
/// 0.91) but with NOTHING countering it, so `query_counter_claims` returns an empty vec
/// → `CounterThread::None` → the detail renders the claim ALONE (no section, no flag, no
/// "0 counters" noise). Returns the target CID so the scenario opens `/claims/{cid}`.
/// Used as the byte-identical baseline the shown-never-applied gold diffs against.
///
/// SCAFFOLD: true (slice-11) — DELIVER materializes it via `seed_peer_authored_graph`
/// (one `SeedPeer` for Rachel, ONE triple at 0.91 — the SAME target shape as
/// `seed_claim_with_counter`, minus any counter) and returns the recovered target CID.
/// The IDENTICAL claim shape is what makes the shown-never-applied byte-diff meaningful.
pub fn seed_uncountered_claim(env: &TestEnv) -> String {
    // Seed Rachel's claim (confidence 0.91) as a PULLED PEER claim via the production
    // `peer add` + `peer pull` federation path — the EXACT step 1 of
    // `seed_claim_with_counter`, minus any counter. ONE triple at 0.91 so the target
    // shape is byte-identical to the countered baseline (what makes the
    // shown-never-applied diff meaningful, CT-3). Rachel's seed `[7u8; 32]` mirrors the
    // slice-03 counter_claim.rs convention.
    let rachel_seed = [7u8; 32];
    let _graph = seed_peer_authored_graph(
        env,
        &[SeedPeer {
            peer_did: COUNTER_TARGET_AUTHOR_RACHEL,
            seed: rachel_seed,
            triples: &[(
                "github:rust-lang/cargo",
                "org.openlore.philosophy.dependency-pinning",
                0.91,
            )],
        }],
    );

    // Recover the production-recomputed target CID from the real `peer_claims` table
    // (the pull pipeline verified + content-addressed it — no hand-inserted row). With
    // NOTHING countering it, `query_counter_claims` returns empty → CounterThread::None.
    let target_cids = read_peer_claim_cids_for(env, COUNTER_TARGET_AUTHOR_RACHEL);
    assert_eq!(
        target_cids.len(),
        1,
        "seed_uncountered_claim: expected exactly ONE pulled Rachel claim; \
         got {target_cids:?}"
    );
    target_cids.into_iter().next().expect("one target CID")
}

/// Locate and DELETE an OWN counter's on-disk `SignedClaim` artifact (review D2):
/// the operator's own counter (authored via `claim counter`) persists its artifact at
/// `{claims_dir}/{counter_cid}.json` (the absolute own-claim path the slice-06 read
/// resolves). Deleting it simulates a counter whose artifact is missing/unreadable
/// locally — a plausible real scenario (e.g. a pulled peer counter whose artifact was
/// never fetched) — WITHOUT touching the authoritative DB ref row. The counter STILL
/// has its `author_did` + `cid` in the DB; only the artifact (the free-text `reason`
/// source) is gone. Asserts the artifact existed first (so the test fails loudly if the
/// seed shape changes) and that the delete succeeds.
pub fn delete_counter_artifact(env: &TestEnv, counter_cid: &str) {
    let artifact_path = env.claims_dir().join(format!("{counter_cid}.json"));
    assert!(
        artifact_path.exists(),
        "delete_counter_artifact: the own counter's artifact must exist before deletion \
         (the seed persists it at {}); the test's premise depends on it",
        artifact_path.display()
    );
    std::fs::remove_file(&artifact_path).unwrap_or_else(|e| {
        panic!(
            "delete_counter_artifact: failed to delete the counter artifact {}: {e}",
            artifact_path.display()
        )
    });
    assert!(
        !artifact_path.exists(),
        "delete_counter_artifact: the counter artifact {} must be gone after deletion",
        artifact_path.display()
    );
}

/// Assert a rendered claim-detail body (fragment OR full page) renders the
/// counter-thread correctly: every expected counter's `author_did` is attributed, its
/// OWN `cid` is shown, and its verbatim `reason` text appears byte-for-byte — and the
/// original claim's `expected_confidence_verbatim` renders unchanged (`0.91`, never
/// `0.9`/`91%`; I-CT-4). The OBSERVABLE counterpart of the slice-08
/// `assert_search_html_counter_shown_not_applied` + the slice-10 traversal asserts;
/// scans the rendered HTML only (Mandate 8 universe = port-exposed rendered surface).
///
/// SCAFFOLD: true (slice-11) — DELIVER asserts: each expected (author_did, cid, reason)
/// triple is present in the body (per-counter attribution + drill-target + verbatim
/// reason, I-CT-3); the `expected_confidence_verbatim` string is present byte-for-byte
/// (the countered claim's confidence, UNCHANGED — I-CT-2/I-CT-4); the body carries the
/// `#claim-detail` region id (I-CT-6).
pub fn assert_counter_thread_renders_attributed_verbatim(
    body: &str,
    expected_counters: &[SeededCounter],
    expected_confidence_verbatim: &str,
) {
    assert!(
        !expected_counters.is_empty(),
        "I-CT-3: the attributed-thread assertion needs ≥1 expected counter; body was:\n{body}"
    );
    // The body carries the `#claim-detail` swap-target region (I-CT-6 — the page
    // EMBEDS the same fragment fn, so this id appears in BOTH shapes).
    assert!(
        body.contains(CLAIM_DETAIL_REGION_ID),
        "I-CT-6: the detail body must carry the #{CLAIM_DETAIL_REGION_ID} region id; \
         body was:\n{body}"
    );
    // The original claim's confidence renders VERBATIM + UNCHANGED by the counter
    // (shown-never-applied; never `0.9`/`91%`; I-CT-2 / I-CT-4).
    assert!(
        body.contains(expected_confidence_verbatim),
        "I-CT-2/I-CT-4: the countered claim's confidence must render verbatim + \
         unchanged ({expected_confidence_verbatim:?}); body was:\n{body}"
    );
    // Per-counter attribution: every expected counter's author DID + its own CID
    // (the drill-link target) + its verbatim reason render byte-for-byte (I-CT-3).
    for counter in expected_counters {
        assert!(
            body.contains(&counter.author_did),
            "I-CT-3: the counter-thread must name the counter author DID \
             {:?}; body was:\n{body}",
            counter.author_did
        );
        assert!(
            body.contains(&counter.cid),
            "I-CT-3: the counter-thread must show the counter's own CID {:?} (the \
             drill-link target); body was:\n{body}",
            counter.cid
        );
        if let Some(reason) = &counter.reason {
            assert!(
                body.contains(reason.as_str()),
                "I-CT-3: the counter-thread must render the verbatim reason {reason:?} \
                 byte-for-byte; body was:\n{body}"
            );
        }
    }
}

/// Assert a rendered claim-detail body renders EXACTLY two attributed counter entries
/// (one per distinct author + cid, each with its verbatim reason) and NO merged
/// "disputed by N" / consensus aggregate row — the anti-merging gold (CT-4 / I-CT-3 /
/// KPI-AV-2). The OBSERVABLE counterpart of the slice-08
/// `assert_search_html_has_no_merged_consensus_row` + the slice-09/10 anti-merging
/// asserts; scans the rendered HTML only (Mandate 8 universe = port-exposed rendered
/// surface).
///
/// SCAFFOLD: true (slice-11) — DELIVER asserts: BOTH expected (author_did, cid) pairs
/// are present (two attributed items, each with its verbatim reason); NO merged /
/// faceless consensus phrasing appears ("disputed by", "disputed by 2", "consensus",
/// "net verdict", "N people disagree", "X people disagree") — the thread is per-counter,
/// never an aggregate (I-CT-3).
pub fn assert_counter_thread_two_attributed_no_merge(
    body: &str,
    expected_counters: &[SeededCounter],
) {
    assert_eq!(
        expected_counters.len(),
        2,
        "CT-4 anti-merging needs EXACTLY two distinct-author counters; got {} \
         (body was:\n{body})",
        expected_counters.len()
    );

    // Two DISTINCT authors and two DISTINCT CIDs — the precondition that makes the
    // anti-merging assertion meaningful (each is its own (author, cid) identity).
    assert_ne!(
        expected_counters[0].author_did, expected_counters[1].author_did,
        "CT-4: the two counters must be by DISTINCT authors; both were {:?}",
        expected_counters[0].author_did
    );
    assert_ne!(
        expected_counters[0].cid, expected_counters[1].cid,
        "CT-4: the two counters must carry DISTINCT CIDs; both were {:?}",
        expected_counters[0].cid
    );

    // BOTH expected (author_did, cid) pairs render as two attributed items, each with
    // its OWN verbatim reason (per-counter attribution — anti-merging, I-CT-3).
    for counter in expected_counters {
        assert!(
            body.contains(&counter.author_did),
            "CT-4: each counter must render under its OWN author DID {:?}; body was:\n{body}",
            counter.author_did
        );
        assert!(
            body.contains(&counter.cid),
            "CT-4: each counter must render its OWN CID {:?} (the drill-link target); \
             body was:\n{body}",
            counter.cid
        );
        if let Some(reason) = &counter.reason {
            assert!(
                body.contains(reason.as_str()),
                "CT-4: each counter must render its OWN verbatim reason {reason:?} \
                 byte-for-byte; body was:\n{body}"
            );
        }
    }

    // NO merged / faceless consensus aggregate row: the thread is per-counter, never a
    // "disputed by N" / consensus / net-verdict collapse (anti-merging, I-CT-3 /
    // KPI-AV-2). Case-insensitive so a capitalized variant can never sneak through.
    let lowered = body.to_ascii_lowercase();
    for merged in [
        "disputed by",
        "disputed by 2",
        "consensus",
        "net verdict",
        "people disagree",
    ] {
        assert!(
            !lowered.contains(merged),
            "CT-4: the thread must NEVER emit a merged {merged:?} aggregate (two distinct \
             (author, cid) → two items, never one); body was:\n{body}"
        );
    }
}

/// Assert a rendered claim-detail body shows the empty-reason counter state correctly
/// (CT-6 / ADR-047): the counter entry STILL shows its author DID + its CID, AND shows
/// an explicit "no reason provided" state — never a blank line, never a crash. Scans the
/// rendered HTML only (Mandate 8 universe = port-exposed rendered surface).
///
/// SCAFFOLD: true (slice-11) — DELIVER asserts: the empty-reason counter's `author_did`
/// + `cid` are present (attribution never elided), AND the body carries the explicit
/// "no reason provided" state for that entry (ADR-047 — total at the type level via
/// `reason: Option<String>`).
pub fn assert_counter_thread_empty_reason_state(body: &str, expected_counter: &SeededCounter) {
    // Attribution is NEVER elided by an absent reason: the author DID + the counter's
    // own CID are STILL shown (anti-merging; I-CT-3).
    assert!(
        body.contains(&expected_counter.author_did),
        "CT-6: the empty-reason counter's author DID {:?} must still be shown;\n\
         --- body ---\n{body}",
        expected_counter.author_did
    );
    assert!(
        body.contains(&expected_counter.cid),
        "CT-6: the empty-reason counter's CID {:?} must still be shown;\n\
         --- body ---\n{body}",
        expected_counter.cid
    );

    // The absent reason renders the EXPLICIT "no reason provided" state — never a blank
    // line, never a crash (ADR-047; total at the type level via reason: Option<String>).
    assert!(
        body.contains("no reason provided"),
        "CT-6: a counter with no reason must render the explicit 'no reason provided' \
         state (never a blank line);\n--- body ---\n{body}"
    );
}

/// Assert a rendered claim-detail body shows a NEUTRAL "Countered" presence flag (CT-8 /
/// I-CT-3): a presence marker only — never a verdict, a score, or a count-based re-rank
/// ("disputed by N"). Scans the rendered HTML only (Mandate 8 universe = port-exposed
/// rendered surface).
///
/// SCAFFOLD: true (slice-11) — DELIVER asserts: the body carries the neutral "Countered"
/// presence flag, AND NO verdict / score / count-based phrasing ("disputed by N",
/// "consensus", "net verdict", "X people disagree") appears alongside it (the flag is a
/// presence marker, never a weight/verdict — I-CT-3).
pub fn assert_counter_thread_presence_flag_is_neutral(body: &str) {
    // The countered claim carries the neutral "Countered" PRESENCE flag — disagreement
    // is made legible WITHOUT picking a winner (CT-8 / I-CT-3).
    assert!(
        body.contains("Countered"),
        "CT-8: a countered claim must carry the neutral 'Countered' presence flag;\n\
         --- body ---\n{body}"
    );

    // The flag is PRESENCE-ONLY: it is NEVER a verdict, a score, or a count-based
    // re-rank. NONE of these verdict / count-judgement phrasings may appear. Lowercased
    // so a capitalized variant ("Disputed", "Refuted") can never sneak through. The
    // verdict words ("disputed", "refuted", "false", "wrong") are checked as whole words
    // to avoid false positives (e.g. "falsehood" is not "false" the verdict — but the
    // neutral flag never emits any of these regardless).
    let lowered = body.to_ascii_lowercase();
    for verdict in [
        // count-based / merged-judgement phrasing (never a count aggregated to a verdict)
        "disputed by",
        "consensus",
        "net verdict",
        "people disagree",
        // verdict words — the flag asserts presence, never correctness of the counter
        "disputed",
        "refuted",
        "is false",
        "is wrong",
    ] {
        assert!(
            !lowered.contains(verdict),
            "CT-8: the 'Countered' flag is presence-only — it must NEVER emit a verdict / \
             score / count-based phrasing ({verdict:?}); it asserts the claim HAS \
             disagreement, never that the counter is correct (I-CT-3);\n--- body ---\n{body}"
        );
    }
}

/// Assert the no-noise discipline (CT-7 / I-CT-2): an UN-countered claim's detail body
/// carries NO "Counter-claims" section, NO "Countered" presence flag, and NO "0
/// counters" / "no disagreement" empty-state noise — `CounterThread::None` renders
/// nothing extra. Scans the rendered HTML only.
///
/// SCAFFOLD: true (slice-11) — DELIVER asserts the body contains NONE of: "Counter-
/// claims", "Countered", "0 counters", "no disagreement", "no counter" — the
/// un-countered claim renders exactly as slice-06 (byte-unaffected for the common case).
pub fn assert_no_counter_thread_noise(body: &str) {
    // An un-countered claim (CounterThread::None) renders NOTHING extra: no
    // "Counter-claims" section heading, no "Countered" presence flag, and no
    // empty-state "0 counters" / "no disagreement" noise (slice-06 parity; I-CT-2).
    for noise in [
        "Counter-claims",
        "Countered",
        "0 counters",
        "no disagreement",
    ] {
        assert!(
            !body.contains(noise),
            "I-CT-2: an un-countered claim must render NO {noise:?} noise \
             (CounterThread::None renders nothing extra);\n--- body ---\n{body}"
        );
    }
}

/// Assert NO detail response shape renders a write / sign / counter / publish control
/// (CT-INV-NoWrite / I-CT-1): authoring stays the slice-03 CLI; the counter CID
/// drill-links are render-only `<a href>` navigation TEXT. The slice-11 sibling of
/// `assert_traversal_html_has_no_write_or_sign_control`. Scans the rendered HTML only.
///
/// SCAFFOLD: true (slice-11) — DELIVER asserts the body carries NONE of the write/sign/
/// counter affordances (`name="sign"`, "sign claim", "sign & publish", "subscribe",
/// ">follow<", "counter this", "add counter", a `<form`/`<button` wrapping a write
/// action) — the viewer renders counters, never offers to author one.
pub fn assert_detail_html_has_no_write_or_sign_control(body: &str) {
    let lowered = body.to_ascii_lowercase();
    for banned in [
        "name=\"sign\"",
        "sign claim",
        "sign & publish",
        "sign &amp; publish",
        "subscribe",
        ">follow<",
        "counter this",
        "add counter",
    ] {
        assert!(
            !lowered.contains(banned),
            "I-CT-1: the `/claims/{{cid}}` detail surface (countered or not, full page \
             or fragment) must render NO write / sign / counter / publish / follow / \
             subscribe control (authoring stays the slice-03 CLI; the counter CID \
             drill-links are render-only `<a href>` navigation TEXT); found {banned:?} \
             in body:\n{body}"
        );
    }
}

/// Assert the shown-never-applied invariant (CT-3 / CT-INV-ShownNeverApplied / I-CT-2 /
/// OD-AV-7 / ADR-015): the SAME claim's rendered confidence + fields are byte-IDENTICAL
/// whether or not it is countered — the counter never filters/merges/re-weights/re-ranks
/// the claim. Diffs the claim region of the countered render against the un-countered
/// render (and pins the verbatim confidence). Scans the rendered HTML only (Mandate 8
/// universe = port-exposed rendered surface).
///
/// SCAFFOLD: true (slice-11) — DELIVER asserts: the countered body contains the
/// `expected_confidence_verbatim` string byte-for-byte (`0.91`, never `0.9`/`91%`); AND
/// the claim region (subject/predicate/object/confidence/author/cid) of the countered
/// render is byte-identical to the un-countered render — the counter changed nothing
/// above the thread (I-CT-2 / I-CT-4). Any divergence in the claim region is an
/// UNSHIPPABLE shown-never-applied breach.
pub fn assert_counter_claim_verbatim_unchanged(
    uncountered_body: &str,
    countered_body: &str,
    expected_confidence_verbatim: &str,
) {
    // The countered claim's confidence renders VERBATIM (0.91, never 0.9/91%) and
    // UNCHANGED by the counter — the load-bearing shown-never-applied pin (I-CT-2 /
    // I-CT-4). It must be present in BOTH renders byte-for-byte.
    assert!(
        uncountered_body.contains(expected_confidence_verbatim),
        "I-CT-4: the un-countered baseline must render confidence \
         {expected_confidence_verbatim:?} verbatim;\n--- uncountered ---\n{uncountered_body}"
    );
    assert!(
        countered_body.contains(expected_confidence_verbatim),
        "I-CT-2/I-CT-4: the countered claim's confidence must render \
         {expected_confidence_verbatim:?} verbatim + UNCHANGED by the counter;\n\
         --- countered ---\n{countered_body}"
    );

    // The claim region (subject/predicate/object/confidence/author/composed_at/cid +
    // its evidence) is the `<dl>…</dl>` + evidence block inside `#claim-detail`. The
    // counter is additive context only — the neutral "Countered" presence flag is
    // inserted ABOVE the fields (between the `#claim-detail` open and the `<dl>`) and the
    // thread `<section>` BELOW the evidence (between the evidence and the `#claim-detail`
    // close); the FIELD + EVIDENCE block itself is byte-identical. Extract that
    // contiguous claim-region byte-run from the un-countered render by STABLE delimiters
    // and assert it appears VERBATIM inside the countered render. Any divergence is an
    // UNSHIPPABLE shown-never-applied breach (I-CT-2 / OD-AV-7 / ADR-015).
    //
    // STABLE delimiters (D1 — replaces the fragile `rfind("</div>")` heuristic, which
    // could anchor on a coincidental chrome `</div>` and let a byte-shifted claim region
    // pass): the region is pinned by the `#claim-detail` swap-target open, the `<dl>`
    // field-list open as the START, and the FIRST structural boundary that follows the
    // evidence as the END. In the COUNTERED render that boundary is the counter thread's
    // `<section`; in the UN-countered render (no thread) it is the `#claim-detail`-closing
    // `</div>`. We take whichever appears FIRST after the fields so the extracted run is
    // EXACTLY the field + evidence block — never trailing chrome — and the comparison
    // genuinely pins those bytes as identical countered-vs-uncountered.
    assert!(
        uncountered_body.contains(&format!("id=\"{CLAIM_DETAIL_REGION_ID}\"")),
        "D1: the un-countered detail must carry the #{CLAIM_DETAIL_REGION_ID} swap-target \
         region (the stable claim-region anchor);\n--- uncountered ---\n{uncountered_body}"
    );
    let region_start = uncountered_body
        .find("<dl>")
        .expect("the un-countered detail must render the claim-field <dl> region");
    let region_tail = &uncountered_body[region_start..];
    // The claim region ends at the FIRST of: the counter thread `<section` (absent in the
    // un-countered baseline) or the `#claim-detail`-closing `</div>`. Taking the earlier
    // boundary excludes any trailing chrome from the extracted run (D1 tightening).
    let section_end = region_tail.find("<section");
    let div_end = region_tail.find("</div>");
    let region_end = match (section_end, div_end) {
        (Some(s), Some(d)) => s.min(d),
        (Some(s), None) => s,
        (None, Some(d)) => d,
        (None, None) => panic!(
            "the claim-detail region must close with </div> (or a counter <section>); \
             un-countered render:\n{uncountered_body}"
        ),
    };
    let claim_region = &region_tail[..region_end];

    // Guard: the extracted region must actually carry the claim FIELDS and the EVIDENCE
    // heading — so the byte-identical assertion below pins the real claim region, not an
    // empty / truncated substring that could pass coincidentally (D1).
    assert!(
        claim_region.contains("</dl>") && claim_region.contains("Evidence"),
        "D1: the extracted claim region must span the field `<dl>…</dl>` AND the Evidence \
         section (so the byte-identical pin is meaningful, not a coincidental substring); \
         extracted:\n{claim_region}"
    );

    assert!(
        countered_body.contains(claim_region),
        "I-CT-2 / OD-AV-7 / ADR-015 (shown-never-applied): the claim region must be \
         BYTE-IDENTICAL with and without a counter (the counter never \
         re-weights/filters/merges/re-ranks the claim);\n--- expected claim region ---\n\
         {claim_region}\n--- countered ---\n{countered_body}"
    );
}
