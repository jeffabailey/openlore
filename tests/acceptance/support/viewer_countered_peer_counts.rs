use super::*;

// =============================================================================
// Slice-19 (viewer-peer-counter-aware-counts; DISTILL) — the COUNTERED-PEER-CLAIMS count
// rendered beside the peer-claims count on the `GET /` landing summary AND in the
// `GET /peer-claims` list header: "4 peer claims (1 countered)" (US-PC-000/001/002;
// ADR-056). The deferred PEER sibling of slice-18. EXTENDS the slice-17/18 `LandingSummary`
// with a FIFTH additive `Option<usize>` field `countered_peer_claims` (`.ok()`-degraded),
// threaded into `render_landing` (beside the unchanged PEER line) + a NEW
// `render_peer_claims_page` `countered_peer_claims: Option<usize>` param via the REUSED
// pure `render_countered(Option<usize>) -> String` helper slice-18 established (single
// source — ADR-056 D3; NO new helper). The count is `count_countered_peer_claims()` = the
// EXACT slice-18 SQL with the OUTER table swapped `claims c → peer_claims p`:
// `COUNT(DISTINCT p.cid) FROM peer_claims p WHERE p.cid IN (SELECT referenced_cid FROM
// claim_references WHERE ref_type='counters' UNION SELECT referenced_cid FROM
// peer_claim_references WHERE ref_type='counters')` — a presence count (a peer claim
// countered by N counterers counts ONCE), peer-only by query shape, invariant to store size
// (ADR-056 D1). The inner `UNION` IN-set is BYTE-IDENTICAL to slice-18's — only the outer
// table differs.
//
// The data shape (the load-bearing seeding fact): a cached PEER claim is countered by EITHER
//   - the OPERATOR (her counter authored via `claim counter <peer_cid>` lands in the user's
//     OWN `claims` table → `claim_references` arm with `referenced_cid == <peer cid>`), OR
//   - ANOTHER PEER (their `counters`-referencing record landing via `peer add` + `peer pull`
//     in `peer_claim_references` with `referenced_cid == <peer cid>`).
// Both arms of the UNION IN-set contribute; the slice-19 seeds exercise BOTH. One peer claim
// countered by TWO distinct counterers (the operator + a peer) proves the presence-once
// `COUNT(DISTINCT)` collapse (→ "(1 countered)", never "(2 countered)").
//
// The asserts scan ONLY the rendered HTML the operator's browser shows (Mandate 8 universe =
// port-exposed rendered surface, never an internal `LandingSummary` field). NO scenario calls
// `render_landing` / `render_peer_claims_page` / `render_countered` / the count read directly
// (those are unit/property-level, exercised in DELIVER) — every assertion is on the `GET /`
// or `GET /peer-claims` HTTP response (Mandate 1 driving-port discipline). The seeds pin the
// GENUINE countered-peer-count with a DIRECT DuckDB `COUNT(DISTINCT)` assert (the SAME
// ADR-056 SQL with outer `peer_claims`), so the fixture is the REAL countered shape, not
// merely "the verbs exited 0".
//
// Layer placement (Mandate 9/11): every scenario is a layer-3/layer-5 subprocess + real-I/O
// test — EXAMPLE-only. The sad paths (honest "(0 countered)", failed countered-peer-count
// read → "(— countered)") are enumerated explicitly, never PBT-generated at this layer. Tier
// B (state-machine PBT) is NOT warranted: a single-shot additive render with no chained
// ≥3-scenario journey and no domain-rich input space (one Option<usize>) — Tier A example
// coverage is exact (Mandate 10 skip criteria).
//
// SCAFFOLD: true (slice-19) — the seeds + asserts COMPILE now (they drive EXISTING `peer add`
// / `peer pull` / `claim counter` verbs + the slice-12/13 `build_verifiable_peer_counter_
// record` + `seed_peer_claims_one_countered` + REUSE the slice-18 `read_countered_*`/render
// asserts); the SCENARIOS stay RED because the production `/` + `/peer-claims` routes do NOT
// render the countered-peer count yet, and `count_countered_peer_claims` / the 5th
// `LandingSummary` field / the `render_peer_claims_page` `Option<usize>` param do NOT exist —
// so "(1 countered)" on the PEER line / `/peer-claims` header is ABSENT → RED
// MISSING_FUNCTIONALITY, never BROKEN. The missing≠zero failed-read scenario drives the
// test-only `OPENLORE_VIEWER_FAIL_COUNTERED_PEER_COUNT` (4th DISTINCT token) effect-shell
// fault seam (slice-18 precedent), panicking at the `start_inner` `todo!()` body until DELIVER
// materializes it — also MISSING_FUNCTIONALITY.
// =============================================================================

/// The `/peer-claims` list route path (the slice-06/07 federated Peer Claims list, whose
/// HEADER this slice extends with the countered count "(N countered)" — US-PC-002).
pub const PEER_CLAIMS_LIST_PATH: &str = "/peer-claims";

/// The headline cached-peer-claims TOTAL the slice-19 headline seed pins: Maria caches 4
/// peer claims (the "4" beside which "(1 countered)" renders — "4 peer claims (1 countered)",
/// US-PC-001). One source of truth so the seed and the assertions agree.
pub const LANDING_COUNTERED_PEER_TOTAL: usize = 4;

/// The headline countered-PEER-claims count the slice-19 seeds pin: of Maria's 4 cached peer
/// claims, EXACTLY 1 is countered. The brief's headline number ("4 peer claims (1 countered)",
/// US-PC-001). One source of truth so the seed and the assertions agree.
pub const COUNTERED_PEER_CLAIMS: usize = 1;

/// Run the ADR-056 countered-PEER-claims `COUNT(DISTINCT)` aggregate DIRECTLY against the
/// env's REAL DuckDB store and return the count — the SAME SQL `count_countered_peer_claims`
/// will implement (ADR-056 D1): the EXACT slice-18 `read_countered_own_claims_count` oracle
/// with the OUTER table swapped `claims c → peer_claims p`. Used by the seeds to PIN the
/// genuine countered-peer-count (e.g. assert it is exactly 1 — including the presence-once
/// collapse of a peer claim countered by two counterers) so the fixture is the REAL countered
/// shape, not merely "the verbs exited 0". A TEST-side oracle over the production-written rows
/// (NO hand-inserted rows): the peer claims came from `peer add` + `peer pull`, the counters
/// from `claim counter` (own arm) + `peer pull` (peer arm), so the count this oracle returns
/// is the count the production read will return.
pub fn read_countered_peer_claims_count(env: &TestEnv) -> usize {
    let db_path = env.duckdb_path();
    let conn = duckdb::Connection::open(&db_path).unwrap_or_else(|err| {
        panic!(
            "open DuckDB at {} for countered-peer-claims count read: {err}",
            db_path.display()
        )
    });
    // The EXACT ADR-056 D1 aggregate: COUNT(DISTINCT peer cid) appearing as a countered
    // referenced_cid across the two indexed ref tables (presence count via the de-duped
    // UNION IN-set + COUNT(DISTINCT) — a peer claim countered N times counts ONCE; peer-only
    // by the outer `peer_claims` table; parameter-free / injection-safe). The inner UNION
    // IN-set is BYTE-IDENTICAL to slice-18's — only the outer table differs.
    let sql = "SELECT COUNT(DISTINCT p.cid) FROM peer_claims p WHERE p.cid IN (\
                   SELECT referenced_cid FROM claim_references      WHERE ref_type = 'counters' \
                   UNION \
                   SELECT referenced_cid FROM peer_claim_references WHERE ref_type = 'counters')";
    conn.query_row(sql, [], |row| row.get::<_, i64>(0))
        .unwrap_or_else(|err| panic!("query countered-peer-claims count: {err}")) as usize
}

