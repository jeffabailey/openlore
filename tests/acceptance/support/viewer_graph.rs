use super::*;

// =============================================================================
// slice-10 (viewer-graph-traversal) `/project` + `/philosophy` traversal harness
// (US-GT-002/003/004; ADR-042/043/044/045). The two new LOCAL read-only routes —
// `GET /project?subject=<uri>` (project survey) and `GET /philosophy?object=<uri>`
// (philosophy survey) — plus the cross-link wiring that turns every survey row
// into a clickable traversal edge.
//
// Driving discipline (Mandate 1): scenarios enter through the REAL `openlore ui`
// subprocess (`ViewerServer`) + in-test HTTP GET (with/without `HX-Request` — the
// slice-07 `get`/`get_htmx` pair). The LOCAL DuckDB store is REAL, seeded through
// the PRODUCTION federation write path (`seed_own_plus_peer_graph` /
// `seed_peer_authored_graph` — the SAME `peer add` + `peer pull` seam slice-09
// uses), so the rows the survey reads are produced by production code, not
// hand-inserted (Pillar 3 / BR-VIEW-4). NO external/network boundary exists —
// `/project` + `/philosophy` are LOCAL + OFFLINE (distinct from `/scrape`'s GitHub
// edge and `/search`'s indexer edge; offline-STRONGER than `/search` — I-GT-2 /
// I-GT-7). NO scenario calls the `viewer-domain` `render_project_*` /
// `render_philosophy_*` fns OR the `group_*` projections directly (those are
// unit/property-level, exercised in DELIVER) — every assertion is on the rendered
// HTML the operator's browser shows (Mandate 8 universe = port-exposed rendered
// surface, never an internal struct field).
//
// Layer placement (nw-tdd-methodology Layered Test Discipline matrix): every
// traversal scenario is a layer-3/layer-5 subprocess + real-I/O test — EXAMPLE-only
// (Mandate 9/11). The sad paths (no-claims, the injection URI) are enumerated
// explicitly, never PBT-generated at this layer (the generative exploration of the
// pure group/render core + the `encode_query_component` round-trip PROPERTY are a
// layer-1/2 DELIVER concern).
//
// Anti-merging seeding postures (the key harness pieces):
//   - PROJECT trail → `seed_project_survey_trail`: ONE subject (a project) with
//                     several attributed claims on DISTINCT objects (philosophies)
//                     so the project survey groups multiple philosophies embodied,
//                     each an attributed edge.
//   - PHILOSOPHY    → `seed_philosophy_survey_trail`: ONE object (a philosophy)
//                     embodied by several DISTINCT subjects (projects), each an
//                     attributed edge — with a SHARED contributor spanning ≥2
//                     projects (the canonical "aha").
//   - TWO AUTHORS   → `seed_two_author_same_edge`: two DISTINCT authors claim the
//                     SAME (subject, object) → two attributed rows under their own
//                     author_dids, never merged/averaged (WD-GT-5 / I-GT-3).
//   - EMPTY         → no seeding for an unknown entity → guided `NoClaims`.
//   - INJECTION URI → `seed_injection_uri_subject`: a claim-controlled subject
//                     carrying HTML/quote/`&`/space characters → the survey row's
//                     href must percent-ENCODE it (the ADR-044 §security boundary).
// =============================================================================

/// The canonical slice-10 traversal entities — one source of truth so the seed
/// call + the rendered-edge assertions never drift on the URI strings. Mirrors the
/// journey's real data (cargo / nixpkgs / bazel / dependency-pinning /
/// reproducible-builds; did:plc:maria-test / rachel-test / tobias-test).
pub const TRAVERSAL_PROJECT_CARGO: &str = "github:rust-lang/cargo";
pub const TRAVERSAL_PROJECT_NIXPKGS: &str = "github:NixOS/nixpkgs";
pub const TRAVERSAL_PROJECT_BAZEL: &str = "github:bazelbuild/bazel";
pub const TRAVERSAL_PROJECT_UNKNOWN: &str = "github:nonexistent/repo";

/// The percent-encoded forms of the well-known project subjects as they MUST appear
/// in a traversal href's `?subject=` query component (the `:` and `/` of a
/// `github:owner/repo` URI → `%3A` / `%2F`; ADR-044 `encode_query_component`). One
/// source of truth so the cross-link assertions pin the EXACT encoded value the
/// production helper must emit. `github:NixOS/nixpkgs` → `github%3ANixOS%2Fnixpkgs`;
/// `github:bazelbuild/bazel` → `github%3Abazelbuild%2Fbazel`.
pub const TRAVERSAL_PROJECT_NIXPKGS_ENCODED: &str = "github%3ANixOS%2Fnixpkgs";
pub const TRAVERSAL_PROJECT_BAZEL_ENCODED: &str = "github%3Abazelbuild%2Fbazel";
pub const TRAVERSAL_PHILOSOPHY_DEP_PINNING: &str = "org.openlore.philosophy.dependency-pinning";
pub const TRAVERSAL_PHILOSOPHY_REPRO_BUILDS: &str = "org.openlore.philosophy.reproducible-builds";
pub const TRAVERSAL_PHILOSOPHY_UNKNOWN: &str = "org.openlore.philosophy.actor-model";

