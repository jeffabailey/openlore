use super::*;

// =============================================================================
// slice-09 (viewer-contributor-scoring) — LOCAL contributor-score seeding +
// render assertions. The `/score` route reads the contributor's LOCAL attributed
// feed (claims ∪ local peer_claims) over the read-only DuckDB store via
// `StoreReadPort::query_contributor_scoring_feed(&Did)` (NO network — I-CS-5),
// runs the REUSED slice-04 PURE `scoring::score`, and renders the ranked
// `WeightedView` as HTML. These seeders land the contributor's LOCAL trail
// through the PRODUCTION federation write path (`peer add` + `peer pull` — the
// SAME store the viewer reads, Pillar 3), in three postures mirroring the
// slice-04 priya-rich / bjorn-sparse / nobody-empty fixtures:
//
//   - RICH  → `seed_contributor_rich_trail`  : a contributor across DISTINCT
//             subjects on a shared object (cross-project span ≥ 2 → lifts out of
//             Sparse; a real weight + a multi-row breakdown that decomposes).
//   - SPARSE→ `seed_contributor_sparse_trail`: a single claim by a single author
//             on a single subject (claim_count=1, distinct_author=1, span=1 →
//             `[SPARSE]` regardless of confidence magnitude — the breadth guard).
//   - EMPTY → no seeding: a DID with zero local rows → the guided `NoClaims`
//             state (no crash, no network).
//
// The contributor is identified by `author_did`. The seeders write `peer_claims`
// rows attributed to the contributor DID (a contributor whose claims the operator
// has already pulled locally), which the `claims ∪ peer_claims` feed read returns.
// =============================================================================

/// The canonical slice-09 contributor DIDs — the rich / sparse fixtures (mirrors
/// the slice-04 priya-rich + bjorn-sparse shape; the empty case uses a DID that is
/// never seeded). Kept as one source of truth so the seed call + the rendered-row
/// assertions never drift on the DID string.
pub const CONTRIBUTOR_RICH_DID: &str = "did:plc:priya-test";
pub const CONTRIBUTOR_SPARSE_DID: &str = "did:plc:bjorn-test";
pub const CONTRIBUTOR_EMPTY_DID: &str = "did:plc:nobody-local";

/// The headline object NSID the rich/sparse contributor trails assert on (the
/// slice-04 reproducible-builds philosophy). One source of truth so the score
/// pairing's object + the assertions never drift.
pub const SCORE_OBJECT_REPRODUCIBLE_BUILDS: &str = "org.openlore.philosophy.reproducible-builds";

/// Seed a RICH local trail for `contributor_did` through the PRODUCTION federation
/// write path (`peer add` + `peer pull` against a `PeerPds` double — the SAME
/// store `openlore ui` opens, Pillar 3 / BR-VIEW-4). The contributor asserts the
/// SAME object (reproducible-builds) across SEVERAL DISTINCT subjects, so the pure
/// scorer's breadth guard sees `cross_project_span >= 2` (lifting the pairing OUT
/// of `[SPARSE]`) and the contributor's feed decomposes into a multi-row breakdown
/// whose subtotals sum to the displayed weight (reproduce-by-hand; KPI-GRAPH-3).
/// Confidences vary per claim so the verbatim-render scenarios have distinct
/// numbers to assert (`0.86`, `0.90`, …).
///
/// SCAFFOLD: true (slice-09) — DELIVER materializes it via the EXISTING
/// `seed_peer_authored_graph` (`peer add` + `peer pull`), passing one `SeedPeer`
/// for `contributor_did` whose `triples` are several DISTINCT subjects on the
/// shared reproducible-builds object at varied confidences. No new mechanism — the
/// rows land in the REAL `peer_claims` table the viewer's local feed read returns.
pub fn seed_contributor_rich_trail(env: &TestEnv, contributor_did: &str) {
    // The contributor asserts the SHARED reproducible-builds object across FOUR
    // DISTINCT subjects (projects) at varied confidences, so the pure scorer sees
    // `cross_project_span >= 2` (lifting the pairing OUT of `[SPARSE]`) and the
    // feed decomposes into a multi-row breakdown. Confidences vary per claim so the
    // verbatim-render scenarios have distinct numbers to assert (`0.86`, `0.90`,
    // `0.74`, `0.62`). DISTINCT subjects keep the canonical CIDs distinct (the
    // store keys on cid; identical triples would collide into one row). Materialized
    // through the PRODUCTION federation write path (`peer add` + `peer pull`) so the
    // rows land in the REAL `peer_claims` table the viewer's LOCAL feed read returns
    // — no network at score time (Pillar 3 / BR-VIEW-4 / I-CS-5).
    seed_peer_authored_graph(env, &[rich_trail_seed_peer(contributor_did)]);
}