/// Counter a single cached PEER claim (`peer_cid`) via the OPERATOR's OWN `claim counter`
/// verb — the `claim_references` arm of the countered-peer-count UNION. The operator CAN
/// counter a PEER claim (the self-counter rule only blocks countering her OWN claim); the
/// counter lands in the user's OWN `claims` table carrying `references[].type == counters`
/// whose `cid == peer_cid` (ADR-015) → a `claim_references` row with `referenced_cid ==
/// peer_cid`. Confirms the sign prompt, DECLINES publish (the read path needs only the LOCAL
/// row). Reuses the slice-11 `seed_claim_with_counter` operator-counter mechanism.
///
/// SCAFFOLD: true (slice-19) — drives the EXISTING slice-03 `claim counter` verb.
pub(crate) fn counter_peer_claim_by_operator(env: &TestEnv, peer_cid: &str) {
    let outcome = run_openlore_with_stdin(
        env,
        &[
            "claim",
            "counter",
            peer_cid,
            "--reason",
            COUNTER_REASON_VERBATIM,
        ],
        "\nN\n",
    );
    assert_eq!(
        outcome.status, 0,
        "counter_peer_claim_by_operator: `claim counter` against the peer cid {peer_cid:?} must \
         exit 0 (the operator CAN counter a PEER claim — only her OWN claim is self-counter \
         blocked);\n--- stdout ---\n{}\n--- stderr ---\n{}",
        outcome.stdout, outcome.stderr
    );
}

/// Seed the env's REAL store to the KNOWN slice-19 headline shape — 4 cached PEER claims
/// (Rachel's, via real `peer add` + `peer pull`), 1 of which is countered by the OPERATOR
/// (her `claim counter` against ONE of Rachel's peer-claim CIDs, landing in
/// `claim_references`). The walking-skeleton + landing/header precondition (US-PC-001/002).
/// After seeding, `count_peer_claims()` returns 4 (the operator's counter lands in her OWN
/// `claims` table, NOT `peer_claims`, so the cached-peer-claims TOTAL stays a clean 4) and
/// `count_countered_peer_claims()` returns 1 — exactly the two aggregates the landing summary
/// + `/peer-claims` header must surface as "4 peer claims (1 countered)". The fixture is
/// pinned with the direct `read_countered_peer_claims_count` ADR-056 oracle so it is the
/// GENUINE countered shape. Returns the [`SeededPeerClaimsList`] (REUSED from slice-13) so the
/// caller can address the countered + un-countered rows by their rendered order.
///
/// Composition: Rachel hosts 4 plain surveyed peer claims (→ `peer_claims`); the OPERATOR
/// counters ONE of them via `claim counter <peer_cid>` (→ her OWN `claims` row carrying a
/// `references[].type == counters` entry whose `cid == peer_cid` → a `claim_references` row
/// with `referenced_cid == peer_cid`). The operator-counter arm keeps the cached-peer total a
/// clean 4 (a distinct-peer counter would add a 5th `peer_claims` row); both arms of the
/// UNION IN-set count a peer cid, so a single counted peer claim from EITHER arm is exercised
/// across the seeds (the distinct-peer arm is exercised by the each-arm + countered-twice
/// seeds). The countered peer claim is Rachel's at confidence 0.40 (so the anti-misread
/// scenario can pin it renders VERBATIM).
///
/// SCAFFOLD: true (slice-19) — drives the EXISTING `peer add` / `peer pull` verbs (Rachel's 4
/// plain claims) + the slice-03 `claim counter` verb (the operator's counter of ONE peer cid,
/// the `claim_references` arm). The rows land in the REAL `peer_claims` + `claim_references`
/// tables the viewer's LOCAL `/` + `/peer-claims` reads. The PINNING asserts below are the
/// falsifiable contract (`count_peer_claims == 4` AND `count_countered_peer_claims == 1`).
pub fn seed_landing_store_with_countered_peer_claims(env: &TestEnv) -> SeededPeerClaimsList {
    // Rachel hosts 4 plain surveyed peer claims; the operator counters the FIRST (at 0.40 so
    // the anti-misread scenario can pin verbatim confidence).
    let surveyed_peer = COUNTER_TARGET_AUTHOR_RACHEL;
    let rachel_seed = [7u8; 32];
    let (rachel_records, rachel_pubkey_hex) = build_verifiable_peer_records_for_triples(
        surveyed_peer,
        rachel_seed,
        &[
            (
                "github:peer/rachel-axum",
                "org.openlore.philosophy.ergonomics",
                0.40,
            ),
            (
                "github:peer/rachel-tokio",
                "org.openlore.philosophy.async-runtime",
                0.70,
            ),
            (
                "github:peer/rachel-serde",
                "org.openlore.philosophy.zero-copy",
                0.70,
            ),
            (
                "github:peer/rachel-hyper",
                "org.openlore.philosophy.composability",
                0.70,
            ),
        ],
    );
    // Counter Rachel's FIRST surveyed claim — its deterministic CID is the counter target.
    let target_cid = rachel_records
        .first()
        .expect("seed_landing_store_with_countered_peer_claims: Rachel's first surveyed record")
        .rkey
        .clone();

    let rachel_pds = PeerPds::for_peer(surveyed_peer, rachel_records);

    let added = run_openlore_with_peer_resolver(
        env,
        &["peer", "add", surveyed_peer],
        surveyed_peer,
        rachel_pds.endpoint_url(),
    );
    assert_eq!(
        added.status, 0,
        "seed_landing_store_with_countered_peer_claims: peer add for {surveyed_peer} must \
         succeed;\n--- stdout ---\n{}\n--- stderr ---\n{}",
        added.stdout, added.stderr
    );
    let pulled = run_openlore_pull_multi(
        env,
        &["peer", "pull"],
        &[PeerSeam {
            peer_did: surveyed_peer,
            peer_endpoint: rachel_pds.endpoint_url(),
            peer_pubkey_hex: &rachel_pubkey_hex,
        }],
    );
    assert_eq!(
        pulled.status, 0,
        "seed_landing_store_with_countered_peer_claims: peer pull must succeed;\n\
         --- stdout ---\n{}\n--- stderr ---\n{}",
        pulled.stdout, pulled.stderr
    );

    // Recover the SURVEYED peer's claim CIDs; split the ONE countered target + the rest.
    let surveyed_cids = read_peer_claim_cids_for(env, surveyed_peer);
    assert!(
        surveyed_cids.contains(&target_cid),
        "seed_landing_store_with_countered_peer_claims: the countered target CID {target_cid:?} \
         must be among the surveyed peer's claims; got {surveyed_cids:?}"
    );

    // The OPERATOR counters the target peer claim via `claim counter` (the `claim_references`
    // arm — keeps the cached-peer TOTAL a clean 4, since the counter lands in OWN `claims`).
    counter_peer_claim_by_operator(env, &target_cid);

    let uncountered_cids = surveyed_cids
        .iter()
        .filter(|cid| *cid != &target_cid)
        .cloned()
        .collect::<Vec<_>>();
    let ordered_cids = read_peer_claim_cids_in_list_order(env);

    // PIN the GENUINE shape: 4 cached peer claims (Rachel's; the operator's counter is in OWN
    // `claims`, NOT `peer_claims`, so the cached-peer total is a clean 4) AND exactly 1
    // countered (the ADR-056 COUNT(DISTINCT) over peer_claims). The direct oracle proves the
    // fixture is the REAL countered shape the production read will surface, NOT merely "the
    // verbs exited 0".
    assert_peer_claims_row_count_for(env, surveyed_peer, LANDING_COUNTERED_PEER_TOTAL);
    let countered = read_countered_peer_claims_count(env);
    assert_eq!(
        countered, COUNTERED_PEER_CLAIMS,
        "seed_landing_store_with_countered_peer_claims: the ADR-056 COUNT(DISTINCT) over \
         peer_claims must be exactly {COUNTERED_PEER_CLAIMS}; got {countered}"
    );

    SeededPeerClaimsList {
        ordered_cids,
        countered_cids: vec![target_cid],
        uncountered_cids,
        peer_did: surveyed_peer.to_string(),
    }
}