/// The two SECOND-author DIDs the anti-merging surveys attribute their peer rows
/// to (the LOCAL user is the OWN author). Rachel is the canonical spanning
/// contributor (claims across ≥2 projects); Tobias is the second author on a
/// shared project (the two-authors-one-project no-merge fixture).
pub const TRAVERSAL_AUTHOR_RACHEL: &str = "did:plc:rachel-test";
pub const TRAVERSAL_AUTHOR_TOBIAS: &str = "did:plc:tobias-test";

/// The `#traversal-results` swap-target id the `/project` + `/philosophy` fragment
/// renders under (the sibling of slice-09's `#score-results` + slice-08's
/// `#search-results`). Asserting it appears in BOTH the fragment and the full-page
/// results region proves the parity-by-construction embedding (I-GT-6). One source
/// of truth so the scenarios never drift.
pub const TRAVERSAL_RESULTS_ID: &str = "traversal-results";

/// A claim-controlled subject URI carrying HOSTILE characters — an HTML/attribute
/// breakout attempt a PEER could author into a signed claim (`"`, `<`, `>`, `&`,
/// and a space). It is the ADR-044 §security fixture: when this subject renders as
/// a `/philosophy` survey row (or any cross-link), its href MUST percent-ENCODE
/// every reserved/unsafe byte so the value cannot break out of the `href` attribute
/// or smuggle a second query param. The raw value also round-trips back to the
/// stored subject verbatim (the linked key resolves to the SAME survey).
pub const TRAVERSAL_INJECTION_SUBJECT: &str = "github:evil/x\"><script>&q= space";

/// The percent-encoded form of [`TRAVERSAL_INJECTION_SUBJECT`] as it MUST appear in
/// a traversal href's `?subject=` query component (every byte outside the
/// unreserved set `A-Z a-z 0-9 - _ . ~` → `%XX`). One source of truth so the
/// injection-boundary assertion pins the EXACT encoded value the production
/// `encode_query_component` (ADR-044) must emit. `"` → `%22`, `<` → `%3C`, `>` →
/// `%3E`, `&` → `%26`, `=` → `%3D`, space → `%20`, `:` → `%3A`, `/` → `%2F`.
pub const TRAVERSAL_INJECTION_SUBJECT_ENCODED: &str =
    "github%3Aevil%2Fx%22%3E%3Cscript%3E%26q%3D%20space";

/// Seed a PROJECT-survey trail through the PRODUCTION federation write path
/// (`peer add` + `peer pull` against a `PeerPds` double — the SAME store `openlore
/// ui` opens, Pillar 3 / BR-VIEW-4): ONE subject (`project`) carrying several
/// attributed claims on DISTINCT objects (philosophies) at varied confidences, so
/// the project survey groups MULTIPLE philosophies-embodied edges (US-GT-002). The
/// claims are authored by the spanning contributor (`author_did`) so the survey's
/// "Contributors who claimed" list names that DID (a link to `/score`). DISTINCT
/// objects keep the canonical CIDs distinct (the store keys on cid). Confidences
/// vary so the verbatim-render + bucket scenarios have distinct numbers to assert
/// (`0.90` triangulated, `0.74` well-evidenced, `0.25` speculative).
///
/// SCAFFOLD: true (slice-10) — DELIVER materializes it via the EXISTING
/// `seed_peer_authored_graph` (`peer add` + `peer pull`), one `SeedPeer` for
/// `author_did` whose `triples` are several DISTINCT objects on the shared
/// `project` subject. No new mechanism — the rows land in the REAL `peer_claims`
/// table the viewer's LOCAL project-survey read returns.
pub fn seed_project_survey_trail(env: &TestEnv, project: &str, author_did: &str) {
    // The contributor asserts the SHARED `project` subject across THREE DISTINCT
    // objects (philosophies) at varied confidences, so the project survey groups
    // three philosophies-embodied edges, each attributed to `author_did`. DISTINCT
    // objects keep the canonical CIDs distinct (identical triples would collide
    // into one row). Materialized through the PRODUCTION federation write path so
    // the rows land in the REAL `peer_claims` table the viewer's LOCAL survey read
    // returns — no network at survey time (Pillar 3 / I-GT-2).
    // ONE `SeedPeer{ peer_did: author_did, triples: &[(project, philosophy_i, conf_i)] }`
    // via `seed_peer_authored_graph` so THREE `peer_claims` rows land on the SHARED
    // `project` subject across DISTINCT objects (philosophies) at varied confidences
    // (dependency-pinning 0.90 → triangulated, a second philosophy 0.74 →
    // well-evidenced, a third 0.25 → speculative). DISTINCT objects keep the canonical
    // CIDs distinct (identical triples collide into one row). The single contributor
    // (`author_did`) is named under "Contributors who claimed" (a `/score` link).
    // Materialized through the PRODUCTION federation write path (`peer add` +
    // `peer pull`) so the rows land in the REAL `peer_claims` table the viewer's LOCAL
    // project-survey read returns — no network at survey time (Pillar 3 / I-GT-2).
    seed_peer_authored_graph(
        env,
        &[SeedPeer {
            peer_did: author_did,
            seed: [41u8; 32],
            triples: &[
                (project, TRAVERSAL_PHILOSOPHY_DEP_PINNING, 0.90),
                (project, "org.openlore.philosophy.reproducible-builds", 0.74),
                (project, "org.openlore.philosophy.memory-safety", 0.25),
            ],
        }],
    );
}

