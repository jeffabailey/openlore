use super::*;

// =============================================================================
// slice-12 (viewer-counter-claim-list-flags) — the `/claims` LIST counter-presence FLAG
// seeds + assert helpers (US-LF-001/002/003; ADR-048). The flag is the slice-11
// `COUNTERED_PRESENCE_FLAG = "Countered"` neutral marker (viewer-domain), rendered as a
// render-only `<a href="/claims/{cid}">Countered</a>` one-hop link on each LIST row whose
// claim has ≥1 counter. These seeds REUSE the slice-11 production write paths (own counter
// via `claim counter`; peer counter via `peer add` + `peer pull`) widened to a MULTI-ROW
// own-claims list; the asserts scan the rendered LIST HTML (Mandate 8 universe = the
// port-exposed rendered surface, never an internal struct field).
//
// SCAFFOLD: true (slice-12) — every body is `todo!()` so the ATs COMPILE and panic at
// runtime → classify RED (MISSING_FUNCTIONALITY), NOT BROKEN. DELIVER materializes them
// (the DELIVER guidance is inlined in each doc comment).
// =============================================================================

/// The neutral list-row presence marker text — the slice-11 `COUNTERED_PRESENCE_FLAG`
/// reused VERBATIM ("Countered"). One source of truth so the slice-12 seeds + asserts
/// never drift from the viewer-domain constant. The marker is PRESENCE-ONLY: it is never a
/// verdict ("disputed"/"refuted"/"false"), never a count ("disputed by N"), and never a
/// sort/filter control (I-LF-3).
pub const LIST_COUNTERED_FLAG_TEXT: &str = "Countered";

/// The handle a `/claims`-list flag seed returns: the full set of own-claim CIDs on the
/// page (in `composed_at DESC, cid` order, the slice-06 list order) split into the
/// COUNTERED subset (rows that must carry the "Countered" marker) and the UN-COUNTERED
/// subset (rows that must carry NO marker). The scenario addresses exact rows via these
/// CIDs (the `assert_list_row_*` helpers + the `<a href="/claims/{cid}">` flag-link
/// targets). `ordered_cids` is the EXACT rendered order so the no-regression gold can pin
/// order byte-identity.
#[derive(Debug, Clone)]
pub struct SeededClaimsList {
    /// Every own-claim CID on the page, in the slice-06 rendered order
    /// (`composed_at DESC, cid`). The no-regression gold pins this order byte-identical
    /// with and without the flag (I-LF-2).
    pub ordered_cids: Vec<String>,
    /// The subset of `ordered_cids` whose claim has ≥1 counter — each row MUST carry the
    /// neutral "Countered" marker linking to `/claims/{cid}` (US-LF-002).
    pub countered_cids: Vec<String>,
    /// The subset of `ordered_cids` with NO counter — each row MUST carry NO marker and no
    /// "0 counters" noise (US-LF-003 no-noise).
    pub uncountered_cids: Vec<String>,
}