/// The RICH-trail [`SeedPeer`] definition (FOUR distinct subjects on the shared
/// reproducible-builds object at varied confidences → `cross_project_span >= 2`,
/// NOT sparse). Held in ONE place so the standalone [`seed_contributor_rich_trail`]
/// and the combined [`seed_contributor_rich_and_sparse_trails`] (C-10) seed the
/// IDENTICAL trail through ONE `seed_peer_authored_graph` call — no drift on the
/// subjects / confidences / seed.
pub(crate) fn rich_trail_seed_peer(contributor_did: &str) -> SeedPeer<'_> {
    // The triple list is inlined with the `&'static str` object const so the array
    // literal is fully constant → promoted to `'static` (the `SeedPeer<'a>` triples
    // borrow). Binding the object to a `let` first would make the array a temporary
    // owned by this fn (E0515 on return).
    SeedPeer {
        peer_did: contributor_did,
        seed: [23u8; 32],
        triples: &[
            (
                "github:bazelbuild/bazel",
                SCORE_OBJECT_REPRODUCIBLE_BUILDS,
                0.86,
            ),
            (
                "github:NixOS/nixpkgs",
                SCORE_OBJECT_REPRODUCIBLE_BUILDS,
                0.90,
            ),
            (
                "github:reproducible-builds/diffoscope",
                SCORE_OBJECT_REPRODUCIBLE_BUILDS,
                0.74,
            ),
            ("github:GNOME/meson", SCORE_OBJECT_REPRODUCIBLE_BUILDS, 0.62),
        ],
    }
}

/// Seed a SPARSE local trail for `contributor_did`: EXACTLY ONE claim, by that one
/// author, on ONE subject (claim_count=1, distinct_author_count=1,
/// cross_project_span=1) — through the PRODUCTION federation write path. The pure
/// core's breadth guard buckets this `[SPARSE]` regardless of how HIGH the single
/// claim's confidence is (the load-bearing epistemic-honesty fixture, US-CS-003 /
/// KPI-GRAPH-4). The confidence is intentionally HIGH (`0.95`) so the scenario
/// proves magnitude does not dress a thin opinion up as Strong.
///
/// SCAFFOLD: true (slice-09) — DELIVER materializes it via `seed_peer_authored_
/// graph` with ONE `SeedPeer` carrying a SINGLE triple (one subject, the shared
/// object, confidence 0.95).
pub fn seed_contributor_sparse_trail(env: &TestEnv, contributor_did: &str) {
    // ONE `SeedPeer{ peer_did: contributor_did, seed, triples: &[(one subject,
    // reproducible-builds, 0.95)] }` via `seed_peer_authored_graph` so exactly ONE
    // `peer_claims` row lands — a single-claim / single-author / no-span feed
    // (claim_count=1, distinct_author_count=1, cross_project_span=1) the pure core
    // buckets `[SPARSE]` at ANY confidence. The confidence is intentionally HIGH
    // (0.95) so the scenario proves magnitude does not dress a thin opinion up as
    // Strong. Materialized through the PRODUCTION federation write path (`peer add`
    // + `peer pull`) so the row lands in the REAL `peer_claims` table the viewer's
    // LOCAL feed read returns — no network at score time (Pillar 3 / I-CS-5).
    seed_peer_authored_graph(env, &[sparse_trail_seed_peer(contributor_did)]);
}

/// The VERBATIM rendered headline weight of the SPARSE trail's single pairing
/// (`0.95`). One claim, one author (rank 1 → multiplier share `1.0`), no
/// cross-project triangulation (`+0.0`), so `subtotal = 0.95 * 1.0 + 0.0 = 0.95`
/// and the pairing weight IS that lone subtotal (Gate 2: weight == Σ subtotal). Held
/// here next to `sparse_trail_seed_peer` (the `0.95` confidence source of truth) so
/// the CARDINAL gold's sparse single-row reproduce-by-hand check
/// ([`assert_score_html_single_row_subtotal_equals_weight`]) can pin the rendered
/// weight against the KNOWN seeded value — catching a `render_weight` `{:.2}` →
/// `{:.1}` format mutation on the sparse surface.
pub const CONTRIBUTOR_SPARSE_RENDERED_WEIGHT: f64 = 0.95;

/// The SPARSE-trail [`SeedPeer`] definition (ONE subject on the shared object at a
/// HIGH 0.95 confidence → claim_count=1, distinct_author_count=1,
/// cross_project_span=1 → `[SPARSE]` at any magnitude). Held in ONE place so the
/// standalone [`seed_contributor_sparse_trail`] and the combined
/// [`seed_contributor_rich_and_sparse_trails`] (C-10) seed the IDENTICAL trail.
pub(crate) fn sparse_trail_seed_peer(contributor_did: &str) -> SeedPeer<'_> {
    // Inlined object const (constant array → `'static` promotion; see
    // [`rich_trail_seed_peer`]).
    SeedPeer {
        peer_did: contributor_did,
        seed: [29u8; 32],
        triples: &[(
            "github:torvalds/linux",
            SCORE_OBJECT_REPRODUCIBLE_BUILDS,
            0.95,
        )],
    }
}

/// Seed BOTH a RICH trail (for `rich_did`) and a SPARSE trail (for `sparse_did`) in
/// ONE `seed_peer_authored_graph` invocation (C-10 breadth-vs-magnitude). A SINGLE
/// call is REQUIRED: `seed_peer_authored_graph` keeps every peer's PDS server alive
/// only for the duration of the call AND wires the resolver/pubkey seams for ALL
/// peers into the ONE `peer pull`. Seeding the two trails through two SEPARATE calls
/// would drop the first peer's PDS before the second call's pull re-pulls every
/// subscribed peer → the first peer's DID resolution 404s. Both contributors assert
/// the SAME reproducible-builds object, so it is BREADTH (cross-project span), not
/// weight magnitude, that separates the buckets (the rich one spans ≥2 projects →
/// non-Sparse; the sparse one is a single claim → `[SPARSE]`). PRODUCTION federation
/// write path (`peer add` + `peer pull`); LOCAL only at score time.
pub fn seed_contributor_rich_and_sparse_trails(env: &TestEnv, rich_did: &str, sparse_did: &str) {
    seed_peer_authored_graph(
        env,
        &[
            rich_trail_seed_peer(rich_did),
            sparse_trail_seed_peer(sparse_did),
        ],
    );
}