/// Seed a cached-peer-claims store where NONE of Maria's cached peer claims is countered
/// (the honest-zero fixture, US-PC-001/002 Theme 3 — C-5): exactly 4 plain cached peer
/// claims (so the peer total matches the headline "4 peer claims") via the production `peer
/// add` + `peer pull` path, NOTHING references any of them as a counter, so
/// `count_countered_peer_claims()` returns `Some(0)` and both surfaces render "(0 countered)"
/// — a SUCCESSFUL read of zero, DISTINCT from the missing marker "(— countered)". The direct
/// ADR-056 oracle pins the count at 0.
///
/// SCAFFOLD: true (slice-19) — drives the EXISTING `peer add` + `peer pull` over Rachel's 4
/// plain triples; NO counter is authored (neither operator nor peer arm), so the ADR-056
/// COUNT(DISTINCT) is an honest Some(0).
pub fn seed_landing_store_no_peer_claim_countered(env: &TestEnv) -> SeededPeerClaimsList {
    // Rachel hosts 4 plain surveyed peer claims; NOTHING counters any of them — the peer total
    // is a clean 4 (matching the headline), the countered count an honest Some(0).
    let surveyed_peer = COUNTER_TARGET_AUTHOR_RACHEL;
    let rachel_seed = [7u8; 32];
    let (rachel_records, rachel_pubkey_hex) = build_verifiable_peer_records_for_triples(
        surveyed_peer,
        rachel_seed,
        &[
            (
                "github:peer/rachel-axum",
                "org.openlore.philosophy.ergonomics",
                0.70,
            ),
            (
                "github:peer/rachel-tokio",
                "org.openlore.philosophy.async-runtime",
                0.70,
            ),
            (
                "github:peer/rachel-serde",
                "org.openlore.philosophy.zero-copy",
                0.70,
            ),
            (
                "github:peer/rachel-hyper",
                "org.openlore.philosophy.composability",
                0.70,
            ),
        ],
    );
    let rachel_pds = PeerPds::for_peer(surveyed_peer, rachel_records);

    let added = run_openlore_with_peer_resolver(
        env,
        &["peer", "add", surveyed_peer],
        surveyed_peer,
        rachel_pds.endpoint_url(),
    );
    assert_eq!(
        added.status, 0,
        "seed_landing_store_no_peer_claim_countered: peer add for {surveyed_peer} must \
         succeed;\n--- stdout ---\n{}\n--- stderr ---\n{}",
        added.stdout, added.stderr
    );
    let pulled = run_openlore_pull_multi(
        env,
        &["peer", "pull"],
        &[PeerSeam {
            peer_did: surveyed_peer,
            peer_endpoint: rachel_pds.endpoint_url(),
            peer_pubkey_hex: &rachel_pubkey_hex,
        }],
    );
    assert_eq!(
        pulled.status, 0,
        "seed_landing_store_no_peer_claim_countered: peer pull must succeed;\n\
         --- stdout ---\n{}\n--- stderr ---\n{}",
        pulled.stdout, pulled.stderr
    );

    let ordered_cids = read_peer_claim_cids_in_list_order(env);

    // PIN: 4 cached peer claims AND exactly 0 countered (Some(0), an honest zero — not a
    // failed read).
    assert_peer_claims_row_count_for(env, surveyed_peer, LANDING_COUNTERED_PEER_TOTAL);
    let countered = read_countered_peer_claims_count(env);
    assert_eq!(
        countered, 0,
        "seed_landing_store_no_peer_claim_countered: with no counter authored the ADR-056 \
         COUNT(DISTINCT) over peer_claims must be 0 (an honest Some(0), not a failed read); \
         got {countered}"
    );

    SeededPeerClaimsList {
        ordered_cids: ordered_cids.clone(),
        countered_cids: vec![],
        uncountered_cids: ordered_cids,
        peer_did: surveyed_peer.to_string(),
    }
}

/// Seed a store where EXACTLY ONE cached peer claim is countered by TWO DISTINCT counterers
/// (the OPERATOR via `claim counter` → `claim_references` AND another peer via `peer pull`
/// → `peer_claim_references`) and NO other cached peer claim is countered — the presence-once
/// boundary fixture (US-PC-000/001 Theme 2 — C-4 / BR-PC-1). The `COUNT(DISTINCT)` must
/// collapse the two ref rows (same `referenced_cid == peer target`, two distinct tables /
/// authors) to ONE → both surfaces render "(1 countered)", NEVER "(2 countered)". The direct
/// ADR-056 oracle pins the count at 1. The countered peer claim is Tobias's at confidence
/// 0.40 (so the anti-misread scenario can pin it renders VERBATIM, never re-weighted).
///
/// SCAFFOLD: true (slice-19) — drives EXISTING `peer add` + `peer pull` (Tobias hosts the
/// target peer claim at 0.40; Rachel hosts a peer counter of it) + `claim counter` (the
/// operator's own counter of the SAME peer cid). NO hand-inserted rows.
pub fn seed_landing_store_one_peer_claim_countered_twice(env: &TestEnv) -> SeededPeerClaimsList {
    // STEP 1 — Tobias hosts the TARGET peer claim (confidence 0.40); Rachel hosts a verifiable
    // COUNTER of it (the `peer_claim_references` arm). Build BOTH peers' records UP FRONT,
    // holding each PDS alive, so a SINGLE `peer pull` over both lands everything. Tobias's
    // target CID is DETERMINISTIC, so Rachel's counter can reference it before either pulls.
    let tobias_seed = [9u8; 32];
    let (tobias_records, tobias_pubkey_hex) = build_verifiable_peer_records_for_triples(
        COUNTER_AUTHOR_TOBIAS,
        tobias_seed,
        &[
            (
                "github:peer/tobias-rust",
                "org.openlore.philosophy.memory-safety",
                0.40,
            ),
            (
                "github:peer/tobias-tokio",
                "org.openlore.philosophy.async-runtime",
                0.70,
            ),
        ],
    );
    let target_cid = tobias_records
        .first()
        .expect("seed_landing_store_one_peer_claim_countered_twice: Tobias's first record")
        .rkey
        .clone();

    let rachel_seed = [7u8; 32];
    let (rachel_counter, rachel_pubkey_hex) = build_verifiable_peer_counter_record(
        COUNTER_TARGET_AUTHOR_RACHEL,
        rachel_seed,
        &target_cid,
        Some(COUNTER_PEER_REASON_VERBATIM),
    );

    let tobias_pds = PeerPds::for_peer(COUNTER_AUTHOR_TOBIAS, tobias_records);
    let rachel_pds = PeerPds::for_peer(COUNTER_TARGET_AUTHOR_RACHEL, vec![rachel_counter]);

    for (did, pds) in [
        (COUNTER_AUTHOR_TOBIAS, &tobias_pds),
        (COUNTER_TARGET_AUTHOR_RACHEL, &rachel_pds),
    ] {
        let added =
            run_openlore_with_peer_resolver(env, &["peer", "add", did], did, pds.endpoint_url());
        assert_eq!(
            added.status, 0,
            "seed_landing_store_one_peer_claim_countered_twice: peer add for {did} must succeed;\n\
             --- stdout ---\n{}\n--- stderr ---\n{}",
            added.stdout, added.stderr
        );
    }
    let pulled = run_openlore_pull_multi(
        env,
        &["peer", "pull"],
        &[
            PeerSeam {
                peer_did: COUNTER_AUTHOR_TOBIAS,
                peer_endpoint: tobias_pds.endpoint_url(),
                peer_pubkey_hex: &tobias_pubkey_hex,
            },
            PeerSeam {
                peer_did: COUNTER_TARGET_AUTHOR_RACHEL,
                peer_endpoint: rachel_pds.endpoint_url(),
                peer_pubkey_hex: &rachel_pubkey_hex,
            },
        ],
    );
    assert_eq!(
        pulled.status, 0,
        "seed_landing_store_one_peer_claim_countered_twice: peer pull must succeed;\n\
         --- stdout ---\n{}\n--- stderr ---\n{}",
        pulled.stdout, pulled.stderr
    );

    // STEP 2 — the OPERATOR ALSO counters the SAME peer target via `claim counter` (the
    // `claim_references` arm). Now the SAME peer CID is referenced by BOTH a `claim_references`
    // row (Maria) AND a `peer_claim_references` row (Rachel) — two distinct counterers, ONE
    // referenced peer CID. The de-duped UNION + COUNT(DISTINCT) must collapse to 1.
    counter_peer_claim_by_operator(env, &target_cid);

    // PIN: exactly 1 countered peer claim (the twice-countered target collapses to ONE via
    // COUNT(DISTINCT) — the presence-once contract; NEVER 2).
    let countered = read_countered_peer_claims_count(env);
    assert_eq!(
        countered, 1,
        "seed_landing_store_one_peer_claim_countered_twice: a peer claim countered by TWO \
         counterers (operator + peer) must count ONCE (presence-once, COUNT(DISTINCT)); got \
         {countered}"
    );

    let surveyed_cids = read_peer_claim_cids_for(env, COUNTER_AUTHOR_TOBIAS);
    let uncountered_cids = surveyed_cids
        .iter()
        .filter(|cid| *cid != &target_cid)
        .cloned()
        .collect::<Vec<_>>();
    let ordered_cids = read_peer_claim_cids_in_list_order(env);

    SeededPeerClaimsList {
        ordered_cids,
        countered_cids: vec![target_cid],
        uncountered_cids,
        peer_did: COUNTER_AUTHOR_TOBIAS.to_string(),
    }
}