/// Seed a PHILOSOPHY-survey trail through the PRODUCTION federation write path: ONE
/// object (`philosophy`) embodied by several DISTINCT subjects (projects), each an
/// attributed claim by the SHARED contributor (`spanning_author_did`) — so the
/// philosophy survey lists multiple projects-that-embody edges AND the spanning
/// contributor appears ONCE under "Contributors who claimed" (the canonical
/// cross-project "aha", US-GT-003). DISTINCT subjects keep the CIDs distinct.
///
/// SCAFFOLD: true (slice-10) — DELIVER materializes it via `seed_peer_authored_
/// graph` with one `SeedPeer` for `spanning_author_did` whose triples are several
/// DISTINCT subjects on the shared `philosophy` object.
pub fn seed_philosophy_survey_trail(env: &TestEnv, philosophy: &str, spanning_author_did: &str) {
    // The spanning contributor embodies the SHARED `philosophy` object across TWO
    // DISTINCT subjects (nixpkgs 0.92, bazel 0.85), so the philosophy survey lists
    // two projects-that-embody edges AND names the ONE spanning contributor under
    // "Contributors who claimed" (deduped — appears once; the non-obvious span).
    // PRODUCTION federation write path; LOCAL only at survey time (I-GT-2).
    //
    // ONE `SeedPeer{ peer_did: spanning_author_did, triples: &[(subject_i, philosophy,
    // conf_i)] }` via `seed_peer_authored_graph` so TWO `peer_claims` rows land on the
    // SHARED `philosophy` object across DISTINCT subjects (projects) at varied
    // confidences (nixpkgs 0.92 → triangulated, bazel 0.85 → well-evidenced). DISTINCT
    // subjects keep the canonical CIDs distinct (identical triples collide into one
    // row). The single spanning contributor (`spanning_author_did`) is named ONCE under
    // "Contributors who claimed" (a `/score` link). The SYMMETRIC mirror of
    // `seed_project_survey_trail`, swapping subject↔object: one shared object embodied
    // by several distinct subjects (vs one shared subject embodying several objects).
    // Materialized through the PRODUCTION federation write path (`peer add` + `peer
    // pull`) so the rows land in the REAL `peer_claims` table the viewer's LOCAL
    // philosophy-survey read returns — no network at survey time (Pillar 3 / I-GT-2).
    seed_peer_authored_graph(
        env,
        &[SeedPeer {
            peer_did: spanning_author_did,
            seed: [42u8; 32],
            triples: &[
                (TRAVERSAL_PROJECT_NIXPKGS, philosophy, 0.92),
                (TRAVERSAL_PROJECT_BAZEL, philosophy, 0.85),
            ],
        }],
    );
}