/// Seed the contributor's two conflicting claims on ONE (subject, object) pairing
/// — two separate `Contribution` rows, never averaged (US-CS-002 Example 4 /
/// I-CS-2 / I-CS-10) — plus a collaborator whose DID shares the contributor's
/// prefix, whose claim on the pairing must never be scored as the contributor's.
pub fn seed_contributor_conflicting_authors(env: &TestEnv) -> (String, String) {
    // Through the PRODUCTION write paths (no hand-inserted rows): the LOCAL user's
    // TWO own claims (real `claim add` → `You`, author `did:plc:test-jeff`) on the
    // SAME (subject, reproducible-builds) at 0.40 and 0.55, and a pulled PEER claim
    // (real `peer add` + `peer pull`) on that pairing by a collaborator whose DID
    // merely STARTS WITH the user's. The contributor feed matches the author DID
    // exactly, so it returns the two own claims — decomposed into TWO rows, never
    // averaged (I-CS-2 / I-CS-10) — and never the collaborator's. Returns (own,
    // collaborator) so the scenario can assert the rows and the exclusion.
    let repro = SCORE_OBJECT_REPRODUCIBLE_BUILDS;
    let subject = "github:denoland/deno";
    let peer_did = "did:plc:test-jeff-collaborator";
    seed_own_plus_peer_graph(
        env,
        &[
            OwnClaim {
                subject,
                object: repro,
                confidence: 0.40,
            },
            OwnClaim {
                subject,
                object: repro,
                confidence: 0.55,
            },
        ],
        &[SeedPeer {
            peer_did,
            seed: [37u8; 32],
            triples: &[(subject, repro, 0.55)],
        }],
    );
    (env.identity.author_did().to_string(), peer_did.to_string())
}

/// Seed ALL THREE contributor-score postures — RICH (`rich_did`), SPARSE
/// (`sparse_did`), and CONFLICTING-authors (the LOCAL user `You`) — in ONE
/// `peer pull` so the CARDINAL transparency gate can exercise every posture over
/// ONE viewer/store. A SINGLE combined call is REQUIRED for the SAME reason
/// [`seed_contributor_rich_and_sparse_trails`] documents: `seed_own_plus_peer_graph`
/// keeps every peer's PDS alive only for the duration of the ONE call AND wires the
/// resolver/pubkey seams for ALL peers into the ONE pull. Seeding the postures
/// through SEPARATE seeder calls would drop the earlier peers' PDS before a later
/// call's pull re-pulls every subscribed peer → the earlier peers' DID resolution
/// 404s (the failure mode the per-seeder docs warn about).
///
/// The conflicting posture is the GQE-2 identical-content shape: the LOCAL user's
/// OWN claim (deno @ 0.40, via the real `claim add` verb → `You`) plus a SECOND,
/// DISTINCT collaborator peer (deno @ 0.55) both assert the SAME (subject,
/// reproducible-builds) pairing, so the local user's contributor feed decomposes
/// that ONE pairing into TWO attributed rows — never merged. The rich + sparse peers
/// ride the SAME single pull. PRODUCTION federation write path; LOCAL only at score
/// time. Returns the conflicting contributor's DID (the LOCAL user).
pub fn seed_contributor_rich_sparse_and_conflicting(
    env: &TestEnv,
    rich_did: &str,
    sparse_did: &str,
) -> String {
    let repro = SCORE_OBJECT_REPRODUCIBLE_BUILDS;
    let conflict_subject = "github:denoland/deno";
    let collaborator_did = "did:plc:test-jeff-collaborator";
    seed_own_plus_peer_graph(
        env,
        // The LOCAL user's two conflicting claims on one pairing (deno @ 0.40 and
        // 0.55 → `You`); the collaborator's deno claim is NOT the user's.
        &[
            OwnClaim {
                subject: conflict_subject,
                object: repro,
                confidence: 0.40,
            },
            OwnClaim {
                subject: conflict_subject,
                object: repro,
                confidence: 0.55,
            },
        ],
        // ALL peers pulled in ONE invocation: the collaborator (deno @ 0.55, the
        // SECOND author on the conflicting pairing) + the rich trail + the sparse
        // trail. The rich/sparse SeedPeer shapes are the SAME single-source-of-truth
        // builders the standalone seeders use, so the postures never drift.
        &[
            SeedPeer {
                peer_did: collaborator_did,
                seed: [37u8; 32],
                triples: &[(conflict_subject, repro, 0.55)],
            },
            rich_trail_seed_peer(rich_did),
            sparse_trail_seed_peer(sparse_did),
        ],
    );
    env.identity.author_did().to_string()
}

/// The `#score-results` swap-target id the `/score` fragment renders under (the
/// sibling of slice-08's `#search-results`). Asserting it appears in BOTH the
/// fragment and the full-page score region proves the parity-by-construction
/// embedding (I-CS-7). One source of truth so the scenarios never drift.
pub const SCORE_RESULTS_ID: &str = "score-results";