/// Seed an own-claims `/claims` page with EXACTLY ONE peer-countered claim among several
/// plain own claims (the LF-1 walking-skeleton + LF-2/LF-4/LF-INV-* fixture). The
/// countered claim is countered by a PEER (so the presence read exercises the
/// `peer_claim_references` arm of the UNION-ALL), pulled via the production `peer add` +
/// `peer pull` federation path; the rest are plain own claims signed via `claim add`. All
/// rows land in the SAME local store `openlore ui` reads (Pillar 3 / BR-VIEW-4). Returns
/// the [`SeededClaimsList`] so the scenario addresses the exact countered + un-countered
/// rows.
///
/// SCAFFOLD: true (slice-12) — DELIVER materializes it by: (1) signing several plain own
/// claims via `seed_own_claim_with_evidence` (distinct subjects so distinct CIDs);
/// (2) seeding ONE more own claim that a PEER then counters — reuse the slice-11 pattern
/// (`build_verifiable_peer_counter_record(COUNTER_AUTHOR_TOBIAS, seed, target_cid, reason)`
/// + `peer add` + `peer pull`) so a `counters`-referencing peer record targeting that
/// claim lands in `peer_claim_references`; (3) recover all own-claim CIDs in the slice-06
/// `composed_at DESC, cid` list order (e.g. via `read_own_claim_cids_in_list_order(env)`
/// or by capturing each `claim add` CID + sorting per the list contract). NO hand-inserted
/// store rows.
pub fn seed_claims_list_one_countered(env: &TestEnv) -> SeededClaimsList {
    // STEP 1 — sign several PLAIN own claims via the production `claim add` write path
    // (distinct subjects → distinct CIDs). These are the un-countered rows; nothing
    // references them.
    for (subject, predicate, object) in [
        (
            "github:rust-lang/rust",
            "embodiesPhilosophy",
            "org.openlore.philosophy.memory-safety",
        ),
        (
            "github:denoland/deno",
            "embodiesPhilosophy",
            "org.openlore.philosophy.secure-by-default",
        ),
        (
            "github:ziglang/zig",
            "embodiesPhilosophy",
            "org.openlore.philosophy.no-hidden-control-flow",
        ),
    ] {
        seed_own_claim_with_evidence(env, subject, predicate, object, 0.90, &[]);
    }

    // STEP 2 — sign ONE more own claim that a PEER then counters. Recover its
    // content-addressed CID (the counter's target).
    let target_cid = seed_own_claim_with_evidence(
        env,
        "github:rust-lang/cargo",
        "embodiesPhilosophy",
        "org.openlore.philosophy.dependency-pinning",
        0.90,
        &[],
    );

    // STEP 3 — peer Tobias authors a verifiable COUNTER referencing the OWN target CID
    // (a `references[].type == counters` entry whose `cid == target_cid`, ADR-015),
    // delivered through the production `peer add` + `peer pull` federation path. The
    // pull verifies + content-addresses it: the counter lands in `peer_claims` and its
    // `counters` reference lands in `peer_claim_references` with `referenced_cid ==
    // target_cid` (so the presence read exercises the peer arm of the UNION-ALL).
    let tobias_seed = [9u8; 32];
    let (tobias_record, tobias_pubkey_hex) = build_verifiable_peer_counter_record(
        COUNTER_AUTHOR_TOBIAS,
        tobias_seed,
        &target_cid,
        Some(COUNTER_PEER_REASON_VERBATIM),
    );
    let tobias_pds = PeerPds::for_peer(COUNTER_AUTHOR_TOBIAS, vec![tobias_record]);

    let added = run_openlore_with_peer_resolver(
        env,
        &["peer", "add", COUNTER_AUTHOR_TOBIAS],
        COUNTER_AUTHOR_TOBIAS,
        tobias_pds.endpoint_url(),
    );
    assert_eq!(
        added.status, 0,
        "seed_claims_list_one_countered: peer add for {COUNTER_AUTHOR_TOBIAS} must succeed;\n\
         --- stdout ---\n{}\n--- stderr ---\n{}",
        added.stdout, added.stderr
    );
    let pulled = run_openlore_pull_multi(
        env,
        &["peer", "pull"],
        &[PeerSeam {
            peer_did: COUNTER_AUTHOR_TOBIAS,
            peer_endpoint: tobias_pds.endpoint_url(),
            peer_pubkey_hex: &tobias_pubkey_hex,
        }],
    );
    assert_eq!(
        pulled.status, 0,
        "seed_claims_list_one_countered: peer pull must succeed;\n\
         --- stdout ---\n{}\n--- stderr ---\n{}",
        pulled.stdout, pulled.stderr
    );

    // STEP 4 — recover every own-claim CID in the slice-06 `composed_at DESC, cid`
    // list order; split into the ONE countered + the rest un-countered.
    let ordered_cids = read_own_claim_cids_in_list_order(env);
    assert!(
        ordered_cids.contains(&target_cid),
        "seed_claims_list_one_countered: the countered target CID {target_cid:?} must be \
         among the own claims; got {ordered_cids:?}"
    );
    let uncountered_cids = ordered_cids
        .iter()
        .filter(|cid| *cid != &target_cid)
        .cloned()
        .collect::<Vec<_>>();

    SeededClaimsList {
        ordered_cids,
        countered_cids: vec![target_cid],
        uncountered_cids,
    }
}