/// Seed a store where TWO distinct cached peer claims are countered, ONE through EACH ref
/// table arm — the either-table-contributes-once fixture (US-PC-000/001 Theme 2 Ex 2 —
/// C-4 / BR-PC-1). Peer claim A is countered by the OPERATOR (`claim counter` →
/// `claim_references`); peer claim B is countered by ANOTHER peer (`peer pull` →
/// `peer_claim_references`); no other cached peer claim is countered. The de-duped UNION
/// across BOTH arms must sum to 2 — each countered peer claim contributing EXACTLY ONCE
/// regardless of which ref table holds its counter. The direct ADR-056 oracle pins 2.
///
/// SCAFFOLD: true (slice-19) — drives EXISTING `peer add` + `peer pull` + `claim counter`.
pub fn seed_landing_store_peer_claims_countered_each_arm(env: &TestEnv) -> SeededPeerClaimsList {
    // STEP 1 — Rachel hosts the two surveyed peer claims (A + B). Tobias hosts a verifiable
    // COUNTER of claim B (the `peer_claim_references` arm). Build records UP FRONT, hold both
    // PDS alive, pull both in ONE invocation.
    let surveyed_peer = COUNTER_TARGET_AUTHOR_RACHEL;
    let rachel_seed = [7u8; 32];
    let (rachel_records, rachel_pubkey_hex) = build_verifiable_peer_records_for_triples(
        surveyed_peer,
        rachel_seed,
        &[
            (
                "github:peer/rachel-arm-a",
                "org.openlore.philosophy.ergonomics",
                0.70,
            ),
            (
                "github:peer/rachel-arm-b",
                "org.openlore.philosophy.zero-copy",
                0.70,
            ),
        ],
    );
    // Claim A — countered by the operator (`claim_references` arm). Claim B — countered by
    // Tobias (`peer_claim_references` arm).
    let target_a = rachel_records
        .first()
        .expect("seed_landing_store_peer_claims_countered_each_arm: Rachel's claim A")
        .rkey
        .clone();
    let target_b = rachel_records
        .get(1)
        .expect("seed_landing_store_peer_claims_countered_each_arm: Rachel's claim B")
        .rkey
        .clone();

    let tobias_seed = [9u8; 32];
    let (tobias_counter_b, tobias_pubkey_hex) = build_verifiable_peer_counter_record(
        COUNTER_AUTHOR_TOBIAS,
        tobias_seed,
        &target_b,
        Some(COUNTER_PEER_REASON_VERBATIM),
    );

    let rachel_pds = PeerPds::for_peer(surveyed_peer, rachel_records);
    let tobias_pds = PeerPds::for_peer(COUNTER_AUTHOR_TOBIAS, vec![tobias_counter_b]);

    for (did, pds) in [
        (surveyed_peer, &rachel_pds),
        (COUNTER_AUTHOR_TOBIAS, &tobias_pds),
    ] {
        let added =
            run_openlore_with_peer_resolver(env, &["peer", "add", did], did, pds.endpoint_url());
        assert_eq!(
            added.status, 0,
            "seed_landing_store_peer_claims_countered_each_arm: peer add for {did} must succeed;\n\
             --- stdout ---\n{}\n--- stderr ---\n{}",
            added.stdout, added.stderr
        );
    }
    let pulled = run_openlore_pull_multi(
        env,
        &["peer", "pull"],
        &[
            PeerSeam {
                peer_did: surveyed_peer,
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
        "seed_landing_store_peer_claims_countered_each_arm: peer pull must succeed;\n\
         --- stdout ---\n{}\n--- stderr ---\n{}",
        pulled.stdout, pulled.stderr
    );

    // STEP 2 — the OPERATOR counters claim A via `claim counter` (the `claim_references` arm).
    counter_peer_claim_by_operator(env, &target_a);

    // PIN: exactly 2 countered peer claims (A via claim_references + B via
    // peer_claim_references — each contributes ONCE through its arm of the de-duped UNION).
    let countered = read_countered_peer_claims_count(env);
    assert_eq!(
        countered, 2,
        "seed_landing_store_peer_claims_countered_each_arm: two peer claims, one countered via \
         EACH ref-table arm, must sum to 2 (each contributes once); got {countered}"
    );

    let surveyed_cids = read_peer_claim_cids_for(env, surveyed_peer);
    let uncountered_cids = surveyed_cids
        .iter()
        .filter(|cid| *cid != &target_a && *cid != &target_b)
        .cloned()
        .collect::<Vec<_>>();
    let ordered_cids = read_peer_claim_cids_in_list_order(env);

    SeededPeerClaimsList {
        ordered_cids,
        countered_cids: vec![target_a, target_b],
        uncountered_cids,
        peer_did: surveyed_peer.to_string(),
    }
}

/// Seed BOTH the slice-19 peer shape (1 countered peer claim) AND the slice-18 own shape
/// (12 own claims, 3 countered) into the SAME store — the no-re-weight / own-untouched /
/// independent-degrade fixture (US-PC-001 Theme 5 + Theme 4 + the PC-INV-OwnUntouched gold).
/// After seeding: `count_countered_peer_claims()` == 1, `count_claims()` == 12,
/// `count_countered_own_claims()` == 3 — so the landing renders both the peer
/// "(1 countered)" AND "12 own claims (3 countered)", and the slice-19 PEER degrade (4th
/// fault-seam token) leaves the slice-18 own count intact. Pins all three with the direct
/// ADR-055/056 oracles. The peer-claims TOTAL is the genuine `count_peer_claims()` over the
/// combined store (the slice-18 own-counter peer rows + the slice-19 surveyed peer rows) —
/// exposed via [`landing_peer_total`], NOT hardcoded, since the slice-18 own seed itself
/// pulls peer-counter rows into `peer_claims`.
///
/// SCAFFOLD: true (slice-19) — a UNIFIED single-pull combined fixture (NOT a re-pull on top
/// of the slice-18 helper, which would 404 the slice-18 peers whose resolver vars a second
/// call cannot re-thread). It seeds the slice-18 OWN shape (12 own claims, 3 countered by
/// Rachel/Tobias — landing in `peer_claim_references` targeting OWN cids) PLUS a surveyed peer
/// (Priya) hosting 4 plain peer claims, ONE of which Tobias ALSO counters (a DISTINCT-peer
/// counter targeting a PEER cid — landing in `peer_claim_references` with `referenced_cid ==
/// <peer cid>`) — ALL in ONE `peer pull` over the three peers (each PDS held alive). Tobias's
/// PDS therefore carries his two own-claim counters (B, C) AND his Priya-peer counter. The
/// own `claims` table stays a clean 12 (the peer counter does NOT touch OWN claims), the own
/// countered count stays 3, and the countered-PEER count is exactly 1 (Priya's countered
/// claim). The own + peer counter reads are independent siblings (own-only by `claims` outer
/// table, peer-only by `peer_claims` outer table — ADR-056 D1 / WD-PC-7).
pub fn seed_landing_store_with_countered_peer_and_own(env: &TestEnv) -> HeldSubscriptions {
    // STEP 1 — the slice-18 OWN substrate: 3 NAMED own claims to be peer-countered (part of
    // the 12) + 9 plain own claims so `count_claims == 12`.
    let target_a = seed_own_claim_with_evidence(
        env,
        "github:slice19/aaa",
        "embodiesPhilosophy",
        "org.openlore.philosophy.dependency-pinning",
        0.90,
        &[],
    );
    let target_b = seed_own_claim_with_evidence(
        env,
        "github:slice19/bbb",
        "embodiesPhilosophy",
        "org.openlore.philosophy.memory-safety",
        0.90,
        &[],
    );
    let target_c = seed_own_claim_with_evidence(
        env,
        "github:slice19/ccc",
        "embodiesPhilosophy",
        "org.openlore.philosophy.reproducible-builds",
        0.30,
        &[],
    );
    seed_own_claims_via_cli(env, LANDING_OWN_CLAIMS - COUNTERED_OWN_CLAIMS);

    // STEP 2 — Priya hosts 4 plain PEER claims; her FIRST claim's deterministic CID is the
    // PEER counter target. Rachel counters own A + C; Tobias counters own B + C AND Priya's
    // peer claim P (the `peer_claim_references` arm targeting a PEER cid → 1 countered peer
    // claim, WITHOUT touching OWN `claims`). Build EVERY record UP FRONT, hold every PDS alive,
    // pull ALL THREE peers in ONE invocation.
    let priya_seed = [13u8; 32];
    let (priya_records, priya_pubkey_hex) = build_verifiable_peer_records_for_triples(
        PEER_COUNT_SURVEYED_DID,
        priya_seed,
        &[
            (
                "github:peer/priya-axum",
                "org.openlore.philosophy.ergonomics",
                0.40,
            ),
            (
                "github:peer/priya-tokio",
                "org.openlore.philosophy.async-runtime",
                0.70,
            ),
            (
                "github:peer/priya-serde",
                "org.openlore.philosophy.zero-copy",
                0.70,
            ),
            (
                "github:peer/priya-hyper",
                "org.openlore.philosophy.composability",
                0.70,
            ),
        ],
    );
    let peer_target = priya_records
        .first()
        .expect("seed_landing_store_with_countered_peer_and_own: Priya's first peer claim")
        .rkey
        .clone();

    let rachel_seed = [7u8; 32];
    let tobias_seed = [9u8; 32];
    let (rachel_counter_a, rachel_pubkey_hex) = build_verifiable_peer_counter_record(
        COUNTERED_PEER_RACHEL_DID,
        rachel_seed,
        &target_a,
        Some(COUNTER_PEER_REASON_VERBATIM),
    );
    let (rachel_counter_c, _r2) = build_verifiable_peer_counter_record(
        COUNTERED_PEER_RACHEL_DID,
        rachel_seed,
        &target_c,
        Some(COUNTER_PEER_REASON_VERBATIM),
    );
    let (tobias_counter_b, tobias_pubkey_hex) = build_verifiable_peer_counter_record(
        COUNTERED_PEER_TOBIAS_DID,
        tobias_seed,
        &target_b,
        Some(COUNTER_PEER_REASON_VERBATIM),
    );
    let (tobias_counter_c, _t2) = build_verifiable_peer_counter_record(
        COUNTERED_PEER_TOBIAS_DID,
        tobias_seed,
        &target_c,
        Some(COUNTER_PEER_REASON_VERBATIM),
    );
    // Tobias ALSO counters Priya's PEER claim P (the peer-arm countered-peer-claim).
    let (tobias_counter_peer, _t3) = build_verifiable_peer_counter_record(
        COUNTERED_PEER_TOBIAS_DID,
        tobias_seed,
        &peer_target,
        Some(COUNTER_PEER_REASON_VERBATIM),
    );

    let priya_pds = PeerPds::for_peer(PEER_COUNT_SURVEYED_DID, priya_records);
    let rachel_pds = PeerPds::for_peer(
        COUNTERED_PEER_RACHEL_DID,
        vec![rachel_counter_a, rachel_counter_c],
    );
    let tobias_pds = PeerPds::for_peer(
        COUNTERED_PEER_TOBIAS_DID,
        vec![tobias_counter_b, tobias_counter_c, tobias_counter_peer],
    );

    for (did, pds) in [
        (PEER_COUNT_SURVEYED_DID, &priya_pds),
        (COUNTERED_PEER_RACHEL_DID, &rachel_pds),
        (COUNTERED_PEER_TOBIAS_DID, &tobias_pds),
    ] {
        let added =
            run_openlore_with_peer_resolver(env, &["peer", "add", did], did, pds.endpoint_url());
        assert_eq!(
            added.status, 0,
            "seed_landing_store_with_countered_peer_and_own: peer add for {did} must succeed;\n\
             --- stdout ---\n{}\n--- stderr ---\n{}",
            added.stdout, added.stderr
        );
    }
    let pulled = run_openlore_pull_multi(
        env,
        &["peer", "pull"],
        &[
            PeerSeam {
                peer_did: PEER_COUNT_SURVEYED_DID,
                peer_endpoint: priya_pds.endpoint_url(),
                peer_pubkey_hex: &priya_pubkey_hex,
            },
            PeerSeam {
                peer_did: COUNTERED_PEER_RACHEL_DID,
                peer_endpoint: rachel_pds.endpoint_url(),
                peer_pubkey_hex: &rachel_pubkey_hex,
            },
            PeerSeam {
                peer_did: COUNTERED_PEER_TOBIAS_DID,
                peer_endpoint: tobias_pds.endpoint_url(),
                peer_pubkey_hex: &tobias_pubkey_hex,
            },
        ],
    );
    assert_eq!(
        pulled.status, 0,
        "seed_landing_store_with_countered_peer_and_own: peer pull must succeed;\n\
         --- stdout ---\n{}\n--- stderr ---\n{}",
        pulled.stdout, pulled.stderr
    );

    // PIN the load-bearing aggregates: own claims 12 (untouched), own countered 3 (slice-18
    // sibling), peer countered exactly 1 (Priya's Tobias-countered claim). The peer-claims
    // TOTAL is the genuine combined count (read via `landing_peer_total`), NOT hardcoded.
    assert_user_author_claim_count(env, LANDING_OWN_CLAIMS);
    let countered_own = read_countered_own_claims_count(env);
    assert_eq!(
        countered_own, COUNTERED_OWN_CLAIMS,
        "seed_landing_store_with_countered_peer_and_own: the slice-18 countered-OWN count must \
         stay {COUNTERED_OWN_CLAIMS} (independent sibling, untouched by the peer shape); got \
         {countered_own}"
    );
    let countered_peer = read_countered_peer_claims_count(env);
    assert_eq!(
        countered_peer, COUNTERED_PEER_CLAIMS,
        "seed_landing_store_with_countered_peer_and_own: the countered-PEER count must be \
         {COUNTERED_PEER_CLAIMS} (Priya's one Tobias-countered peer claim); got {countered_peer}"
    );

    HeldSubscriptions {
        _peers: vec![priya_pds, rachel_pds, tobias_pds],
    }
}

/// The genuine `count_peer_claims()` TOTAL over the env's REAL store — the number the landing
/// renders beside "peer claims". Used by the combined peer+own scenarios where the total is
/// NOT a clean headline 4 (the slice-18 own seed itself pulls peer-counter rows into
/// `peer_claims`), so the no-re-weight assert reads the GENUINE total rather than a hardcoded
/// constant. Read-only; opens a SECOND short-lived connection.
pub fn landing_peer_total(env: &TestEnv) -> usize {
    let db_path = env.duckdb_path();
    let conn = duckdb::Connection::open(&db_path).unwrap_or_else(|err| {
        panic!(
            "open DuckDB at {} for peer_claims total read: {err}",
            db_path.display()
        )
    });
    conn.query_row("SELECT COUNT(*) FROM peer_claims", [], |row| {
        row.get::<_, i64>(0)
    })
    .unwrap_or_else(|err| panic!("query peer_claims total: {err}")) as usize
}

/// Pile on `count` MORE plain cached peer claims (a SECOND surveyed peer, none countered) so
/// the countered-peer count's invariance to store size is observable (US-PC-000 Theme 8 /
/// C-3 — no N+1). Each is a plain pulled peer claim via the production `peer add` + `peer
/// pull` path; NOTHING counters them, so the ADR-056 COUNT(DISTINCT) stays unchanged. Used by
/// the no-N+1 scenarios to inflate `peer_claims` WITHOUT changing the countered count.
///
/// SCAFFOLD: true (slice-19) — drives the EXISTING `peer add` + `peer pull` over a fresh
/// surveyed peer hosting `count` plain triples.
pub fn seed_extra_plain_peer_claims(env: &TestEnv, count: usize) {
    if count == 0 {
        return;
    }
    let bulk_peer = PEER_COUNT_BULK_DID;
    let bulk_seed = [23u8; 32];
    let triples: Vec<(String, String, f64)> = (0..count)
        .map(|i| {
            (
                format!("github:peer/bulk-{i:04}"),
                "org.openlore.philosophy.maintainability".to_string(),
                0.60,
            )
        })
        .collect();
    let triple_refs: Vec<(&str, &str, f64)> = triples
        .iter()
        .map(|(s, p, c)| (s.as_str(), p.as_str(), *c))
        .collect();
    let (records, pubkey_hex) =
        build_verifiable_peer_records_for_triples(bulk_peer, bulk_seed, &triple_refs);
    let pds = PeerPds::for_peer(bulk_peer, records);
    let added = run_openlore_with_peer_resolver(
        env,
        &["peer", "add", bulk_peer],
        bulk_peer,
        pds.endpoint_url(),
    );
    assert_eq!(
        added.status, 0,
        "seed_extra_plain_peer_claims: peer add for {bulk_peer} must succeed;\n\
         --- stdout ---\n{}\n--- stderr ---\n{}",
        added.stdout, added.stderr
    );

    // `peer pull` re-resolves EVERY currently-subscribed peer in one invocation (ADR-016
    // sequential per-peer loop), not just the freshly-added bulk peer. The no-N+1 scenario
    // calls this seed AFTER `seed_landing_store_with_countered_peer_claims`, which subscribed
    // the deterministic headline peer Rachel (`did:plc:rachel-test`, seed `[7u8; 32]`, the 4
    // headline triples) and then DROPPED her in-process PDS. So this re-pull must re-bind a
    // LIVE Rachel seam alongside the bulk seam — otherwise Rachel resolves to HTTP 404, the
    // per-peer fault-isolation loop records her as a skip, and the invocation exits non-zero.
    // Rachel is fully deterministic, so we rebuild her PDS here (held alive across the pull)
    // and wire BOTH seams; the bulk peer's 120 plain claims land, Rachel's 4 are already
    // cached (re-pull is a no-op for her rows), and the countered-peer COUNT(DISTINCT) stays
    // invariant to the inflated store size.
    let (rachel_records, rachel_pubkey_hex) = build_verifiable_peer_records_for_triples(
        COUNTER_TARGET_AUTHOR_RACHEL,
        [7u8; 32],
        &[
            (
                "github:peer/rachel-axum",
                "org.openlore.philosophy.ergonomics",
                0.40,
            ),
            (
                "github:peer/rachel-tokio",
                "org.openlore.philosophy.async-runtime",
                0.70,
            ),
            (
                "github:peer/rachel-serde",
                "org.openlore.philosophy.zero-copy",
                0.70,
            ),
            (
                "github:peer/rachel-hyper",
                "org.openlore.philosophy.composability",
                0.70,
            ),
        ],
    );
    let rachel_pds = PeerPds::for_peer(COUNTER_TARGET_AUTHOR_RACHEL, rachel_records);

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
                peer_did: bulk_peer,
                peer_endpoint: pds.endpoint_url(),
                peer_pubkey_hex: &pubkey_hex,
            },
        ],
    );
    assert_eq!(
        pulled.status, 0,
        "seed_extra_plain_peer_claims: peer pull must succeed;\n\
         --- stdout ---\n{}\n--- stderr ---\n{}",
        pulled.stdout, pulled.stderr
    );
    // Keep both PDSes alive across the pull above; the viewer reads the LOCAL store, not the
    // PDS, after the pull, so dropping them now is safe (the rows are persisted locally).
    drop(pds);
    drop(rachel_pds);
}

