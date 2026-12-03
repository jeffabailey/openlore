use super::*;

// =============================================================================
// slice-13 (viewer-counter-flags-graph-surfaces; DISTILL) — the SAME neutral
// "Countered" presence flag (slice-11/12 `COUNTERED_PRESENCE_FLAG`, REUSED
// verbatim) extended to the OTHER two LOCAL surfaces the operator scans: the
// FEDERATED `/peer-claims` list (US-CF-002) and the GRAPH-TRAVERSAL `/project` +
// `/philosophy` EDGE surveys (US-CF-003). REUSES the slice-12
// `StoreReadPort::counter_presence_for(&[cid]) -> HashSet<String>` batch read
// (ADR-048 / ADR-049) — NO new read method. `/score` is OUT (deferred slice-14).
//
// The flag is render-only `<a href="/claims/{cid}">Countered</a>` navigation
// TEXT (one-hop link to the slice-11 thread), PRESENCE-only (a row/edge countered
// by N authors shows ONE neutral marker, never "disputed by N"), and ADDITIVE: it
// NEVER re-orders the peer list / paging, and on the edge surfaces NEVER changes
// the `group_by` grouping, group order, edge order, deduped contributor list, or
// any cross-link (I-CF-2 / I-CF-9 shown-never-applied). An un-countered row/edge
// renders byte-identically to slice-06 (`/peer-claims`) / slice-10 (traversal).
//
// Seeding drives the PRODUCTION paths (Pillar 3 / BR-VIEW-4): peer claims +
// survey edges land via `peer add` + `peer pull` (REUSING `seed_peer_claims_via_
// pull` / `seed_project_survey_trail` / `seed_philosophy_survey_trail`); the
// COUNTER targeting a row/edge's CID lands via a DISTINCT peer's
// `build_verifiable_peer_counter_record` + `peer add` + `peer pull` (so its
// `counters` reference lands in `peer_claim_references` with
// `referenced_cid == <target cid>`, the peer arm of the UNION-ALL). NO
// hand-inserted store rows. The presence read is LOCAL (DB-index only); NO network
// seam on any of these three routes (offline by construction, I-CF-5).
//
// Layer placement (Mandate 9/11): every slice-13 scenario is a layer-3/layer-5
// subprocess + real-I/O test — EXAMPLE-only. The sad/edge paths (none-countered,
// multi-counter, mixed survey) are enumerated explicitly, never PBT-generated at
// this layer. The strict 1-query N+1 bound is a DELIVER `adapter-duckdb`
// unit/property assertion (REUSED slice-12 read); at this subprocess AT layer the
// N+1 guard is asserted via its behavioral proxy (a survey of MANY edges across
// MANY groups flags the countered subset correctly in ONE request).
//
// Mandate 7 RED scaffolds (ADR-025): every seed + assert below is `todo!()` —
// it COMPILES now (signatures resolve so the AT files build), then PANICS at
// runtime → classifies RED (MISSING_FUNCTIONALITY), NOT BROKEN. They stay RED
// until DELIVER's per-scenario RED→GREEN→COMMIT cycles.
// =============================================================================

/// The handle a `/peer-claims` flag seed returns: every peer-claim CID on the page
/// (in the slice-06 `/peer-claims` rendered order), split into the COUNTERED subset
/// (rows that MUST carry the "Countered" marker linking to `/claims/{cid}`) and the
/// UN-COUNTERED subset (rows that MUST carry NO marker). Mirrors [`SeededClaimsList`]
/// for the federated surface.
#[derive(Debug, Clone)]
pub struct SeededPeerClaimsList {
    /// Every peer-claim CID on the page, in the slice-06 `/peer-claims` rendered
    /// order. The no-regression gold pins this order byte-identical with the flag.
    pub ordered_cids: Vec<String>,
    /// The subset of `ordered_cids` whose claim has >= 1 counter — each row MUST carry
    /// the neutral "Countered" marker linking to `/claims/{cid}` (US-CF-002).
    pub countered_cids: Vec<String>,
    /// The subset of `ordered_cids` with NO counter — each row MUST carry NO marker
    /// and no "0 counters" noise (US-CF-002 no-noise).
    pub uncountered_cids: Vec<String>,
    /// The peer DID whose claims populate the list (the row-origin column must keep
    /// showing this DID verbatim beside any flag — US-CF-002 origin-unchanged AC).
    pub peer_did: String,
}

/// The handle a traversal-survey flag seed returns (`/project` or `/philosophy`):
/// every EDGE CID across the WHOLE survey (the UNION of every `EdgeRow.cid` across
/// every `EdgeGroup`, the flatten point of ADR-050), split into the COUNTERED subset
/// (edges that MUST carry the marker in their UNCHANGED group + position) and the
/// UN-COUNTERED subset (edges that MUST render exactly as slice-10). `entity` is the
/// traversal target the scenario queries (`?subject=` for `/project`, `?object=` for
/// `/philosophy`).
#[derive(Debug, Clone)]
pub struct SeededSurveyEdges {
    /// The traversal target the scenario queries (`subject` for `/project`,
    /// `object` for `/philosophy`).
    pub entity: String,
    /// Every edge CID across the whole survey, in the slice-10 rendered (grouped)
    /// order. The no-regression gold pins grouping/edge-order byte-identical with the
    /// flag (I-CF-9).
    pub ordered_cids: Vec<String>,
    /// The subset of `ordered_cids` whose claim has >= 1 counter — each edge MUST carry
    /// the neutral "Countered" marker in its UNCHANGED group + position (US-CF-003).
    pub countered_cids: Vec<String>,
    /// The subset of `ordered_cids` with NO counter — each edge MUST render exactly as
    /// slice-10 (no marker, no noise; US-CF-003).
    pub uncountered_cids: Vec<String>,
}

/// Read every PEER-claim CID from the env's REAL `peer_claims` table in the EXACT
/// slice-06 `/peer-claims` list render order (mirrors the production
/// `list_peer_claims` ordering). The slice-13 `/peer-claims` flag seeds return their
/// CIDs in this order so a scenario can address rows by their rendered position + the
/// no-regression gold can pin order byte-identity. Read-only; opens a SECOND
/// short-lived connection. The sibling of [`read_own_claim_cids_in_list_order`] for
/// the FEDERATED surface.
///
/// SCAFFOLD: true (slice-13).
pub fn read_peer_claim_cids_in_list_order(env: &TestEnv) -> Vec<String> {
    let db_path = env.duckdb_path();
    let conn = duckdb::Connection::open(&db_path).unwrap_or_else(|err| {
        panic!(
            "open DuckDB at {} for peer_claims list-order cid read: {err}",
            db_path.display()
        )
    });
    // Mirror the production `DuckDbStoreReadAdapter::list_peer_claims` order
    // (`composed_at DESC, cid`) so the returned CIDs match the rendered row order.
    let mut stmt = conn
        .prepare("SELECT cid FROM peer_claims ORDER BY composed_at DESC, cid")
        .unwrap_or_else(|err| panic!("prepare peer_claims list-order cid read: {err}"));
    let rows = stmt
        .query_map([], |row| row.get::<_, String>(0))
        .unwrap_or_else(|err| panic!("query peer_claims cids in list order: {err}"));
    rows.map(|r| r.expect("decode peer_claims cid")).collect()
}

/// Read every EDGE CID a traversal survey is built from, in the slice-10 grouped
/// render order — the UNION of every edge's claim CID across every `EdgeGroup` (the
/// `subject`-survey for `/project`, the `object`-survey for `/philosophy`). Reads the
/// SAME `claims` U `peer_claims` rows the production `query_project_survey` /
/// `query_philosophy_survey` return, in the SAME order, so the slice-13 traversal flag
/// seeds can return the EXACT edge CID set + order (ADR-050: the survey rows ARE the
/// flat union of every future-group edge). `dimension` selects the survey: `"project"`
/// keys on `subject == entity`, `"philosophy"` keys on `object == entity`. Read-only.
///
/// SCAFFOLD: true (slice-13).
pub fn read_survey_edge_cids_in_render_order(
    env: &TestEnv,
    dimension: &str,
    entity: &str,
) -> Vec<String> {
    // Mirror the production `query_survey` engine (adapter-duckdb): own `claims` UNION
    // ALL local `peer_claims`, filtered by the survey dimension, ORDERED by the OTHER
    // dimension then `source_table, cid` — the SAME flat union + order the viewer's
    // `query_project_survey` / `query_philosophy_survey` return and `group_by` then
    // groups in render order (ADR-050: the survey rows ARE the flat union of every
    // future-group edge). `"project"` keys on `subject == entity` (groups by `object`);
    // `"philosophy"` keys on `object == entity` (groups by `subject`).
    let (filter_col, order_col) = match dimension {
        "project" => ("subject", "object"),
        "philosophy" => ("object", "subject"),
        other => panic!(
            "read_survey_edge_cids_in_render_order: dimension must be \"project\" or \
             \"philosophy\", got {other:?}"
        ),
    };
    let db_path = env.duckdb_path();
    let conn = duckdb::Connection::open(&db_path).unwrap_or_else(|err| {
        panic!(
            "open DuckDB at {} for survey edge-cid read: {err}",
            db_path.display()
        )
    });
    let sql = format!(
        "SELECT cid FROM ( \
           SELECT c.cid AS cid, c.{order_col} AS order_col, 'Own' AS source_table \
           FROM claims c WHERE c.{filter_col} = ? \
           UNION ALL \
           SELECT pc.cid AS cid, pc.{order_col} AS order_col, 'Peer' AS source_table \
           FROM peer_claims pc WHERE pc.{filter_col} = ? \
         ) ORDER BY order_col, source_table, cid"
    );
    let mut stmt = conn
        .prepare(&sql)
        .unwrap_or_else(|err| panic!("prepare survey edge-cid read: {err}"));
    let rows = stmt
        .query_map(duckdb::params![entity, entity], |row| {
            row.get::<_, String>(0)
        })
        .unwrap_or_else(|err| panic!("query survey edge cids for {entity}: {err}"));
    rows.map(|r| r.expect("decode survey edge cid")).collect()
}