/// Assert a rendered `/score` body (fragment OR full page) shows a pairing's
/// transparent breakdown: the displayed weight AND a per-claim breakdown that
/// NAMES every expected contributing author DID + carries a verbatim confidence —
/// and NO opaque-number / merged-consensus render. The OBSERVABLE counterpart of
/// the slice-04 `--explain` decomposition (I-CS-2 / I-CS-10 / KPI-GRAPH-3); scans
/// the rendered HTML only (Mandate 8 universe = port-exposed rendered surface,
/// never an internal struct field).
///
/// SCAFFOLD: true (slice-09) — DELIVER asserts: every `expected_author` DID is in
/// the body (per-row attribution); each `expected_confidence_verbatim` string is
/// present byte-for-byte (`0.86`, never `0.9`/`86%`); and NO merged-consensus
/// phrasing appears (the breakdown is per-claim, not a faceless aggregate).
pub fn assert_score_html_breakdown_attributed_and_verbatim(
    body: &str,
    expected_authors: &[&str],
    expected_confidences_verbatim: &[&str],
) {
    // Every contributing author DID is rendered (per-row attribution — non-Option
    // author_did, I-CS-10).
    for did in expected_authors {
        assert!(
            body.contains(did),
            "I-CS-10: the `/score` breakdown must attribute a row to {did:?} (every \
             contribution carries its author DID); body was:\n{body}"
        );
    }
    // Each confidence is rendered VERBATIM — the exact stored `f64` string, never a
    // truncated `0.9` or a `%`-formatted value (I-CS-6 / KPI-4).
    for conf in expected_confidences_verbatim {
        assert!(
            body.contains(conf),
            "I-CS-6: the `/score` breakdown must render the confidence {conf:?} \
             verbatim (never 0.9 / 90%); body was:\n{body}"
        );
    }
    // The score is NEVER a faceless merged consensus number — the breakdown is
    // per-claim (anti-merging in aggregates, I-CS-2).
    let lowered = body.to_ascii_lowercase();
    for banned in [
        "authors agree",
        "the network says",
        "consensus score",
        "community consensus",
    ] {
        assert!(
            !lowered.contains(banned),
            "I-CS-2 (anti-merging): the `/score` render must show NO merged / \
             faceless consensus row; found {banned:?} in body:\n{body}"
        );
    }
}

/// Read the canonical CIDs of every `peer_claims` row attributed to `peer_did`
/// (the rows `peer pull` recomputed + stored), so a `/score` scenario can assert
/// the rendered breakdown NAMES each contributing claim's cid (I-CS-10). Read
/// from the SAME store the viewer's local feed read returns; the CIDs are the
/// production-recomputed values, never hand-stamped fixtures. Held here so the
/// cid-naming assertion never drifts from the seeded rows.
pub fn read_peer_claim_cids_for(env: &TestEnv, peer_did: &str) -> Vec<String> {
    let db_path = env.duckdb_path();
    let conn = duckdb::Connection::open(&db_path).unwrap_or_else(|err| {
        panic!(
            "open DuckDB at {} for peer_claims cid read: {err}",
            db_path.display()
        )
    });
    let mut stmt = conn
        .prepare("SELECT cid FROM peer_claims WHERE author_did = ?")
        .unwrap_or_else(|err| panic!("prepare peer_claims cid read: {err}"));
    let rows = stmt
        .query_map(duckdb::params![peer_did], |row| row.get::<_, String>(0))
        .unwrap_or_else(|err| panic!("query peer_claims cids for {peer_did}: {err}"));
    rows.map(|r| r.expect("decode peer_claims cid")).collect()
}

/// Read every OWN-claim CID from the env's REAL `claims` table in the EXACT slice-06
/// `/claims` list render order (`composed_at DESC, cid` — mirrors
/// `DuckDbStoreReadAdapter::list_claims`). The slice-12 list-flag seeds return their
/// CIDs in this order so a scenario can address rows by their rendered position +
/// the no-regression gold can pin order byte-identity. Read-only; opens a SECOND
/// short-lived connection (the env's `ui` viewer holds its own handle).
pub fn read_own_claim_cids_in_list_order(env: &TestEnv) -> Vec<String> {
    let db_path = env.duckdb_path();
    let conn = duckdb::Connection::open(&db_path).unwrap_or_else(|err| {
        panic!(
            "open DuckDB at {} for claims cid read: {err}",
            db_path.display()
        )
    });
    let mut stmt = conn
        .prepare("SELECT cid FROM claims ORDER BY composed_at DESC, cid")
        .unwrap_or_else(|err| panic!("prepare own claims list-order cid read: {err}"));
    let rows = stmt
        .query_map([], |row| row.get::<_, String>(0))
        .unwrap_or_else(|err| panic!("query own claims cids in list order: {err}"));
    rows.map(|r| r.expect("decode own claims cid")).collect()
}