/// The surveyed peer DID the combined peer+own fixture uses to host the 4 cached peer claims
/// (distinct from the slice-18 own-counter peers Rachel/Tobias). One of its claims is countered
/// by Tobias (the peer arm) so the combined fixture has exactly 1 countered peer claim while the
/// own claims stay 12.
pub const PEER_COUNT_SURVEYED_DID: &str = "did:plc:priya-test";

/// The bulk-fill peer DID `seed_extra_plain_peer_claims` uses to host MANY plain (un-countered)
/// peer claims for the no-N+1 store-size-invariance proxy (distinct from the slice-18
/// own-counter peers Rachel/Tobias so the two shapes do not collide).
pub const PEER_COUNT_BULK_DID: &str = "did:plc:bulk-test";

/// Start the `openlore ui` viewer over the env's REAL store with the LOCAL
/// `count_countered_peer_claims()` read forced to FAIL mid-request — the slice-19
/// graceful-degrade seam (US-PC-000/001/002 Theme 4 / C-2 / C-5 CARDINAL / WD-PC-2/6 /
/// ADR-056 D4). The peer-claims + the slice-18 own counts STILL succeed; ONLY the
/// countered-PEER-count read fails (a 4th DISTINCT fault-seam token,
/// `OPENLORE_VIEWER_FAIL_COUNTERED_PEER_COUNT`, so the PEER count fails INDEPENDENTLY of the
/// own count), so BOTH the landing summary and the `/peer-claims` header render the missing
/// marker "(— countered)" while the peer-claims "4" + the slice-18 own "(3 countered)" + the
/// other counts + the nav hub + the `/peer-claims` rows + slice-13 flags render, the page
/// staying a normal 200 (never a 5xx / blank / raw stack trace). The failed read maps to
/// `None` (`.ok()`), DISTINCT from a fabricated `Some(0)` → "(0 countered)".
///
/// SEEDING-SEAM NOTE (documented DISTILL choice, mirroring the slice-18 degrade precedent):
/// the slice-06/15 viewer harness holds ONE long-lived DuckDB connection taken at STARTUP, so
/// the existing `make_store_unreadable` lock would refuse STARTUP rather than exercise a
/// MID-REQUEST per-count read failure. There is NO readily-available mid-request per-count
/// read-failure seam in the slice-06/15 harness. Per the DISTILL guidance, the OBSERVABLE
/// missing-marker contract (a failed countered-peer-count read → "(— countered)" while the
/// sibling counts + rows render, page 200) is scaffolded against a TEST-ONLY effect-shell
/// fault seam (the `OPENLORE_VIEWER_FAIL_COUNTERED_PEER_COUNT` env var, threaded by
/// `start_inner` — a 4th DISTINCT token from the slice-18 `OPENLORE_VIEWER_FAIL_COUNTERED_
/// COUNT` so the PEER count degrades independently); the SUCCESSFUL-zero distinction is fully
/// exercisable today via `seed_landing_store_no_peer_claim_countered`. DELIVER materializes
/// the per-count fault seam (a `#[cfg(debug_assertions)]`-gated, release-forbidden,
/// xtask-guarded effect-shell branch substituting `Err(StoreReadError)` for the REAL
/// `count_countered_peer_claims()` read on BOTH the `/` and `/peer-claims` handlers, appended
/// to the xtask `VIEWER_FAIL_SEAM_TOKENS` guard) with the SAME observable target — exactly as
/// slice-18 materialized `OPENLORE_VIEWER_FAIL_COUNTERED_COUNT`. Until then the scenario panics
/// at the `todo!()` `start_inner` body (slice-06) → RED MISSING_FUNCTIONALITY, never BROKEN.
///
/// SCAFFOLD: true (slice-19).
pub fn start_viewer_with_failing_countered_peer_count(env: &TestEnv) -> ViewerServer {
    ViewerServer::start_inner(
        env, None, None, None, false, false, false, true, false, false,
    )
}