/// Seed a trail where TWO DISTINCT authors claim the SAME (subject, object) at
/// DIFFERENT confidences, so the survey for that entity decomposes into TWO
/// separate attributed rows under their OWN author_dids — never averaged/merged
/// into one faceless consensus row (the cardinal anti-merging guarantee, WD-GT-5 /
/// I-GT-3). Returns the two author DIDs (in seeded order: own, peer) so the
/// scenario can assert both rows are present + attributed. Mirrors the slice-09
/// `seed_contributor_conflicting_authors` shape exactly, swapping the survey key.
///
/// SCAFFOLD: true (slice-10) — DELIVER materializes it via `seed_own_plus_peer_
/// graph` (the GQE-2 identical-content-two-authors fixture shape): the LOCAL user
/// (`You`) + a pulled peer both assert the same (subject, object) at different
/// confidences, landing two attributed rows on one survey group.
pub fn seed_two_author_same_edge(env: &TestEnv, subject: &str, object: &str) -> (String, String) {
    // The LOCAL user's OWN claim (via the real `claim add` verb → the local DID) AND
    // a pulled PEER claim (via the real `peer add` + `peer pull` verbs → Tobias) by
    // a SECOND, DISTINCT author both assert the SAME (subject, object) at DISTINCT
    // confidences (0.92 own + 0.70 peer). The own row lands in `claims`, the peer row
    // in `peer_claims`; the survey read returns BOTH (UNION ALL, no merge) and the
    // pure `group_*` projection decomposes the ONE group into TWO attributed
    // `EdgeRow`s under their own author_dids — never averaged/merged (anti-merging;
    // I-GT-3). NO hand-inserted store rows. Returns the two distinct author DIDs in
    // seeded order (own, peer). Mirrors slice-09's `seed_contributor_conflicting_
    // authors` shape exactly, swapping the survey key to the passed (subject, object).
    seed_own_plus_peer_graph(
        env,
        &[OwnClaim {
            subject,
            object,
            confidence: 0.92,
        }],
        &[SeedPeer {
            peer_did: TRAVERSAL_AUTHOR_TOBIAS,
            seed: [43u8; 32],
            triples: &[(subject, object, 0.70)],
        }],
    );
    (
        env.identity.author_did().to_string(),
        TRAVERSAL_AUTHOR_TOBIAS.to_string(),
    )
}

/// Seed ONE attributed claim whose SUBJECT is the HOSTILE claim-controlled URI
/// [`TRAVERSAL_INJECTION_SUBJECT`] (carrying `"`, `<`, `>`, `&`, space) on a known
/// philosophy object — so a `/philosophy` survey row (and any cross-link) must
/// render that subject's `/project` href with the value PERCENT-ENCODED (the
/// ADR-044 §security injection boundary). The claim is authored by a peer (the
/// hostile-input source is a PEER's signed claim, the attacker-influenced surface).
/// Returns the philosophy object the injection subject embodies (so the scenario
/// can query `/philosophy?object=<that>` and find the hostile subject as a row).
///
/// SCAFFOLD: true (slice-10) — DELIVER materializes it via `seed_peer_authored_
/// graph` with one `SeedPeer` whose single triple is `(INJECTION_SUBJECT,
/// dependency-pinning, 0.50)`. The subject is a valid stored string; the SECURITY
/// contract is purely on the OUTBOUND href encoding, not on rejecting the claim.
pub fn seed_injection_uri_subject(env: &TestEnv) -> String {
    // One peer claim whose SUBJECT is the hostile URI on the dependency-pinning
    // object, via the PRODUCTION federation write path. The hostile value is stored
    // verbatim (claims are not rejected for their subject text — anti-merging /
    // no-invented-edge are the only survey contracts); the SECURITY boundary is that
    // when the `/philosophy` survey for dependency-pinning renders this subject as a
    // `/project` cross-link, the href percent-ENCODES it (ADR-044). Returns the
    // object so the scenario queries `/philosophy?object=<dependency-pinning>`.
    seed_peer_authored_graph(
        env,
        &[SeedPeer {
            peer_did: TRAVERSAL_AUTHOR_RACHEL,
            seed: [7u8; 32],
            triples: &[(
                TRAVERSAL_INJECTION_SUBJECT,
                TRAVERSAL_PHILOSOPHY_DEP_PINNING,
                0.50,
            )],
        }],
    );
    TRAVERSAL_PHILOSOPHY_DEP_PINNING.to_string()
}