/// Seed a FEDERATED `/peer-claims` page with EXACTLY ONE countered peer claim among
/// several un-countered peer claims (the CF-1 walking-skeleton + CF-2/CF-4/CF-INV-*
/// fixture). The countered peer claim is countered by a DISTINCT peer (Tobias) — so
/// the presence read exercises the `peer_claim_references` arm of the UNION-ALL —
/// pulled via the PRODUCTION `peer add` + `peer pull` federation path; the rest are
/// plain pulled peer claims. ALL rows land in the SAME local store `openlore ui` reads
/// (Pillar 3 / BR-VIEW-4). Returns the [`SeededPeerClaimsList`] so the scenario
/// addresses the exact countered + un-countered rows + the peer-origin DID.
///
/// SCAFFOLD: true (slice-13) — DELIVER materializes it by: (1) pulling several plain
/// peer claims from a surveyed peer (REUSE `seed_peer_claims_via_pull`) whose rows land
/// in `peer_claims`; (2) recovering ONE of those peer-claim CIDs as the counter target;
/// (3) a DISTINCT peer (Tobias) authoring a verifiable `counters`-referencing record
/// targeting that CID (`build_verifiable_peer_counter_record` + `peer add` +
/// `peer pull`) so it lands in `peer_claim_references` with `referenced_cid ==
/// target_cid`; (4) recovering every peer-claim CID in the slice-06 list order
/// (`read_peer_claim_cids_in_list_order`) and splitting the ONE countered + the rest.
pub fn seed_peer_claims_one_countered(env: &TestEnv) -> SeededPeerClaimsList {
    // STEP 1 — build BOTH peers' verifiable wire records UP FRONT, holding each `PeerPds`
    // ALIVE for the whole function so a SINGLE `peer pull` over BOTH peers succeeds (pulling
    // one peer at a time would leave the other's now-dropped PDS unreachable and fail the
    // pull). Rachel is the SURVEYED peer hosting several plain claims (the `/peer-claims`
    // rows); Tobias is the DISTINCT peer hosting a COUNTER referencing ONE of Rachel's
    // claims. Rachel's target CID is DETERMINISTIC (the pull pipeline recomputes the SAME
    // CID the builder computes), so Tobias's counter can reference it before either is
    // pulled.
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
        ],
    );
    // Counter Rachel's FIRST surveyed claim — its deterministic CID is the counter target.
    let target_cid = rachel_records
        .first()
        .expect("seed_peer_claims_one_countered: Rachel's first surveyed record")
        .rkey
        .clone();

    let tobias_seed = [9u8; 32];
    let (tobias_record, tobias_pubkey_hex) = build_verifiable_peer_counter_record(
        COUNTER_AUTHOR_TOBIAS,
        tobias_seed,
        &target_cid,
        Some(COUNTER_PEER_REASON_VERBATIM),
    );

    let rachel_pds = PeerPds::for_peer(surveyed_peer, rachel_records);
    let tobias_pds = PeerPds::for_peer(COUNTER_AUTHOR_TOBIAS, vec![tobias_record]);

    // STEP 2 — subscribe to BOTH peers via the real `peer add` verb (resolver wired per
    // peer), then `peer pull` BOTH in ONE invocation while both PDS are alive. The
    // production pull pipeline verifies each record, recomputes its CID, and writes
    // `peer_claims` (+ `peer_claim_references` for Tobias's `counters` reference, landing
    // with `referenced_cid == target_cid` — the peer arm of the UNION-ALL the presence
    // read exercises).
    for (did, pds) in [
        (surveyed_peer, &rachel_pds),
        (COUNTER_AUTHOR_TOBIAS, &tobias_pds),
    ] {
        let added =
            run_openlore_with_peer_resolver(env, &["peer", "add", did], did, pds.endpoint_url());
        assert_eq!(
            added.status, 0,
            "seed_peer_claims_one_countered: peer add for {did} must succeed;\n\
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
        "seed_peer_claims_one_countered: peer pull must succeed;\n\
         --- stdout ---\n{}\n--- stderr ---\n{}",
        pulled.stdout, pulled.stderr
    );

    // STEP 3 — recover the SURVEYED peer's claim CIDs; split the ONE countered target +
    // the rest un-countered. (The un-countered set is Rachel's OTHER claims — NOT Tobias's
    // counter row, which is the disagreement itself, not one of the rows under scrutiny.)
    let surveyed_cids = read_peer_claim_cids_for(env, surveyed_peer);
    assert!(
        surveyed_cids.contains(&target_cid),
        "seed_peer_claims_one_countered: the countered target CID {target_cid:?} must be \
         among the surveyed peer's claims; got {surveyed_cids:?}"
    );
    let uncountered_cids = surveyed_cids
        .iter()
        .filter(|cid| *cid != &target_cid)
        .cloned()
        .collect::<Vec<_>>();

    // Every peer-claim CID in the slice-06 `/peer-claims` render order (for the
    // no-regression gold). Includes Tobias's counter row + Rachel's rows.
    let ordered_cids = read_peer_claim_cids_in_list_order(env);

    SeededPeerClaimsList {
        ordered_cids,
        countered_cids: vec![target_cid],
        uncountered_cids,
        peer_did: surveyed_peer.to_string(),
    }
}

/// Seed a FEDERATED `/peer-claims` page where ONE peer claim is countered by TWO
/// DISTINCT authors (the CF presence-only GOLD fixture; I-CF-3 / KPI-AV-2). Two
/// distinct peers each author a verifiable `counters`-referencing record targeting the
/// SAME peer-claim CID, delivered through the PRODUCTION `peer add` + `peer pull`
/// federation path, so BOTH land in `peer_claim_references` with the SAME
/// `referenced_cid`. The `counter_presence_for` UNION-ALL DISTINCT collapses the two
/// distinct-author counters of the SAME CID to ONE presence membership → the row
/// carries EXACTLY ONE neutral "Countered" marker (never "disputed by 2"). Returns the
/// [`SeededPeerClaimsList`] whose single `countered_cids` entry is the twice-countered
/// peer row.
///
/// SCAFFOLD: true (slice-13) — adapts `seed_claims_list_target_two_counters_distinct_
/// authors` to the FEDERATED surface (the target is a PEER claim on `/peer-claims`).
pub fn seed_peer_claims_target_two_counters_distinct_authors(
    env: &TestEnv,
) -> SeededPeerClaimsList {
    // STEP 1 — build the SURVEYED peer's (Rachel's) plain claims + BOTH distinct COUNTER
    // authors' verifiable records UP FRONT, holding every `PeerPds` ALIVE for the whole
    // function so a SINGLE `peer pull` over all three peers succeeds. Rachel hosts the
    // `/peer-claims` rows; Tobias and Maria are the TWO DISTINCT counter authors, each
    // referencing the SAME Rachel-claim CID (the twice-countered target). Rachel's target
    // CID is DETERMINISTIC (the pull pipeline recomputes the SAME CID the builder computes),
    // so both counters can reference it before any record is pulled.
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
        ],
    );
    // Counter Rachel's FIRST surveyed claim — its deterministic CID is the shared target of
    // BOTH distinct-author counters.
    let target_cid = rachel_records
        .first()
        .expect("seed_peer_claims_target_two_counters_distinct_authors: Rachel's first record")
        .rkey
        .clone();

    // TWO DISTINCT counter authors (Tobias + Maria), each authoring a verifiable
    // `counters`-referencing record targeting the SAME `target_cid` (ADR-015). Both land in
    // `peer_claim_references` with the SAME `referenced_cid` — two DISTINCT authors, one
    // referenced CID. The `counter_presence_for` UNION-ALL DISTINCT collapses them to ONE
    // presence membership → ONE flag.
    let tobias_seed = [9u8; 32];
    let (tobias_record, tobias_pubkey_hex) = build_verifiable_peer_counter_record(
        COUNTER_AUTHOR_TOBIAS,
        tobias_seed,
        &target_cid,
        Some(COUNTER_PEER_REASON_VERBATIM),
    );
    let maria_did = "did:plc:maria-test";
    let maria_seed = [11u8; 32];
    let (maria_record, maria_pubkey_hex) = build_verifiable_peer_counter_record(
        maria_did,
        maria_seed,
        &target_cid,
        Some(COUNTER_REASON_VERBATIM),
    );

    let rachel_pds = PeerPds::for_peer(surveyed_peer, rachel_records);
    let tobias_pds = PeerPds::for_peer(COUNTER_AUTHOR_TOBIAS, vec![tobias_record]);
    let maria_pds = PeerPds::for_peer(maria_did, vec![maria_record]);

    // STEP 2 — subscribe to ALL THREE peers via the real `peer add` verb (resolver wired per
    // peer), then `peer pull` ALL in ONE invocation while every PDS is alive. The production
    // pull pipeline verifies each record, recomputes its CID, and writes `peer_claims` (+
    // `peer_claim_references` for BOTH counters, each landing with
    // `referenced_cid == target_cid`).
    for (did, pds) in [
        (surveyed_peer, &rachel_pds),
        (COUNTER_AUTHOR_TOBIAS, &tobias_pds),
        (maria_did, &maria_pds),
    ] {
        let added =
            run_openlore_with_peer_resolver(env, &["peer", "add", did], did, pds.endpoint_url());
        assert_eq!(
            added.status, 0,
            "seed_peer_claims_target_two_counters_distinct_authors: peer add for {did} must \
             succeed;\n--- stdout ---\n{}\n--- stderr ---\n{}",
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
            PeerSeam {
                peer_did: maria_did,
                peer_endpoint: maria_pds.endpoint_url(),
                peer_pubkey_hex: &maria_pubkey_hex,
            },
        ],
    );
    assert_eq!(
        pulled.status, 0,
        "seed_peer_claims_target_two_counters_distinct_authors: peer pull must succeed;\n\
         --- stdout ---\n{}\n--- stderr ---\n{}",
        pulled.stdout, pulled.stderr
    );

    // STEP 3 — recover the SURVEYED peer's claim CIDs; split the ONE twice-countered target +
    // the rest un-countered. (The two counters live under Tobias + Maria in `peer_claims`,
    // NOT under Rachel — so the surveyed set is exactly Rachel's three rows.)
    let surveyed_cids = read_peer_claim_cids_for(env, surveyed_peer);
    assert!(
        surveyed_cids.contains(&target_cid),
        "seed_peer_claims_target_two_counters_distinct_authors: the twice-countered target \
         CID {target_cid:?} must be among the surveyed peer's claims; got {surveyed_cids:?}"
    );
    let uncountered_cids = surveyed_cids
        .iter()
        .filter(|cid| *cid != &target_cid)
        .cloned()
        .collect::<Vec<_>>();

    // Every peer-claim CID in the slice-06 `/peer-claims` render order (for the
    // no-regression gold). Includes both counter rows + Rachel's rows.
    let ordered_cids = read_peer_claim_cids_in_list_order(env);

    SeededPeerClaimsList {
        ordered_cids,
        countered_cids: vec![target_cid],
        uncountered_cids,
        peer_did: surveyed_peer.to_string(),
    }
}