/// Assert the LANDING render shows the countered-PEER count "(`n` countered)" beside the
/// peer-claims line (US-PC-001 — the headline "4 peer claims (1 countered)"). Universe
/// (Mandate 8 — port-exposed rendered surface): the rendered body contains the exact
/// parenthetical `"({n} countered)"` (the REUSED `render_countered(Some(n))` output, ADR-056
/// D3). Scans the OBSERVABLE HTML the operator's browser shows; never an internal
/// `LandingSummary` field. The caller separately asserts the peer-claims "4" still renders
/// (the count is additive, never a re-weight — C-4) + the slice-18 own line is untouched.
///
/// NOTE: the slice-18 own line ALSO renders a `"(N countered)"` parenthetical on the landing
/// (the own count). The headline seeds keep the peer count (1) DISTINCT from the own count
/// (3) so a `"(1 countered)"` scan unambiguously targets the peer line; the
/// `assert_landing_own_line_untouched` companion pins the own "(3 countered)" still renders.
///
/// SCAFFOLD: true (slice-19).
pub fn assert_landing_peer_countered_count(body: &str, n: usize) {
    // The landing renders BOTH the slice-18 own "(N countered)" AND the slice-19 peer
    // "(N countered)". To target the PEER count unambiguously (not the own line's
    // parenthetical), scan the count at the PEER-LINE position: the rendered shape is
    // "<peer total> peer claims (<n> countered)" (the slice-18 own line is the SEPARATE
    // "<own total> own claims (<own countered> countered)"). We assert the "peer claims (N
    // countered)" adjacency — so a bare "(0 countered)" from the own line cannot satisfy a
    // peer assert vacuously (No Fixture Theater). The exact whitespace/markup between
    // "peer claims" and the parenthetical is DELIVER's render decision; we tolerate a single
    // space (the headline copy) and fall back to a same-line scan that still requires the
    // "peer claims" label to PRECEDE the parenthetical.
    assert_countered_count_beside_label(
        body,
        "peer claims",
        n,
        "US-PC-001 — \"4 peer claims (1 countered)\"",
    );
}