/// Assert a rendered traversal survey body (fragment OR full page) groups its
/// attributed edges correctly: every expected group `key` (a philosophy on
/// `/project`, a project on `/philosophy`) is rendered, each expected `author_did`
/// is attributed on an edge row, each `expected_confidence_verbatim` string is
/// present byte-for-byte (`0.90`, never `0.9`/`90%`; I-GT-5), each expected
/// `bucket_label` (the REUSED claim-domain display-only bucket) is shown, and NO
/// merged/averaged consensus row appears (anti-merging; I-GT-3). The OBSERVABLE
/// counterpart of the slice-09 `assert_score_html_breakdown_attributed_and_verbatim`
/// — scans the rendered HTML only (Mandate 8 universe = port-exposed rendered
/// surface, never an internal struct field).
///
/// SCAFFOLD: true (slice-10).
pub fn assert_traversal_html_groups_attributed_and_verbatim(
    body: &str,
    expected_group_keys: &[&str],
    expected_authors: &[&str],
    expected_confidences_verbatim: &[&str],
    expected_bucket_labels: &[&str],
) {
    // Every expected group key (a philosophy on `/project`, a project on
    // `/philosophy`) is rendered — the survey groups by the OTHER dimension.
    for key in expected_group_keys {
        assert!(
            body.contains(key),
            "I-GT-3: the traversal survey must render the group key {key:?} (the \
             OTHER-dimension traversal target); body was:\n{body}"
        );
    }
    // Every expected author DID is attributed on an edge row (per-row, non-Option
    // attribution — two authors → two rows, never merged away; I-GT-3).
    for did in expected_authors {
        assert!(
            body.contains(did),
            "I-GT-3: the traversal survey must attribute an edge to {did:?} (every \
             edge carries its author DID; anti-merging); body was:\n{body}"
        );
    }
    // Each confidence is rendered VERBATIM — the exact stored `f64` string, never a
    // truncated `0.9` or a `%`-formatted value (I-GT-5).
    for conf in expected_confidences_verbatim {
        assert!(
            body.contains(conf),
            "I-GT-5: the traversal survey must render the confidence {conf:?} verbatim \
             (never 0.9 / 90%); body was:\n{body}"
        );
    }
    // Each expected display-only bucket label (the REUSED claim-domain confidence
    // bucket) is shown on its edge — the viewer recomputes NO bucket.
    for bucket in expected_bucket_labels {
        assert!(
            body.contains(bucket),
            "I-GT-5: the traversal survey must render the display-only confidence \
             bucket {bucket:?} (REUSED claim-domain bucket); body was:\n{body}"
        );
    }
    // The survey is NEVER a faceless merged consensus — each edge is per-claim
    // (anti-merging; I-GT-3). No averaged-consensus phrasing appears.
    let lowered = body.to_ascii_lowercase();
    for banned in [
        "authors agree",
        "the network says",
        "consensus score",
        "community consensus",
        "averaged",
    ] {
        assert!(
            !lowered.contains(banned),
            "I-GT-3 (anti-merging): the traversal survey must show NO merged / \
             averaged consensus row; found {banned:?} in body:\n{body}"
        );
    }
}

/// Assert a rendered traversal survey body names every `cid` it is built from — each
/// displayed edge maps to exactly ONE signed claim (no invented edges; I-GT-4). The
/// sibling of slice-09's `assert_score_html_breakdown_names_cids`. The CIDs are read
/// from the SAME store the viewer's survey read returns (production-recomputed, never
/// hand-stamped).
///
/// SCAFFOLD: true (slice-10).
pub fn assert_traversal_html_names_cids(body: &str, expected_cids: &[String]) {
    assert!(
        !expected_cids.is_empty(),
        "I-GT-4: the cid-naming assertion needs ≥1 expected cid (the seeded survey \
         trail produced none); body was:\n{body}"
    );
    for cid in expected_cids {
        assert!(
            body.contains(cid.as_str()),
            "I-GT-4: the traversal survey must NAME the contributing claim cid {cid:?} \
             on its edge row (every edge maps to exactly one signed claim — no invented \
             edges); body was:\n{body}"
        );
    }
}