/// Seed a FEDERATED `/peer-claims` page with NO counters at all (the CF no-noise
/// fixture): several plain pulled peer claims, NOTHING references any of them as a
/// counter, so `counter_presence_for` returns the EMPTY set and the list renders
/// byte-identically to slice-06. Returns the [`SeededPeerClaimsList`] with an EMPTY
/// `countered_cids` (every CID is in `uncountered_cids`).
///
/// SCAFFOLD: true (slice-13).
pub fn seed_peer_claims_none_countered(env: &TestEnv) -> SeededPeerClaimsList {
    // Pull several PLAIN peer claims from ONE surveyed peer (Rachel) via the PRODUCTION
    // `peer add` + `peer pull` federation path — NOTHING counters any of them, so
    // `counter_presence_for` returns the EMPTY set and the list renders byte-identically
    // to slice-06. NO counter is authored, NO second peer is added/pulled.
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
        "seed_peer_claims_none_countered: peer add for {surveyed_peer} must succeed;\n\
         --- stdout ---\n{}\n--- stderr ---\n{}",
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
        "seed_peer_claims_none_countered: peer pull must succeed;\n\
         --- stdout ---\n{}\n--- stderr ---\n{}",
        pulled.stdout, pulled.stderr
    );

    // Recover every peer-claim CID in the slice-06 `/peer-claims` render order. With no
    // counter authored, EVERY row is un-countered: countered_cids is EMPTY and every CID
    // lands in uncountered_cids.
    let ordered_cids = read_peer_claim_cids_in_list_order(env);
    let uncountered_cids = ordered_cids.clone();

    SeededPeerClaimsList {
        ordered_cids,
        countered_cids: Vec::new(),
        uncountered_cids,
        peer_did: surveyed_peer.to_string(),
    }
}