/// Assert the rendered landing body shows "(`n` countered)" at the count position of the
/// surface labelled `label` ("peer claims" or "own claims") — i.e. the FIRST
/// "(<token> countered)" parenthetical that FOLLOWS the `label` text precedes any later
/// surface label. This disambiguates the TWO countered parentheticals the landing renders
/// (slice-18 own + slice-19 peer) so a peer assert cannot be satisfied vacuously by the own
/// line's parenthetical, and vice-versa (No Fixture Theater). Universe (Mandate 8 —
/// port-exposed rendered surface): the substring window from `label` to the next surface
/// boundary contains exactly "(`n` countered)". Scans the OBSERVABLE HTML; never an internal
/// `LandingSummary` field.
pub(crate) fn assert_countered_count_beside_label(
    body: &str,
    label: &str,
    n: usize,
    headline: &str,
) {
    let label_pos = body.find(label).unwrap_or_else(|| {
        panic!(
            "the landing summary must label the {label:?} count so the {label:?} countered \
             count can be read at its position ({headline}); body was:\n{body}"
        )
    });
    // The window from the label to the END of body (the parenthetical the render appends
    // immediately after the count for THIS surface is the FIRST "(… countered)" after the
    // label). Extract the first countered parenthetical in that window.
    let window = &body[label_pos..];
    let found = extract_countered_parenthetical(window).unwrap_or_else(|| {
        panic!(
            "the landing summary must show a countered count beside the {label:?} count \
             ({headline}); no \"(… countered)\" parenthetical followed {label:?}; body \
             was:\n{body}"
        )
    });
    assert_eq!(
        found,
        n.to_string(),
        "the {label:?} countered count must be \"({n} countered)\" at the {label:?} position \
         ({headline}); found \"({found} countered)\" instead; body was:\n{body}"
    );
}