/// Assert a rendered traversal survey body lists each expected contributor DID as a
/// traversal LINK to `/score?contributor=<bare-did>` (the slice-09 terminus reused;
/// the bare-DID form, ADR-044 Q1). A spanning contributor appears ONCE (deduped).
/// The link is a render-only `<a href>` (no executable control). Scans the
/// OBSERVABLE rendered surface only.
///
/// SCAFFOLD: true (slice-10).
pub fn assert_traversal_html_contributors_link_to_score(body: &str, expected_dids: &[&str]) {
    assert!(
        !expected_dids.is_empty(),
        "GT-4: the contributors-link assertion needs ≥1 expected contributor DID (the \
         seeded two-author survey produced none); body was:\n{body}"
    );
    // The labeled distinct-contributors section MUST be present (the survey lists the
    // contributors-who-claimed, never a blank region).
    assert!(
        body.contains("Contributors who claimed"),
        "GT-4: the survey must render the labeled \"Contributors who claimed\" section; \
         body was:\n{body}"
    );
    for did in expected_dids {
        // Each contributor links to the slice-09 `/score` terminus in BARE-DID form
        // (ADR-044 Q1): the signing `#fragment` locator is dropped, then the bare DID is
        // percent-encoded into the query component (ADR-044 §security). The expected
        // href mirrors the production `encode_query_component` exactly.
        let bare = did.split('#').next().unwrap_or(did);
        let expected_href = format!(
            "/score?contributor={}",
            encode_query_component_for_test(bare)
        );
        // Render-only navigation TEXT: a plain `<a href=…>` anchor, never a button/form
        // control. The exact `<a href="<expected>">` opening tag MUST appear (so a no-JS
        // click is a full navigation that LANDS on the contributor's /score).
        let expected_anchor = format!("<a href=\"{expected_href}\">");
        assert!(
            body.contains(&expected_anchor),
            "GT-4: contributor {did:?} must render as a render-only `<a href>` traversal \
             link to its bare-DID /score terminus ({expected_anchor:?}); body was:\n{body}"
        );
    }
    // Anti-merging: the two distinct authors are NEVER folded into one aggregate
    // contributor link — each expected DID resolves to a DISTINCT bare /score href.
    let distinct_hrefs: std::collections::BTreeSet<String> = expected_dids
        .iter()
        .map(|did| {
            let bare = did.split('#').next().unwrap_or(did);
            format!(
                "/score?contributor={}",
                encode_query_component_for_test(bare)
            )
        })
        .collect();
    assert_eq!(
        distinct_hrefs.len(),
        expected_dids.len(),
        "GT-4: each contributor must resolve to a DISTINCT /score link — the survey must \
         NOT merge the authors into a single aggregate contributor; body was:\n{body}"
    );
}

/// Percent-encode a value into an href QUERY COMPONENT the SAME way the production
/// `viewer_domain::encode_query_component` does (ADR-044 §security): every byte
/// OUTSIDE the unreserved set (`A-Z a-z 0-9 - _ . ~`) becomes `%XX` (uppercase hex).
/// Lives in the test harness (NOT a viewer-domain import) so the assertion scans the
/// OBSERVABLE rendered surface against an INDEPENDENT oracle of the expected href —
/// Mandate 8 (the rendered byte sequence, not a re-call of the production fn).
pub fn encode_query_component_for_test(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for &byte in value.as_bytes() {
        let unreserved = byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~');
        if unreserved {
            out.push(byte as char);
        } else {
            out.push('%');
            out.push_str(&format!("{byte:02X}"));
        }
    }
    out
}

/// Assert a rendered traversal survey body renders each survey cross-link as a plain
/// `<a href>` to the correct route — subject → `/project?subject=`, object →
/// `/philosophy?object=` — so a no-JS click is a FULL navigation (progressive
/// enhancement; the href value MUST be present so the navigation lands). For each
/// `(raw_value, expected_route_prefix)` the rendered href is
/// `<route_prefix>?<key>=<encoded(raw_value)>` (the percent-encoded value, ADR-044).
/// The render-only `<a href>` carries no executable control.
///
/// SCAFFOLD: true (slice-10).
pub fn assert_traversal_html_crosslink_is_plain_anchor(body: &str, expected_hrefs: &[&str]) {
    assert!(
        !expected_hrefs.is_empty(),
        "GT-9/GT-12/GT-14: the crosslink-anchor assertion needs ≥1 expected href (the \
         seeded survey rendered no traversal cross-link); body was:\n{body}"
    );
    for href in expected_hrefs {
        // The cross-link is a render-only `<a href="…">` opening tag — a plain anchor,
        // so a no-JS click is a FULL navigation that lands on the OTHER-dimension survey
        // (progressive enhancement; WD-GT-3). The exact opening tag (with the
        // percent-encoded value already baked into the expected href, ADR-044) MUST
        // appear verbatim so the navigation target is the inert, injection-safe route.
        let expected_anchor = format!("<a href=\"{href}\">");
        assert!(
            body.contains(&expected_anchor),
            "GT-9/GT-12/GT-14: the traversal cross-link must render as a plain `<a href>` \
             anchor to {href:?} ({expected_anchor:?}) — a no-JS click is a full \
             navigation; body was:\n{body}"
        );
        // The href value MUST NOT be smuggled into an executable control: it appears in
        // an `<a href>`, never as a `<button>`'s/`<form>`'s `formaction`/`action`
        // attribute. A render-only navigation edge carries NO write/submit control
        // (I-GT-1 / WD-GT-8).
        for control_attr in [
            format!("action=\"{href}\""),
            format!("formaction=\"{href}\""),
        ] {
            assert!(
                !body.contains(&control_attr),
                "GT-9/GT-12/GT-14: the traversal cross-link to {href:?} must be a plain \
                 `<a href>`, never a button/form executable control (found \
                 {control_attr:?}); body was:\n{body}"
            );
        }
    }
}