/// Read the RECORDED slice-06 baseline for the own-claims `/claims` list of THIS store
/// (tactic (b) for the LF-6 no-regression gold): every own-claim CID in the slice-06
/// `composed_at DESC, cid` order, paired with that row's VERBATIM confidence cell string
/// (`render_confidence` → `"0.90"`, two decimals). Reads the SAME `claims` table the viewer
/// reads, in the SAME order the slice-06 list SQL uses, so the returned [`Slice06Baseline`]
/// is the no-flag reference render's order + count + confidence WITHOUT depending on a
/// pre-flag binary or a no-flag HTTP seam (neither exists). The CID-canonicalizes-composed_at
/// constraint that rules out a twin-store baseline does NOT affect this read — it reflects
/// the SAME rows the flagged render projects.
pub fn read_slice06_list_baseline(env: &TestEnv) -> Slice06Baseline {
    let db_path = env.duckdb_path();
    let conn = duckdb::Connection::open(&db_path).unwrap_or_else(|err| {
        panic!(
            "open DuckDB at {} for slice-06 baseline read: {err}",
            db_path.display()
        )
    });
    let mut stmt = conn
        .prepare("SELECT cid, confidence FROM claims ORDER BY composed_at DESC, cid")
        .unwrap_or_else(|err| panic!("prepare slice-06 baseline read: {err}"));
    let rows = stmt
        .query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, f64>(1)?))
        })
        .unwrap_or_else(|err| panic!("query slice-06 baseline rows: {err}"));
    let mut ordered_cids = Vec::new();
    let mut confidence_cells = Vec::new();
    for r in rows {
        let (cid, confidence) = r.expect("decode slice-06 baseline row");
        ordered_cids.push(cid);
        // Mirror viewer-domain `render_confidence`: two decimals, VERBATIM (0.90, never 0.9).
        confidence_cells.push(format!("{confidence:.2}"));
    }
    Slice06Baseline {
        ordered_cids,
        confidence_cells,
    }
}

/// Assert a rendered `/score` body NAMES every expected claim cid in its per-claim
/// breakdown (I-CS-10): every breakdown row identifies the contributing claim by
/// its cid, so the weight is never an opaque number detached from the claims that
/// produced it. The OBSERVABLE counterpart of the slice-04 `--explain` cid column;
/// scans the rendered HTML only (Mandate 8 universe = port-exposed rendered
/// surface). Used ALONGSIDE [`assert_score_html_breakdown_attributed_and_verbatim`]
/// (author DID + verbatim confidence) to pin the FULL per-row identity
/// (author_did + cid) the C-4 anti-opaque-number criterion requires.
pub fn assert_score_html_breakdown_names_cids(body: &str, expected_cids: &[String]) {
    assert!(
        !expected_cids.is_empty(),
        "I-CS-10: the cid-naming assertion needs ≥1 expected cid (the seeded rich \
         trail produced none); body was:\n{body}"
    );
    for cid in expected_cids {
        assert!(
            body.contains(cid.as_str()),
            "I-CS-10: the `/score` breakdown must name the contributing claim cid \
             {cid:?} (every row identifies its claim — the weight is never an opaque \
             number); body was:\n{body}"
        );
    }
}

/// Assert the rendered `/score` body marks a pairing `[SPARSE]` and carries the
/// "treat as a lead, not a conclusion" honesty line — the projected breadth-guard
/// state for thin evidence (I-CS-3 / KPI-GRAPH-4). Scans the OBSERVABLE rendered
/// surface only; the `[SPARSE]` decision is the pure core's (`WeightBucket::
/// Sparse`), the viewer PROJECTS it (never recomputes). Also asserts the pairing
/// is NOT labelled `Strong` (a thin opinion is never dressed up by magnitude).
///
/// SCAFFOLD: true (slice-09).
pub fn assert_score_html_renders_sparse_honesty(body: &str) {
    assert!(
        body.contains("[SPARSE]"),
        "I-CS-3: a thin (single-claim/single-author/no-span) pairing must render \
         the `[SPARSE]` marker; body was:\n{body}"
    );
    let lowered = body.to_ascii_lowercase();
    assert!(
        lowered.contains("treat as a lead"),
        "I-CS-3: a `[SPARSE]` pairing must carry the \"treat as a lead, not a \
         conclusion\" honesty line; body was:\n{body}"
    );
    // The honesty line carries the COUNTS (N claims, M authors) PROJECTED from the
    // pure core's `claim_count` / `distinct_author_count` (WD-CS-6 — the viewer
    // recomputes NO bucket and NO counts): "based on 1 claim(s) by 1 author(s)".
    // A single-claim / single-author sparse trail is N=1, M=1.
    assert!(
        lowered.contains("based on 1 claim") && lowered.contains("by 1 author"),
        "I-CS-3 / KPI-GRAPH-4: a `[SPARSE]` pairing's honesty line must name the \
         projected counts (based on N claim(s) by M author(s)) — here N=1, M=1; \
         body was:\n{body}"
    );
    // The thin pairing is NEVER labelled Strong, regardless of confidence magnitude
    // (the breadth guard, not the weight, decides the bucket).
    assert!(
        !body.contains("Strong"),
        "I-CS-3: a thin pairing must NOT be labelled Strong (magnitude does not \
         dress a single opinion up as well-supported); body was:\n{body}"
    );
}

