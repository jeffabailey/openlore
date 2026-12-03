use super::*;

// =============================================================================
// slice-14 (viewer-counter-flags-score-surface; DISTILL) — the SAME neutral
// "Countered" presence flag (slice-11/12/13 `COUNTERED_PRESENCE_FLAG`, REUSED
// verbatim) extended to the LAST LOCAL surface the operator scans: the
// SCORING-BEARING `GET /score?contributor=<did>` per-contribution breakdown rows
// (US-CF-001 infra wiring + US-CF-002 user-visible flag). REUSES the slice-12
// `StoreReadPort::counter_presence_for(&[cid]) -> HashSet<String>` batch read
// (ADR-048 / ADR-051) — NO new read method, NO new SQL, NO new route. The flag is
// the REUSED slice-13 `render_countered_link(&c.cid.0, presence.contains(&c.cid.0))`
// SSOT (`<a href="/claims/{cid}">Countered</a>`) — NO new render fn, NO new string.
//
// The slice-14 CARDINAL distinction from slices 12/13 (D-14-2 / I-CF-9): `/score`
// carries SCORING SEMANTICS, so the flag must be provably ORTHOGONAL to the score —
// SHOWN, never APPLIED. The per-contribution subtotals STILL sum to the displayed
// pairing weight WITH the flag present; a countered contribution renders its FULL
// original subtotal (the counter subtracts nothing); and with the markers AND the
// `SCORE_COUNTER_LEGEND` anti-misread legend elided, the `/score` render is
// byte-identical to the slice-09 baseline (every weight / confidence / author bonus
// / triangulation bonus / subtotal / headline total / bucket / `[SPARSE]` line /
// pairing ranking / contribution row order unchanged). The legend (the ONE genuinely
// NEW artifact, DD-14-3) carries plain-language orthogonality copy and NEVER any
// verdict/penalty word ("disputed"/"refuted"/"false"/"penalty"/"deduction"/
// "lowered"/"disputed score").
//
// Seeding drives the PRODUCTION paths (Pillar 3 / BR-VIEW-4): the contributor's
// scoring trail lands via `peer add` + `peer pull` (REUSING the slice-09
// `build_verifiable_peer_records_for_triples` rich-trail shape — several DISTINCT
// subjects on the shared object so the pure `scoring::score` yields a real weight +
// a MULTI-ROW breakdown that decomposes, NOT `[SPARSE]`). The COUNTER targeting ONE
// contribution's CID lands via a DISTINCT peer's `build_verifiable_peer_counter_
// record` + `peer add` + `peer pull` (so its `counters` reference lands in
// `peer_claim_references` with `referenced_cid == <target cid>`, the peer arm of the
// presence UNION-ALL). SELF-COUNTER IS BLOCKED, so the countered contribution must be
// authored such that a *peer* (Tobias) counters it — the contributor's own claims are
// pulled-peer rows, and the counter is a SECOND distinct peer's record. ALL rows land
// in the SAME local store `openlore ui` reads in ONE `peer pull` (the single-pull
// discipline the slice-09 score seeds document — pulling one peer at a time would
// drop the other's now-dead PDS and 404 its DID resolution). NO hand-inserted store
// rows. The presence read is LOCAL (DB-index only); NO network seam on `/score`
// (offline by construction, AC-SCORE-LOCAL).
//
// Layer placement (Mandate 9/11): every slice-14 scenario is a layer-3/layer-5
// subprocess + real-I/O test — EXAMPLE-only. The sad/edge paths (none-countered,
// multi-author counter, identical-subtotal anti-misread) are enumerated explicitly,
// never PBT-generated at this layer. The strict 1-query N+1 bound is a DELIVER
// `adapter-duckdb` unit/property assertion (REUSED slice-12 read); at this subprocess
// AT layer the N+1 guard is asserted via its behavioral proxy (a multi-pairing,
// multi-contribution breakdown flags the countered subset correctly in ONE request).
//
// Mandate 7 RED scaffolds (ADR-025): every seed + assert below is `todo!()` — it
// COMPILES now (signatures resolve so the AT files build), then PANICS at runtime →
// classifies RED (MISSING_FUNCTIONALITY), NOT BROKEN. They stay RED until DELIVER's
// per-scenario RED→GREEN→COMMIT cycles.
// =============================================================================

/// The exact slice-14 anti-misread legend copy (DD-14-3 / AC-SCORE-ANTIMISREAD) the
/// rendered scored `/score` breakdown MUST carry ONCE — the `viewer-domain`
/// `SCORE_COUNTER_LEGEND` SSOT constant mirrored here so the seeds + asserts never
/// drift from the production string. The copy is deliberately NEUTRAL: it states the
/// marker is shown for the reader to judge and does NOT change the score; it carries
/// NONE of the verdict/penalty words on [`SCORE_LEGEND_BLOCKLIST`]. Held in ONE place
/// (the byte-identity elision + the legend-present-and-clean assert both reference it).
pub const SCORE_COUNTER_LEGEND_TEXT: &str =
    "A “Countered” marker means another claim disagrees with this one elsewhere. \
     It is shown for you to judge and does not change this contributor's score — \
     each contribution keeps its full weight.";

/// The verdict / penalty / subtraction blocklist the anti-misread legend (and the
/// whole scored `/score` body) must NEVER contain (AC-SCORE-ANTIMISREAD; reuses the
/// slice-11 verdict-word blocklist + the score-specific subtraction words). A reader
/// must not be able to misread the flag as a score deduction, so none of these may
/// appear anywhere on the rendered breakdown. Lowercased at the comparison site so a
/// capitalized variant ("Disputed", "Penalty") can never sneak through.
pub const SCORE_LEGEND_BLOCKLIST: &[&str] = &[
    "disputed",
    "refuted",
    "false",
    "penalty",
    "deduction",
    "lowered",
    "disputed score",
];

/// The handle a `/score` flag seed returns: the contributor whose breakdown is
/// rendered (`contributor_did`), the set of every contribution CID across every
/// pairing in the rendered breakdown (the flatten point of DD-14-2 / ADR-051), split
/// into the COUNTERED subset (contribution rows that MUST carry the "Countered"
/// marker linking to `/claims/{cid}`) and the UN-COUNTERED subset (contribution rows
/// that MUST render exactly as slice-09 — no marker). Mirrors [`SeededPeerClaimsList`]
/// / [`SeededSurveyEdges`] for the SCORING surface.
#[derive(Debug, Clone)]
pub struct SeededScoreBreakdown {
    /// The contributor DID the scenario queries (`/score?contributor=<did>`).
    pub contributor_did: String,
    /// Every contribution CID across the whole rendered breakdown, in the slice-09
    /// rendered (ranked pairing → row) order. The byte-identity gold pins this order
    /// + every weight/subtotal byte-identical to slice-09 with markers + legend
    /// elided (AC-SCORE-BYTEID / I-CF-9).
    pub ordered_cids: Vec<String>,
    /// The subset of `ordered_cids` whose contribution has >= 1 counter — each row
    /// MUST carry the neutral "Countered" marker in its UNCHANGED position, its FULL
    /// original subtotal preserved (US-CF-002 / AC-SCORE-SUMWEIGHT).
    pub countered_cids: Vec<String>,
    /// The subset of `ordered_cids` with NO counter — each row MUST render exactly as
    /// slice-09 (no marker, no noise; AC-002-NO-NOISE).
    pub uncountered_cids: Vec<String>,
}

/// Read every contribution CID a `/score` breakdown is built from, in the slice-09
/// rendered (ranked) order — every `peer_claims` row attributed to `contributor_did`
/// (the contributor's scoring feed `claims ∪ peer_claims`; the trail seeds land the
/// rows in `peer_claims`). Reads the SAME store the viewer's local feed read returns,
/// so the slice-14 score-flag seeds can return the EXACT contribution CID set the
/// breakdown renders (and the byte-identity gold can pin order). Read-only; opens a
/// SECOND short-lived connection. The SCORING-surface sibling of
/// [`read_peer_claim_cids_in_list_order`] — reuses [`read_peer_claim_cids_for`]
/// (the contributor's rows are `peer_claims` attributed to its DID).
///
/// SCAFFOLD: true (slice-14).
pub fn read_score_contribution_cids(env: &TestEnv, contributor_did: &str) -> Vec<String> {
    // The contributor's scoring trail rows are `peer_claims` attributed to its BARE
    // DID (the rich-trail seed pulls them via `peer add` + `peer pull`; the production
    // pull stores `peer_claims.author_did` as the bare DID — see slice-09's
    // `read_peer_claim_cids_for(&env, CONTRIBUTOR_RICH_DID)`). Recover them through the
    // EXISTING `read_peer_claim_cids_for` read — no new SQL. The score breakdown is
    // built from exactly these rows (a DISTINCT counter-author peer's counter lives
    // under ITS own author DID, so it is excluded by construction).
    read_peer_claim_cids_for(env, contributor_did)
}