/// Assert a rendered traversal survey body carries the hostile claim-controlled
/// subject's `/project` cross-link with the value PERCENT-ENCODED — the ADR-044
/// §security injection boundary. The rendered href MUST contain the EXACT encoded
/// form ([`TRAVERSAL_INJECTION_SUBJECT_ENCODED`]) and MUST NOT contain the raw
/// hostile characters (`"><script>`, the un-encoded `&`/space) INSIDE the href
/// attribute — so a peer's hostile subject cannot break out of the attribute or
/// smuggle a second query param. The raw subject MAY still appear as escaped TEXT in
/// the row's visible label (maud auto-escapes text); the assertion is specifically
/// about the HREF being inert.
///
/// SCAFFOLD: true (slice-10).
pub fn assert_traversal_href_percent_encoded(body: &str) {
    // The hostile subject renders as a `/project` cross-link. The expected, inert
    // anchor carries the EXACT percent-encoded form (one source of truth: the
    // production `encode_query_component` must emit precisely this). Independently
    // re-derive it from the raw subject so the oracle is not a copy of the constant.
    let expected_value = encode_query_component_for_test(TRAVERSAL_INJECTION_SUBJECT);
    assert_eq!(
        expected_value, TRAVERSAL_INJECTION_SUBJECT_ENCODED,
        "test oracle drift: encode_query_component_for_test must agree with \
         TRAVERSAL_INJECTION_SUBJECT_ENCODED"
    );
    let expected_href = format!("/project?subject={expected_value}");
    let expected_anchor = format!("<a href=\"{expected_href}\">");
    assert!(
        body.contains(&expected_anchor),
        "GT-14 (ADR-044 §security): the hostile subject's `/project` cross-link must \
         render with the value PERCENT-ENCODED ({expected_anchor:?}) so every \
         reserved/unsafe byte is %XX; body was:\n{body}"
    );

    // Parse EVERY `/project?subject=` href value from the rendered HTML and assert no
    // raw reserved/unsafe byte survives inside it — the href cannot break out of the
    // attribute or smuggle a second query param. We scan the OBSERVABLE bytes between
    // `href="` and the closing `"`, not an internal struct field (Mandate 8).
    let needle = "href=\"/project?subject=";
    let mut found_href = false;
    let mut rest = body;
    while let Some(pos) = rest.find(needle) {
        found_href = true;
        let after = &rest[pos + needle.len()..];
        let end = after
            .find('"')
            .expect("a rendered href attribute must be closed by a quote");
        let href_value = &after[..end];
        // Every reserved/unsafe byte MUST be percent-encoded — none may appear raw
        // inside the href value. A raw `"` is impossible (it would have closed the
        // attribute early), a raw `<`/`>` could inject markup, a raw `&` could smuggle
        // a second query param, and a raw space/`?`/`#` could break the URL.
        for unsafe_char in ['"', '<', '>', '&', ' ', '?', '#'] {
            assert!(
                !href_value.contains(unsafe_char),
                "GT-14 (ADR-044 §security): the `/project` href value {href_value:?} \
                 leaked a RAW unsafe byte {unsafe_char:?} — it must be %XX-encoded so \
                 it cannot break out of the attribute or smuggle a query param; \
                 body was:\n{body}"
            );
        }
        rest = &after[end..];
    }
    assert!(
        found_href,
        "GT-14: the injection survey must render the hostile subject as a `/project` \
         cross-link href (none found); body was:\n{body}"
    );

    // Defense-in-depth: the hostile subject's markup payload must NEVER appear as an
    // EXECUTABLE breakout anywhere in the response — no injected `<script>` tag and no
    // attribute-closing `\"><script` sequence (the classic href breakout). The raw
    // subject MAY appear as auto-escaped visible TEXT (maud escapes `<`→`&lt;`), but
    // never as live markup.
    for breakout in ["<script>", "\"><script", "\"></a><script"] {
        assert!(
            !body.contains(breakout),
            "GT-14 (ADR-044 §security): the hostile subject must NOT inject markup — \
             found {breakout:?} in the rendered body:\n{body}"
        );
    }
}