/// Assert the rendered `/score` body shows the guided `NoClaims` empty state for a
/// contributor with no local claims — the fixed plain-language "No local claims for
/// that contributor." notice, naming nothing fake (OD-CS-6 / I-CS-5). Asserts the
/// queried DID is named (so the operator knows WHO was looked up) and that NO score
/// / weight / `[SPARSE]` / stack-trace leaks (emptiness is not a zero score).
///
/// SCAFFOLD: true (slice-09).
pub fn assert_score_html_renders_no_claims(body: &str, queried_did: &str) {
    let lowered = body.to_ascii_lowercase();
    assert!(
        lowered.contains("no local claims"),
        "OD-CS-6: an unknown contributor must render the guided \"No local claims \
         for that contributor.\" notice; body was:\n{body}"
    );
    assert!(
        body.contains(queried_did),
        "OD-CS-6: the empty state must name the queried DID {queried_did:?} so the \
         operator knows who was looked up; body was:\n{body}"
    );
    // Emptiness is NOT a zero score — no fabricated weight/bucket appears, and no
    // raw error/stack trace leaks (I-CS-5 reliability).
    for banned in [
        "[SPARSE]",
        "weight",
        "panicked",
        "RUST_BACKTRACE",
        "thread 'main'",
    ] {
        assert!(
            !body.contains(banned),
            "OD-CS-6: the empty state must show NO fabricated score and NO leaked \
             error internals; found {banned:?} in body:\n{body}"
        );
    }
}

/// Assert the running sum of a pairing's per-claim subtotals EQUALS its displayed
/// weight, READ FROM THE RENDERED HTML (the J-002c reproduce-by-hand release gate,
/// KPI-GRAPH-3 / I-CS-2). This is the cardinal transparency-by-construction
/// assertion: it parses the headline weight + the per-row subtotals out of the
/// rendered breakdown TABLE and checks `Σ subtotal == weight` (within an epsilon) —
/// proving the operator can reproduce the number by hand from what she SEES, not by
/// trusting the pure core off-screen.
///
/// SCAFFOLD: true (slice-09) — DELIVER parses the rendered weight value + the
/// per-row subtotal values out of the breakdown markup (the table the renderer
/// emits) and asserts the row subtotals sum to the displayed weight (|Σ − weight| <
/// 1e-9). The PARSE shape is DELIVER's against the render tests; the CONTRACT
/// (rendered subtotals sum to the rendered weight) is fixed here.
pub fn assert_score_html_breakdown_sums_to_displayed_weight(body: &str) {
    // Parse the OBSERVABLE rendered surface (Mandate 8 universe = port-exposed
    // rendered HTML), never the in-process `WeightedPairing` — the whole point is
    // that the HTML itself is self-consistent. Each pairing renders as one
    // `<section>` carrying its headline `Weight: <2dp>` (a `<p>`) and a breakdown
    // `<table>` whose `<tbody>` rows end in the per-claim `Subtotal` `<td>` (the
    // last cell). For EACH pairing the running sum of the row subtotals must equal
    // that pairing's displayed weight (reproduce-by-hand; KPI-GRAPH-3).
    let pairings = parse_score_pairings(body);
    assert!(
        !pairings.is_empty(),
        "C-5 reproduce-by-hand: the rendered `/score` body must carry ≥1 pairing \
         <section> with a Weight + breakdown table to reproduce by hand; body \
         was:\n{body}"
    );
    // The whole rendered surface must decompose >1 contribution overall — a
    // reproduce-by-hand gate over a TRIVIAL single row proves nothing (the brief's
    // multi-row requirement). The rich trail seeds a multi-pairing/multi-row feed.
    let total_rows: usize = pairings.iter().map(|p| p.subtotals.len()).sum();
    assert!(
        total_rows > 1,
        "C-5 reproduce-by-hand must hold over a NON-trivial breakdown (>1 \
         contribution rendered across the pairings, not a single row); parsed \
         {total_rows} subtotal row(s) from body:\n{body}"
    );
    for pairing in &pairings {
        assert!(
            !pairing.subtotals.is_empty(),
            "C-5: a rendered pairing (weight {}) carried a breakdown table with NO \
             subtotal rows — a weight must never appear without its decomposition; \
             body was:\n{body}",
            pairing.weight
        );
        let running: f64 = pairing.subtotals.iter().sum();
        // Both the weight and each subtotal are rendered to two decimals, so a row's
        // displayed value carries up to 0.005 of rounding error; the sum of `n`
        // rows is within `0.005 * n` of the displayed weight (plus the weight's own
        // ≤0.005). A re-render is byte-identical, so this tolerance never flakes.
        let epsilon = 0.005 * (pairing.subtotals.len() as f64 + 1.0);
        assert!(
            (running - pairing.weight).abs() <= epsilon,
            "C-5 reproduce-by-hand (KPI-GRAPH-3): the running sum of the rendered \
             per-claim subtotals ({running:.2}) must equal the displayed pairing \
             weight ({:.2}); subtotals parsed = {:?}; body was:\n{body}",
            pairing.weight,
            pairing.subtotals,
        );
    }
}