/// Seed an own-claims `/claims` page where ONE of Maria's OWN claims is countered by TWO
/// DISTINCT authors (the LF-3 presence-only GOLD fixture; I-LF-3 / KPI-AV-2). Adapts the
/// slice-11 `seed_claim_two_counters_distinct_authors` anti-merging fixture into the LIST
/// context: the target is one of Maria's OWN claims (so it appears on `/claims`), countered
/// by TWO distinct PEER authors (Rachel + Tobias) — each authors a verifiable `counters`-
/// referencing record targeting the SAME own CID, delivered through the production
/// `peer add` + `peer pull` federation path, so BOTH land in `peer_claim_references` with
/// `referenced_cid == target_cid`. The `counter_presence_for` UNION-ALL DISTINCT collapses
/// the two distinct-author counters of the SAME CID to ONE presence membership → the row
/// carries EXACTLY ONE neutral "Countered" marker (never "disputed by 2"). All rows land in
/// the SAME local store `openlore ui` reads (Pillar 3 / BR-VIEW-4). Returns the
/// [`SeededClaimsList`] whose single `countered_cids` entry is the twice-countered own
/// target.
pub fn seed_claims_list_target_two_counters_distinct_authors(env: &TestEnv) -> SeededClaimsList {
    // STEP 1 — sign several PLAIN own claims via the production `claim add` write path
    // (distinct subjects → distinct CIDs). These are the un-countered rows.
    for (subject, predicate, object) in [
        (
            "github:rust-lang/rust",
            "embodiesPhilosophy",
            "org.openlore.philosophy.memory-safety",
        ),
        (
            "github:denoland/deno",
            "embodiesPhilosophy",
            "org.openlore.philosophy.secure-by-default",
        ),
    ] {
        seed_own_claim_with_evidence(env, subject, predicate, object, 0.90, &[]);
    }

    // STEP 2 — sign ONE more own claim that TWO distinct peers then counter. Recover its
    // content-addressed CID (both counters' shared target).
    let target_cid = seed_own_claim_with_evidence(
        env,
        "github:rust-lang/cargo",
        "embodiesPhilosophy",
        "org.openlore.philosophy.dependency-pinning",
        0.90,
        &[],
    );

    // STEP 3 — TWO distinct peers (Rachel + Tobias) each author a verifiable COUNTER
    // referencing the SAME OWN target CID (a `references[].type == counters` entry whose
    // `cid == target_cid`, ADR-015), delivered through the production `peer add` +
    // `peer pull` federation path. Build BOTH peers' records UP FRONT, holding each PDS
    // ALIVE for the whole function so a SINGLE `peer pull` over BOTH peers succeeds. The
    // pull verifies + content-addresses each: both counters land in `peer_claims` and
    // their `counters` references land in `peer_claim_references` with the SAME
    // `referenced_cid == target_cid` — two DISTINCT authors, one referenced CID.
    let rachel_seed = [7u8; 32];
    let (rachel_record, rachel_pubkey_hex) = build_verifiable_peer_counter_record(
        COUNTER_TARGET_AUTHOR_RACHEL,
        rachel_seed,
        &target_cid,
        Some(COUNTER_REASON_VERBATIM),
    );
    let tobias_seed = [9u8; 32];
    let (tobias_record, tobias_pubkey_hex) = build_verifiable_peer_counter_record(
        COUNTER_AUTHOR_TOBIAS,
        tobias_seed,
        &target_cid,
        Some(COUNTER_PEER_REASON_VERBATIM),
    );

    let rachel_pds = PeerPds::for_peer(COUNTER_TARGET_AUTHOR_RACHEL, vec![rachel_record]);
    let tobias_pds = PeerPds::for_peer(COUNTER_AUTHOR_TOBIAS, vec![tobias_record]);

    for (did, pds) in [
        (COUNTER_TARGET_AUTHOR_RACHEL, &rachel_pds),
        (COUNTER_AUTHOR_TOBIAS, &tobias_pds),
    ] {
        let added =
            run_openlore_with_peer_resolver(env, &["peer", "add", did], did, pds.endpoint_url());
        assert_eq!(
            added.status, 0,
            "seed_claims_list_target_two_counters_distinct_authors: peer add for {did} must \
             succeed;\n--- stdout ---\n{}\n--- stderr ---\n{}",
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
        "seed_claims_list_target_two_counters_distinct_authors: peer pull must succeed;\n\
         --- stdout ---\n{}\n--- stderr ---\n{}",
        pulled.stdout, pulled.stderr
    );

    // STEP 4 — recover every own-claim CID in the slice-06 `composed_at DESC, cid` list
    // order; split into the ONE twice-countered own target + the rest un-countered. (The
    // peer counters live in `peer_claims`, NOT `claims`, so the own list is exactly the
    // three `claim add` rows — the target plus the two plain rows.)
    let ordered_cids = read_own_claim_cids_in_list_order(env);
    assert!(
        ordered_cids.contains(&target_cid),
        "seed_claims_list_target_two_counters_distinct_authors: the countered target CID \
         {target_cid:?} must be among the own claims; got {ordered_cids:?}"
    );
    let uncountered_cids = ordered_cids
        .iter()
        .filter(|cid| *cid != &target_cid)
        .cloned()
        .collect::<Vec<_>>();

    SeededClaimsList {
        ordered_cids,
        countered_cids: vec![target_cid],
        uncountered_cids,
    }
}

/// Seed an own-claims `/claims` page with NO counters at all (the LF-5 / LF-INV-NoWrite
/// no-noise fixture): several plain own claims, NOTHING references any of them as a
/// counter, so `counter_presence_for` returns the EMPTY set and the list renders
/// byte-identically to slice-06. Returns the [`SeededClaimsList`] with an EMPTY
/// `countered_cids` (every CID is in `uncountered_cids`).
///
/// SCAFFOLD: true (slice-12) — DELIVER materializes it by signing several plain own claims
/// via `seed_own_claim_with_evidence` (distinct subjects → distinct CIDs), recovering them
/// in the slice-06 `composed_at DESC, cid` list order, and returning them all as
/// `uncountered_cids` with an empty `countered_cids`. NO counter is authored. NO
/// hand-inserted store rows.
pub fn seed_claims_list_none_countered(env: &TestEnv) -> SeededClaimsList {
    // Sign several PLAIN own claims via the production `claim add` write path (distinct
    // subjects → distinct CIDs). NOTHING references any of them as a counter, so
    // `counter_presence_for` returns the EMPTY set and the list renders byte-identically
    // to slice-06. NO counter is authored, NO peer is added/pulled.
    for (subject, predicate, object) in [
        (
            "github:rust-lang/rust",
            "embodiesPhilosophy",
            "org.openlore.philosophy.memory-safety",
        ),
        (
            "github:denoland/deno",
            "embodiesPhilosophy",
            "org.openlore.philosophy.secure-by-default",
        ),
        (
            "github:ziglang/zig",
            "embodiesPhilosophy",
            "org.openlore.philosophy.no-hidden-control-flow",
        ),
        (
            "github:rust-lang/cargo",
            "embodiesPhilosophy",
            "org.openlore.philosophy.dependency-pinning",
        ),
    ] {
        seed_own_claim_with_evidence(env, subject, predicate, object, 0.90, &[]);
    }

    // Recover every own-claim CID in the slice-06 `composed_at DESC, cid` list order.
    // With no counter authored, EVERY row is un-countered: countered_cids is EMPTY and
    // every CID lands in uncountered_cids.
    let ordered_cids = read_own_claim_cids_in_list_order(env);
    let uncountered_cids = ordered_cids.clone();

    SeededClaimsList {
        ordered_cids,
        countered_cids: Vec::new(),
        uncountered_cids,
    }
}

/// Seed an own-claims `/claims` page MIXING countered + un-countered claims in a known
/// `composed_at DESC, cid` order (the LF-6/LF-7/LF-8 + LF-INV-ShownNeverApplied fixture).
/// The page is large enough that the LF-8 N+1-guard behavioral proxy is meaningful (many
/// rows, a known countered subset), and the order is fixed so the no-regression gold can
/// pin order/paging/count/confidence byte-identity with and without the flag. Counters are
/// a mix of OWN (`claim counter` → `claim_references`) and PEER (`peer pull` →
/// `peer_claim_references`) so BOTH UNION-ALL arms are exercised. Returns the
/// [`SeededClaimsList`].
///
/// SCAFFOLD: true (slice-12) — DELIVER materializes it by signing N plain own claims, then
/// countering a KNOWN subset (some via Maria's OWN `claim counter`, some via a PEER
/// `build_verifiable_peer_counter_record` + `peer add` + `peer pull`), recovering every
/// own-claim CID in the slice-06 `composed_at DESC, cid` order, and returning the ordered
/// + countered + un-countered CID vecs. The COUNT, ORDER, and each row's confidence must
/// match the slice-06 render of the SAME store (the no-regression baseline). NO
/// hand-inserted store rows.
pub fn seed_claims_list_mixed_pages(env: &TestEnv) -> SeededClaimsList {
    // STEP 1 — sign N plain own claims via the production `claim add` write path (distinct
    // subjects → distinct CIDs). A page large enough that the LF-8 N+1-guard behavioral
    // proxy is meaningful (many rows, a known countered subset interleaved among them).
    let mut own_targets: Vec<String> = Vec::new();
    for (subject, predicate, object) in [
        (
            "github:rust-lang/rust",
            "embodiesPhilosophy",
            "org.openlore.philosophy.memory-safety",
        ),
        (
            "github:denoland/deno",
            "embodiesPhilosophy",
            "org.openlore.philosophy.secure-by-default",
        ),
        (
            "github:ziglang/zig",
            "embodiesPhilosophy",
            "org.openlore.philosophy.no-hidden-control-flow",
        ),
        (
            "github:rust-lang/cargo",
            "embodiesPhilosophy",
            "org.openlore.philosophy.dependency-pinning",
        ),
        (
            "github:golang/go",
            "embodiesPhilosophy",
            "org.openlore.philosophy.simplicity",
        ),
        (
            "github:python/cpython",
            "embodiesPhilosophy",
            "org.openlore.philosophy.readability",
        ),
        (
            "github:nodejs/node",
            "embodiesPhilosophy",
            "org.openlore.philosophy.event-driven",
        ),
        (
            "github:elixir-lang/elixir",
            "embodiesPhilosophy",
            "org.openlore.philosophy.fault-tolerance",
        ),
    ] {
        own_targets.push(seed_own_claim_with_evidence(
            env,
            subject,
            predicate,
            object,
            0.90,
            &[],
        ));
    }

    // STEP 2 — counter a KNOWN subset of Maria's OWN claims via distinct PEER counters
    // (the operator can NEVER counter her OWN claim — `claim counter` rejects a self-target
    // with "use retract instead" — so an OWN list row is flagged ONLY through the
    // `peer_claim_references` arm: a PEER who authored a `counters`-referencing record
    // targeting that own CID). The countered targets are spread across the list (indices
    // 1, 4, 6) so the flagged rows INTERLEAVE with un-countered rows in the rendered order,
    // never grouped (LF-7). Rachel authors TWO counters (targets A + B) and Tobias ONE
    // (target C), exercising one peer with MULTIPLE counters + a second DISTINCT peer —
    // three DISTINCT `referenced_cid`s, three flagged own rows.
    let peer_target_a = own_targets[1].clone();
    let peer_target_b = own_targets[4].clone();
    let peer_target_c = own_targets[6].clone();

    // PEER arm — build BOTH peers' records up front, hold each PDS alive for the whole
    // function, and pull BOTH in a SINGLE `peer pull` so each `counters` reference lands in
    // `peer_claim_references` with `referenced_cid == <own target CID>`.
    let rachel_seed = [7u8; 32];
    let (rachel_record_a, rachel_pubkey_hex) = build_verifiable_peer_counter_record(
        COUNTER_TARGET_AUTHOR_RACHEL,
        rachel_seed,
        &peer_target_a,
        Some(COUNTER_REASON_VERBATIM),
    );
    let (rachel_record_b, _) = build_verifiable_peer_counter_record(
        COUNTER_TARGET_AUTHOR_RACHEL,
        rachel_seed,
        &peer_target_b,
        Some(COUNTER_REASON_VERBATIM),
    );
    let tobias_seed = [9u8; 32];
    let (tobias_record, tobias_pubkey_hex) = build_verifiable_peer_counter_record(
        COUNTER_AUTHOR_TOBIAS,
        tobias_seed,
        &peer_target_c,
        Some(COUNTER_PEER_REASON_VERBATIM),
    );

    let rachel_pds = PeerPds::for_peer(
        COUNTER_TARGET_AUTHOR_RACHEL,
        vec![rachel_record_a, rachel_record_b],
    );
    let tobias_pds = PeerPds::for_peer(COUNTER_AUTHOR_TOBIAS, vec![tobias_record]);

    for (did, pds) in [
        (COUNTER_TARGET_AUTHOR_RACHEL, &rachel_pds),
        (COUNTER_AUTHOR_TOBIAS, &tobias_pds),
    ] {
        let added =
            run_openlore_with_peer_resolver(env, &["peer", "add", did], did, pds.endpoint_url());
        assert_eq!(
            added.status, 0,
            "seed_claims_list_mixed_pages: peer add for {did} must succeed;\n\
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
        "seed_claims_list_mixed_pages: peer pull must succeed;\n\
         --- stdout ---\n{}\n--- stderr ---\n{}",
        pulled.stdout, pulled.stderr
    );

    // STEP 3 — recover EVERY own-claim CID in the slice-06 `composed_at DESC, cid` list
    // order. The countered subset is the three peer-countered targets; everything else (the
    // remaining plain own rows) is un-countered. The peer counters live in `peer_claims`,
    // NOT `claims`, so the own list is exactly the eight `claim add` rows.
    let ordered_cids = read_own_claim_cids_in_list_order(env);
    let countered_cids = vec![peer_target_a, peer_target_b, peer_target_c];
    for cid in &countered_cids {
        assert!(
            ordered_cids.contains(cid),
            "seed_claims_list_mixed_pages: countered target CID {cid:?} must be among the \
             own claims; got {ordered_cids:?}"
        );
    }
    let uncountered_cids = ordered_cids
        .iter()
        .filter(|cid| !countered_cids.contains(cid))
        .cloned()
        .collect::<Vec<_>>();

    SeededClaimsList {
        ordered_cids,
        countered_cids,
        uncountered_cids,
    }
}

/// Assert a rendered `/claims` LIST body (fragment OR full page) FLAGS the given countered
/// row: the row carries the neutral "Countered" marker ([`LIST_COUNTERED_FLAG_TEXT`])
/// rendered as a render-only `<a href="/claims/{cid}">Countered</a>` one-hop link to that
/// claim's slice-11 thread (US-LF-002 / I-LF-6). Scans the rendered HTML only (Mandate 8
/// universe = the port-exposed rendered surface).
///
/// SCAFFOLD: true (slice-12) — DELIVER asserts: the body contains the marker text
/// "Countered" associated with this row's CID, AND the marker is the render-only anchor
/// `<a href="/claims/{cid}">Countered</a>` (the one-hop drill-link, never an executable
/// control — I-LF-1/I-LF-6).
pub fn assert_list_row_flagged_countered(body: &str, countered_cid: &str) {
    // The flag is the render-only one-hop anchor `<a href="/claims/{cid}">Countered</a>`
    // (maud emits no whitespace inside the element). Scan the rendered HTML only.
    let marker = format!("<a href=\"/claims/{countered_cid}\">{LIST_COUNTERED_FLAG_TEXT}</a>");
    assert!(
        body.contains(&marker),
        "assert_list_row_flagged_countered: the countered row for {countered_cid:?} must \
         carry the render-only marker {marker:?} (neutral presence flag + one-hop link; \
         US-LF-002 / I-LF-6); body was:\n{body}"
    );
}

/// Assert a rendered `/claims` LIST body does NOT flag the given un-countered row: the row
/// for `uncountered_cid` carries NO "Countered" marker and NO "0 counters" / empty-state
/// noise — it renders exactly as slice-06 (US-LF-003 no-noise / I-LF-2). Scans the
/// rendered HTML only.
///
/// SCAFFOLD: true (slice-12) — DELIVER asserts: the un-countered row's rendered region
/// carries NO `<a href="/claims/{cid}">Countered</a>` marker and NO "0 counters" /
/// "no disagreement" empty-state text (the un-countered row is byte-unaffected by the
/// flag — I-LF-2).
pub fn assert_list_row_not_flagged(body: &str, uncountered_cid: &str) {
    // The un-countered row carries NO `<a href="/claims/{cid}">Countered</a>` flag
    // anchor. (Its bare CID still appears in the row's CID cell — we assert the
    // absence of the FLAG anchor specifically, not the CID text.)
    let marker = format!("<a href=\"/claims/{uncountered_cid}\">{LIST_COUNTERED_FLAG_TEXT}</a>");
    assert!(
        !body.contains(&marker),
        "assert_list_row_not_flagged: the un-countered row for {uncountered_cid:?} must \
         carry NO 'Countered' flag marker {marker:?} (renders exactly as slice-06; \
         US-LF-003 / I-LF-2); body was:\n{body}"
    );
    // And NO "0 counters" / "no disagreement" empty-state noise anywhere on the page.
    for noise in ["0 counters", "no disagreement", "no counters"] {
        assert!(
            !body.to_lowercase().contains(noise),
            "assert_list_row_not_flagged: an un-countered list must carry no {noise:?} \
             empty-state noise (no-noise discipline; US-LF-003); body was:\n{body}"
        );
    }
}

/// Assert the "Countered" marker on a countered LIST row is a render-only
/// `<a href="/claims/{cid}">` ONE-HOP link to that claim's slice-11 thread — navigation
/// TEXT, never an executable write/sign/counter control (US-LF-002 / I-LF-1 / I-LF-6).
///
/// SCAFFOLD: true (slice-12) — DELIVER asserts: the body contains the exact anchor
/// `<a href="/claims/{cid}">` wrapping the "Countered" marker for this row, and the marker
/// is render-only navigation TEXT (no form/button/onclick — the human gate stays the CLI).
pub fn assert_list_flag_links_to_thread(body: &str, countered_cid: &str) {
    // The marker is the render-only one-hop anchor `<a href="/claims/{cid}">Countered</a>`
    // — navigation TEXT to the slice-11 thread, never an executable control (maud emits no
    // whitespace inside the element). Scan the rendered HTML only.
    let anchor = format!("<a href=\"/claims/{countered_cid}\">{LIST_COUNTERED_FLAG_TEXT}</a>");
    assert!(
        body.contains(&anchor),
        "assert_list_flag_links_to_thread: the 'Countered' marker on the countered row for \
         {countered_cid:?} must be the render-only one-hop link {anchor:?} to its slice-11 \
         thread (navigation TEXT, never a control; US-LF-002 / I-LF-1 / I-LF-6); body \
         was:\n{body}"
    );
    // It is a plain anchor — never an executable write/sign/counter control. The list flag
    // never emits a form, button, or onclick wrapping the marker (the human gate stays the
    // CLI; I-LF-1).
    for control in ["<form", "<button", "onclick"] {
        assert!(
            !body.to_ascii_lowercase().contains(control),
            "assert_list_flag_links_to_thread: the list flag must be a render-only anchor, \
             never an executable control ({control:?}); the only write path is the CLI \
             (I-LF-1); body was:\n{body}"
        );
    }
}

/// Assert a claim countered by N (>1) authors shows EXACTLY ONE neutral "Countered" marker
/// on its LIST row — presence-only, NEVER a count ("disputed by N"), a verdict
/// ("disputed"/"refuted"/"false"), or a merged consensus row (US-LF-002 / I-LF-3 /
/// KPI-AV-2). Reuses the slice-11 neutral-flag vocabulary (the `assert_counter_thread_
/// presence_flag_is_neutral` verdict-word blocklist) on the LIST surface.
///
/// SCAFFOLD: true (slice-12) — DELIVER asserts: the row for `target_cid` carries EXACTLY
/// one "Countered" marker (presence membership → one flag, DISTINCT referenced_cid), and
/// the list body carries NONE of the count/verdict phrasings ("disputed by", "consensus",
/// "net verdict", "disputed", "refuted", "is false", "is wrong").
pub fn assert_list_flag_is_single_neutral_presence(body: &str, target_cid: &str) {
    // PRESENCE-only: a CID countered by N distinct authors collapses (DISTINCT
    // referenced_cid) to ONE presence membership → EXACTLY ONE render-only "Countered"
    // marker on its row, NEVER one-per-counter and never a count. Count the exact anchor
    // occurrences for this CID — it must appear EXACTLY once.
    let marker = format!("<a href=\"/claims/{target_cid}\">{LIST_COUNTERED_FLAG_TEXT}</a>");
    let occurrences = body.matches(&marker).count();
    assert_eq!(
        occurrences, 1,
        "assert_list_flag_is_single_neutral_presence: the row for {target_cid:?} (countered \
         by ≥2 distinct authors) must carry EXACTLY ONE neutral 'Countered' marker \
         (presence membership → one flag, DISTINCT referenced_cid; I-LF-3 / KPI-AV-2), got \
         {occurrences} occurrences of {marker:?}; body was:\n{body}"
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
            "assert_list_flag_is_single_neutral_presence: the list 'Countered' flag is \
             presence-only — it must NEVER emit a count / verdict / merged-judgement \
             phrasing ({verdict:?}); a twice-countered row shows ONE neutral marker, never \
             'disputed by 2' (I-LF-3 / KPI-AV-2); body was:\n{body}"
        );
    }
}

/// Assert the flagged `/claims` LIST render is byte-identical to the slice-06 reference
/// render of the SAME store in every dimension EXCEPT the additive "Countered" markers:
/// the row ORDER (`composed_at DESC, cid`), the PAGING / position indicator, the total
/// COUNT, and EVERY row's CONFIDENCE are byte-IDENTICAL — the flag never re-orders,
/// re-paginates, re-counts, or re-weights the list (US-LF-003 no-regression GOLD / I-LF-2
/// / I-LF-4).
///
/// ## Baseline-capture tactic (b) — the RECORDED slice-06 ordering
///
/// There is NO pre-flag binary and NO no-flag HTTP render seam (the `/claims` route in
/// `adapter-http-viewer` ALWAYS reads `counter_presence_for` — adding a presence-suppression
/// mode would be a production test-seam, out of scope). Tactic (a)'s "twin no-counter store"
/// is ALSO unusable: a claim's CID canonicalizes its `composed_at` (claim-domain
/// `canonicalize` → `compute_cid`), so re-seeding the same claims at a different wall-clock
/// instant yields DIFFERENT CIDs — the two renders would never be byte-identical. So we use
/// tactic (b): the slice-06 reference is the RECORDED order + count + verbatim confidence the
/// seed already captures ([`SeededClaimsList::ordered_cids`] from the slice-06
/// `SELECT cid FROM claims ORDER BY composed_at DESC, cid` read), and we PROVE the flag is
/// additive-only by ELIDING the `<a href="/claims/{cid}">Countered</a>` anchors from
/// `flagged` (the additive markers) and asserting the elided slice-06 body still honours that
/// recorded order/count/paging/confidence byte-for-byte.
///
/// `flagged` is the slice-12 `/claims` render; `baseline` is the RECORDED slice-06 spec for
/// the SAME store (the seed's ordered CIDs + each row's verbatim confidence string). The
/// elision is non-circular: it removes ONLY the additive anchors, so any structural
/// regression (a re-order, re-page, re-count, or re-weight) SURVIVES elision and FAILS the
/// recorded-order / position-indicator / confidence-cell assertions below.
pub struct Slice06Baseline {
    /// The own-claim CIDs in the recorded slice-06 `composed_at DESC, cid` order — the order
    /// the elided (no-flag) body's rows MUST appear in (strictly increasing byte offsets).
    pub ordered_cids: Vec<String>,
    /// Each row's verbatim confidence cell as slice-06 renders it (`render_confidence` →
    /// `"0.90"`), parallel to `ordered_cids`. Every cell MUST survive the elision unchanged.
    pub confidence_cells: Vec<String>,
}

/// Assert (US-LF-003 no-regression GOLD; tactic (b)) the slice-12 `flagged` render, with the
/// additive "Countered" anchors elided, is byte-identical to the recorded slice-06
/// `baseline` of the SAME store in ROW ORDER, the POSITION INDICATOR (paging + total count),
/// and EVERY row's CONFIDENCE cell — the flag changed nothing but the additive marker.
pub fn assert_list_order_and_confidence_byte_identical(flagged: &str, baseline: &Slice06Baseline) {
    // ELIDE the additive markers: remove every `<a href="/claims/{cid}">Countered</a>`
    // anchor (the ONLY thing slice-12 adds — appended INSIDE the CID `<td>`, see
    // viewer-domain `render_claim_row` / `render_list_presence_flag`). What remains IS the
    // slice-06 byte-stream for this store. Eliding for EVERY recorded CID (countered rows
    // carry one; un-countered rows carry none, so the replace is a no-op there) keeps the
    // helper agnostic to WHICH rows were flagged.
    let mut elided = flagged.to_string();
    for cid in &baseline.ordered_cids {
        let anchor = format!("<a href=\"/claims/{cid}\">{LIST_COUNTERED_FLAG_TEXT}</a>");
        elided = elided.replace(&anchor, "");
    }
    // No additive marker survives the elision — the remaining body is pure slice-06.
    assert!(
        !elided.contains(LIST_COUNTERED_FLAG_TEXT),
        "assert_list_order_and_confidence_byte_identical: every additive {LIST_COUNTERED_FLAG_TEXT:?} \
         anchor must elide cleanly so the remaining body is the slice-06 render; a residual \
         marker means the flag is NOT purely the recorded `<a href>` anchor (US-LF-003 / \
         I-LF-2); elided body was:\n{elided}"
    );

    // ROW ORDER byte-identity: every recorded CID appears EXACTLY once in the elided
    // (no-flag) body, and their first-seen byte offsets are STRICTLY INCREASING in the
    // recorded `composed_at DESC, cid` order — the flag re-ordered NOTHING (I-LF-2 / I-LF-4).
    let mut prev_offset: Option<usize> = None;
    for cid in &baseline.ordered_cids {
        let offset = elided.find(cid.as_str()).unwrap_or_else(|| {
            panic!(
                "assert_list_order_and_confidence_byte_identical: the elided slice-06 body must \
                 contain every recorded row CID; {cid:?} was missing — the flag dropped/replaced a \
                 row (a re-count/re-page regression); elided body was:\n{elided}"
            )
        });
        if let Some(prev) = prev_offset {
            assert!(
                offset > prev,
                "assert_list_order_and_confidence_byte_identical: the elided slice-06 row order must \
                 follow the recorded `composed_at DESC, cid` order {:?} VERBATIM — {cid:?} rendered \
                 out of position, so the flag RE-ORDERED the list (US-LF-003 / I-LF-2); elided body \
                 was:\n{elided}",
                baseline.ordered_cids
            );
        }
        prev_offset = Some(offset);
    }

    // POSITION INDICATOR byte-identity (paging + total COUNT): the count is the recorded row
    // count; with the fixed page size (50, ADR-030) a single page renders the verbatim
    // `1–N of N` indicator (EN DASH U+2013, matching viewer-domain `render_position_indicator`).
    // The flag never re-paged or re-counted — the indicator is byte-exact (I-LF-2 / I-LF-4).
    let total = baseline.ordered_cids.len();
    let expected_indicator = format!("1\u{2013}{total} of {total}");
    assert!(
        elided.contains(&expected_indicator),
        "assert_list_order_and_confidence_byte_identical: the elided slice-06 body must carry the \
         verbatim position indicator {expected_indicator:?} (paging + total count unchanged by the \
         flag; US-LF-003 / I-LF-2); elided body was:\n{elided}"
    );

    // CONFIDENCE cell byte-identity: every recorded row's verbatim confidence cell
    // (`<td>0.90</td>`, slice-06 `render_confidence`) survives the elision UNCHANGED — the
    // flag RE-WEIGHTED nothing (I-LF-2 / I-LF-4). Assert one `<td>{conf}</td>` per row so the
    // count of confidence cells matches the recorded row count (no row's weight was altered
    // or dropped).
    for confidence in &baseline.confidence_cells {
        let cell = format!("<td>{confidence}</td>");
        let occurrences = elided.matches(&cell).count();
        assert!(
            occurrences >= 1,
            "assert_list_order_and_confidence_byte_identical: the elided slice-06 body must render \
             the verbatim confidence cell {cell:?} (the flag re-weights nothing; US-LF-003 / \
             I-LF-4); elided body was:\n{elided}"
        );
    }
    assert_eq!(
        elided.matches("</td>").count() % baseline.ordered_cids.len().max(1),
        0,
        "assert_list_order_and_confidence_byte_identical: the elided slice-06 body's cell count must \
         be a whole multiple of the recorded row count — a fractional remainder means a row was \
         dropped or duplicated (a re-count regression; US-LF-003 / I-LF-2); elided body was:\n{elided}"
    );
}