/// Seed a `/project?subject=<entity>` survey with EXACTLY ONE countered edge among
/// several un-countered edges spread across the survey's groups (the CF-3 walking
/// fixture for the EDGE surface). The surveyed edges are authored by Rachel via
/// `seed_project_survey_trail` (REUSED, landing in `peer_claims`); ONE edge's claim CID
/// is then countered by a DISTINCT peer (Tobias) via `build_verifiable_peer_counter_
/// record` + `peer add` + `peer pull` (landing in `peer_claim_references` with
/// `referenced_cid == that edge's cid`). ALL rows land in the SAME local store
/// `openlore ui` reads (Pillar 3 / I-GT-2). Returns the [`SeededSurveyEdges`] so the
/// scenario addresses the exact flagged edge in its unchanged group/position.
///
/// SCAFFOLD: true (slice-13) — DELIVER materializes it by: (1) seeding the project
/// survey (REUSE `seed_project_survey_trail` so >= 3 edges across groups land in
/// `peer_claims`); (2) recovering the survey's edge CIDs in render order
/// (`read_survey_edge_cids_in_render_order(env, "project", entity)`); (3) a DISTINCT
/// peer countering ONE of those edge CIDs; (4) splitting the ONE countered + the rest.
pub fn seed_project_survey_one_edge_countered(env: &TestEnv) -> SeededSurveyEdges {
    // STEP 1 — build BOTH peers' verifiable wire records UP FRONT, holding each `PeerPds`
    // ALIVE for the whole function so a SINGLE `peer pull` over BOTH peers succeeds (a
    // second pull after the first peer is already subscribed would re-resolve that peer
    // with no resolver wired and fail). Rachel is the SURVEYED contributor asserting the
    // SHARED project subject across THREE DISTINCT philosophies (so three
    // philosophies-embodied edges across three groups land in `peer_claims` — the LOCAL
    // `/project` survey rows, Pillar 3 / I-GT-2). Tobias is the DISTINCT peer hosting a
    // COUNTER referencing ONE of Rachel's edge claims. Rachel's target CID is DETERMINISTIC
    // (the pull pipeline recomputes the SAME CID the builder computes), so Tobias's counter
    // references it before either is pulled.
    let surveyed_project = "github:peer/rachel-cargo";
    let surveyed_author = COUNTER_TARGET_AUTHOR_RACHEL;
    let rachel_seed = [41u8; 32];
    let (rachel_records, rachel_pubkey_hex) = build_verifiable_peer_records_for_triples(
        surveyed_author,
        rachel_seed,
        &[
            (surveyed_project, TRAVERSAL_PHILOSOPHY_DEP_PINNING, 0.90),
            (
                surveyed_project,
                "org.openlore.philosophy.reproducible-builds",
                0.74,
            ),
            (
                surveyed_project,
                "org.openlore.philosophy.memory-safety",
                0.25,
            ),
        ],
    );
    // Counter Rachel's FIRST surveyed edge — its deterministic CID is the counter target.
    let target_cid = rachel_records
        .first()
        .expect("seed_project_survey_one_edge_countered: Rachel's first surveyed record")
        .rkey
        .clone();

    let tobias_seed = [9u8; 32];
    let (tobias_record, tobias_pubkey_hex) = build_verifiable_peer_counter_record(
        COUNTER_AUTHOR_TOBIAS,
        tobias_seed,
        &target_cid,
        Some(COUNTER_PEER_REASON_VERBATIM),
    );

    let rachel_pds = PeerPds::for_peer(surveyed_author, rachel_records);
    let tobias_pds = PeerPds::for_peer(COUNTER_AUTHOR_TOBIAS, vec![tobias_record]);

    // STEP 2 — subscribe to BOTH peers via the real `peer add` verb (resolver wired per
    // peer), then `peer pull` BOTH in ONE invocation while both PDS are alive. The
    // production pull pipeline verifies each record, recomputes its CID, and writes
    // `peer_claims` (+ `peer_claim_references` for Tobias's `counters` reference, landing
    // with `referenced_cid == target_cid` — the peer arm of the UNION-ALL the presence read
    // exercises).
    for (did, pds) in [
        (surveyed_author, &rachel_pds),
        (COUNTER_AUTHOR_TOBIAS, &tobias_pds),
    ] {
        let added =
            run_openlore_with_peer_resolver(env, &["peer", "add", did], did, pds.endpoint_url());
        assert_eq!(
            added.status, 0,
            "seed_project_survey_one_edge_countered: peer add for {did} must succeed;\n\
             --- stdout ---\n{}\n--- stderr ---\n{}",
            added.stdout, added.stderr
        );
    }
    let pulled = run_openlore_pull_multi(
        env,
        &["peer", "pull"],
        &[
            PeerSeam {
                peer_did: surveyed_author,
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
        "seed_project_survey_one_edge_countered: peer pull must succeed;\n\
         --- stdout ---\n{}\n--- stderr ---\n{}",
        pulled.stdout, pulled.stderr
    );

    // STEP 3 — recover the survey's edge CIDs in the slice-10 grouped render order (the
    // flat union of every EdgeRow.cid across every EdgeGroup — ADR-050's flatten point),
    // then split the ONE countered edge + the rest un-countered. (Tobias's counter row
    // carries a DIFFERENT subject, so it never appears in THIS project's survey.)
    let ordered_cids = read_survey_edge_cids_in_render_order(env, "project", surveyed_project);
    assert!(
        ordered_cids.contains(&target_cid),
        "seed_project_survey_one_edge_countered: the countered target CID {target_cid:?} \
         must be among the surveyed project's edges; got {ordered_cids:?}"
    );
    let uncountered_cids = ordered_cids
        .iter()
        .filter(|cid| *cid != &target_cid)
        .cloned()
        .collect::<Vec<_>>();

    SeededSurveyEdges {
        entity: surveyed_project.to_string(),
        ordered_cids,
        countered_cids: vec![target_cid],
        uncountered_cids,
    }
}

/// Seed a `/philosophy?object=<entity>` survey with a KNOWN countered subset across
/// several groups (the CF-3 SYMMETRIC fixture for the EDGE surface). The SYMMETRIC
/// mirror of [`seed_project_survey_one_edge_countered`], swapping subject<->object: the
/// surveyed edges are authored by Rachel via `seed_philosophy_survey_trail` (REUSED,
/// landing in `peer_claims`); a KNOWN subset of edge claim CIDs is then countered by a
/// DISTINCT peer (Tobias) via the federation path (landing in `peer_claim_references`).
/// Returns the [`SeededSurveyEdges`].
///
/// SCAFFOLD: true (slice-13).
pub fn seed_philosophy_survey_one_edge_countered(env: &TestEnv) -> SeededSurveyEdges {
    // The SYMMETRIC mirror of `seed_project_survey_one_edge_countered`, swapping
    // subject↔object: Rachel embodies the SHARED philosophy OBJECT across THREE DISTINCT
    // subjects (projects), so three projects-that-embody edges across the philosophy
    // survey's groups land in `peer_claims` (the LOCAL `/philosophy` survey rows, Pillar 3
    // / I-GT-2). Tobias is the DISTINCT peer hosting a COUNTER referencing ONE of Rachel's
    // edge claims. Rachel's target CID is DETERMINISTIC (the pull pipeline recomputes the
    // SAME CID the builder computes), so Tobias's counter references it before either is
    // pulled. Build BOTH peers' verifiable wire records UP FRONT, holding each `PeerPds`
    // ALIVE for the whole function so a SINGLE `peer pull` over BOTH peers succeeds.
    let surveyed_philosophy = TRAVERSAL_PHILOSOPHY_DEP_PINNING;
    let surveyed_author = COUNTER_TARGET_AUTHOR_RACHEL;
    let rachel_seed = [42u8; 32];
    let (rachel_records, rachel_pubkey_hex) = build_verifiable_peer_records_for_triples(
        surveyed_author,
        rachel_seed,
        &[
            (TRAVERSAL_PROJECT_NIXPKGS, surveyed_philosophy, 0.92),
            (TRAVERSAL_PROJECT_BAZEL, surveyed_philosophy, 0.85),
            ("github:rust-lang/cargo", surveyed_philosophy, 0.74),
        ],
    );
    // Counter Rachel's FIRST surveyed edge — its deterministic CID is the counter target.
    let target_cid = rachel_records
        .first()
        .expect("seed_philosophy_survey_one_edge_countered: Rachel's first surveyed record")
        .rkey
        .clone();

    let tobias_seed = [9u8; 32];
    let (tobias_record, tobias_pubkey_hex) = build_verifiable_peer_counter_record(
        COUNTER_AUTHOR_TOBIAS,
        tobias_seed,
        &target_cid,
        Some(COUNTER_PEER_REASON_VERBATIM),
    );

    let rachel_pds = PeerPds::for_peer(surveyed_author, rachel_records);
    let tobias_pds = PeerPds::for_peer(COUNTER_AUTHOR_TOBIAS, vec![tobias_record]);

    for (did, pds) in [
        (surveyed_author, &rachel_pds),
        (COUNTER_AUTHOR_TOBIAS, &tobias_pds),
    ] {
        let added =
            run_openlore_with_peer_resolver(env, &["peer", "add", did], did, pds.endpoint_url());
        assert_eq!(
            added.status, 0,
            "seed_philosophy_survey_one_edge_countered: peer add for {did} must succeed;\n\
             --- stdout ---\n{}\n--- stderr ---\n{}",
            added.stdout, added.stderr
        );
    }
    let pulled = run_openlore_pull_multi(
        env,
        &["peer", "pull"],
        &[
            PeerSeam {
                peer_did: surveyed_author,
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
        "seed_philosophy_survey_one_edge_countered: peer pull must succeed;\n\
         --- stdout ---\n{}\n--- stderr ---\n{}",
        pulled.stdout, pulled.stderr
    );

    // Recover the survey's edge CIDs in the slice-10 grouped render order (the flat union of
    // every EdgeRow.cid across every EdgeGroup — ADR-050's flatten point), then split the
    // ONE countered edge + the rest un-countered. (Tobias's counter row carries a DIFFERENT
    // object, so it never appears in THIS philosophy's survey.)
    let ordered_cids =
        read_survey_edge_cids_in_render_order(env, "philosophy", surveyed_philosophy);
    assert!(
        ordered_cids.contains(&target_cid),
        "seed_philosophy_survey_one_edge_countered: the countered target CID {target_cid:?} \
         must be among the surveyed philosophy's edges; got {ordered_cids:?}"
    );
    let uncountered_cids = ordered_cids
        .iter()
        .filter(|cid| *cid != &target_cid)
        .cloned()
        .collect::<Vec<_>>();

    SeededSurveyEdges {
        entity: surveyed_philosophy.to_string(),
        ordered_cids,
        countered_cids: vec![target_cid],
        uncountered_cids,
    }
}

/// Seed a `/project?subject=<entity>` survey where ONE edge is countered by TWO
/// DISTINCT authors (the EDGE presence-only GOLD fixture; I-CF-3 / KPI-GRAPH-2). Two
/// distinct peers each author a verifiable `counters`-referencing record targeting the
/// SAME edge claim CID via a single `peer pull`, so BOTH land in
/// `peer_claim_references` with the SAME `referenced_cid` → the DISTINCT read collapses
/// them to ONE presence membership → the edge carries EXACTLY ONE neutral marker in its
/// unchanged group/position (never "disputed by 2"). Returns the [`SeededSurveyEdges`]
/// whose single `countered_cids` entry is the twice-countered edge.
///
/// SCAFFOLD: true (slice-13).
pub fn seed_project_survey_edge_two_counters_distinct_authors(env: &TestEnv) -> SeededSurveyEdges {
    // Rachel is the SURVEYED contributor asserting the SHARED project subject across THREE
    // DISTINCT philosophies (three edges across three groups land in `peer_claims` — the
    // LOCAL `/project` survey rows, Pillar 3 / I-GT-2). TWO DISTINCT peers (Tobias + Uli)
    // each author a verifiable COUNTER referencing the SAME edge claim CID (Rachel's first
    // edge), so BOTH land in `peer_claim_references` with the SAME `referenced_cid` → the
    // DISTINCT read collapses them to ONE presence membership → the edge carries EXACTLY ONE
    // neutral marker (never "disputed by 2"). Build ALL THREE peers' records UP FRONT,
    // holding each `PeerPds` ALIVE so a SINGLE `peer pull` over all three succeeds.
    let surveyed_project = "github:peer/rachel-cargo";
    let surveyed_author = COUNTER_TARGET_AUTHOR_RACHEL;
    let rachel_seed = [41u8; 32];
    let (rachel_records, rachel_pubkey_hex) = build_verifiable_peer_records_for_triples(
        surveyed_author,
        rachel_seed,
        &[
            (surveyed_project, TRAVERSAL_PHILOSOPHY_DEP_PINNING, 0.90),
            (surveyed_project, TRAVERSAL_PHILOSOPHY_REPRO_BUILDS, 0.74),
            (
                surveyed_project,
                "org.openlore.philosophy.memory-safety",
                0.25,
            ),
        ],
    );
    // BOTH counters target Rachel's FIRST surveyed edge — its deterministic CID.
    let target_cid = rachel_records
        .first()
        .expect("seed_project_survey_edge_two_counters_distinct_authors: Rachel's first record")
        .rkey
        .clone();

    // TWO DISTINCT counter authors, each referencing the SAME target CID (distinct reasons
    // so they are genuinely two separate signed records, collapsed only by DISTINCT
    // referenced_cid — never merged into a count).
    let second_counter_author = "did:plc:uli-test";
    let tobias_seed = [9u8; 32];
    let (tobias_record, tobias_pubkey_hex) = build_verifiable_peer_counter_record(
        COUNTER_AUTHOR_TOBIAS,
        tobias_seed,
        &target_cid,
        Some(COUNTER_PEER_REASON_VERBATIM),
    );
    let uli_seed = [11u8; 32];
    let (uli_record, uli_pubkey_hex) = build_verifiable_peer_counter_record(
        second_counter_author,
        uli_seed,
        &target_cid,
        Some(COUNTER_REASON_VERBATIM),
    );

    let rachel_pds = PeerPds::for_peer(surveyed_author, rachel_records);
    let tobias_pds = PeerPds::for_peer(COUNTER_AUTHOR_TOBIAS, vec![tobias_record]);
    let uli_pds = PeerPds::for_peer(second_counter_author, vec![uli_record]);

    for (did, pds) in [
        (surveyed_author, &rachel_pds),
        (COUNTER_AUTHOR_TOBIAS, &tobias_pds),
        (second_counter_author, &uli_pds),
    ] {
        let added =
            run_openlore_with_peer_resolver(env, &["peer", "add", did], did, pds.endpoint_url());
        assert_eq!(
            added.status, 0,
            "seed_project_survey_edge_two_counters_distinct_authors: peer add for {did} must \
             succeed;\n--- stdout ---\n{}\n--- stderr ---\n{}",
            added.stdout, added.stderr
        );
    }
    let pulled = run_openlore_pull_multi(
        env,
        &["peer", "pull"],
        &[
            PeerSeam {
                peer_did: surveyed_author,
                peer_endpoint: rachel_pds.endpoint_url(),
                peer_pubkey_hex: &rachel_pubkey_hex,
            },
            PeerSeam {
                peer_did: COUNTER_AUTHOR_TOBIAS,
                peer_endpoint: tobias_pds.endpoint_url(),
                peer_pubkey_hex: &tobias_pubkey_hex,
            },
            PeerSeam {
                peer_did: second_counter_author,
                peer_endpoint: uli_pds.endpoint_url(),
                peer_pubkey_hex: &uli_pubkey_hex,
            },
        ],
    );
    assert_eq!(
        pulled.status, 0,
        "seed_project_survey_edge_two_counters_distinct_authors: peer pull must succeed;\n\
         --- stdout ---\n{}\n--- stderr ---\n{}",
        pulled.stdout, pulled.stderr
    );

    // Recover the survey's edge CIDs in slice-10 render order, then split the ONE
    // twice-countered edge + the rest. (Both counters' rows carry a DIFFERENT subject, so
    // they never appear in THIS project's survey.)
    let ordered_cids = read_survey_edge_cids_in_render_order(env, "project", surveyed_project);
    assert!(
        ordered_cids.contains(&target_cid),
        "seed_project_survey_edge_two_counters_distinct_authors: the twice-countered target \
         CID {target_cid:?} must be among the surveyed project's edges; got {ordered_cids:?}"
    );
    let uncountered_cids = ordered_cids
        .iter()
        .filter(|cid| *cid != &target_cid)
        .cloned()
        .collect::<Vec<_>>();

    SeededSurveyEdges {
        entity: surveyed_project.to_string(),
        ordered_cids,
        countered_cids: vec![target_cid],
        uncountered_cids,
    }
}

/// Seed a survey with NO counters at all (the EDGE no-noise fixture): several plain
/// surveyed edges, NOTHING references any of them as a counter, so
/// `counter_presence_for` returns the EMPTY set and the survey renders byte-identically
/// to slice-10. Returns the [`SeededSurveyEdges`] with an EMPTY `countered_cids`.
/// `dimension` selects `"project"` (subject survey) or `"philosophy"` (object survey)
/// so the one helper serves the no-noise scenario on BOTH routes.
///
/// SCAFFOLD: true (slice-13).
pub fn seed_survey_none_countered(env: &TestEnv, dimension: &str) -> SeededSurveyEdges {
    // The no-noise mirror of `seed_{project,philosophy}_survey_one_edge_countered`: seed
    // ONLY Rachel's surveyed edges (three triples sharing the queried entity, so several
    // edges across the survey's groups land in `peer_claims` via the PRODUCTION peer add +
    // peer pull path, Pillar 3 / I-GT-2) — and author NO counter against ANY of them. With
    // nothing in `peer_claim_references` referencing these edge CIDs, the flattened
    // `counter_presence_for` over the survey's edges returns the EMPTY set, so no edge is
    // flagged and the survey renders byte-identically to slice-10 (US-CF-003 / I-CF-2).
    let surveyed_author = COUNTER_TARGET_AUTHOR_RACHEL;
    let rachel_seed = [43u8; 32];
    let (entity, triples): (&str, [(&str, &str, f64); 3]) = match dimension {
        "project" => {
            let surveyed_project = "github:peer/rachel-cargo";
            (
                surveyed_project,
                [
                    (surveyed_project, TRAVERSAL_PHILOSOPHY_DEP_PINNING, 0.90),
                    (
                        surveyed_project,
                        "org.openlore.philosophy.reproducible-builds",
                        0.74,
                    ),
                    (
                        surveyed_project,
                        "org.openlore.philosophy.memory-safety",
                        0.25,
                    ),
                ],
            )
        }
        "philosophy" => {
            let surveyed_philosophy = TRAVERSAL_PHILOSOPHY_DEP_PINNING;
            (
                surveyed_philosophy,
                [
                    (TRAVERSAL_PROJECT_NIXPKGS, surveyed_philosophy, 0.92),
                    (TRAVERSAL_PROJECT_BAZEL, surveyed_philosophy, 0.85),
                    ("github:rust-lang/cargo", surveyed_philosophy, 0.74),
                ],
            )
        }
        other => panic!(
            "seed_survey_none_countered: unknown dimension {other:?} (expected \
             \"project\" or \"philosophy\")"
        ),
    };

    let (rachel_records, rachel_pubkey_hex) =
        build_verifiable_peer_records_for_triples(surveyed_author, rachel_seed, &triples);
    let rachel_pds = PeerPds::for_peer(surveyed_author, rachel_records);

    // Subscribe to Rachel via the real `peer add` verb, then `peer pull` her surveyed
    // edges. NO second peer + NO counter record is seeded — the no-noise condition.
    let added = run_openlore_with_peer_resolver(
        env,
        &["peer", "add", surveyed_author],
        surveyed_author,
        rachel_pds.endpoint_url(),
    );
    assert_eq!(
        added.status, 0,
        "seed_survey_none_countered: peer add for {surveyed_author} must succeed;\n\
         --- stdout ---\n{}\n--- stderr ---\n{}",
        added.stdout, added.stderr
    );
    let pulled = run_openlore_pull_multi(
        env,
        &["peer", "pull"],
        &[PeerSeam {
            peer_did: surveyed_author,
            peer_endpoint: rachel_pds.endpoint_url(),
            peer_pubkey_hex: &rachel_pubkey_hex,
        }],
    );
    assert_eq!(
        pulled.status, 0,
        "seed_survey_none_countered: peer pull must succeed;\n\
         --- stdout ---\n{}\n--- stderr ---\n{}",
        pulled.stdout, pulled.stderr
    );

    // Recover the survey's edge CIDs in the slice-10 grouped render order. With NO counter
    // authored against any of them, EVERY edge is un-countered (countered_cids EMPTY).
    let ordered_cids = read_survey_edge_cids_in_render_order(env, dimension, entity);
    assert!(
        !ordered_cids.is_empty(),
        "seed_survey_none_countered: the surveyed {dimension} must render >= 1 edge so the \
         no-noise assertion is meaningful; got an empty survey for {entity:?}"
    );

    SeededSurveyEdges {
        entity: entity.to_string(),
        uncountered_cids: ordered_cids.clone(),
        ordered_cids,
        countered_cids: Vec::new(),
    }
}

/// Seed a LARGE `/project?subject=<entity>` survey with MANY edges across MANY groups
/// and a KNOWN countered subset (the CF N+1-flatten behavioral-proxy fixture; I-CF-8 /
/// ADR-050). The survey is large enough that a per-group or per-edge presence call
/// would be observably wrong; the known countered subset is spread across DISTINCT
/// groups so the single flattened call (ADR-050: collect every `EdgeRow.cid` across all
/// groups from the FLAT survey rows BEFORE grouping) must flag every countered edge —
/// and only those — in ONE request. Returns the [`SeededSurveyEdges`].
///
/// SCAFFOLD: true (slice-13).
pub fn seed_project_survey_many_groups_known_countered_subset(env: &TestEnv) -> SeededSurveyEdges {
    // Rachel is the SURVEYED contributor asserting the SHARED project subject across MANY
    // DISTINCT philosophies — eight edges. Since `/project` groups by `object`
    // (philosophy), eight DISTINCT objects yield EIGHT groups: a genuinely LARGE,
    // multi-group survey over which a per-group or per-edge presence call would be
    // observably wrong, but the ADR-050 single flattened call (every EdgeRow.cid across
    // every group, collected from the FLAT survey rows BEFORE grouping) must flag every
    // countered edge — and only those — in ONE request. THREE of the eight edges are then
    // countered, each by a DISTINCT peer, and the targets are spread across DISTINCT
    // groups (the 1st, 4th, and 7th surveyed objects) so the proxy genuinely exercises the
    // cross-group flatten — a per-group call would miss the groups it never visits.
    //
    // Build ALL FOUR peers' verifiable wire records UP FRONT, holding each `PeerPds` ALIVE
    // for the whole function so a SINGLE `peer pull` over all of them succeeds (a second
    // pull after a peer is already subscribed would re-resolve it with no resolver wired
    // and fail).
    let surveyed_project = "github:peer/rachel-cargo";
    let surveyed_author = COUNTER_TARGET_AUTHOR_RACHEL;
    let rachel_seed = [41u8; 32];
    // EIGHT distinct philosophy objects → eight edges across eight groups. Distinct
    // confidences keep each triple genuinely distinct (no canonical-CID aliasing).
    let surveyed_objects = [
        TRAVERSAL_PHILOSOPHY_DEP_PINNING,
        TRAVERSAL_PHILOSOPHY_REPRO_BUILDS,
        "org.openlore.philosophy.memory-safety",
        "org.openlore.philosophy.unix-philosophy",
        "org.openlore.philosophy.federation-first",
        "org.openlore.philosophy.capability-security",
        "org.openlore.philosophy.zero-copy",
        "org.openlore.philosophy.actor-model",
    ];
    let triples = surveyed_objects
        .iter()
        .enumerate()
        .map(|(i, object)| {
            // Confidences in (0,1], distinct per edge: 0.90, 0.81, 0.72, ...
            let confidence = 0.90 - (i as f64) * 0.09;
            (surveyed_project, *object, confidence)
        })
        .collect::<Vec<_>>();
    let (rachel_records, rachel_pubkey_hex) =
        build_verifiable_peer_records_for_triples(surveyed_author, rachel_seed, &triples);

    // The KNOWN countered subset: the surveyed edges at indices 0, 3, and 6 — spread
    // across THREE DISTINCT groups (objects), so a per-group presence read could not flag
    // them all from a single group's CIDs. Their deterministic CIDs are the counter
    // targets (the pull pipeline recomputes the SAME CID the builder computed).
    let countered_indices = [0usize, 3, 6];
    let target_cids = countered_indices
        .iter()
        .map(|&i| {
            rachel_records
                .get(i)
                .unwrap_or_else(|| {
                    panic!(
                        "seed_project_survey_many_groups_known_countered_subset: Rachel's \
                         surveyed record #{i} must exist"
                    )
                })
                .rkey
                .clone()
        })
        .collect::<Vec<_>>();

    // THREE DISTINCT counter authors, one per target (distinct seeds → distinct keys;
    // distinct target CIDs → distinct counter-record CIDs). Each lands in
    // `peer_claim_references` with `referenced_cid == its target`, the peer arm of the
    // UNION-ALL the single flattened presence read exercises.
    let counter_authors: [(&str, [u8; 32]); 3] = [
        (COUNTER_AUTHOR_TOBIAS, [9u8; 32]),
        ("did:plc:uli-test", [11u8; 32]),
        ("did:plc:wren-test", [13u8; 32]),
    ];
    let counters = counter_authors
        .iter()
        .zip(target_cids.iter())
        .map(|((did, seed), target_cid)| {
            let (record, pubkey_hex) = build_verifiable_peer_counter_record(
                did,
                *seed,
                target_cid,
                Some(COUNTER_PEER_REASON_VERBATIM),
            );
            (*did, record, pubkey_hex)
        })
        .collect::<Vec<_>>();

    let rachel_pds = PeerPds::for_peer(surveyed_author, rachel_records);
    let counter_pds = counters
        .iter()
        .map(|(did, record, _)| (*did, PeerPds::for_peer(did, vec![record.clone()])))
        .collect::<Vec<_>>();

    // STEP 2 — subscribe to every peer via the real `peer add` verb (resolver wired per
    // peer), then `peer pull` ALL of them in ONE invocation while every PDS is alive.
    let added = run_openlore_with_peer_resolver(
        env,
        &["peer", "add", surveyed_author],
        surveyed_author,
        rachel_pds.endpoint_url(),
    );
    assert_eq!(
        added.status, 0,
        "seed_project_survey_many_groups_known_countered_subset: peer add for \
         {surveyed_author} must succeed;\n--- stdout ---\n{}\n--- stderr ---\n{}",
        added.stdout, added.stderr
    );
    for (did, pds) in &counter_pds {
        let added =
            run_openlore_with_peer_resolver(env, &["peer", "add", did], did, pds.endpoint_url());
        assert_eq!(
            added.status, 0,
            "seed_project_survey_many_groups_known_countered_subset: peer add for {did} must \
             succeed;\n--- stdout ---\n{}\n--- stderr ---\n{}",
            added.stdout, added.stderr
        );
    }

    let mut seams = vec![PeerSeam {
        peer_did: surveyed_author,
        peer_endpoint: rachel_pds.endpoint_url(),
        peer_pubkey_hex: &rachel_pubkey_hex,
    }];
    for ((did, _record, pubkey_hex), (_, pds)) in counters.iter().zip(counter_pds.iter()) {
        seams.push(PeerSeam {
            peer_did: did,
            peer_endpoint: pds.endpoint_url(),
            peer_pubkey_hex: pubkey_hex,
        });
    }
    let pulled = run_openlore_pull_multi(env, &["peer", "pull"], &seams);
    assert_eq!(
        pulled.status, 0,
        "seed_project_survey_many_groups_known_countered_subset: peer pull must succeed;\n\
         --- stdout ---\n{}\n--- stderr ---\n{}",
        pulled.stdout, pulled.stderr
    );

    // STEP 3 — recover the survey's edge CIDs in the slice-10 grouped render order (the
    // flat union of every EdgeRow.cid across every EdgeGroup — ADR-050's flatten point),
    // then split the KNOWN countered subset + the rest un-countered. (Every counter row
    // carries a DIFFERENT subject, so none appear in THIS project's survey.)
    let ordered_cids = read_survey_edge_cids_in_render_order(env, "project", surveyed_project);
    for target_cid in &target_cids {
        assert!(
            ordered_cids.contains(target_cid),
            "seed_project_survey_many_groups_known_countered_subset: the countered target CID \
             {target_cid:?} must be among the surveyed project's edges; got {ordered_cids:?}"
        );
    }
    let uncountered_cids = ordered_cids
        .iter()
        .filter(|cid| !target_cids.contains(cid))
        .cloned()
        .collect::<Vec<_>>();

    SeededSurveyEdges {
        entity: surveyed_project.to_string(),
        ordered_cids,
        countered_cids: target_cids,
        uncountered_cids,
    }
}

/// Assert a rendered `/peer-claims` LIST body (fragment OR full page) FLAGS the given
/// countered peer row: the row carries the neutral "Countered" marker
/// ([`LIST_COUNTERED_FLAG_TEXT`]) rendered as a render-only
/// `<a href="/claims/{cid}">Countered</a>` one-hop link to that claim's slice-11
/// thread (US-CF-002 / I-CF-6). The FEDERATED-surface sibling of
/// [`assert_list_row_flagged_countered`]. Scans the rendered HTML only.
///
/// SCAFFOLD: true (slice-13).
pub fn assert_peer_claim_row_flagged_countered(body: &str, countered_cid: &str) {
    // The flag is the render-only one-hop anchor `<a href="/claims/{cid}">Countered</a>`
    // (maud emits no whitespace inside the element). Scan the rendered HTML only.
    let marker = format!("<a href=\"/claims/{countered_cid}\">{LIST_COUNTERED_FLAG_TEXT}</a>");
    assert!(
        body.contains(&marker),
        "assert_peer_claim_row_flagged_countered: the countered /peer-claims row for \
         {countered_cid:?} must carry the render-only marker {marker:?} (neutral presence \
         flag + one-hop link; US-CF-002 / I-CF-6); body was:\n{body}"
    );
}

/// Assert a rendered `/peer-claims` LIST body does NOT flag the given un-countered peer
/// row: the row for `uncountered_cid` carries NO "Countered" marker and NO "0 counters"
/// / empty-state noise — it renders exactly as slice-06 (US-CF-002 no-noise). The
/// FEDERATED sibling of [`assert_list_row_not_flagged`]. Scans the rendered HTML only.
///
/// SCAFFOLD: true (slice-13).
pub fn assert_peer_claim_row_not_flagged(body: &str, uncountered_cid: &str) {
    // The un-countered row carries NO `<a href="/claims/{cid}">Countered</a>` flag
    // anchor. (Its bare CID still appears in the row's CID cell — we assert the
    // absence of the FLAG anchor specifically, not the CID text.)
    let marker = format!("<a href=\"/claims/{uncountered_cid}\">{LIST_COUNTERED_FLAG_TEXT}</a>");
    assert!(
        !body.contains(&marker),
        "assert_peer_claim_row_not_flagged: the un-countered /peer-claims row for \
         {uncountered_cid:?} must carry NO 'Countered' flag marker {marker:?} (renders \
         exactly as slice-06; US-CF-002 no-noise); body was:\n{body}"
    );
    // And NO "0 counters" / "no disagreement" empty-state noise anywhere on the page.
    for noise in ["0 counters", "no disagreement", "no counters"] {
        assert!(
            !body.to_lowercase().contains(noise),
            "assert_peer_claim_row_not_flagged: an un-countered /peer-claims list must carry \
             no {noise:?} empty-state noise (no-noise discipline; US-CF-002); body was:\n{body}"
        );
    }
}

/// Assert the "Countered" marker on a countered `/peer-claims` row is a render-only
/// `<a href="/claims/{cid}">` ONE-HOP link to that claim's slice-11 thread — navigation
/// TEXT, never an executable write/sign/counter control (US-CF-002 / I-CF-1 / I-CF-6).
/// The FEDERATED sibling of [`assert_list_flag_links_to_thread`].
///
/// SCAFFOLD: true (slice-13).
pub fn assert_peer_claim_flag_links_to_thread(body: &str, countered_cid: &str) {
    // The marker is the render-only one-hop anchor `<a href="/claims/{cid}">Countered</a>`
    // — navigation TEXT to the slice-11 thread, never an executable control (maud emits no
    // whitespace inside the element). Scan the rendered HTML only.
    let anchor = format!("<a href=\"/claims/{countered_cid}\">{LIST_COUNTERED_FLAG_TEXT}</a>");
    assert!(
        body.contains(&anchor),
        "assert_peer_claim_flag_links_to_thread: the 'Countered' marker on the countered \
         /peer-claims row for {countered_cid:?} must be the render-only one-hop link \
         {anchor:?} to its slice-11 thread (navigation TEXT, never a control; US-CF-002 / \
         I-CF-1 / I-CF-6); body was:\n{body}"
    );
    // It is a plain anchor — never an executable write/sign/counter control. The peer list
    // flag never emits a form, button, or onclick wrapping the marker (the human gate stays
    // the CLI; I-CF-1).
    for control in ["<form", "<button", "onclick"] {
        assert!(
            !body.to_ascii_lowercase().contains(control),
            "assert_peer_claim_flag_links_to_thread: the /peer-claims flag must be a \
             render-only anchor, never an executable control ({control:?}); the only write \
             path is the CLI (I-CF-1); body was:\n{body}"
        );
    }
}

/// Assert a `/peer-claims` row countered by N (>1) authors shows EXACTLY ONE neutral
/// "Countered" marker — presence-only, NEVER a count ("disputed by N"), a verdict, or a
/// merged consensus row (US-CF-002 / I-CF-3 / KPI-AV-2). The FEDERATED sibling of
/// [`assert_list_flag_is_single_neutral_presence`].
///
/// SCAFFOLD: true (slice-13).
pub fn assert_peer_claim_flag_is_single_neutral_presence(body: &str, target_cid: &str) {
    // PRESENCE-only: a peer CID countered by N distinct authors collapses (DISTINCT
    // referenced_cid) to ONE presence membership → EXACTLY ONE render-only "Countered"
    // marker on its row, NEVER one-per-counter and never a count. Count the exact anchor
    // occurrences for this CID — it must appear EXACTLY once.
    let marker = format!("<a href=\"/claims/{target_cid}\">{LIST_COUNTERED_FLAG_TEXT}</a>");
    let occurrences = body.matches(&marker).count();
    assert_eq!(
        occurrences, 1,
        "assert_peer_claim_flag_is_single_neutral_presence: the /peer-claims row for \
         {target_cid:?} (countered by ≥2 distinct authors) must carry EXACTLY ONE neutral \
         'Countered' marker (presence membership → one flag, DISTINCT referenced_cid; \
         I-CF-3 / KPI-AV-2), got {occurrences} occurrences of {marker:?}; body was:\n{body}"
    );

    // The flag is PRESENCE-only: the list body carries NONE of the count / verdict /
    // merged-judgement phrasings — never "disputed by N", never a consensus or net
    // verdict. Lowercased so a capitalized variant can never sneak through (mirrors the
    // slice-11 `assert_counter_thread_presence_flag_is_neutral` blocklist on the LIST).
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
            "assert_peer_claim_flag_is_single_neutral_presence: the /peer-claims 'Countered' \
             flag is presence-only — it must NEVER emit a count / verdict / merged-judgement \
             phrasing ({verdict:?}); a twice-countered row shows ONE neutral marker, never \
             'disputed by 2' (I-CF-3 / KPI-AV-2); body was:\n{body}"
        );
    }
}

/// Assert the `/peer-claims` row for the given peer still shows its peer ORIGIN (the
/// peer's `author_did`) verbatim BESIDE any flag — the flag is ADDITIVE and changes
/// nothing about the origin column (US-CF-002 origin-unchanged AC / I-CF-4). Scans the
/// rendered HTML only.
///
/// SCAFFOLD: true (slice-13).
pub fn assert_peer_claim_row_origin_unchanged(body: &str, peer_did: &str) {
    // The peer-origin column renders the peer's `author_did` VERBATIM (viewer-domain
    // `render_peer_origin` -> `{author_did} (via {pds})`). The flag is ADDITIVE: it lives
    // in the trailing CID cell and changes NOTHING about the origin column, so the bare
    // peer DID still appears verbatim in the rendered body beside the flag.
    assert!(
        body.contains(peer_did),
        "assert_peer_claim_row_origin_unchanged: the flagged /peer-claims body must still \
         show the peer origin {peer_did:?} verbatim beside the flag — the flag is additive \
         and changes nothing about the origin column (US-CF-002 / I-CF-4); body was:\n{body}"
    );
}

/// Assert the flagged `/peer-claims` render is byte-identical to the slice-06 reference
/// render of the SAME store in row ORDER and paging EXCEPT the additive "Countered"
/// markers — the flag never re-orders or re-pages the federated list (US-CF-002
/// no-regression / I-CF-2). Uses the slice-12 baseline+marker-elision tactic adapted to
/// the `/peer-claims` order.
///
/// SCAFFOLD: true (slice-13).
pub fn assert_peer_claims_order_byte_identical(flagged: &str, ordered_cids: &[String]) {
    // ELIDE the additive markers: remove every `<a href="/claims/{cid}">Countered</a>`
    // anchor (the ONLY thing slice-13 adds — appended INSIDE the CID `<td>`, see
    // viewer-domain `render_peer_claim_row` / `render_peer_list_presence_flag`). What
    // remains IS the slice-06 `/peer-claims` byte-stream for this store. Eliding for EVERY
    // recorded CID (countered rows carry one; un-countered rows carry none, so the replace
    // is a no-op there) keeps the helper agnostic to WHICH rows were flagged.
    let mut elided = flagged.to_string();
    for cid in ordered_cids {
        let anchor = format!("<a href=\"/claims/{cid}\">{LIST_COUNTERED_FLAG_TEXT}</a>");
        elided = elided.replace(&anchor, "");
    }
    // No additive marker survives the elision — the remaining body is pure slice-06.
    assert!(
        !elided.contains(LIST_COUNTERED_FLAG_TEXT),
        "assert_peer_claims_order_byte_identical: every additive {LIST_COUNTERED_FLAG_TEXT:?} \
         anchor must elide cleanly so the remaining body is the slice-06 /peer-claims render; \
         a residual marker means the flag is NOT purely the recorded `<a href>` anchor \
         (US-CF-002 / I-CF-2); elided body was:\n{elided}"
    );

    // ROW ORDER byte-identity: every recorded peer-claim CID appears in the elided
    // (no-flag) body, and their first-seen byte offsets are STRICTLY INCREASING in the
    // recorded `/peer-claims` render order — the flag re-ordered / re-paged NOTHING
    // (US-CF-002 / I-CF-2).
    let mut prev_offset: Option<usize> = None;
    for cid in ordered_cids {
        let offset = elided.find(cid.as_str()).unwrap_or_else(|| {
            panic!(
                "assert_peer_claims_order_byte_identical: the elided slice-06 /peer-claims body \
                 must contain every recorded row CID; {cid:?} was missing — the flag \
                 dropped/replaced a row (a re-count/re-page regression); elided body was:\n{elided}"
            )
        });
        if let Some(prev) = prev_offset {
            assert!(
                offset > prev,
                "assert_peer_claims_order_byte_identical: the elided slice-06 /peer-claims row \
                 order must follow the recorded render order {ordered_cids:?} VERBATIM — {cid:?} \
                 rendered out of position, so the flag RE-ORDERED the list (US-CF-002 / I-CF-2); \
                 elided body was:\n{elided}"
            );
        }
        prev_offset = Some(offset);
    }
}

/// Assert a rendered traversal survey body (`/project` or `/philosophy`, fragment OR
/// full page) FLAGS the given countered EDGE: the edge carries the neutral "Countered"
/// marker rendered as a render-only `<a href="/claims/{cid}">Countered</a>` one-hop link
/// to that claim's slice-11 thread (US-CF-003 / I-CF-6). The EDGE-surface sibling of
/// [`assert_list_row_flagged_countered`]. Scans the rendered HTML only.
///
/// SCAFFOLD: true (slice-13).
pub fn assert_edge_flagged_countered(body: &str, countered_cid: &str) {
    // The flag is the render-only one-hop anchor `<a href="/claims/{cid}">Countered</a>`
    // (maud emits no whitespace inside the element). Scan the rendered HTML only.
    let marker = format!("<a href=\"/claims/{countered_cid}\">{LIST_COUNTERED_FLAG_TEXT}</a>");
    assert!(
        body.contains(&marker),
        "assert_edge_flagged_countered: the traversal edge for the countered CID \
         {countered_cid:?} must carry the neutral render-only one-hop {marker:?} anchor to \
         its slice-11 thread (US-CF-003 / I-CF-6); body was:\n{body}"
    );
}

/// Assert a rendered traversal survey body does NOT flag the given un-countered EDGE:
/// the edge for `uncountered_cid` carries NO "Countered" marker and NO empty-state noise
/// — it renders exactly as slice-10 (US-CF-003 no-noise). The EDGE sibling of
/// [`assert_list_row_not_flagged`]. Scans the rendered HTML only.
///
/// SCAFFOLD: true (slice-13).
pub fn assert_edge_not_flagged(body: &str, uncountered_cid: &str) {
    // The un-countered edge carries NO `<a href="/claims/{cid}">Countered</a>` flag anchor.
    // (Its bare CID still appears in the edge's CID cell — we assert the absence of the
    // FLAG anchor specifically, not the CID text.)
    let marker = format!("<a href=\"/claims/{uncountered_cid}\">{LIST_COUNTERED_FLAG_TEXT}</a>");
    assert!(
        !body.contains(&marker),
        "assert_edge_not_flagged: the un-countered traversal edge for {uncountered_cid:?} \
         must carry NO 'Countered' flag marker {marker:?} (renders exactly as slice-10; \
         US-CF-003 / I-CF-2); body was:\n{body}"
    );
    // And NO "0 counters" / "no disagreement" empty-state noise anywhere on the page.
    for noise in ["0 counters", "no disagreement", "no counters"] {
        assert!(
            !body.to_lowercase().contains(noise),
            "assert_edge_not_flagged: an un-countered survey must carry no {noise:?} \
             empty-state noise (no-noise discipline; US-CF-003); body was:\n{body}"
        );
    }
}

/// Assert the "Countered" marker on a countered traversal EDGE is a render-only
/// `<a href="/claims/{cid}">` ONE-HOP link to that claim's slice-11 thread — navigation
/// TEXT, never an executable write/sign/counter control (US-CF-003 / I-CF-1 / I-CF-6).
/// The EDGE sibling of [`assert_list_flag_links_to_thread`].
///
/// SCAFFOLD: true (slice-13).
pub fn assert_edge_flag_links_to_thread(body: &str, countered_cid: &str) {
    // The marker is the render-only one-hop anchor `<a href="/claims/{cid}">Countered</a>`
    // — navigation TEXT to the slice-11 thread, never an executable control (maud emits no
    // whitespace inside the element). Scan the rendered HTML only. The EDGE sibling of
    // [`assert_peer_claim_flag_links_to_thread`].
    let anchor = format!("<a href=\"/claims/{countered_cid}\">{LIST_COUNTERED_FLAG_TEXT}</a>");
    assert!(
        body.contains(&anchor),
        "assert_edge_flag_links_to_thread: the 'Countered' marker on the countered traversal \
         edge for {countered_cid:?} must be the render-only one-hop link {anchor:?} to its \
         slice-11 thread (navigation TEXT, never a control; US-CF-003 / I-CF-1 / I-CF-6); \
         body was:\n{body}"
    );
    // It is a plain anchor — never an executable write/sign/counter control. The edge flag
    // never emits a form, button, or onclick wrapping the marker (the human gate stays the
    // CLI; I-CF-1).
    for control in ["<form", "<button", "onclick"] {
        assert!(
            !body.to_ascii_lowercase().contains(control),
            "assert_edge_flag_links_to_thread: the traversal-edge flag must be a render-only \
             anchor, never an executable control ({control:?}); the only write path is the \
             CLI (I-CF-1); body was:\n{body}"
        );
    }
}

/// Assert a traversal EDGE countered by N (>1) authors shows EXACTLY ONE neutral
/// "Countered" marker in its unchanged group/position — presence-only, NEVER a count,
/// a verdict, or a merged consensus row (US-CF-003 / I-CF-3 / KPI-GRAPH-2). The EDGE
/// sibling of [`assert_list_flag_is_single_neutral_presence`].
///
/// SCAFFOLD: true (slice-13).
pub fn assert_edge_flag_is_single_neutral_presence(body: &str, target_cid: &str) {
    // PRESENCE-only: an edge countered by N distinct authors collapses (DISTINCT
    // referenced_cid) to ONE presence membership → EXACTLY ONE render-only "Countered"
    // marker on its edge, NEVER one-per-counter and never a count. Count the exact anchor
    // occurrences for this CID — it must appear EXACTLY once. The EDGE sibling of
    // [`assert_peer_claim_flag_is_single_neutral_presence`].
    let marker = format!("<a href=\"/claims/{target_cid}\">{LIST_COUNTERED_FLAG_TEXT}</a>");
    let occurrences = body.matches(&marker).count();
    assert_eq!(
        occurrences, 1,
        "assert_edge_flag_is_single_neutral_presence: the traversal edge for {target_cid:?} \
         (countered by ≥2 distinct authors) must carry EXACTLY ONE neutral 'Countered' marker \
         (presence membership → one flag, DISTINCT referenced_cid; I-CF-3 / KPI-GRAPH-2), got \
         {occurrences} occurrences of {marker:?}; body was:\n{body}"
    );

    // The flag is PRESENCE-only: the survey body carries NONE of the count / verdict /
    // merged-judgement phrasings — never "disputed by N", never a consensus or net verdict.
    // Lowercased so a capitalized variant can never sneak through (mirrors the LIST sibling).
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
            "assert_edge_flag_is_single_neutral_presence: the traversal-edge 'Countered' flag \
             is presence-only — it must NEVER emit a count / verdict / merged-judgement \
             phrasing ({verdict:?}); a twice-countered edge shows ONE neutral marker, never \
             'disputed by 2' (I-CF-3 / KPI-GRAPH-2); body was:\n{body}"
        );
    }
}