/// Assert the LANDING render shows the MISSING-marker "(— countered)" for the countered-PEER
/// count (a FAILED read, ADR-056 D4 / C-5), DISTINCT from a successful "(0 countered)".
/// Universe (port-exposed rendered surface): the rendered body contains the exact
/// `"(— countered)"` parenthetical (the `render_countered(None)` output). We scan the
/// COUNTERED-COUNT POSITION, NOT the bare marker (the chrome title's em-dash would collide).
/// Used by the failed-read degrade scenario (Theme 4). The caller separately asserts the
/// peer-claims count + the slice-18 own line still render + the page is 200 (the degrade is
/// per-count, independent — the PEER count fails via the 4th distinct fault-seam token).
///
/// SCAFFOLD: true (slice-19).
pub fn assert_landing_peer_countered_missing(body: &str) {
    // Scan the count at the PEER-LINE position (the slice-18 own line legitimately renders its
    // own "(N countered)" — a failed PEER read must NOT be confused with the own count). The
    // peer-line parenthetical must be the missing marker "(— countered)".
    let label = "peer claims";
    let label_pos = body.find(label).unwrap_or_else(|| {
        panic!(
            "the landing summary must still label the {label:?} count even when its read \
             FAILED (the surface is present, only the number is missing); body was:\n{body}"
        )
    });
    let window = &body[label_pos..];
    let found = extract_countered_parenthetical(window).unwrap_or_else(|| {
        panic!(
            "a FAILED countered-peer-count read must render the missing-marker beside the \
             {label:?} count; no \"(… countered)\" parenthetical followed {label:?}; body \
             was:\n{body}"
        )
    });
    assert_eq!(
        found, COUNTERED_MISSING_MARKER,
        "a FAILED countered-peer-count read must render the missing-marker \
         \"({COUNTERED_MISSING_MARKER} countered)\" at the {label:?} position — DISTINCT from a \
         fabricated \"(0 countered)\" (ADR-056 D4 / C-5); found \"({found} countered)\" instead; \
         body was:\n{body}"
    );
}

/// Assert the `/peer-claims` HEADER render shows the countered-PEER count "(`n` countered)" —
/// the SAME helper output the landing renders (US-PC-002, single source — ADR-056 D3).
/// Universe (port-exposed rendered surface): the rendered `/peer-claims` body contains the
/// exact `"({n} countered)"` parenthetical in the header region (near the "Peer Claims"
/// heading + read-only notice). The caller separately asserts the list rows / order / paging /
/// origin + slice-13 flags are byte-identical to the no-header-count baseline (the header
/// count is additive, never a re-order/filter/re-weight — C-4 / WD-PC-9).
///
/// SCAFFOLD: true (slice-19).
pub fn assert_peer_claims_header_countered_count(body: &str, n: usize) {
    let needle = format!("({n} countered)");
    assert!(
        body.contains(&needle),
        "the `/peer-claims` list header must show the countered-peer count {needle:?} (the SAME \
         single-source count the landing shows, US-PC-002 / ADR-056 D3); body was:\n{body}"
    );
}

/// Assert the `/peer-claims` HEADER render shows the MISSING-marker "(— countered)" for the
/// countered-PEER count (a FAILED read, ADR-056 D4 / C-5) while the list rows still render.
/// Universe (port-exposed rendered surface): the rendered `/peer-claims` body contains the
/// exact `"(— countered)"` parenthetical, NOT a fabricated "(0 countered)". Used by the
/// `/peer-claims` failed-read degrade scenario (Theme 4). The caller separately asserts the
/// list rows + slice-13 per-row flags still render + the page is 200.
///
/// SCAFFOLD: true (slice-19).
pub fn assert_peer_claims_header_countered_missing(body: &str) {
    let needle = format!("({COUNTERED_MISSING_MARKER} countered)");
    assert!(
        body.contains(&needle),
        "a FAILED countered-peer-count read on `/peer-claims` must render the missing-marker at \
         the header count position {needle:?} — DISTINCT from a fabricated \"(0 countered)\" \
         (ADR-056 D4 / C-5); body was:\n{body}"
    );
    assert!(
        !body.contains("(0 countered)"),
        "a FAILED countered-peer-count read on `/peer-claims` must NOT fabricate \
         \"(0 countered)\" (C-5); body was:\n{body}"
    );
}

/// Assert the LANDING "(N countered)" peer count EQUALS the `/peer-claims` header
/// "(N countered)" count for the SAME store (US-PC-002 single-source consistency — WD-PC-8 /
/// R-PC-6). The REUSED `render_countered` helper renders the SAME number on both surfaces;
/// this pins the equality on the OBSERVABLE rendered surfaces (Mandate 8). Universe
/// (port-exposed): the `"(N countered)"` parenthetical extracted from the `/peer-claims` body
/// (which carries ONLY the peer count — no own count on that route) matches the SAME
/// parenthetical on the landing PEER line. A divergence is an UNSHIPPABLE single-source
/// breach (the two orientation surfaces must agree).
///
/// IMPLEMENTATION NOTE: the `/peer-claims` route renders ONLY the peer countered count, so
/// `extract_countered_parenthetical(peer_body)` yields the peer number directly. The landing
/// renders BOTH the slice-18 own "(N countered)" AND the slice-19 peer "(N countered)"; rather
/// than positionally disambiguate, this assert pins that the `/peer-claims` peer number is
/// PRESENT on the landing — the strong single-source equality — leaving the slice-18 own line
/// to `assert_landing_own_line_untouched`. The headline seeds keep peer (1) ≠ own (3) so the
/// presence check is unambiguous.
///
/// SCAFFOLD: true (slice-19).
pub fn assert_landing_and_peer_claims_countered_consistent(
    landing_body: &str,
    peer_claims_body: &str,
) {
    let peer_count = extract_countered_parenthetical(peer_claims_body).unwrap_or_else(|| {
        panic!(
            "assert_landing_and_peer_claims_countered_consistent: the `/peer-claims` body must \
             carry a \"(N countered)\" parenthetical to compare; body was:\n{peer_claims_body}"
        )
    });
    let needle = format!("({peer_count} countered)");
    assert!(
        landing_body.contains(&needle),
        "the `/peer-claims` header \"({peer_count} countered)\" must ALSO appear on the landing \
         PEER line for the same store (single source — WD-PC-8 / R-PC-6); the two orientation \
         surfaces diverged. landing body was:\n{landing_body}"
    );
}

/// Assert the slice-18 OWN line "12 own claims (3 countered)" renders UNTOUCHED on the landing
/// — the slice-19 peer count must NOT re-touch / re-weight / blank the slice-18 own surface
/// (BR-PC-4 / WD-PC-7 — own+peer completion, peer-only, no third dimension). Universe
/// (port-exposed rendered surface): the rendered landing body contains the own-claims label +
/// count "12" AND the slice-18 own "(3 countered)" parenthetical. Used by the no-re-weight
/// scenario, the independent-degrade scenario (the own count survives the peer count's
/// failure), and the PC-INV-OwnUntouched gold. Reuses the slice-17/18 own count consts.
///
/// SCAFFOLD: true (slice-19).
pub fn assert_landing_own_line_untouched(body: &str) {
    // The slice-18 own line still labels + counts the OWN claims ("12 own claims").
    assert_landing_shows_count(body, "own claims", LANDING_OWN_CLAIMS);
    // AND the slice-18 own "(3 countered)" parenthetical still renders at the OWN-line position
    // (untouched by the peer count — independent sibling). Position-aware so the peer line's
    // parenthetical cannot satisfy it vacuously.
    assert_countered_count_beside_label(
        body,
        "own claims",
        COUNTERED_OWN_CLAIMS,
        "BR-PC-4 / WD-PC-7 — \"12 own claims (3 countered)\" untouched",
    );
}