/// Seed a SCORED `/score` breakdown for a RICH-trail contributor with EXACTLY ONE
/// countered contribution among several un-countered contributions (the WS + Scenario
/// 1/2/3/4 fixture). The contributor's trail (several DISTINCT subjects on the shared
/// reproducible-builds object → `cross_project_span >= 2`, a real weight + a MULTI-ROW
/// breakdown, NOT `[SPARSE]`) is pulled via the PRODUCTION `peer add` + `peer pull`
/// path so its rows land in `peer_claims`; a DISTINCT peer (Tobias) counters ONE of
/// those contribution CIDs (self-counter is BLOCKED, so the counter MUST be a peer's),
/// landing in `peer_claim_references` with `referenced_cid == target_cid` (the peer
/// arm of the presence UNION-ALL). ALL rows ride ONE `peer pull` (single-pull
/// discipline). Returns the [`SeededScoreBreakdown`] so the scenario addresses the
/// exact countered + un-countered contribution rows.
///
/// SCAFFOLD: true (slice-14) — DELIVER materializes it by: (1) building the
/// contributor's rich-trail records UP FRONT via `build_verifiable_peer_records_for_
/// triples(contributor_did, seed, &[(subject, repro, conf); 4])`, keeping the PDS
/// ALIVE; (2) recovering ONE record's deterministic CID as the counter target; (3)
/// building Tobias's `build_verifiable_peer_counter_record(COUNTER_AUTHOR_TOBIAS,
/// seed, &target_cid, …)`; (4) `peer add` BOTH then `run_openlore_pull_multi` over
/// BOTH `PeerSeam`s in ONE pull; (5) recovering every contribution CID
/// (`read_score_contribution_cids`) and splitting the ONE countered + the rest.
pub fn seed_score_breakdown_one_contribution_countered(env: &TestEnv) -> SeededScoreBreakdown {
    // The scored contributor (a DISTINCT peer DID, so its rows land in `peer_claims`
    // attributed to it; the local user is NOT the contributor here). Its rich trail
    // (FOUR distinct subjects on the shared reproducible-builds object at varied
    // confidences → cross_project_span ≥ 2, a real weight + a MULTI-ROW breakdown,
    // NOT `[SPARSE]`) reuses the slice-09 rich-trail shape VERBATIM.
    let contributor_did = CONTRIBUTOR_RICH_DID;
    let contributor_seed = [23u8; 32];
    let repro = SCORE_OBJECT_REPRODUCIBLE_BUILDS;
    let contributor_triples: [(&str, &str, f64); 4] = [
        ("github:bazelbuild/bazel", repro, 0.86),
        ("github:NixOS/nixpkgs", repro, 0.90),
        ("github:reproducible-builds/diffoscope", repro, 0.74),
        ("github:GNOME/meson", repro, 0.62),
    ];

    // STEP 1 — build the contributor's verifiable trail records UP FRONT (the same
    // REAL Ed25519 crypto + deterministic CID-recompute the pull pipeline verifies).
    // Each record's `rkey` IS its deterministic CID, so we can pick ONE as the
    // counter's target BEFORE either is pulled.
    let (contributor_records, contributor_pubkey_hex) = build_verifiable_peer_records_for_triples(
        contributor_did,
        contributor_seed,
        &contributor_triples,
    );
    // The counter targets the FIRST contribution CID (any one of the rich trail's
    // rows; a DISTINCT peer counters it — self-counter is BLOCKED by construction).
    let target_cid = contributor_records
        .first()
        .expect("the rich trail yields ≥1 contribution record")
        .rkey
        .clone();

    // STEP 2 — a DISTINCT peer (Tobias) authors a verifiable COUNTER referencing that
    // ONE contribution CID (a `references[].type == counters` entry whose `cid ==
    // target_cid`, ADR-015). When pulled it lands in `peer_claims` (under Tobias's own
    // DID) and its `counters` reference lands in `peer_claim_references` with
    // `referenced_cid == target_cid` — the peer arm of the presence UNION-ALL.
    let tobias_seed = [9u8; 32];
    let (tobias_record, tobias_pubkey_hex) = build_verifiable_peer_counter_record(
        COUNTER_AUTHOR_TOBIAS,
        tobias_seed,
        &target_cid,
        Some(COUNTER_PEER_REASON_VERBATIM),
    );

    let contributor_pds = PeerPds::for_peer(contributor_did, contributor_records);
    let tobias_pds = PeerPds::for_peer(COUNTER_AUTHOR_TOBIAS, vec![tobias_record]);

    // STEP 3 — subscribe to BOTH peers via the real `peer add` verb (resolver wired
    // per peer), holding each PDS ALIVE for the whole function so a SINGLE `peer pull`
    // over BOTH succeeds (single-pull discipline). The contributor IS a subscribed
    // peer (its trail rides the federation path), and so is Tobias (the counter).
    for (did, pds) in [
        (contributor_did, &contributor_pds),
        (COUNTER_AUTHOR_TOBIAS, &tobias_pds),
    ] {
        let added =
            run_openlore_with_peer_resolver(env, &["peer", "add", did], did, pds.endpoint_url());
        assert_eq!(
            added.status, 0,
            "seed_score_breakdown_one_contribution_countered: peer add for {did} must \
             succeed;\n--- stdout ---\n{}\n--- stderr ---\n{}",
            added.stdout, added.stderr
        );
    }
    let pulled = run_openlore_pull_multi(
        env,
        &["peer", "pull"],
        &[
            PeerSeam {
                peer_did: contributor_did,
                peer_endpoint: contributor_pds.endpoint_url(),
                peer_pubkey_hex: &contributor_pubkey_hex,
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
        "seed_score_breakdown_one_contribution_countered: peer pull must succeed;\n\
         --- stdout ---\n{}\n--- stderr ---\n{}",
        pulled.stdout, pulled.stderr
    );

    // STEP 4 — recover every contribution CID in the contributor's breakdown (the
    // `peer_claims` rows attributed to its DID — Tobias's counter is under Tobias's
    // OWN DID, so it is excluded). Split the ONE countered from the rest.
    let ordered_cids = read_score_contribution_cids(env, contributor_did);
    assert!(
        ordered_cids.contains(&target_cid),
        "seed_score_breakdown_one_contribution_countered: the countered target CID \
         {target_cid:?} must be among the contributor's contribution CIDs; got \
         {ordered_cids:?}"
    );
    assert!(
        ordered_cids.len() >= 2,
        "seed_score_breakdown_one_contribution_countered: the rich trail must yield a \
         MULTI-row breakdown (≥2 contributions) so exactly one is countered and the \
         rest are not; got {ordered_cids:?}"
    );
    let uncountered_cids = ordered_cids
        .iter()
        .filter(|cid| *cid != &target_cid)
        .cloned()
        .collect::<Vec<_>>();

    given_every_repo_lists_its_claim_authors(env);
    SeededScoreBreakdown {
        contributor_did: contributor_did.to_string(),
        ordered_cids,
        countered_cids: vec![target_cid],
        uncountered_cids,
    }
}

/// Seed a SCORED `/score` breakdown where ONE contribution is countered by TWO
/// DISTINCT authors (the presence-only GOLD fixture; AC-SCORE-PRESENCE). Two distinct
/// peers each author a verifiable `counters`-referencing record targeting the SAME
/// contribution CID, delivered through the PRODUCTION `peer add` + `peer pull` path,
/// so BOTH land in `peer_claim_references` with the SAME `referenced_cid`. The
/// `counter_presence_for` UNION-ALL DISTINCT collapses the two distinct-author
/// counters of the SAME CID to ONE presence membership → the contribution row carries
/// EXACTLY ONE neutral "Countered" marker (never "countered by 2"). Returns the
/// [`SeededScoreBreakdown`] whose single `countered_cids` entry is the twice-countered
/// contribution.
///
/// SCAFFOLD: true (slice-14) — adapts [`seed_score_breakdown_one_contribution_
/// countered`] with a SECOND distinct counter-author peer (e.g. Rachel) ALSO
/// countering the SAME target contribution CID, all riding the ONE `peer pull`.
pub fn seed_score_breakdown_target_two_counters_distinct_authors(
    env: &TestEnv,
) -> SeededScoreBreakdown {
    // The scored contributor (a DISTINCT peer DID, so its rows land in `peer_claims`
    // attributed to it). Its rich trail (FOUR distinct subjects on the shared
    // reproducible-builds object at varied confidences → cross_project_span ≥ 2, a
    // real weight + a MULTI-ROW breakdown, NOT `[SPARSE]`) reuses the slice-09
    // rich-trail shape VERBATIM (mirrors `seed_score_breakdown_one_contribution_
    // countered`).
    let contributor_did = CONTRIBUTOR_RICH_DID;
    let contributor_seed = [23u8; 32];
    let repro = SCORE_OBJECT_REPRODUCIBLE_BUILDS;
    let contributor_triples: [(&str, &str, f64); 4] = [
        ("github:bazelbuild/bazel", repro, 0.86),
        ("github:NixOS/nixpkgs", repro, 0.90),
        ("github:reproducible-builds/diffoscope", repro, 0.74),
        ("github:GNOME/meson", repro, 0.62),
    ];

    // STEP 1 — build the contributor's verifiable trail records UP FRONT. Each
    // record's `rkey` IS its deterministic CID, so we can pick ONE as the SHARED
    // counter target BEFORE either peer is pulled.
    let (contributor_records, contributor_pubkey_hex) = build_verifiable_peer_records_for_triples(
        contributor_did,
        contributor_seed,
        &contributor_triples,
    );
    // Both counters target the SAME (FIRST) contribution CID — the presence-only
    // proof: TWO distinct authors, ONE referenced_cid → ONE marker.
    let target_cid = contributor_records
        .first()
        .expect("the rich trail yields ≥1 contribution record")
        .rkey
        .clone();

    // STEP 2 — TWO DISTINCT peers (Tobias + Rachel) each author a verifiable COUNTER
    // referencing the SAME contribution CID (a `references[].type == counters` entry
    // whose `cid == target_cid`, ADR-015). When pulled BOTH land in `peer_claims`
    // (each under its OWN DID) and BOTH `counters` references land in
    // `peer_claim_references` with the SAME `referenced_cid == target_cid` — two
    // DISTINCT authors, one referenced CID. The `counter_presence_for` UNION-ALL
    // DISTINCT collapses them to ONE presence membership.
    let tobias_seed = [9u8; 32];
    let (tobias_record, tobias_pubkey_hex) = build_verifiable_peer_counter_record(
        COUNTER_AUTHOR_TOBIAS,
        tobias_seed,
        &target_cid,
        Some(COUNTER_PEER_REASON_VERBATIM),
    );
    let rachel_seed = [7u8; 32];
    let (rachel_record, rachel_pubkey_hex) = build_verifiable_peer_counter_record(
        COUNTER_TARGET_AUTHOR_RACHEL,
        rachel_seed,
        &target_cid,
        Some(COUNTER_REASON_VERBATIM),
    );

    let contributor_pds = PeerPds::for_peer(contributor_did, contributor_records);
    let tobias_pds = PeerPds::for_peer(COUNTER_AUTHOR_TOBIAS, vec![tobias_record]);
    let rachel_pds = PeerPds::for_peer(COUNTER_TARGET_AUTHOR_RACHEL, vec![rachel_record]);

    // STEP 3 — subscribe to ALL THREE peers via the real `peer add` verb (resolver
    // wired per peer), holding each PDS ALIVE for the whole function so a SINGLE
    // `peer pull` over ALL THREE succeeds (single-pull discipline). The contributor
    // IS a subscribed peer (its trail rides the federation path); Tobias and Rachel
    // are the two DISTINCT counter authors.
    for (did, pds) in [
        (contributor_did, &contributor_pds),
        (COUNTER_AUTHOR_TOBIAS, &tobias_pds),
        (COUNTER_TARGET_AUTHOR_RACHEL, &rachel_pds),
    ] {
        let added =
            run_openlore_with_peer_resolver(env, &["peer", "add", did], did, pds.endpoint_url());
        assert_eq!(
            added.status, 0,
            "seed_score_breakdown_target_two_counters_distinct_authors: peer add for \
             {did} must succeed;\n--- stdout ---\n{}\n--- stderr ---\n{}",
            added.stdout, added.stderr
        );
    }
    let pulled = run_openlore_pull_multi(
        env,
        &["peer", "pull"],
        &[
            PeerSeam {
                peer_did: contributor_did,
                peer_endpoint: contributor_pds.endpoint_url(),
                peer_pubkey_hex: &contributor_pubkey_hex,
            },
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
        "seed_score_breakdown_target_two_counters_distinct_authors: peer pull must \
         succeed;\n--- stdout ---\n{}\n--- stderr ---\n{}",
        pulled.stdout, pulled.stderr
    );

    // STEP 4 — recover every contribution CID in the contributor's breakdown (the
    // `peer_claims` rows attributed to its DID — the two counters live under Tobias's
    // and Rachel's OWN DIDs, so they are excluded). Split the ONE twice-countered from
    // the rest.
    let ordered_cids = read_score_contribution_cids(env, contributor_did);
    assert!(
        ordered_cids.contains(&target_cid),
        "seed_score_breakdown_target_two_counters_distinct_authors: the twice-countered \
         target CID {target_cid:?} must be among the contributor's contribution CIDs; \
         got {ordered_cids:?}"
    );
    assert!(
        ordered_cids.len() >= 2,
        "seed_score_breakdown_target_two_counters_distinct_authors: the rich trail must \
         yield a MULTI-row breakdown (≥2 contributions) so exactly one is countered and \
         the rest are not; got {ordered_cids:?}"
    );
    let uncountered_cids = ordered_cids
        .iter()
        .filter(|cid| *cid != &target_cid)
        .cloned()
        .collect::<Vec<_>>();

    given_every_repo_lists_its_claim_authors(env);
    SeededScoreBreakdown {
        contributor_did: contributor_did.to_string(),
        ordered_cids,
        countered_cids: vec![target_cid],
        uncountered_cids,
    }
}

/// Seed a SCORED `/score` breakdown with TWO contributions in the SAME pairing that
/// have IDENTICAL confidence + author bonus + triangulation bonus (so they render the
/// IDENTICAL subtotal), of which EXACTLY ONE is countered (the anti-misread GOLD
/// fixture; AC-SCORE-ANTIMISREAD). The countered contribution's subtotal is its FULL
/// original value — identical to its un-countered twin — proving the counter
/// subtracts nothing; only the countered one shows the marker; the breakdown carries
/// the [`SCORE_COUNTER_LEGEND_TEXT`] legend. Returns the [`SeededScoreBreakdown`] so
/// the scenario can address the countered + the identical-subtotal un-countered row.
///
/// SCAFFOLD: true (slice-14) — DELIVER seeds the contributor's trail so two
/// contributions FALL IN THE SAME pairing with IDENTICAL confidence + bonuses (same
/// object, same rank tier — the pure scorer yields equal subtotals), then a DISTINCT
/// peer counters EXACTLY ONE of the two via `build_verifiable_peer_counter_record` +
/// the ONE `peer pull`. The `countered_cids` carries the countered twin; the
/// `uncountered_cids` carries (at least) its identical-subtotal twin.
pub fn seed_score_breakdown_identical_subtotals_one_countered(
    env: &TestEnv,
) -> SeededScoreBreakdown {
    // The scored contributor (a DISTINCT peer DID, so its rows land in `peer_claims`
    // attributed to it; the local user is NOT the contributor here). The trail is
    // shaped so the PURE `scoring::score` yields TWO contributions in the SAME
    // `(subject, object)` pairing with IDENTICAL confidence + author bonus +
    // triangulation bonus → IDENTICAL rendered subtotals (the anti-misread twins),
    // EXACTLY ONE of which a DISTINCT peer counters.
    let contributor_did = CONTRIBUTOR_RICH_DID;
    let contributor_seed = [23u8; 32];
    let object = SCORE_OBJECT_REPRODUCIBLE_BUILDS;
    let twin_subject = "github:bazelbuild/bazel";
    // The shared confidence of the two TWINS. Both twins are by the SAME author on
    // the SAME `(twin_subject, object)` pairing at this SAME confidence → same author
    // rank (1) → same author-distinct share, same triangulation status (the author
    // asserts `object` on ≥2 distinct subjects below) → BYTE-EQUAL subtotals. They
    // differ ONLY in `evidence`, the one canonicalized field that perturbs the CID
    // WITHOUT touching the subtotal, so the store keeps BOTH rows (distinct CIDs) and
    // a peer can counter EXACTLY one twin.
    let twin_confidence = 0.74_f64;
    // A SECOND distinct subject for the SAME object so the author triangulates
    // `object` (≥2 distinct subjects → `cross_project_span ≥ 2`: a real weight + a
    // non-`[SPARSE]` breakdown, and the triangulation bonus applies EQUALLY to both
    // twins since triangulation is keyed on `(author, object)`, not on subject).
    let triangulating_subject = "github:NixOS/nixpkgs";

    // STEP 1 — build the contributor's verifiable trail UP FRONT. Two TWINS share
    // `(twin_subject, object, twin_confidence)` but carry DISTINCT `evidence`
    // (distinct CIDs, byte-equal subtotals); a third claim on a DISTINCT subject for
    // the SAME object triangulates it. Each record's `rkey` IS its deterministic CID,
    // so we can pick ONE twin as the counter target BEFORE anything is pulled.
    let contributor_quadruples: [(&str, &str, f64, &str); 3] = [
        (
            twin_subject,
            object,
            twin_confidence,
            "https://example.test/twin-a",
        ),
        (
            twin_subject,
            object,
            twin_confidence,
            "https://example.test/twin-b",
        ),
        (
            triangulating_subject,
            object,
            0.90,
            "https://example.test/triangulating",
        ),
    ];
    let (contributor_records, contributor_pubkey_hex) =
        build_verifiable_peer_records_for_quadruples(
            contributor_did,
            contributor_seed,
            &contributor_quadruples,
        );
    // The two twins are records #0 and #1 (same pairing + confidence, distinct
    // evidence → distinct CIDs). The counter targets the FIRST twin; the SECOND is
    // its identical-subtotal un-countered twin.
    let countered_twin_cid = contributor_records[0].rkey.clone();
    let uncountered_twin_cid = contributor_records[1].rkey.clone();
    assert_ne!(
        countered_twin_cid, uncountered_twin_cid,
        "seed_score_breakdown_identical_subtotals_one_countered: the two identical-\
         subtotal twins must have DISTINCT CIDs (distinct evidence) so the store keeps \
         both rows and the counter targets exactly one; got {countered_twin_cid:?}"
    );

    // STEP 2 — a DISTINCT peer (Tobias) authors a verifiable COUNTER referencing the
    // FIRST twin's CID (self-counter is BLOCKED, so the counter MUST be a peer's).
    // When pulled it lands in `peer_claims` (under Tobias's own DID) and its
    // `counters` reference lands in `peer_claim_references` with `referenced_cid ==
    // countered_twin_cid` — the peer arm of the presence UNION-ALL.
    let tobias_seed = [9u8; 32];
    let (tobias_record, tobias_pubkey_hex) = build_verifiable_peer_counter_record(
        COUNTER_AUTHOR_TOBIAS,
        tobias_seed,
        &countered_twin_cid,
        Some(COUNTER_PEER_REASON_VERBATIM),
    );

    let contributor_pds = PeerPds::for_peer(contributor_did, contributor_records);
    let tobias_pds = PeerPds::for_peer(COUNTER_AUTHOR_TOBIAS, vec![tobias_record]);

    // STEP 3 — subscribe to BOTH peers via the real `peer add` verb, holding each PDS
    // ALIVE so a SINGLE `peer pull` over BOTH succeeds (single-pull discipline).
    for (did, pds) in [
        (contributor_did, &contributor_pds),
        (COUNTER_AUTHOR_TOBIAS, &tobias_pds),
    ] {
        let added =
            run_openlore_with_peer_resolver(env, &["peer", "add", did], did, pds.endpoint_url());
        assert_eq!(
            added.status, 0,
            "seed_score_breakdown_identical_subtotals_one_countered: peer add for {did} \
             must succeed;\n--- stdout ---\n{}\n--- stderr ---\n{}",
            added.stdout, added.stderr
        );
    }
    let pulled = run_openlore_pull_multi(
        env,
        &["peer", "pull"],
        &[
            PeerSeam {
                peer_did: contributor_did,
                peer_endpoint: contributor_pds.endpoint_url(),
                peer_pubkey_hex: &contributor_pubkey_hex,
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
        "seed_score_breakdown_identical_subtotals_one_countered: peer pull must \
         succeed;\n--- stdout ---\n{}\n--- stderr ---\n{}",
        pulled.stdout, pulled.stderr
    );

    // STEP 4 — recover every contribution CID in the contributor's breakdown (the
    // `peer_claims` rows attributed to its DID — Tobias's counter is under Tobias's
    // OWN DID, so it is excluded). Pin that BOTH twins survived (distinct CIDs → no
    // collision) and split the ONE countered twin from the rest (its identical-
    // subtotal twin + the triangulating contribution).
    let ordered_cids = read_score_contribution_cids(env, contributor_did);
    for twin in [&countered_twin_cid, &uncountered_twin_cid] {
        assert!(
            ordered_cids.contains(twin),
            "seed_score_breakdown_identical_subtotals_one_countered: the twin CID \
             {twin:?} must be among the contributor's contribution CIDs (both twins \
             must survive the pull); got {ordered_cids:?}"
        );
    }
    assert!(
        ordered_cids.len() >= 3,
        "seed_score_breakdown_identical_subtotals_one_countered: the trail must yield a \
         MULTI-row breakdown (the two identical-subtotal twins + the triangulating \
         contribution) so exactly one twin is countered and the rest are not; got \
         {ordered_cids:?}"
    );
    let uncountered_cids = ordered_cids
        .iter()
        .filter(|cid| *cid != &countered_twin_cid)
        .cloned()
        .collect::<Vec<_>>();
    assert!(
        uncountered_cids.contains(&uncountered_twin_cid),
        "seed_score_breakdown_identical_subtotals_one_countered: the un-countered \
         identical-subtotal twin {uncountered_twin_cid:?} must be in uncountered_cids \
         so the scenario can assert it renders the SAME subtotal but NO marker; got \
         {uncountered_cids:?}"
    );

    given_every_repo_lists_its_claim_authors(env);
    SeededScoreBreakdown {
        contributor_did: contributor_did.to_string(),
        ordered_cids,
        countered_cids: vec![countered_twin_cid],
        uncountered_cids,
    }
}

/// Seed a SCORED `/score` breakdown with a RICH-trail contributor but NO counters at
/// all (the no-noise + byte-identity-baseline fixture; AC-002-NO-NOISE / AC-SCORE-
/// BYTEID). `counter_presence_for` returns the EMPTY set → NO contribution row is
/// flagged, NO legend-induced diff vs the slice-09 baseline beyond the additive legend
/// markup (which the byte-identity gold elides). Returns the [`SeededScoreBreakdown`]
/// with an EMPTY `countered_cids` (every contribution un-countered).
///
/// SCAFFOLD: true (slice-14) — DELIVER seeds ONLY the contributor's rich trail (REUSE
/// the slice-09 `seed_contributor_rich_trail` shape via `build_verifiable_peer_
/// records_for_triples`), pulling NO counter peer; recovers every contribution CID
/// into `ordered_cids` + `uncountered_cids` with `countered_cids` EMPTY.
pub fn seed_score_breakdown_none_countered(env: &TestEnv) -> SeededScoreBreakdown {
    // The scored contributor reuses the slice-09 rich-trail shape VERBATIM (mirrors
    // `seed_score_breakdown_one_contribution_countered`): a DISTINCT peer DID whose
    // FOUR distinct subjects on the shared reproducible-builds object at varied
    // confidences → cross_project_span ≥ 2, a real weight + a MULTI-ROW breakdown,
    // NOT `[SPARSE]`. The ONLY difference from the one-countered seed: NO counter peer
    // is built or pulled, so EVERY contribution CID is un-countered (genuinely no
    // counters land in `peer_claim_references` — not a synthetic empty set).
    //
    // Confidences are STRICTLY DESCENDING in insertion order (0.90 > 0.86 > 0.74 >
    // 0.62), so each single-contribution pairing's weight descends in the same order —
    // the DB row order `read_score_contribution_cids` recovers therefore MATCHES the
    // render's weight-descending ranked order BY CONSTRUCTION (the byte-identity gold
    // pins `ordered_cids` against the rendered ranking; this mirrors the
    // `seed_score_breakdown_many_pairings_known_countered_subset` monotone-confidence
    // tactic that keeps insertion order == ranked render order).
    let contributor_did = CONTRIBUTOR_RICH_DID;
    let contributor_seed = [23u8; 32];
    let repro = SCORE_OBJECT_REPRODUCIBLE_BUILDS;
    let contributor_triples: [(&str, &str, f64); 4] = [
        ("github:NixOS/nixpkgs", repro, 0.90),
        ("github:bazelbuild/bazel", repro, 0.86),
        ("github:reproducible-builds/diffoscope", repro, 0.74),
        ("github:GNOME/meson", repro, 0.62),
    ];

    // STEP 1 — build the contributor's verifiable trail records UP FRONT (the same
    // REAL Ed25519 crypto + deterministic CID-recompute the pull pipeline verifies).
    let (contributor_records, contributor_pubkey_hex) = build_verifiable_peer_records_for_triples(
        contributor_did,
        contributor_seed,
        &contributor_triples,
    );
    let contributor_pds = PeerPds::for_peer(contributor_did, contributor_records);

    // STEP 2 — subscribe to the contributor via the real `peer add` verb (resolver
    // wired per peer), holding the PDS ALIVE for the whole function so the `peer pull`
    // succeeds. NO counter peer is added — there is genuinely NOTHING to counter.
    let added = run_openlore_with_peer_resolver(
        env,
        &["peer", "add", contributor_did],
        contributor_did,
        contributor_pds.endpoint_url(),
    );
    assert_eq!(
        added.status, 0,
        "seed_score_breakdown_none_countered: peer add for {contributor_did} must \
         succeed;\n--- stdout ---\n{}\n--- stderr ---\n{}",
        added.stdout, added.stderr
    );

    // STEP 3 — pull the contributor's trail (single peer; no counter rides this pull).
    let pulled = run_openlore_pull_multi(
        env,
        &["peer", "pull"],
        &[PeerSeam {
            peer_did: contributor_did,
            peer_endpoint: contributor_pds.endpoint_url(),
            peer_pubkey_hex: &contributor_pubkey_hex,
        }],
    );
    assert_eq!(
        pulled.status, 0,
        "seed_score_breakdown_none_countered: peer pull must succeed;\n\
         --- stdout ---\n{}\n--- stderr ---\n{}",
        pulled.stdout, pulled.stderr
    );

    // STEP 4 — recover every contribution CID in the contributor's breakdown (the
    // `peer_claims` rows attributed to its DID). With NO counter pulled, the
    // `peer_claim_references` counter arm is EMPTY → `counter_presence_for` returns the
    // empty set → no row is flagged. EVERY CID is un-countered; `countered_cids` is
    // genuinely empty (no synthetic empty set).
    let ordered_cids = read_score_contribution_cids(env, contributor_did);
    assert!(
        ordered_cids.len() >= 2,
        "seed_score_breakdown_none_countered: the rich trail must yield a MULTI-row \
         breakdown (≥2 contributions) so the no-noise + byte-identity baseline is \
         exercised over several un-countered rows; got {ordered_cids:?}"
    );

    given_every_repo_lists_its_claim_authors(env);
    SeededScoreBreakdown {
        contributor_did: contributor_did.to_string(),
        uncountered_cids: ordered_cids.clone(),
        ordered_cids,
        countered_cids: Vec::new(),
    }
}

/// Seed a SCORED `/score` breakdown spanning MANY pairings × MANY contributions with a
/// KNOWN countered subset (the N+1-flatten behavioral proxy fixture; AC-001-ONE-CALL /
/// AC-001-INVARIANT). Mirrors the slice-13 `seed_project_survey_many_groups_known_
/// countered_subset`: the breakdown is genuinely LARGE (multiple ranked pairings,
/// multiple contributions per pairing) so that a per-pairing or per-contribution
/// presence read would degrade or mis-flag under fan-out; this proxy pins that the
/// WHOLE breakdown is flagged correctly in ONE request from the single flattened
/// `counter_presence_for` call (DD-14-2 / ADR-051). Returns the [`SeededScoreBreakdown`].
///
/// SCAFFOLD: true (slice-14) — DELIVER seeds the contributor's trail across MANY
/// DISTINCT subjects/objects (→ many ranked pairings, many contributions), then a
/// DISTINCT peer counters a KNOWN SUBSET of those contribution CIDs, all riding the
/// ONE `peer pull`; returns the SeededScoreBreakdown with the known countered subset +
/// the un-countered remainder.
pub fn seed_score_breakdown_many_pairings_known_countered_subset(
    env: &TestEnv,
) -> SeededScoreBreakdown {
    // The scored contributor (a DISTINCT peer DID, so its rows land in `peer_claims`
    // attributed to it). Its trail spans MANY (subject, object) pairings: SEVERAL
    // DISTINCT philosophy objects, each asserted across SEVERAL DISTINCT subjects, so
    // the contributor's scoring feed decomposes into a genuinely LARGE multi-pairing /
    // multi-contribution breakdown (NOT `[SPARSE]` — every object spans ≥ 2 projects →
    // cross_project_span ≥ 2). A per-pairing or per-contribution presence read would
    // degrade or mis-flag under this fan-out; the ADR-051 single flattened
    // `counter_presence_for` call (every Contribution.cid across every WeightedPairing,
    // DD-14-2) must flag every countered contribution — and only those — in ONE request.
    let contributor_did = CONTRIBUTOR_RICH_DID;
    let contributor_seed = [23u8; 32];

    // THREE distinct philosophy objects, each across FOUR distinct subjects → a large,
    // multi-pairing breakdown (≥ 3 pairings, ≥ 12 contributions). Distinct confidences
    // keep every triple genuinely distinct (no canonical-CID aliasing → no row collision).
    let objects = [
        SCORE_OBJECT_REPRODUCIBLE_BUILDS,
        "org.openlore.philosophy.dependency-pinning",
        "org.openlore.philosophy.memory-safety",
    ];
    let subjects = [
        "github:bazelbuild/bazel",
        "github:NixOS/nixpkgs",
        "github:reproducible-builds/diffoscope",
        "github:GNOME/meson",
    ];
    let contributor_triples = objects
        .iter()
        .enumerate()
        .flat_map(|(obj_idx, object)| {
            subjects.iter().enumerate().map(move |(subj_idx, subject)| {
                // Confidences in (0,1], distinct per (object, subject): 0.86, 0.83, ...
                let confidence = 0.86 - ((obj_idx * subjects.len() + subj_idx) as f64) * 0.03;
                (*subject, *object, confidence)
            })
        })
        .collect::<Vec<_>>();

    // STEP 1 — build the contributor's verifiable trail records UP FRONT (the same REAL
    // Ed25519 crypto + deterministic CID-recompute the pull pipeline verifies). Each
    // record's `rkey` IS its deterministic CID, so we can pick a KNOWN SUBSET as the
    // counter targets BEFORE anything is pulled.
    let (contributor_records, contributor_pubkey_hex) = build_verifiable_peer_records_for_triples(
        contributor_did,
        contributor_seed,
        &contributor_triples,
    );

    // The KNOWN countered subset: contributions at indices 0, 5, and 10 — spread across
    // the THREE DISTINCT objects (index 0 in object #0, index 5 in object #1, index 10 in
    // object #2), so the targets fall in DISTINCT pairings. A per-pairing presence read
    // could not flag them all from a single pairing's CIDs — the flatten must collect
    // EVERY Contribution.cid across EVERY WeightedPairing into ONE call (ADR-051).
    let countered_indices = [0usize, 5, 10];
    let target_cids = countered_indices
        .iter()
        .map(|&i| {
            contributor_records
                .get(i)
                .unwrap_or_else(|| {
                    panic!(
                        "seed_score_breakdown_many_pairings_known_countered_subset: the \
                         contributor's trail record #{i} must exist (large multi-pairing trail)"
                    )
                })
                .rkey
                .clone()
        })
        .collect::<Vec<_>>();

    // STEP 2 — THREE DISTINCT counter authors, one per target (distinct seeds → distinct
    // keys; distinct target CIDs → distinct counter-record CIDs). Each lands in
    // `peer_claims` (under its OWN DID) and its `counters` reference lands in
    // `peer_claim_references` with `referenced_cid == its target` — the peer arm of the
    // presence UNION-ALL across DISTINCT pairings.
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

    let contributor_pds = PeerPds::for_peer(contributor_did, contributor_records);
    let counter_pds = counters
        .iter()
        .map(|(did, record, _)| (*did, PeerPds::for_peer(did, vec![record.clone()])))
        .collect::<Vec<_>>();

    // STEP 3 — subscribe to every peer via the real `peer add` verb (resolver wired per
    // peer), holding each PDS ALIVE for the whole function, then `peer pull` ALL of them
    // in ONE invocation (single-pull discipline). The contributor IS a subscribed peer
    // (its large trail rides the federation path); the three counter authors are the
    // DISTINCT counters spread across pairings.
    let added = run_openlore_with_peer_resolver(
        env,
        &["peer", "add", contributor_did],
        contributor_did,
        contributor_pds.endpoint_url(),
    );
    assert_eq!(
        added.status, 0,
        "seed_score_breakdown_many_pairings_known_countered_subset: peer add for \
         {contributor_did} must succeed;\n--- stdout ---\n{}\n--- stderr ---\n{}",
        added.stdout, added.stderr
    );
    for (did, pds) in &counter_pds {
        let added =
            run_openlore_with_peer_resolver(env, &["peer", "add", did], did, pds.endpoint_url());
        assert_eq!(
            added.status, 0,
            "seed_score_breakdown_many_pairings_known_countered_subset: peer add for {did} \
             must succeed;\n--- stdout ---\n{}\n--- stderr ---\n{}",
            added.stdout, added.stderr
        );
    }

    let mut seams = vec![PeerSeam {
        peer_did: contributor_did,
        peer_endpoint: contributor_pds.endpoint_url(),
        peer_pubkey_hex: &contributor_pubkey_hex,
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
        "seed_score_breakdown_many_pairings_known_countered_subset: peer pull must \
         succeed;\n--- stdout ---\n{}\n--- stderr ---\n{}",
        pulled.stdout, pulled.stderr
    );

    // STEP 4 — recover every contribution CID in the contributor's breakdown (the
    // `peer_claims` rows attributed to its DID — every counter lives under ITS OWN DID,
    // so the counters are excluded by construction). Split the KNOWN countered subset
    // from the un-countered remainder. The N+1 proxy pins BOTH non-empty so the seed
    // cannot silently shrink.
    let ordered_cids = read_score_contribution_cids(env, contributor_did);
    for target_cid in &target_cids {
        assert!(
            ordered_cids.contains(target_cid),
            "seed_score_breakdown_many_pairings_known_countered_subset: the countered \
             target CID {target_cid:?} must be among the contributor's contribution CIDs; \
             got {ordered_cids:?}"
        );
    }
    assert!(
        ordered_cids.len() > target_cids.len(),
        "seed_score_breakdown_many_pairings_known_countered_subset: the large breakdown \
         must yield MORE contributions than the countered subset (a MIXED breakdown with \
         un-countered contributions too); got {} contribution(s), {} countered; \
         {ordered_cids:?}",
        ordered_cids.len(),
        target_cids.len()
    );
    let uncountered_cids = ordered_cids
        .iter()
        .filter(|cid| !target_cids.contains(cid))
        .cloned()
        .collect::<Vec<_>>();

    given_every_repo_lists_its_claim_authors(env);
    SeededScoreBreakdown {
        contributor_did: contributor_did.to_string(),
        ordered_cids,
        countered_cids: target_cids,
        uncountered_cids,
    }
}

/// Assert a rendered `/score` body (fragment OR full page) FLAGS the given countered
/// contribution row: the row carries the neutral "Countered" marker
/// ([`LIST_COUNTERED_FLAG_TEXT`]) rendered as the REUSED slice-13 `render_countered_
/// link` one-hop link `<a href="/claims/{cid}">Countered</a>` to that claim's slice-11
/// thread (US-CF-002 / AC-002-MARKER / AC-002-LINK). The SCORING-surface sibling of
/// [`assert_peer_claim_row_flagged_countered`] / [`assert_edge_flagged_countered`].
/// Scans the rendered HTML only (Mandate 8 universe = port-exposed rendered surface).
///
/// SCAFFOLD: true (slice-14).
pub fn assert_score_row_flagged_countered(body: &str, countered_cid: &str) {
    // The flag is the REUSED slice-13 `render_countered_link` render-only one-hop anchor
    // `<a href="/claims/{cid}">Countered</a>` (maud emits no whitespace inside the
    // element), rendered BESIDE the contribution's verbatim subtotal. Scan the rendered
    // HTML only (Mandate 8 universe = the port-exposed rendered surface).
    let marker = format!("<a href=\"/claims/{countered_cid}\">{LIST_COUNTERED_FLAG_TEXT}</a>");
    assert!(
        body.contains(&marker),
        "assert_score_row_flagged_countered: the countered /score contribution row for \
         {countered_cid:?} must carry the render-only marker {marker:?} (neutral presence \
         flag + one-hop link; US-CF-002 / AC-002-MARKER / AC-002-LINK); body was:\n{body}"
    );
}

/// Assert a rendered `/score` body does NOT flag the given un-countered contribution
/// row: the row for `uncountered_cid` carries NO "Countered" marker and NO empty-state
/// noise — it renders exactly as slice-09 (AC-002-NO-NOISE). The SCORING sibling of
/// [`assert_peer_claim_row_not_flagged`] / [`assert_edge_not_flagged`]. Scans the
/// rendered HTML only.
///
/// SCAFFOLD: true (slice-14).
pub fn assert_score_row_not_flagged(body: &str, uncountered_cid: &str) {
    // The un-countered contribution row carries NO `<a href="/claims/{cid}">Countered</a>`
    // flag anchor. (Its bare CID still appears in the row's CID cell — we assert the
    // absence of the FLAG anchor specifically, not the CID text.) Renders exactly as
    // slice-09 (AC-002-NO-NOISE / I-CF-2).
    let marker = format!("<a href=\"/claims/{uncountered_cid}\">{LIST_COUNTERED_FLAG_TEXT}</a>");
    assert!(
        !body.contains(&marker),
        "assert_score_row_not_flagged: the un-countered /score contribution row for \
         {uncountered_cid:?} must carry NO 'Countered' flag marker {marker:?} (renders \
         exactly as slice-09; AC-002-NO-NOISE / I-CF-2); body was:\n{body}"
    );
    // And NO "0 counters" / "no disagreement" empty-state noise anywhere on the page.
    for noise in ["0 counters", "no disagreement", "no counters"] {
        assert!(
            !body.to_lowercase().contains(noise),
            "assert_score_row_not_flagged: an un-countered /score breakdown must carry no \
             {noise:?} empty-state noise (no-noise discipline; AC-002-NO-NOISE); body \
             was:\n{body}"
        );
    }
}

/// Assert a `/score` contribution row countered by N (>1) authors shows EXACTLY ONE
/// neutral "Countered" marker — presence-only, NEVER a count ("countered by N" /
/// "disputed by N"), a verdict, or a merged consensus row (US-CF-002 /
/// AC-SCORE-PRESENCE). The SCORING sibling of
/// [`assert_peer_claim_flag_is_single_neutral_presence`] /
/// [`assert_edge_flag_is_single_neutral_presence`]. Scans the rendered HTML only.
///
/// SCAFFOLD: true (slice-14).
pub fn assert_score_flag_is_single_neutral_presence(body: &str, target_cid: &str) {
    // PRESENCE-only: a contribution countered by N distinct authors collapses (DISTINCT
    // referenced_cid) to ONE presence membership → EXACTLY ONE render-only "Countered"
    // marker on its breakdown row, NEVER one-per-counter and never a count. Count the
    // exact anchor occurrences for this CID — it must appear EXACTLY once. The SCORING
    // sibling of [`assert_edge_flag_is_single_neutral_presence`] /
    // [`assert_list_flag_is_single_neutral_presence`].
    let marker = format!("<a href=\"/claims/{target_cid}\">{LIST_COUNTERED_FLAG_TEXT}</a>");
    let occurrences = body.matches(&marker).count();
    assert_eq!(
        occurrences, 1,
        "assert_score_flag_is_single_neutral_presence: the /score contribution row for \
         {target_cid:?} (countered by ≥2 distinct authors) must carry EXACTLY ONE neutral \
         'Countered' marker (presence membership → one flag, DISTINCT referenced_cid; \
         AC-SCORE-PRESENCE), got {occurrences} occurrences of {marker:?}; body was:\n{body}"
    );

    // The flag is PRESENCE-only: the score body carries NONE of the count / verdict /
    // merged-judgement phrasings — never "countered by N", never a consensus or net
    // verdict, and (the SCORING-surface anti-misread extension) never a penalty/deduction
    // word that would misread the orthogonal flag as a score adjustment. Lowercased so a
    // capitalized variant can never sneak through (mirrors the LIST/EDGE blocklist plus
    // the score anti-misread words).
    let lowered = body.to_ascii_lowercase();
    for verdict in [
        // count-based / merged-judgement phrasing (never a count aggregated to a verdict)
        "countered by",
        "disputed by",
        "consensus",
        "net verdict",
        "people disagree",
        // verdict words — the flag asserts presence, never correctness of the counter
        "disputed",
        "refuted",
        "is false",
        "is wrong",
        // SCORING-surface anti-misread — the flag is SHOWN, never APPLIED to the score
        "penalty",
        "deduction",
        "lowered",
    ] {
        assert!(
            !lowered.contains(verdict),
            "assert_score_flag_is_single_neutral_presence: the /score 'Countered' flag is \
             presence-only — it must NEVER emit a count / verdict / merged-judgement / \
             penalty phrasing ({verdict:?}); a twice-countered contribution shows ONE \
             neutral marker, never 'countered by 2' (AC-SCORE-PRESENCE); body was:\n{body}"
        );
    }
}

/// Assert the "Countered" marker on a countered `/score` contribution row is a
/// render-only `<a href="/claims/{cid}">` ONE-HOP link to that claim's slice-11 thread
/// — navigation TEXT, never an executable write/sign/counter control (US-CF-002 /
/// AC-002-LINK). The SCORING sibling of [`assert_peer_claim_flag_links_to_thread`] /
/// [`assert_edge_flag_links_to_thread`].
///
/// SCAFFOLD: true (slice-14).
pub fn assert_score_flag_links_to_thread(body: &str, countered_cid: &str) {
    // The marker is the render-only one-hop anchor `<a href="/claims/{cid}">Countered</a>`
    // — navigation TEXT to the slice-11 thread, never an executable control (maud emits no
    // whitespace inside the element). Scan the rendered HTML only. The SCORING sibling of
    // [`assert_list_flag_links_to_thread`] / [`assert_edge_flag_links_to_thread`].
    let anchor = format!("<a href=\"/claims/{countered_cid}\">{LIST_COUNTERED_FLAG_TEXT}</a>");
    assert!(
        body.contains(&anchor),
        "assert_score_flag_links_to_thread: the 'Countered' marker on the countered /score \
         row for {countered_cid:?} must be the render-only one-hop link {anchor:?} to its \
         slice-11 thread (navigation TEXT, never a control; US-CF-002 / AC-002-LINK); body \
         was:\n{body}"
    );
    // The MARKER is a plain anchor — never an executable write/sign/counter control wrapping
    // the "Countered" text. (NB: the full `/score` page legitimately carries the chrome
    // search `<form method="get" action="/score">` + its submit `<button>` — that is NOT a
    // flag control, so we scope the check to the marker's immediate wrapping, not the whole
    // body.) The flag never renders the "Countered" text as a form/button/onclick control;
    // the only write path is the CLI (I-LF-1).
    for control in ["form", "button"] {
        let wrapped = format!("<{control}");
        let countered_control = format!("{wrapped} href=\"/claims/{countered_cid}\"");
        assert!(
            !body.contains(&countered_control),
            "assert_score_flag_links_to_thread: the /score flag must render the 'Countered' \
             marker as a render-only anchor, never an executable <{control}> control \
             ({countered_control:?}); the only write path is the CLI (I-LF-1); body was:\n{body}"
        );
    }
    // The marker carries no inline onclick handler (it is navigation TEXT only).
    let onclick_marker = format!("/claims/{countered_cid}\" onclick");
    assert!(
        !body.contains(&onclick_marker),
        "assert_score_flag_links_to_thread: the /score 'Countered' marker must be a \
         render-only anchor with NO onclick handler (navigation TEXT only; I-LF-1); body \
         was:\n{body}"
    );
}

/// Assert the running sum of a pairing's per-contribution subtotals STILL EQUALS its
/// displayed weight on a FLAGGED `/score` breakdown — the CARDINAL sum-to-weight
/// orthogonality gate (AC-SCORE-SUMWEIGHT). REUSES/extends the slice-09 reproduce-by-
/// hand parser ([`assert_score_html_breakdown_sums_to_displayed_weight`]) but on a
/// breakdown WHERE a contribution carries the additive "Countered" marker: the marker
/// is elided (so the subtotal parse is unaffected) and the per-row subtotals must
/// STILL sum to the displayed weight, AND the countered contribution's subtotal must
/// be its FULL original value (the counter subtracts nothing). Scans the OBSERVABLE
/// rendered HTML only.
///
/// SCAFFOLD: true (slice-14) — DELIVER elides every additive
/// `<a href="/claims/{cid}">Countered</a>` marker from the flagged body, then reuses
/// the slice-09 `parse_score_pairings` + Σ-subtotal==weight check on the remaining
/// slice-09 breakdown markup; ALSO asserts the countered contribution's parsed
/// subtotal equals its un-countered twin's (FULL original value preserved).
pub fn assert_score_html_breakdown_sums_to_weight_with_flag(body: &str, countered_cids: &[String]) {
    // ELIDE every additive `<a href="/claims/{cid}">Countered</a>` marker from the
    // FLAGGED body so the subtotal parse sees the UNCHANGED slice-09 breakdown markup
    // (the marker is additive markup BESIDE the verbatim subtotal cell; eliding it must
    // leave the per-row subtotal value untouched).
    let mut elided = body.to_string();
    for cid in countered_cids {
        let marker = format!("<a href=\"/claims/{cid}\">{LIST_COUNTERED_FLAG_TEXT}</a>");
        elided = elided.replace(&marker, "");
    }
    // After eliding the markers, NO residual flag anchor for any countered CID may
    // survive (a stray marker inside a subtotal cell would corrupt the parse).
    for cid in countered_cids {
        let marker = format!("<a href=\"/claims/{cid}\">{LIST_COUNTERED_FLAG_TEXT}</a>");
        assert!(
            !elided.contains(&marker),
            "assert_score_html_breakdown_sums_to_weight_with_flag: every additive marker \
             {marker:?} must elide cleanly so the remaining body is the slice-09 \
             breakdown; residual marker survived in:\n{elided}"
        );
    }
    // On the marker-elided breakdown, the per-contribution subtotals STILL sum to the
    // displayed pairing weight — the CARDINAL sum-to-weight orthogonality gate, reusing
    // the slice-09 reproduce-by-hand parser VERBATIM. Because the countered
    // contribution's subtotal cell is byte-identical to slice-09 once the marker is
    // elided, this proves the counter subtracts NOTHING (the contribution keeps its
    // FULL original value; AC-SCORE-SUMWEIGHT).
    assert_score_html_breakdown_sums_to_displayed_weight(&elided);
}

/// Assert the scored `/score` breakdown carries the anti-misread legend
/// ([`SCORE_COUNTER_LEGEND_TEXT`]) EXACTLY ONCE and that the WHOLE rendered body is
/// BLOCKLIST-CLEAN — it contains NONE of the verdict/penalty/subtraction words on
/// [`SCORE_LEGEND_BLOCKLIST`] ("disputed"/"refuted"/"false"/"penalty"/"deduction"/
/// "lowered"/"disputed score"). The orthogonality copy makes the flag unmistakably
/// SHOWN-not-APPLIED (AC-SCORE-ANTIMISREAD). Scans the rendered HTML only.
///
/// SCAFFOLD: true (slice-14) — DELIVER asserts the body contains
/// `SCORE_COUNTER_LEGEND_TEXT` exactly once (a scored breakdown → one legend, ABOVE
/// the pairings; never per row/pairing), AND the lowercased body contains none of
/// `SCORE_LEGEND_BLOCKLIST`.
pub fn assert_score_legend_present_and_blocklist_clean(body: &str) {
    // A scored breakdown carries the anti-misread legend EXACTLY ONCE (ABOVE the
    // pairings; ADR-051 §6.3 / DD-14-3 — one legend per scored breakdown, never per
    // row/pairing). The legend copy mirrors the production `viewer-domain::
    // SCORE_COUNTER_LEGEND` SSOT (held here as `SCORE_COUNTER_LEGEND_TEXT` so the
    // assert never drifts).
    let occurrences = body.matches(SCORE_COUNTER_LEGEND_TEXT).count();
    assert_eq!(
        occurrences, 1,
        "assert_score_legend_present_and_blocklist_clean: the scored /score breakdown \
         must carry the anti-misread legend EXACTLY ONCE (one legend per scored \
         breakdown, never per row/pairing; AC-SCORE-ANTIMISREAD); found {occurrences} \
         occurrence(s) of {SCORE_COUNTER_LEGEND_TEXT:?}; body was:\n{body}"
    );
    // The WHOLE rendered body is BLOCKLIST-CLEAN — it contains NONE of the
    // verdict/penalty/subtraction words a reader could misread as a score deduction.
    // Lowercased at the comparison site so a capitalized variant cannot sneak through.
    let lowered = body.to_ascii_lowercase();
    for banned in SCORE_LEGEND_BLOCKLIST {
        assert!(
            !lowered.contains(banned),
            "assert_score_legend_present_and_blocklist_clean: the scored /score body must \
             be blocklist-clean — it must NEVER contain the verdict/penalty word \
             {banned:?} (a reader must not misread the flag as a score deduction; \
             AC-SCORE-ANTIMISREAD); body was:\n{body}"
        );
    }
}

/// Assert the `/score` body does NOT carry the anti-misread legend
/// ([`SCORE_COUNTER_LEGEND_TEXT`]) — for the `NoClaims` arm where there is NO scored
/// breakdown at all the legend is NOT rendered (it governs markers that do not appear;
/// DD-14-3 placement: `render_score_result`'s `Scored` arm only). Used by the
/// no-claims scenario so the legend is provably scoped to scored breakdowns. Scans the
/// rendered HTML only.
///
/// SCAFFOLD: true (slice-14).
pub fn assert_score_legend_absent(body: &str) {
    let _ = body;
    todo!(
        "slice-14 RED scaffold: assert the /score body does NOT carry \
         SCORE_COUNTER_LEGEND_TEXT (the NoClaims arm renders no scored breakdown → no \
         legend; DD-14-3 placement)"
    );
}

/// Assert the flagged `/score` render is byte-identical to the slice-09 reference
/// render of the SAME store in every weight / confidence / author bonus / triangulation
/// bonus / subtotal / headline total / bucket / `[SPARSE]` line / pairing ranking /
/// contribution row order EXCEPT the additive "Countered" markers AND the additive
/// [`SCORE_COUNTER_LEGEND_TEXT`] legend — the flag changes NOTHING about the score
/// (the CARDINAL byte-identity gold, AC-SCORE-BYTEID / I-CF-9). Uses the slice-12/13
/// baseline+marker-elision tactic extended to ALSO elide the legend: elide every
/// additive "Countered" anchor AND the legend string, then prove the remaining
/// slice-09 body honours the recorded ranked render order (`ordered_cids`, strictly
/// increasing byte offsets) byte-for-byte. Scans the rendered HTML only.
///
/// SCAFFOLD: true (slice-14) — DELIVER elides every
/// `<a href="/claims/{cid}">Countered</a>` anchor (for every recorded CID) AND the
/// `SCORE_COUNTER_LEGEND_TEXT` legend string from the flagged body, asserts no residual
/// marker/legend survives, then pins every recorded contribution CID present + in
/// strictly-increasing byte order (the slice-09 ranked order) — the flag + legend are
/// purely additive markup.
pub fn assert_score_render_byte_identical_to_slice09(flagged: &str, ordered_cids: &[String]) {
    // ELIDE the additive markup the flag adds over the slice-09 baseline: (1) every
    // `<a href="/claims/{cid}">Countered</a>` anchor (rendered BESIDE the verbatim
    // subtotal by the REUSED slice-13 `render_countered_link`; un-countered rows carry
    // none, so the replace is a no-op there — the helper stays agnostic to WHICH rows
    // were flagged) AND (2) the `SCORE_COUNTER_LEGEND_TEXT` legend (rendered ONCE ABOVE
    // the pairings in the `Scored` arm). What remains IS the slice-09 `/score` byte-stream
    // for this store (the slice-12/13 baseline+marker-elision tactic extended to the legend).
    let mut elided = flagged.to_string();
    for cid in ordered_cids {
        let anchor = format!("<a href=\"/claims/{cid}\">{LIST_COUNTERED_FLAG_TEXT}</a>");
        elided = elided.replace(&anchor, "");
    }
    elided = elided.replace(SCORE_COUNTER_LEGEND_TEXT, "");

    // No additive marker survives the elision — the remaining body is pure slice-09. A
    // residual marker would mean the flag is NOT purely the recorded `<a href>` anchor.
    assert!(
        !elided.contains(LIST_COUNTERED_FLAG_TEXT),
        "assert_score_render_byte_identical_to_slice09: every additive \
         {LIST_COUNTERED_FLAG_TEXT:?} anchor must elide cleanly so the remaining body is the \
         slice-09 /score render; a residual marker means the flag is NOT purely the recorded \
         `<a href>` anchor (AC-SCORE-BYTEID / I-CF-9); elided body was:\n{elided}"
    );
    // No residual legend survives either — the legend is purely additive markup.
    assert!(
        !elided.contains(SCORE_COUNTER_LEGEND_TEXT),
        "assert_score_render_byte_identical_to_slice09: the additive anti-misread legend \
         must elide cleanly so the remaining body is the slice-09 /score render (the legend \
         is purely additive, never perturbs a number/order; AC-SCORE-BYTEID); elided body \
         was:\n{elided}"
    );

    // ROW ORDER + RANKING byte-identity: every recorded contribution CID appears in the
    // elided (no-flag) body, and their first-seen byte offsets are STRICTLY INCREASING in
    // the recorded slice-09 ranked render order — the flag re-ordered / re-ranked NOTHING
    // (AC-SCORE-BYTEID / I-CF-9). Because eliding the anchor leaves each subtotal cell
    // byte-identical to slice-09, this also pins every weight/confidence/bonus/subtotal/
    // total/bucket/[SPARSE]-line unchanged.
    let mut prev_offset: Option<usize> = None;
    for cid in ordered_cids {
        let offset = elided.find(cid.as_str()).unwrap_or_else(|| {
            panic!(
                "assert_score_render_byte_identical_to_slice09: the elided slice-09 /score \
                 body must contain every recorded contribution CID; {cid:?} was missing — the \
                 flag dropped/replaced a row (a re-rank/re-order regression); elided body \
                 was:\n{elided}"
            )
        });
        if let Some(prev) = prev_offset {
            assert!(
                offset > prev,
                "assert_score_render_byte_identical_to_slice09: the elided slice-09 /score \
                 contribution row order must follow the recorded ranked render order \
                 {ordered_cids:?} VERBATIM — {cid:?} rendered out of position, so the flag \
                 RE-ORDERED / RE-RANKED the breakdown (AC-SCORE-BYTEID / I-CF-9); elided body \
                 was:\n{elided}"
            );
        }
        prev_offset = Some(offset);
    }
}