/// Assert the flagged traversal-survey render is byte-identical to the slice-10
/// reference render of the SAME store in GROUPING, group order, edge order, and the
/// deduped contributor list EXCEPT the additive "Countered" markers — the flag never
/// re-groups, re-orders, or re-deduplicates the survey (US-CF-003 no-regression GOLD /
/// I-CF-9). Uses the slice-12 baseline+marker-elision tactic adapted to the traversal
/// survey: elide every additive "Countered" anchor and prove the remaining slice-10
/// body honours the recorded grouping + edge order (`ordered_cids`, strictly increasing
/// byte offsets) byte-for-byte. This is the CARDINAL no-regroup gold (I-CF-9).
///
/// SCAFFOLD: true (slice-13).
pub fn assert_survey_grouping_and_order_byte_identical(flagged: &str, ordered_cids: &[String]) {
    // ELIDE the additive markers: remove every `<a href="/claims/{cid}">Countered</a>`
    // anchor (the ONLY thing slice-13 adds — appended INSIDE the CID `<td>`, see
    // viewer-domain `render_edge_row`). What remains IS the slice-10 traversal byte-stream
    // for this store. Eliding for EVERY recorded CID (countered edges carry one;
    // un-countered edges carry none, so the replace is a no-op there) keeps the helper
    // agnostic to WHICH edges were flagged.
    let mut elided = flagged.to_string();
    for cid in ordered_cids {
        let anchor = format!("<a href=\"/claims/{cid}\">{LIST_COUNTERED_FLAG_TEXT}</a>");
        elided = elided.replace(&anchor, "");
    }
    // No additive marker survives the elision — the remaining body is pure slice-10.
    assert!(
        !elided.contains(LIST_COUNTERED_FLAG_TEXT),
        "assert_survey_grouping_and_order_byte_identical: every additive \
         {LIST_COUNTERED_FLAG_TEXT:?} anchor must elide cleanly so the remaining body is the \
         slice-10 traversal render; a residual marker means the flag is NOT purely the \
         recorded `<a href>` anchor (US-CF-003 / I-CF-9); elided body was:\n{elided}"
    );

    // GROUPING + EDGE ORDER byte-identity: every recorded edge CID appears in the elided
    // (no-flag) body, and their first-seen byte offsets are STRICTLY INCREASING in the
    // recorded slice-10 grouped render order — the flag re-grouped / re-ordered NOTHING
    // (US-CF-003 CARDINAL no-regroup gold / I-CF-9).
    let mut prev_offset: Option<usize> = None;
    for cid in ordered_cids {
        let offset = elided.find(cid.as_str()).unwrap_or_else(|| {
            panic!(
                "assert_survey_grouping_and_order_byte_identical: the elided slice-10 \
                 traversal body must contain every recorded edge CID; {cid:?} was missing — \
                 the flag dropped/replaced an edge (a re-group/re-order regression); elided \
                 body was:\n{elided}"
            )
        });
        if let Some(prev) = prev_offset {
            assert!(
                offset > prev,
                "assert_survey_grouping_and_order_byte_identical: the elided slice-10 \
                 traversal edge order must follow the recorded grouped render order \
                 {ordered_cids:?} VERBATIM — {cid:?} rendered out of position, so the flag \
                 RE-GROUPED / RE-ORDERED the survey (US-CF-003 / I-CF-9); elided body \
                 was:\n{elided}"
            );
        }
        prev_offset = Some(offset);
    }
}