/// Assert a rendered traversal survey body shows the guided `NoClaims` state for an
/// entity with no local claims (US-GT-002/003 Example 3 / I-GT-4): the guided "no
/// claims … in your local graph" notice naming the queried entity, a CLI next-step
/// hint (`graph query` / `scrape`), NO fabricated edge, and NO leaked stack trace.
/// The sibling of slice-09's `assert_score_html_renders_no_claims`.
///
/// SCAFFOLD: true (slice-10).
/// Strip the slice-21 persistent left-nav chrome (`<nav id="viewer-nav">…</nav>`,
/// ADR-058) from a rendered full page so a CONTENT-region assertion is not tripped by
/// the fixed site-navigation links (`/project`, `/philosophy`, `/score`, …) the nav
/// carries on every page. Returns the body unchanged when no such nav is present (e.g.
/// an HX-Request fragment, which carries no chrome). Purely a test-side view — the
/// production markup is unchanged. The nav has no nested `<nav>`, so the first `</nav>`
/// after the open tag is its close.
pub(crate) fn strip_persistent_nav(body: &str) -> String {
    const NAV_OPEN: &str = "<nav id=\"viewer-nav\"";
    const NAV_CLOSE: &str = "</nav>";
    let Some(start) = body.find(NAV_OPEN) else {
        return body.to_string();
    };
    let Some(rel_end) = body[start..].find(NAV_CLOSE) else {
        return body.to_string();
    };
    let end = start + rel_end + NAV_CLOSE.len();
    let mut out = String::with_capacity(body.len());
    out.push_str(&body[..start]);
    out.push_str(&body[end..]);
    out
}

pub fn assert_traversal_html_renders_no_claims(body: &str, queried_entity: &str) {
    let lowered = body.to_ascii_lowercase();
    // The guided plain-language notice: emptiness is recognized as emptiness, naming
    // that there are no claims in the LOCAL graph (US-GT-002/003 Example 3 / I-GT-4).
    assert!(
        lowered.contains("no claims") && lowered.contains("local graph"),
        "I-GT-4: a claim-less entity must render the guided \"No claims … in your \
         local graph\" notice; body was:\n{body}"
    );
    // The notice NAMES the queried subject so the operator knows WHAT was looked up.
    assert!(
        body.contains(queried_entity),
        "I-GT-4: the guided NoClaims state must name the queried entity \
         {queried_entity:?} so the operator knows what was looked up; body was:\n{body}"
    );
    // The CLI next-step hint points the operator at the CLI (`graph query` / `scrape`)
    // rather than a dead end (NFR-VIEW-6 / I-GT-4).
    assert!(
        lowered.contains("graph query") || lowered.contains("scrape"),
        "I-GT-4: the guided NoClaims state must hint a CLI next step (graph query / \
         scrape) so emptiness points somewhere actionable; body was:\n{body}"
    );
    // No FABRICATED traversal edge: emptiness invents no edge row — no traversal
    // `<a href>` to the OTHER dimension and no cid surfaces (I-GT-4). Scope this to the
    // CONTENT region: since slice-21 (ADR-058) the persistent left `<nav id="viewer-nav">`
    // chrome carries the FIXED landing-hub surface links (`/project`, `/philosophy`,
    // `/score`, …) on every full page — that is site navigation, NOT an edge fabricated
    // from the empty survey data. Strip that nav so the invariant tests what it means:
    // the empty CONTENT invents no drill link. The HX-Request fragment carries no chrome,
    // so `strip_persistent_nav` returns it unchanged and the check still covers it fully.
    let content = strip_persistent_nav(body).to_ascii_lowercase();
    for banned in [
        "href=\"/project",
        "href=\"/philosophy",
        "href=\"/score",
        "cid",
    ] {
        assert!(
            !content.contains(banned),
            "I-GT-4: the guided NoClaims state must fabricate NO traversal edge in the \
             content region (found {banned:?}); body was:\n{body}"
        );
    }
    // No leaked stack trace / raw error internals — a calm guided state, never a panic
    // surface (I-GT-4 / NFR-VIEW-6).
    for banned in [
        "panicked",
        "RUST_BACKTRACE",
        "thread 'main'",
        "stack backtrace",
    ] {
        assert!(
            !body.contains(banned),
            "I-GT-4: the guided NoClaims state must leak NO stack trace / error \
             internal (found {banned:?}); body was:\n{body}"
        );
    }
}

/// Assert a rendered traversal survey body carries NO sign / publish / follow /
/// subscribe control on any shape — the read-only-surface guarantee on the
/// traversal routes (I-GT-1 / WD-GT-3). The sibling of slice-09's
/// `assert_score_html_has_no_write_or_sign_control`. Cross-links ARE present and
/// are render-only `<a href>` navigation TEXT, never executable controls.
///
/// SCAFFOLD: true (slice-10).
pub fn assert_traversal_html_has_no_write_or_sign_control(body: &str) {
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
            "I-GT-1 / WD-GT-3: the traversal surface (`/project` + `/philosophy`) \
             must render NO sign / publish / follow / subscribe control (traversal is \
             a read; cross-links are render-only `<a href>` navigation TEXT; \
             signing/following stays in the CLI); found {banned:?} in body:\n{body}"
        );
    }
}