/// Assert the SPARSE single-row reproduce-by-hand case on a rendered `/score` body:
/// the displayed pairing weight EQUALS its single breakdown-row subtotal, BOTH read
/// from the rendered HTML, AND that displayed weight matches `expected_weight`
/// verbatim (the known seeded value). This is the trivial-but-real Σ(one row) ==
/// weight case the multi-row [`assert_score_html_breakdown_sums_to_displayed_weight`]
/// guard deliberately skips (it requires >1 row), so the sparse surface's render
/// path is left otherwise un-pinned. Closing that gap: it parses the OBSERVABLE
/// rendered surface (Mandate 8 universe = port-exposed HTML, never the in-process
/// `WeightedPairing`), reusing the SAME `parse_score_pairings` logic as the multi-row
/// helper, so the sparse `render_weight` (`{:.2}`) formatter is exercised here too.
///
/// Catches a `render_weight` format mutation: `{:.2}` → `{:.1}` renders the headline
/// weight as `1.0` instead of `0.95`, so the parsed weight no longer equals the
/// `expected_weight` literal (the equality-vs-subtotal half stays true under that
/// mutation because BOTH cells share `render_weight`, but the verbatim literal half
/// fails). Asserts exactly ONE pairing with exactly ONE subtotal row (the sparse
/// shape by construction); a multi-row body here would mean the wrong posture.
pub fn assert_score_html_single_row_subtotal_equals_weight(body: &str, expected_weight: f64) {
    // Reuse the SAME observable-HTML parse the multi-row reproduce-by-hand gate uses
    // (a `<section>` per pairing → headline `Weight:` + the breakdown table's last-
    // `<td>` subtotals), so the sparse surface is held to the identical render
    // contract — never an internal struct.
    let pairings = parse_score_pairings(body);
    assert_eq!(
        pairings.len(),
        1,
        "sparse reproduce-by-hand: the SPARSE `/score` body must render EXACTLY one \
         pairing <section> (single subject/object); parsed {} pairing(s) from body:\n{body}",
        pairings.len()
    );
    let pairing = &pairings[0];
    assert_eq!(
        pairing.subtotals.len(),
        1,
        "sparse reproduce-by-hand: the SPARSE pairing must render EXACTLY one \
         breakdown subtotal row (single claim, single author); parsed {} subtotal \
         row(s): {:?}; body was:\n{body}",
        pairing.subtotals.len(),
        pairing.subtotals
    );
    let subtotal = pairing.subtotals[0];

    // (a) The trivial-but-real Σ(one row) == weight case, on the OBSERVABLE surface:
    // the lone parsed subtotal equals the parsed displayed weight (both two-decimal
    // renders, so |diff| < 0.005 covers the per-cell rounding; a re-render is byte-
    // identical so this never flakes). This pins the single-row arithmetic the multi-
    // row helper skips.
    assert!(
        (subtotal - pairing.weight).abs() < 0.005,
        "sparse reproduce-by-hand: the SPARSE pairing's lone rendered subtotal \
         ({subtotal:.2}) must equal its displayed weight ({:.2}) — the trivial \
         Σ(one row) == weight case; body was:\n{body}",
        pairing.weight
    );

    // (b) The displayed weight matches the KNOWN seeded value VERBATIM. This is the
    // load-bearing half that catches a `render_weight` `{:.2}` → `{:.1}` mutation:
    // the equality-vs-subtotal half above survives such a mutation (both cells share
    // `render_weight`, so both shift together), but the rendered weight would read
    // `1.0` instead of `0.95`, so the parsed value no longer equals `expected_weight`.
    assert!(
        (pairing.weight - expected_weight).abs() < 0.005,
        "sparse reproduce-by-hand: the SPARSE pairing's displayed weight \
         ({:.2}) must equal the known seeded value ({expected_weight:.2}) verbatim — \
         a `render_weight` format mutation (e.g. `{{:.2}}` → `{{:.1}}`) would render \
         the wrong value here; body was:\n{body}",
        pairing.weight
    );
}

/// Assert the ANTI-OPAQUE structural invariant on a rendered `/score` body: NO
/// displayed weight EVER appears without its accompanying per-claim breakdown table
/// (I-CS-2 / J-002c, the anti-opaque half of the CARDINAL gate). An opaque-number
/// regression — rendering a `Weight:` headline while hiding the per-claim breakdown
/// — silently re-creates the aggregator failure J-002 exists to avoid; this guard
/// makes it unshippable. Distinct from
/// [`assert_score_html_breakdown_sums_to_displayed_weight`] (which checks the
/// ARITHMETIC Σ-subtotal == weight): THIS guard checks the STRUCTURE — every weight
/// is STRUCTURALLY paired with a breakdown `<table>`, scanning the OBSERVABLE
/// rendered HTML only (Mandate 8 universe = port-exposed rendered surface).
///
/// Scans EVERY pairing `<section>` (the unit a weight renders under): a section that
/// shows a `Weight:` headline MUST also carry a breakdown `<table>`. Also asserts at
/// least one weight is present (a vacuous pass over a body with no weight would prove
/// nothing on a Scored surface).
pub fn assert_score_html_every_weight_has_a_breakdown(body: &str) {
    // Split on the per-pairing `<section>` boundary (the SAME boundary
    // `parse_score_pairings` uses). Text before the first `<section>` is chrome.
    let sections: Vec<&str> = body.split("<section").skip(1).collect();

    // The whole rendered surface must show ≥1 weight — a guard that passes vacuously
    // over a body with NO `Weight:` proves nothing on a Scored surface.
    let total_weights = body.matches("Weight:").count();
    assert!(
        total_weights >= 1,
        "anti-opaque (I-CS-2 / J-002c): the rendered `/score` body must show ≥1 \
         `Weight:` headline for the breakdown-presence guard to be meaningful; body \
         was:\n{body}"
    );

    // EVERY section that shows a weight MUST carry a breakdown `<table>` — no weight
    // is ever an opaque number detached from its per-claim decomposition. A weight
    // rendered OUTSIDE any `<section>` (i.e. in the chrome, before the first section)
    // would also be a breach: every `Weight:` occurrence must fall inside a section
    // that carries a table, so the in-section count must equal the total count.
    let mut weights_in_sections = 0usize;
    for section in &sections {
        let section_weights = section.matches("Weight:").count();
        if section_weights == 0 {
            continue;
        }
        weights_in_sections += section_weights;
        assert!(
            section.contains("<table"),
            "anti-opaque (I-CS-2 / J-002c): a `/score` pairing section renders a \
             `Weight:` headline with NO accompanying breakdown `<table>` — a weight \
             must NEVER be shown without its per-claim breakdown (opaque-number \
             regression); offending section:\n<section{section}"
        );
    }
    assert_eq!(
        weights_in_sections, total_weights,
        "anti-opaque (I-CS-2 / J-002c): every displayed `Weight:` must fall inside a \
         pairing <section> that carries a breakdown table; found {total_weights} \
         weight(s) total but only {weights_in_sections} inside breakdown-bearing \
         sections (a weight rendered outside any breakdown section is an opaque \
         number); body was:\n{body}"
    );
}

/// One parsed `/score` pairing: its displayed headline weight + the per-claim
/// subtotals read out of the breakdown table — both extracted from the OBSERVABLE
/// rendered HTML (never an internal struct). Used by
/// [`assert_score_html_breakdown_sums_to_displayed_weight`].
pub(crate) struct ParsedScorePairing {
    weight: f64,
    subtotals: Vec<f64>,
}

/// Parse every rendered pairing out of a `/score` body: split on the per-pairing
/// `<section>` boundary, then for each section extract the headline `Weight:`
/// value and the breakdown table's per-row subtotals (the LAST `<td>` of each
/// `<tbody>` row — the `Subtotal` column the renderer emits last). Plain string
/// scanning over the maud-emitted (compact) markup; no HTML/regex dependency so
/// the helper stays self-contained in the support module.
pub(crate) fn parse_score_pairings(body: &str) -> Vec<ParsedScorePairing> {
    body.split("<section")
        .skip(1) // text before the first <section> is chrome, never a pairing
        .filter_map(|section| {
            let weight = parse_weight(section)?;
            let subtotals = parse_row_subtotals(section);
            Some(ParsedScorePairing { weight, subtotals })
        })
        .collect()
}

/// Extract the headline weight from one pairing section: the number following the
/// rendered `Weight: ` text node (e.g. `Weight: 1.36 Strong`).
pub(crate) fn parse_weight(section: &str) -> Option<f64> {
    let after = section.split("Weight: ").nth(1)?;
    parse_leading_f64(after)
}

/// Extract each breakdown row's subtotal (the LAST `<td>` of every `<tbody>`
/// row). Scopes to the `<tbody>` so the `<thead>` header cells are never parsed
/// as numbers; the subtotal is the last `<td>` because the renderer emits it last
/// (Author, CID, Confidence, Author bonus, Triangulation bonus, Subtotal).
pub(crate) fn parse_row_subtotals(section: &str) -> Vec<f64> {
    let tbody = match section.split_once("<tbody>") {
        Some((_, rest)) => rest.split("</tbody>").next().unwrap_or(rest),
        None => return Vec::new(),
    };
    tbody
        .split("<tr>")
        .skip(1)
        .filter_map(|row| {
            // The subtotal is the LAST cell: take the text of the final `<td>`.
            let last_cell = row.rsplit("<td>").next()?;
            let value = last_cell.split("</td>").next()?;
            value.trim().parse::<f64>().ok()
        })
        .collect()
}

/// Parse the leading floating-point number out of a string slice (digits, an
/// optional leading sign, and a single decimal point), ignoring any trailing
/// markup/text. Returns `None` when no number leads the slice.
pub(crate) fn parse_leading_f64(s: &str) -> Option<f64> {
    let trimmed = s.trim_start();
    let mut seen_dot = false;
    let end = trimmed
        .char_indices()
        .take_while(|(i, c)| {
            c.is_ascii_digit()
                || (*c == '-' && *i == 0)
                || (*c == '.' && !std::mem::replace(&mut seen_dot, true))
        })
        .last()
        .map(|(i, c)| i + c.len_utf8())?;
    trimmed[..end].parse::<f64>().ok()
}

/// Assert a rendered `/score` body carries NO sign / publish / follow / subscribe
/// control — the read-only-surface guarantee on the score view (I-CS-1 / WD-CS-3).
/// The sibling of the slice-08 search no-write assertion. Scans the OBSERVABLE
/// rendered surface for control elements + bare control labels.
///
/// SCAFFOLD: true (slice-09).
pub fn assert_score_html_has_no_write_or_sign_control(body: &str) {
    let lowered = body.to_ascii_lowercase();
    for banned in [
        "name=\"sign\"",
        "sign claim",
        "sign & publish",
        "sign &amp; publish",
        "subscribe",
        ">follow<",
    ] {
        assert!(
            !lowered.contains(banned),
            "I-CS-1 / WD-CS-3: the `/score` surface must render NO sign / publish / \
             follow / subscribe control (the score is a read + pure compute; \
             signing/following stays in the CLI); found {banned:?} in body:\n{body}"
        );
    }
}
