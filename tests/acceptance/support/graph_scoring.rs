use super::*;

// =============================================================================
// Slice-04 — graph-seeding + scoring/traversal assertion helpers (step 07-01)
// =============================================================================
//
// SCAFFOLD: true (slice-04)
//
// Slice-04 is a READ slice over the LOCAL federated graph: own claims
// (slice-01 `claims`), peer claims (slice-03 `peer_claims`), and scraper-signed
// claims (slice-02, normal author claims). Scoring + traversal are local
// read-only analysis over the REAL DuckDB store — so slice-04 needs NO new
// external fake. The graph is SEEDED into the real store by REUSING the
// slice-03 seam: own claims via the real `claim add` verb, peer claims via the
// real `peer add` + `peer pull` verbs against the slice-03 `PeerPds` double
// (`build_verifiable_peer_records` / `build_verifiable_peer_records_with_objects`).
//
// Per DD-GRAPH-10 (symmetric with slice-03 DD-FED-10): the load-bearing
// assertion helpers carry a `todo!()` body with a precise contract docstring;
// the SIGNATURES are correct NOW so every slice-04 test file compiles and
// reaches its own `todo!()` (RED, not BROKEN). DELIVER materializes the bodies
// per scenario; the universe entries each helper names MUST be port-exposed
// (rendered-output substrings, DuckDB row counts, on-disk artifact scans) —
// NEVER internal scoring/StoragePort struct fields (Mandate 8).

/// A named federated-graph fixture: the precondition shape a slice-04 scenario
/// seeds into the REAL DuckDB before exercising the explorer verbs. Each
/// variant maps to a worked example in user-stories.md / data-models.md.
///
/// SCAFFOLD: true (slice-04) — DELIVER fills each variant's concrete seeding
/// recipe (which own claims via `claim add`, which peers via `peer add` +
/// `peer pull` with `build_verifiable_peer_records*`).
#[derive(Debug, Clone)]
pub enum FederatedGraphFixture {
    /// US-GRAPH-001 Example 1: 4 dependency-pinning claims across 3 projects by
    /// 3 authors (Rachel/cargo 0.91, Tobias/deno 0.55, Maria/deno 0.40,
    /// Rachel/nixpkgs 0.88).
    DependencyPinningThreeAuthors,
    /// US-GRAPH-001 Example 3: github:denoland/deno with the SAME (subject,
    /// object) by the local user (0.40) AND a pulled peer (Tobias 0.55) — the
    /// identical-content zero-merge fixture.
    DenoIdenticalContentTwoAuthors,
    /// One own claim + one pulled peer claim about github:rust-lang/cargo — the
    /// bare-`--subject` default-off regression fixture (WD-87).
    CargoOwnPlusOnePeer,
    /// US-GRAPH-002 Example 1: did:plc:rachel-test authors 5 claims across 4
    /// subjects (cargo x2, nixpkgs, tokio, serde).
    RachelFiveClaimsFourSubjects,
    /// Three of the LOCAL user's own claims, no peers (self-review fixture).
    OwnClaimsOnlyThree,
    /// Tobias subscribed + pulled, THEN soft-removed (slice-03 `peer remove`
    /// without `--purge`) so his cache survives as unsubscribed-cache.
    TobiasThenSoftRemoved,
    /// US-GRAPH-003 Example 1 / data-models worked examples: cargo (Rachel 0.91,
    /// spans nixpkgs too), nixpkgs (Rachel 0.88), deno (Tobias 0.55 + Maria
    /// 0.40) — the canonical weighted/explain fixture.
    DependencyPinningWeightedWorkedExample,
    /// US-GRAPH-003 Example 2 / SC-3 leg: a single dependency-pinning—free
    /// actor-model claim (tokio, 1 author, conf 0.50, no span) — the sparse
    /// fixture.
    ActorModelSingleSparseClaim,
    /// US-GRAPH-003 Example 3: deno with reproducible-builds claims from 2
    /// distinct authors (Aanya 0.40 + Tobias 0.55) + a single-author comparator.
    ReproducibleBuildsMultiAuthor,
    /// US-GRAPH-003 Example 4: one project with two sharply-disagreeing
    /// confidences (0.85 and 0.20) by two authors.
    ConflictingConfidencesOneProject,
    /// US-GRAPH-004 Example 1: Rachel asserts dependency-pinning on BOTH cargo
    /// and nixpkgs — the cross-project span the traversal must surface.
    DependencyPinningRachelSpansTwoProjects,
    /// US-GRAPH-004 Example 3: a dense graph where one contributor's claims fan
    /// out beyond depth 2 (many philosophies + co-claimants).
    DenseFanOutBeyondDepthTwo,
}

impl FederatedGraphFixture {
    pub fn dependency_pinning_three_authors() -> Self {
        Self::DependencyPinningThreeAuthors
    }
    pub fn deno_identical_content_two_authors() -> Self {
        Self::DenoIdenticalContentTwoAuthors
    }
    pub fn cargo_own_plus_one_peer() -> Self {
        Self::CargoOwnPlusOnePeer
    }
    pub fn rachel_five_claims_four_subjects() -> Self {
        Self::RachelFiveClaimsFourSubjects
    }
    pub fn own_claims_only_three() -> Self {
        Self::OwnClaimsOnlyThree
    }
    pub fn tobias_then_soft_removed() -> Self {
        Self::TobiasThenSoftRemoved
    }
    pub fn dependency_pinning_weighted_worked_example() -> Self {
        Self::DependencyPinningWeightedWorkedExample
    }
    pub fn actor_model_single_sparse_claim() -> Self {
        Self::ActorModelSingleSparseClaim
    }
    pub fn reproducible_builds_multi_author() -> Self {
        Self::ReproducibleBuildsMultiAuthor
    }
    pub fn conflicting_confidences_one_project() -> Self {
        Self::ConflictingConfidencesOneProject
    }
    pub fn dependency_pinning_rachel_spans_two_projects() -> Self {
        Self::DependencyPinningRachelSpansTwoProjects
    }
    pub fn dense_fan_out_beyond_depth_two() -> Self {
        Self::DenseFanOutBeyondDepthTwo
    }
}

/// A live handle to a seeded federated graph: owns the `PeerPds` doubles (so
/// their HTTP servers stay alive for the duration of the scenario) and records
/// the seeded authors/subjects/cids so assertions can pin per-author rows.
/// Returned by [`seed_federated_graph`]; held by the test for the scenario's
/// lifetime (dropping it tears down the peer servers — RAII per scenario).
///
/// `Debug` so a failing assertion can print the seeded shape.
pub struct SeededGraph {
    /// The peer-PDS doubles, kept alive so their in-process HTTP servers keep
    /// answering for the scenario's lifetime (dropping tears them down). Held
    /// by DID for diagnostics; the `PeerPds` itself is not `Debug`.
    _peers: Vec<PeerPds>,
    /// The seeded (author_did, subject, object, confidence) tuples — the
    /// canonical fixture shape, recorded so assertions can pin per-author rows
    /// without re-deriving the recipe.
    pub seeded: Vec<SeededClaim>,
    /// The Ed25519 pubkey hex of each subscribed peer, in the SAME order as
    /// `_peers`. Retained so [`SeededGraph::add_peer_claim`] can re-wire the
    /// verify seam for EVERY already-subscribed peer on the post-add `peer
    /// pull` (the verb pulls all active subscriptions; an un-seamed peer would
    /// fail resolution and fail the pull).
    peer_pubkeys: Vec<String>,
}

impl std::fmt::Debug for SeededGraph {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SeededGraph")
            .field("peer_count", &self._peers.len())
            .field("seeded", &self.seeded)
            .finish()
    }
}

/// One seeded claim's canonical attribution shape (recorded by the seeder for
/// per-author-row assertions). The bare author DID, subject, object, and the
/// numeric confidence that the dimension view must surface verbatim.
#[derive(Debug, Clone)]
pub struct SeededClaim {
    pub author_did: String,
    pub subject: String,
    pub object: String,
    pub confidence: f64,
}

impl SeededGraph {
    /// Pull an ADDITIONAL peer claim mid-scenario (used by GQE-14 to prove the
    /// weight recomputes at query time after new claims arrive). Subscribes +
    /// pulls the extra claim via the real `peer add` + `peer pull` verbs, so
    /// the store genuinely gains a contributing row.
    ///
    /// SCAFFOLD: true (slice-04).
    pub fn add_peer_claim(&mut self, env: &TestEnv, claim: AddedPeerClaim) {
        let recipe = claim.recipe();

        // Materialize the additional peer's verifiable wire record (REAL
        // Ed25519 + CID recompute — the production pull pipeline verifies it),
        // start its PeerPds, subscribe via `peer add`, then pull it. This grows
        // the real store by a genuine contributing row, so the next weighted
        // query recomputes a DIFFERENT weight for the affected pairing.
        let (records, pubkey_hex) = build_verifiable_peer_records_for_triples(
            recipe.peer_did,
            recipe.seed,
            &[(recipe.subject, recipe.object, recipe.confidence)],
        );
        let pds = PeerPds::for_peer(recipe.peer_did, records);

        let added = run_openlore_with_peer_resolver(
            env,
            &["peer", "add", recipe.peer_did],
            recipe.peer_did,
            pds.endpoint_url(),
        );
        assert_eq!(
            added.status, 0,
            "SeededGraph::add_peer_claim: peer add for {} must succeed;\n\
             --- stdout ---\n{}\n--- stderr ---\n{}",
            recipe.peer_did, added.stdout, added.stderr
        );

        // The `peer pull` verb pulls EVERY active subscription, so the verify
        // seams for ALL already-subscribed peers must be re-wired alongside the
        // new one — otherwise the original peers fail DID resolution and the
        // pull exits non-zero. Their `PeerPds` doubles are still alive in
        // `_peers` (this handle owns them); pair each with its retained pubkey.
        self._peers.push(pds);
        self.peer_pubkeys.push(pubkey_hex);
        let seams: Vec<PeerSeam<'_>> = self
            ._peers
            .iter()
            .zip(self.peer_pubkeys.iter())
            .map(|(peer, pubkey)| PeerSeam {
                peer_did: peer.peer_did(),
                peer_endpoint: peer.endpoint_url(),
                peer_pubkey_hex: pubkey,
            })
            .collect();
        let pulled = run_openlore_pull_multi(env, &["peer", "pull"], &seams);
        assert_eq!(
            pulled.status, 0,
            "SeededGraph::add_peer_claim: peer pull must succeed;\n\
             --- stdout ---\n{}\n--- stderr ---\n{}",
            pulled.stdout, pulled.stderr
        );
        given_every_repo_lists_its_claim_authors(env);

        // Record the new contributing claim's attribution shape.
        self.seeded.push(SeededClaim {
            author_did: recipe.peer_did.to_string(),
            subject: recipe.subject.to_string(),
            object: recipe.object.to_string(),
            confidence: recipe.confidence,
        });
    }
}

/// The concrete (peer, subject, object, confidence) seeding recipe for one
/// [`AddedPeerClaim`] variant.
pub(crate) struct AddedPeerClaimRecipe {
    peer_did: &'static str,
    seed: [u8; 32],
    subject: &'static str,
    object: &'static str,
    confidence: f64,
}

/// One additional peer claim to inject mid-scenario via
/// [`SeededGraph::add_peer_claim`].
///
/// SCAFFOLD: true (slice-04) — DELIVER fills the concrete (peer, subject,
/// object, confidence) recipe per variant.
#[derive(Debug, Clone)]
pub enum AddedPeerClaim {
    /// A THIRD author's dependency-pinning claim on github:denoland/deno, so
    /// deno's weight changes on the re-run (GQE-14).
    DenoThirdAuthor,
}

impl AddedPeerClaim {
    pub fn deno_third_author() -> Self {
        Self::DenoThirdAuthor
    }

    /// The concrete seeding recipe for this variant.
    fn recipe(&self) -> AddedPeerClaimRecipe {
        match self {
            // A THIRD author (distinct DID + seed, not colliding with the
            // worked-example peers rachel[7]/tobias[9]/maria[11]) asserts
            // dependency-pinning on github:denoland/deno. After the pull, deno
            // gains a third contributing claim by a third distinct author — so
            // its adherence weight recomputes to a DIFFERENT value (GQE-14
            // query-time-compute proof).
            Self::DenoThirdAuthor => AddedPeerClaimRecipe {
                peer_did: "did:plc:priya-test",
                seed: [13u8; 32],
                subject: "github:denoland/deno",
                object: "org.openlore.philosophy.dependency-pinning",
                confidence: 0.66,
            },
        }
    }
}

/// Seed a named federated-graph fixture into the REAL DuckDB store by reusing
/// the slice-03 seam: own claims via the real `claim add` verb, peer claims via
/// the real `peer add` + `peer pull` verbs against `PeerPds` doubles built with
/// `build_verifiable_peer_records*`. NO new external fake — scoring/traversal
/// is local read-only analysis over the seeded real store.
///
/// Returns a [`SeededGraph`] that OWNS the peer-PDS doubles (keep it alive for
/// the scenario) and records the seeded authors/subjects/cids for assertions.
///
/// SCAFFOLD: true (slice-04) — DELIVER materializes each
/// [`FederatedGraphFixture`] variant's seeding recipe in step 07-* (the first
/// slice-04 step that wires the scoring crate + extended StoragePort + cli
/// flags). The seeder is the single place the slice-04 graph fixtures live, so
/// the per-scenario preconditions stay declarative (a fixture name, not 40
/// lines of subscribe/pull plumbing per test).
pub fn seed_federated_graph(env: &TestEnv, fixture: FederatedGraphFixture) -> SeededGraph {
    match fixture {
        FederatedGraphFixture::DependencyPinningThreeAuthors => {
            // US-GRAPH-001 Example 1: 4 dependency-pinning claims across 3
            // projects by 3 distinct authors — all PEER claims (the local user
            // makes no claim here). Each author is a separate subscribed peer;
            // their claims are materialized with REAL Ed25519 crypto + CID
            // recompute so the production pull pipeline verifies them.
            let dep = "org.openlore.philosophy.dependency-pinning";
            seed_peer_authored_graph(
                env,
                &[
                    SeedPeer {
                        peer_did: "did:plc:rachel-test",
                        seed: [7u8; 32],
                        triples: &[
                            ("github:rust-lang/cargo", dep, 0.91),
                            ("github:NixOS/nixpkgs", dep, 0.88),
                        ],
                    },
                    SeedPeer {
                        peer_did: "did:plc:tobias-test",
                        seed: [9u8; 32],
                        triples: &[("github:denoland/deno", dep, 0.55)],
                    },
                    SeedPeer {
                        peer_did: "did:plc:maria-test",
                        seed: [11u8; 32],
                        triples: &[("github:denoland/deno", dep, 0.40)],
                    },
                ],
            )
        }
        FederatedGraphFixture::DenoIdenticalContentTwoAuthors => {
            // US-GRAPH-001 Example 3 (KPI-GRAPH-2 zero-merge): the SAME
            // (subject, object) on github:denoland/deno asserted by TWO distinct
            // authors — the LOCAL user's OWN claim (0.40) AND a pulled PEER claim
            // from Tobias (0.55). The identical-content pair must render as TWO
            // rows (never merged), so the seeder mixes one own `claim add` with
            // one peer `peer add` + `peer pull`.
            let dep = "org.openlore.philosophy.dependency-pinning";
            let deno = "github:denoland/deno";
            seed_own_plus_peer_graph(
                env,
                &[OwnClaim {
                    subject: deno,
                    object: dep,
                    confidence: 0.40,
                }],
                &[SeedPeer {
                    peer_did: "did:plc:tobias-test",
                    seed: [9u8; 32],
                    triples: &[(deno, dep, 0.55)],
                }],
            )
        }
        FederatedGraphFixture::CargoOwnPlusOnePeer => {
            // GQE-3 (WD-87 bare-`--subject` default-off regression): the SAME
            // subject (github:rust-lang/cargo) asserted by BOTH the local user
            // (own `claim add`) AND one subscribed peer (`peer add` + `peer
            // pull`). The peer row is the load-bearing precondition: if the bare
            // `--subject` path EVER widened to peers under the explorer changes,
            // the peer's DID + cid WOULD surface. It must not — the bare path
            // stays own-claims-only (slice-01/03 contract preserved).
            let dep = "org.openlore.philosophy.dependency-pinning";
            let cargo = "github:rust-lang/cargo";
            seed_own_plus_peer_graph(
                env,
                &[OwnClaim {
                    subject: cargo,
                    object: dep,
                    confidence: 0.91,
                }],
                &[SeedPeer {
                    peer_did: "did:plc:rachel-test",
                    seed: [7u8; 32],
                    triples: &[(cargo, dep, 0.42)],
                }],
            )
        }
        FederatedGraphFixture::RachelFiveClaimsFourSubjects => {
            // US-GRAPH-002 Example 1 (GQE-6): did:plc:rachel-test authors 5
            // claims across 4 subjects (cargo x2, nixpkgs, tokio, serde) — the
            // contributor's full reasoning trail. All PEER claims (Rachel is a
            // subscribed peer; the local user makes no claim here). Materialized
            // with REAL Ed25519 crypto + CID recompute so the production pull
            // pipeline verifies them. The two cargo claims assert DISTINCT
            // philosophies so their canonical CIDs differ (the store keys on cid;
            // two identical triples would collide into one row).
            let dep = "org.openlore.philosophy.dependency-pinning";
            let repro = "org.openlore.philosophy.reproducible-builds";
            let workspace = "org.openlore.philosophy.workspace-cohesion";
            let actor = "org.openlore.philosophy.actor-model";
            let ergonomics = "org.openlore.philosophy.ergonomic-api";
            seed_peer_authored_graph(
                env,
                &[SeedPeer {
                    peer_did: "did:plc:rachel-test",
                    seed: [7u8; 32],
                    triples: &[
                        ("github:rust-lang/cargo", dep, 0.91),
                        ("github:rust-lang/cargo", repro, 0.74),
                        ("github:NixOS/nixpkgs", workspace, 0.88),
                        ("github:tokio-rs/tokio", actor, 0.62),
                        ("github:serde-rs/serde", ergonomics, 0.80),
                    ],
                }],
            )
        }
        FederatedGraphFixture::OwnClaimsOnlyThree => {
            // US-GRAPH-002 Example 2 (GQE-7 self-review): three of the LOCAL
            // user's OWN claims, no peers. Seeded via the real `claim add` verb
            // (source_table "Own" -> AuthorRelationship::You), so a
            // `--contributor <own_did>` query lists them annotated "(you)" — a
            // valid self-review, never "(subscribed peer)". Three DISTINCT
            // (subject, object) triples so their canonical CIDs differ (the
            // store keys on cid; identical triples would collide into one row).
            let dep = "org.openlore.philosophy.dependency-pinning";
            let repro = "org.openlore.philosophy.reproducible-builds";
            let memory = "org.openlore.philosophy.memory-safety";
            seed_own_plus_peer_graph(
                env,
                &[
                    OwnClaim {
                        subject: "github:rust-lang/cargo",
                        object: dep,
                        confidence: 0.91,
                    },
                    OwnClaim {
                        subject: "github:NixOS/nixpkgs",
                        object: repro,
                        confidence: 0.74,
                    },
                    OwnClaim {
                        subject: "github:rust-lang/rust",
                        object: memory,
                        confidence: 0.86,
                    },
                ],
                &[],
            )
        }
        FederatedGraphFixture::TobiasThenSoftRemoved => {
            // US-GRAPH-002 Example 4 (GQE-9): Tobias is subscribed + pulled (his
            // cached claims land in `peer_claims`), THEN soft-removed via the real
            // `peer remove` verb WITHOUT `--purge` (WD-25): his subscription row's
            // `removed_at` is set but his cache survives. A `--contributor
            // <tobias>` query must therefore list his RETAINED cached claims
            // annotated "(unsubscribed cache)" (the `removed_at IS NOT NULL` →
            // `AuthorRelationship::UnsubscribedCache` classification), NOT
            // "(subscribed peer)". The peer-authored seeder runs the real add +
            // pull; the soft-remove is appended here so the seeded shape is the
            // exact unsubscribed-cache relationship state.
            let dep = "org.openlore.philosophy.dependency-pinning";
            let repro = "org.openlore.philosophy.reproducible-builds";
            let tobias_did = "did:plc:tobias-test";
            let graph = seed_peer_authored_graph(
                env,
                &[SeedPeer {
                    peer_did: tobias_did,
                    seed: [9u8; 32],
                    triples: &[
                        ("github:denoland/deno", dep, 0.55),
                        ("github:denoland/deno", repro, 0.71),
                    ],
                }],
            );

            // Soft-remove Tobias via the real `peer remove` verb (no `--purge`):
            // sets `removed_at`, retains the cached `peer_claims` rows (WD-25).
            let removed = run_openlore(env, &["peer", "remove", tobias_did]);
            assert_eq!(
                removed.status, 0,
                "seed TobiasThenSoftRemoved: `peer remove {tobias_did}` (soft, no --purge) must \
                 succeed;\n--- stdout ---\n{}\n--- stderr ---\n{}",
                removed.stdout, removed.stderr
            );
            // Pin the soft-remove storage contract so the fixture is the genuine
            // unsubscribed-cache state, not merely "the verb exited 0": the
            // subscription row is soft-removed AND every cached claim is retained.
            assert_subscription_soft_removed_for(env, tobias_did);
            assert_peer_claims_row_count_for(env, tobias_did, graph.seeded.len());

            graph
        }
        FederatedGraphFixture::DependencyPinningWeightedWorkedExample => {
            // US-GRAPH-003 Example 1 / data-models.md worked examples (GQE-10
            // weighted; Gate 2): the canonical weighted fixture — cargo (Rachel
            // 0.91, ALSO claims nixpkgs so Rachel spans two projects → +0.50
            // cross-project triangulation), nixpkgs (Rachel 0.88, same span),
            // deno (Tobias 0.55 + Maria 0.40 → second-author +0.25 bonus). The
            // SAME peer-authored shape as DependencyPinningThreeAuthors (all PEER
            // claims, REAL Ed25519 crypto + CID recompute so the production pull
            // pipeline verifies them), recorded so the per-author breakdown rows
            // can be pinned. The pure scoring core aggregates these per-claim
            // rows into the ranked weights (Rust, NEVER SQL — I-GRAPH-2/WD-73).
            let dep = "org.openlore.philosophy.dependency-pinning";
            seed_peer_authored_graph(
                env,
                &[
                    SeedPeer {
                        peer_did: "did:plc:rachel-test",
                        seed: [7u8; 32],
                        triples: &[
                            ("github:rust-lang/cargo", dep, 0.91),
                            ("github:NixOS/nixpkgs", dep, 0.88),
                        ],
                    },
                    SeedPeer {
                        peer_did: "did:plc:tobias-test",
                        seed: [9u8; 32],
                        triples: &[("github:denoland/deno", dep, 0.55)],
                    },
                    SeedPeer {
                        peer_did: "did:plc:maria-test",
                        seed: [11u8; 32],
                        triples: &[("github:denoland/deno", dep, 0.40)],
                    },
                ],
            )
        }
        FederatedGraphFixture::DependencyPinningRachelSpansTwoProjects => {
            // US-GRAPH-004 Example 1 (GQE-20 / KPI-GRAPH-1 north star): the
            // cross-project span the traversal must surface. Rachel asserts
            // dependency-pinning on BOTH github:rust-lang/cargo (0.91) AND
            // github:NixOS/nixpkgs (0.88) — so a `--object dependency-pinning
            // --traverse` walk discovers that ONE contributor's claims
            // triangulate across two projects (the non-obvious "aha"). Tobias
            // contributes the third project (github:denoland/deno, 0.55) so the
            // tree fans philosophy -> {cargo, nixpkgs, deno} -> their authors,
            // and Rachel's two-project span stands out against Tobias's one.
            // All PEER claims (the local user makes none here), materialized
            // with REAL Ed25519 crypto + CID recompute so the production pull
            // pipeline verifies them and each edge maps to a real signed claim
            // (Gate 5). The two Rachel triples assert the SAME object on
            // DISTINCT subjects, so their canonical CIDs differ (the store keys
            // on cid; identical triples would collide into one row).
            let dep = "org.openlore.philosophy.dependency-pinning";
            seed_peer_authored_graph(
                env,
                &[
                    SeedPeer {
                        peer_did: "did:plc:rachel-test",
                        seed: [7u8; 32],
                        triples: &[
                            ("github:rust-lang/cargo", dep, 0.91),
                            ("github:NixOS/nixpkgs", dep, 0.88),
                        ],
                    },
                    SeedPeer {
                        peer_did: "did:plc:tobias-test",
                        seed: [9u8; 32],
                        triples: &[("github:denoland/deno", dep, 0.55)],
                    },
                ],
            )
        }
        FederatedGraphFixture::ActorModelSingleSparseClaim => {
            // US-GRAPH-003 Example 2 (GQE-11 sparse) + US-GRAPH-004 Example 2
            // (GQE-21 no-fabrication): ONE isolated claim — the local user's own
            // actor-model claim on github:tokio-rs/tokio at confidence 0.50, with
            // NO cross-project span and NO co-author. A single author on a single
            // project means the `--traverse` walk discovers the node but NO
            // connecting (cross-project) edges; the renderer states "no connecting
            // edges found at depth 2" and fabricates nothing (Gate 5). Seeded via
            // the real `claim add` verb (source_table "Own"), so the single edge
            // maps to a real signed local claim.
            let actor = "org.openlore.philosophy.actor-model";
            seed_own_plus_peer_graph(
                env,
                &[OwnClaim {
                    subject: "github:tokio-rs/tokio",
                    object: actor,
                    confidence: 0.50,
                }],
                &[],
            )
        }
        FederatedGraphFixture::DenseFanOutBeyondDepthTwo => {
            // US-GRAPH-004 Example 3 (GQE-22 / WD-76 bounded): a DENSE graph
            // where Rachel's claims fan out beyond depth 2 so the default
            // depth-2 bound MUST omit deeper edges. The recursive walk hops
            // within a shared subject (`eb.subject = w.subject`), so a project
            // carrying many distinct claims lets the walk reach depth 3+. Seed
            // FOUR distinct authors (Rachel + three co-claimants) asserting
            // dependency-pinning on the SAME shared project
            // (github:rust-lang/cargo): four distinct authors -> four distinct
            // CIDs on one subject, so a `--contributor did:plc:rachel-test
            // --traverse` walk anchored on Rachel's edge (depth 1) steps to the
            // co-claimants (depth 2) and again (depth 3) — the depth-2 default
            // bound cuts the depth-3 edges and reports them as omitted (WD-76).
            // The walk lists each claim once, so the depth-3 layer is real:
            // Tobias also claims github:rust-lang/rustup, reached only through
            // his cargo claim (Rachel -> cargo -> Tobias -> rustup).
            // All PEER claims (the local user makes none here), each with REAL
            // Ed25519 crypto + CID recompute so every edge maps to a real signed
            // claim (Gate 5).
            let dep = "org.openlore.philosophy.dependency-pinning";
            let cargo = "github:rust-lang/cargo";
            let rustup = "github:rust-lang/rustup";
            seed_peer_authored_graph(
                env,
                &[
                    SeedPeer {
                        peer_did: "did:plc:rachel-test",
                        seed: [7u8; 32],
                        triples: &[(cargo, dep, 0.91)],
                    },
                    SeedPeer {
                        peer_did: "did:plc:tobias-test",
                        seed: [9u8; 32],
                        triples: &[(cargo, dep, 0.80), (rustup, dep, 0.75)],
                    },
                    SeedPeer {
                        peer_did: "did:plc:maria-test",
                        seed: [11u8; 32],
                        triples: &[(cargo, dep, 0.70)],
                    },
                    SeedPeer {
                        peer_did: "did:plc:aanya-test",
                        seed: [13u8; 32],
                        triples: &[(cargo, dep, 0.60)],
                    },
                ],
            )
        }
        FederatedGraphFixture::ReproducibleBuildsMultiAuthor => {
            // US-GRAPH-003 Example 3 (GQE-12 multi-author triangulation;
            // KPI-GRAPH-1/2): github:denoland/deno carries reproducible-builds
            // claims from TWO distinct authors (Tobias 0.55 + Aanya 0.40), so the
            // pairing earns the per-ADDITIONAL-distinct-author bonus (+0.25 on the
            // second author) and the multi-author breadth line fires. A
            // single-author comparator (Rachel on github:rust-lang/cargo at 0.55 —
            // similar MAX confidence to deno) anchors the ranking so the
            // triangulation lift is OBSERVABLE: deno (2 authors, weight ≈ 1.05+)
            // ranks above cargo (1 author, weight 0.55). All PEER claims, REAL
            // Ed25519 crypto + CID recompute so the production pull pipeline
            // verifies them; both deno authors stay individually attributed in the
            // decomposition (anti-merging, WD-73). No author spans two projects for
            // THIS object, so the lift is multi-author, not cross-project.
            let repro = "org.openlore.philosophy.reproducible-builds";
            let deno = "github:denoland/deno";
            let cargo = "github:rust-lang/cargo";
            seed_peer_authored_graph(
                env,
                &[
                    SeedPeer {
                        peer_did: "did:plc:tobias-test",
                        seed: [9u8; 32],
                        triples: &[(deno, repro, 0.55)],
                    },
                    SeedPeer {
                        peer_did: "did:plc:aanya-test",
                        seed: [13u8; 32],
                        triples: &[(deno, repro, 0.40)],
                    },
                    SeedPeer {
                        peer_did: "did:plc:rachel-test",
                        seed: [7u8; 32],
                        triples: &[(cargo, repro, 0.55)],
                    },
                ],
            )
        }
        FederatedGraphFixture::ConflictingConfidencesOneProject => {
            // US-GRAPH-003 Example 4 (GQE-13 anti-merging; KPI-GRAPH-2): ONE project
            // (github:denoland/deno) on dependency-pinning carries two sharply
            // DISAGREEING confidences by two distinct authors (Rachel 0.85, Tobias
            // 0.20). BOTH must contribute per their OWN confidence — never averaged
            // into a single 0.525 value, never dropped. The decomposition keeps both
            // authors AND both confidences visible (anti-merging, WD-73 / ADR-022).
            // All PEER claims, REAL Ed25519 crypto + CID recompute so the production
            // pull pipeline verifies them.
            let dep = "org.openlore.philosophy.dependency-pinning";
            let deno = "github:denoland/deno";
            seed_peer_authored_graph(
                env,
                &[
                    SeedPeer {
                        peer_did: "did:plc:rachel-test",
                        seed: [7u8; 32],
                        triples: &[(deno, dep, 0.85)],
                    },
                    SeedPeer {
                        peer_did: "did:plc:tobias-test",
                        seed: [9u8; 32],
                        triples: &[(deno, dep, 0.20)],
                    },
                ],
            )
        }
        // The remaining variants materialize per-scenario in later slice-04
        // steps (GQE-10..27 stay RED until then).
        other => {
            let _ = env;
            todo!(
                "DELIVER (slice-04, later step): seed the {other:?} federated-graph fixture \
                 (own claims via `claim add`, peer claims via `peer add` + `peer pull`)"
            )
        }
    }
}

/// One peer's seed recipe: its DID, Ed25519 seed, and the
/// `(subject, object, confidence)` triples it authors.
pub(crate) struct SeedPeer<'a> {
    pub(crate) peer_did: &'a str,
    pub(crate) seed: [u8; 32],
    pub(crate) triples: &'a [(&'a str, &'a str, f64)],
}

/// One of the LOCAL user's own claims to seed via the real `claim add` verb
/// (signed + persisted locally, NOT published — the read path only needs the
/// local row). The author is `env.identity.author_did()` ("(you)").
pub(crate) struct OwnClaim<'a> {
    pub(crate) subject: &'a str,
    pub(crate) object: &'a str,
    pub(crate) confidence: f64,
}

/// Seed a federated graph that MIXES the local user's own claims (via the real
/// `claim add` verb) with subscribed-peer claims (via `peer add` + `peer pull`).
/// Used by the identical-content zero-merge fixture (GQE-2 /
/// `DenoIdenticalContentTwoAuthors`): the same `(subject, object)` is asserted
/// by both the local user AND a peer, and they must land as TWO attributed rows
/// (own → `You`, peer → `SubscribedPeer`) — never a merged aggregate.
///
/// Returns a [`SeededGraph`] owning the live `PeerPds` doubles AND recording the
/// canonical seeded attribution shape (own claims first, attributed to the bare
/// local DID; then peer claims attributed to their authors) so the assertion can
/// pin per-author rows.
pub(crate) fn seed_own_plus_peer_graph(
    env: &TestEnv,
    own_claims: &[OwnClaim<'_>],
    peers: &[SeedPeer<'_>],
) -> SeededGraph {
    let local_did = env.identity.author_did().to_string();

    // -- Own claims via the real `claim add` verb. `\n` confirms the sign
    // prompt; `N` declines publishing (local-only — the read path needs only
    // the persisted local row). --
    let mut seeded: Vec<SeededClaim> = Vec::new();
    for own in own_claims {
        let confidence = own.confidence.to_string();
        seed_repo_authority(env, own.subject, None);
        let added = run_openlore_with_stdin(
            env,
            &[
                "claim",
                "add",
                "--subject",
                own.subject,
                "--predicate",
                "embodiesPhilosophy",
                "--object",
                own.object,
                "--evidence",
                "https://example.test/own",
                "--confidence",
                &confidence,
            ],
            "\nN\n",
        );
        assert_eq!(
            added.status, 0,
            "seed_own_plus_peer_graph: claim add for {} must succeed;\n--- stdout ---\n{}\n--- stderr ---\n{}",
            own.subject, added.stdout, added.stderr
        );
        seeded.push(SeededClaim {
            author_did: local_did.clone(),
            subject: own.subject.to_string(),
            object: own.object.to_string(),
            confidence: own.confidence,
        });
    }

    // -- Peer claims via the real `peer add` + `peer pull` verbs, reusing the
    // peer-authored seeding path (its returned graph owns the live PeerPds
    // doubles + records the peer attribution). --
    let peer_graph = seed_peer_authored_graph(env, peers);
    seeded.extend(peer_graph.seeded);

    SeededGraph {
        _peers: peer_graph._peers,
        seeded,
        peer_pubkeys: peer_graph.peer_pubkeys,
    }
}

/// Seed a federated graph whose claims are ALL authored by subscribed peers
/// (no local-user own claim). For each peer: build verifiable wire records,
/// start a `PeerPds`, subscribe via the real `peer add` verb, then pull every
/// subscribed peer in ONE `peer pull` so the per-claim rows land in the real
/// `peer_claims` table (each attributed to its author — anti-merging held).
/// Returns a [`SeededGraph`] owning the live `PeerPds` doubles.
pub(crate) fn seed_peer_authored_graph(env: &TestEnv, peers: &[SeedPeer<'_>]) -> SeededGraph {
    let mut held_peers: Vec<PeerPds> = Vec::new();
    let mut pubkeys: Vec<String> = Vec::new();
    let mut seeded: Vec<SeededClaim> = Vec::new();

    // Build records + start each peer's PDS, recording the canonical seeded
    // attribution shape for later per-author-row assertions.
    for peer in peers {
        let (records, pubkey_hex) =
            build_verifiable_peer_records_for_triples(peer.peer_did, peer.seed, peer.triples);
        for (subject, object, confidence) in peer.triples {
            seeded.push(SeededClaim {
                author_did: peer.peer_did.to_string(),
                subject: (*subject).to_string(),
                object: (*object).to_string(),
                confidence: *confidence,
            });
        }
        let pds = PeerPds::for_peer(peer.peer_did, records);

        // Subscribe via the real `peer add` verb (resolver wired for THIS peer).
        let added = run_openlore_with_peer_resolver(
            env,
            &["peer", "add", peer.peer_did],
            peer.peer_did,
            pds.endpoint_url(),
        );
        assert_eq!(
            added.status, 0,
            "seed_federated_graph: peer add for {} must succeed;\n--- stdout ---\n{}\n--- stderr ---\n{}",
            peer.peer_did, added.stdout, added.stderr
        );

        held_peers.push(pds);
        pubkeys.push(pubkey_hex);
    }

    // Pull every subscribed peer in ONE invocation (resolver + pubkey seams
    // wired for all peers at once). The production pull pipeline verifies each
    // record + recomputes its CID, then stores it attributed to its author.
    let seams: Vec<PeerSeam<'_>> = peers
        .iter()
        .zip(held_peers.iter())
        .zip(pubkeys.iter())
        .map(|((peer, pds), pubkey)| PeerSeam {
            peer_did: peer.peer_did,
            peer_endpoint: pds.endpoint_url(),
            peer_pubkey_hex: pubkey,
        })
        .collect();
    let pulled = run_openlore_pull_multi(env, &["peer", "pull"], &seams);
    assert_eq!(
        pulled.status, 0,
        "seed_federated_graph: peer pull must succeed;\n--- stdout ---\n{}\n--- stderr ---\n{}",
        pulled.stdout, pulled.stderr
    );
    // Each repo lists its authors, and the reader re-checked (only attested
    // `github:` assertions weigh, owner-only-signing slice 3).
    given_every_repo_lists_its_claim_authors(env);

    SeededGraph {
        _peers: held_peers,
        seeded,
        peer_pubkeys: pubkeys,
    }
}

/// Build a verifiable peer record set over caller-supplied
/// `(subject, object, confidence)` triples. The flexible sibling of
/// [`build_verifiable_peer_records`] (which hardcodes Rachel's cargo triples)
/// and [`build_verifiable_peer_records_with_objects`] (which hardcodes the
/// subject). The slice-04 graph fixtures need full control of subject + object
/// + confidence per claim (cross-project spans, multi-author pairings), so this
/// materializes the same REAL Ed25519 crypto + CID-recompute the pull pipeline
/// verifies, over an arbitrary triple list.
///
/// Returns `(records, peer_pubkey_hex)` exactly like
/// [`build_verifiable_peer_records`]. Test-support is the only place this
/// construction is acceptable; the production populate path is `peer pull`.
pub fn build_verifiable_peer_records_for_triples(
    peer_did: &str,
    peer_seed: [u8; 32],
    triples: &[(&str, &str, f64)],
) -> (Vec<FakePeerRecord>, String) {
    use claim_domain::{canonicalize, compute_cid, sign, SigningKey, VerifyingKey};
    use ed25519_dalek::SigningKey as DalekSigningKey;

    let dalek_sk = DalekSigningKey::from_bytes(&peer_seed);
    let dalek_vk = dalek_sk.verifying_key();
    let signing_key = SigningKey(dalek_sk.to_bytes().to_vec());
    let pubkey_hex = hex_lower(&VerifyingKey(dalek_vk.to_bytes().to_vec()).0);

    let records = triples
        .iter()
        .map(|(subject, object, confidence)| {
            let confidence_wrapper: claim_domain::Confidence =
                serde_json::from_value(serde_json::json!(confidence))
                    .expect("confidence value is well-formed");
            let unsigned = claim_domain::UnsignedClaim {
                subject: (*subject).to_string(),
                predicate: "embodiesPhilosophy".to_string(),
                object: (*object).to_string(),
                evidence: vec![format!("https://example.test/{subject}")],
                confidence: confidence_wrapper,
                author_did: claim_domain::Did(format!("{peer_did}#org.openlore.application")),
                composed_at: "2026-05-22T09:18:44Z".to_string(),
                references: Vec::new(),
                reason: None,
            };

            let canonical = canonicalize(&unsigned).expect("canonicalize triple claim");
            let cid = compute_cid(&canonical);
            let signature = sign(&cid, &signing_key).expect("sign triple claim");
            let sig_b64 = base64url_no_pad(&signature.signature_bytes);

            let body = serde_json::json!({
                "subject": subject,
                "predicate": "embodiesPhilosophy",
                "object": object,
                "evidence": [format!("https://example.test/{subject}")],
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

/// Build a verifiable peer record set over caller-supplied
/// `(subject, object, confidence, evidence)` quadruples — the IDENTICAL-SUBTOTAL
/// TWIN sibling of [`build_verifiable_peer_records_for_triples`] (which derives
/// `evidence` from `subject`, so two records sharing `(subject, object,
/// confidence)` canonicalize IDENTICALLY → the SAME deterministic CID → a row
/// collision). The slice-14 anti-misread twin fixture (SF-5) needs TWO claims in
/// the SAME `(subject, object)` pairing with the SAME `confidence` (so the pure
/// `scoring::score` apportions IDENTICAL subtotals — same author rank, same
/// triangulation status, same base) yet DISTINCT CIDs so the store keeps both
/// rows and a DISTINCT peer can counter EXACTLY ONE of them. `evidence` is the
/// ONLY canonicalized field that perturbs the CID WITHOUT touching the subtotal
/// (the subtotal reads `confidence` × author-rank-share + triangulation, never
/// `evidence`), so threading a DISTINCT `evidence` per twin yields distinct CIDs +
/// byte-equal subtotals.
///
/// Returns `(records, peer_pubkey_hex)` exactly like
/// [`build_verifiable_peer_records_for_triples`]. Test-support is the only place
/// this construction is acceptable; the production populate path is `peer pull`.
pub fn build_verifiable_peer_records_for_quadruples(
    peer_did: &str,
    peer_seed: [u8; 32],
    quadruples: &[(&str, &str, f64, &str)],
) -> (Vec<FakePeerRecord>, String) {
    use claim_domain::{canonicalize, compute_cid, sign, SigningKey, VerifyingKey};
    use ed25519_dalek::SigningKey as DalekSigningKey;

    let dalek_sk = DalekSigningKey::from_bytes(&peer_seed);
    let dalek_vk = dalek_sk.verifying_key();
    let signing_key = SigningKey(dalek_sk.to_bytes().to_vec());
    let pubkey_hex = hex_lower(&VerifyingKey(dalek_vk.to_bytes().to_vec()).0);

    let records = quadruples
        .iter()
        .map(|(subject, object, confidence, evidence)| {
            let confidence_wrapper: claim_domain::Confidence =
                serde_json::from_value(serde_json::json!(confidence))
                    .expect("confidence value is well-formed");
            let unsigned = claim_domain::UnsignedClaim {
                subject: (*subject).to_string(),
                predicate: "embodiesPhilosophy".to_string(),
                object: (*object).to_string(),
                evidence: vec![(*evidence).to_string()],
                confidence: confidence_wrapper,
                author_did: claim_domain::Did(format!("{peer_did}#org.openlore.application")),
                composed_at: "2026-05-22T09:18:44Z".to_string(),
                references: Vec::new(),
                reason: None,
            };

            let canonical = canonicalize(&unsigned).expect("canonicalize quadruple claim");
            let cid = compute_cid(&canonical);
            let signature = sign(&cid, &signing_key).expect("sign quadruple claim");
            let sig_b64 = base64url_no_pad(&signature.signature_bytes);

            let body = serde_json::json!({
                "subject": subject,
                "predicate": "embodiesPhilosophy",
                "object": object,
                "evidence": [evidence],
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

/// Build ONE verifiable PEER COUNTER record: a signed claim authored by `peer_did`
/// that carries `references: [{ type: "counters", cid: target_cid }]` (ADR-015) +
/// an optional free-text `reason`, so that when it is `peer pull`ed through the
/// PRODUCTION federation path it lands in `peer_claims` + `peer_claim_references`
/// (referenced_cid == target_cid) and the ADR-046 2-step counter-thread read
/// (`query_counter_claims`) finds it as an attributed peer counter. This is the
/// sibling of [`build_verifiable_peer_records_for_triples`] (which hardcodes
/// `references: Vec::new()` + `reason: None`) — the slice-11 anti-merging /
/// empty-reason fixtures need a counter-shaped peer record, not a plain triple.
///
/// The `references` + `reason` are carried in BOTH the canonicalized
/// [`UnsignedClaim`] (so `compute_cid` is over the true counter shape) AND the
/// wire JSON body (so the pull pipeline's `parse_references` + `reason` decode
/// reconstruct the SAME unsigned claim and the recomputed CID byte-matches the
/// published rkey, WD-24). `reason == None` emits NO `reason` field (the ADR-015
/// wire-optional empty-reason edge — the empty-reason fixture, CT-6).
///
/// Returns `(record, peer_pubkey_hex)` so the caller wires the verify seam.
/// Test-support is the only place this construction is acceptable; the production
/// populate path is `peer pull`.
pub fn build_verifiable_peer_counter_record(
    peer_did: &str,
    peer_seed: [u8; 32],
    target_cid: &str,
    reason: Option<&str>,
) -> (FakePeerRecord, String) {
    use claim_domain::{canonicalize, compute_cid, sign, SigningKey, VerifyingKey};
    use ed25519_dalek::SigningKey as DalekSigningKey;

    let dalek_sk = DalekSigningKey::from_bytes(&peer_seed);
    let dalek_vk = dalek_sk.verifying_key();
    let signing_key = SigningKey(dalek_sk.to_bytes().to_vec());
    let pubkey_hex = hex_lower(&VerifyingKey(dalek_vk.to_bytes().to_vec()).0);

    // A counter is a claim whose `references[]` carries a `Counters` entry whose
    // `cid` is the target. Subject/predicate/object identify the counter's own
    // assertion; what makes it a COUNTER is the `counters` reference (ADR-015).
    let confidence_wrapper: claim_domain::Confidence =
        serde_json::from_value(serde_json::json!(0.40)).expect("confidence value is well-formed");
    let unsigned = claim_domain::UnsignedClaim {
        subject: "github:rust-lang/cargo".to_string(),
        predicate: "embodiesPhilosophy".to_string(),
        object: "org.openlore.philosophy.dependency-pinning".to_string(),
        evidence: vec!["https://example.test/counter".to_string()],
        confidence: confidence_wrapper,
        author_did: claim_domain::Did(format!("{peer_did}#org.openlore.application")),
        composed_at: "2026-05-22T09:18:44Z".to_string(),
        references: vec![claim_domain::ClaimReference {
            ref_type: claim_domain::ReferenceType::Counters,
            cid: claim_domain::Cid(target_cid.to_string()),
        }],
        reason: reason.map(|r| r.to_string()),
    };

    let canonical = canonicalize(&unsigned).expect("canonicalize peer counter claim");
    let cid = compute_cid(&canonical);
    let signature = sign(&cid, &signing_key).expect("sign peer counter claim");
    let sig_b64 = base64url_no_pad(&signature.signature_bytes);

    // The wire JSON body MUST mirror the unsigned claim so the pull pipeline's
    // decode (`parse_references` + `reason`) reconstructs the SAME unsigned claim
    // and the recomputed CID byte-matches the published rkey. `reason == None`
    // omits the field entirely (the wire-optional empty-reason edge).
    let mut body = serde_json::json!({
        "subject": "github:rust-lang/cargo",
        "predicate": "embodiesPhilosophy",
        "object": "org.openlore.philosophy.dependency-pinning",
        "evidence": ["https://example.test/counter"],
        "confidence": 0.40,
        "author": format!("{peer_did}#org.openlore.application"),
        "composedAt": "2026-05-22T09:18:44Z",
        "references": [{ "type": "counters", "cid": target_cid }],
        "signature": {
            "kid": format!("{peer_did}#org.openlore.application"),
            "alg": "EdDSA",
            "sig": sig_b64,
        }
    });
    if let Some(reason) = reason {
        body["reason"] = serde_json::json!(reason);
    }

    (FakePeerRecord::claim(cid.0, body), pubkey_hex)
}

/// Run `openlore <args>` with the network disabled (no PDS/peer endpoint
/// reachable), so a read-only LOCAL explorer command must still succeed.
/// Proves the local-first guardrail (I-GRAPH-7 / WD-79 / WD-92; extends
/// slice-01 KPI-5 / I-9): scoring/traversal/dimension reads touch only the
/// local store and open no socket.
///
/// Network-disable seam: mirror [`run_openlore`] (clean env + the slice-01
/// stub seams `OPENLORE_HOME` / `OPENLORE_DID` / `OPENLORE_KEY_SEED_HEX`) but
/// deliberately do NOT export `OPENLORE_PDS_ENDPOINT` nor any per-peer
/// `OPENLORE_PEER_PDS_ENDPOINT_<did>` resolver var. With `OPENLORE_PDS_ENDPOINT`
/// absent the composition root binds the no-network PdsPort adapter (see
/// `wiring::Wiring::production`), and with no peer resolver endpoint there is no
/// reachable peer either — there is genuinely NO network endpoint to dial.
/// A read-only LOCAL explorer (`--object`/`--contributor`/`--traverse`/
/// `--weighted`) reads only the seeded DuckDB and so still succeeds; any verb
/// that DID need the network would fail to reach it, proving the read path
/// opened no socket. Pair with [`assert_no_pds_call_was_made`] for the
/// no-outbound-call half of the universe.
///
/// `env_clear()` plus the explicit allow-list is what makes the disable real:
/// the parent's `OPENLORE_PDS_ENDPOINT` (if any) is dropped, so the subprocess
/// cannot inherit a live endpoint behind the test's back.
pub fn run_openlore_network_disabled(env: &TestEnv, args: &[&str]) -> CliOutcome {
    let bin = assert_cmd::cargo::cargo_bin("openlore");
    let output = Command::new(&bin)
        .args(args)
        .env_clear()
        .env("OPENLORE_HOME", &env.home)
        .env("OPENLORE_DID", env.identity.author_did())
        .env("OPENLORE_KEY_SEED_HEX", &env.identity.seed_hex)
        // Network disabled: OPENLORE_PDS_ENDPOINT and every per-peer resolver
        // endpoint are intentionally OMITTED. No reachable PDS / peer.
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

/// Universe-bound (Gate 4 `weight_and_bucket_never_persisted`): assert that
/// after a weighted query NO `adherence_weight` and NO `weight_bucket` label
/// appears in any DuckDB table, any on-disk `<cid>.json` artifact, or any
/// record. Scans every table + every artifact for the forbidden substrings
/// (`adherence_weight`, and the bucket labels `STRONG` / `MODERATE` / `SPARSE`
/// in a persisted position), extending the slice-01/03 confidence-bucket
/// no-persist scan. Port-exposed names:
/// `storage.duckdb.no_weight_or_bucket_column`,
/// `storage.local_claim_store.no_weight_or_bucket_string`.
///
/// SCAFFOLD: true (slice-04) — DELIVER materializes the table + artifact scan
/// (raw `duckdb::Connection` is acceptable in test-support; production never
/// has a persist path for these by design, WD-89).
pub fn assert_weight_not_persisted(env: &TestEnv) {
    // The forbidden weight/bucket vocabulary (WD-72/WD-89): the aggregate
    // weight column name and the slice-04 weight-bucket labels. These are a
    // DISPLAY-ONLY aggregate recomputed at query time — none may appear in any
    // persisted position (a table name, a column name, a stored cell, or an
    // on-disk artifact). Matched case-INSENSITIVELY so a `STRONG`/`Strong`/
    // `strong` leak in any casing is still caught.
    const FORBIDDEN: &[&str] = &[
        "adherence_weight",
        "weight_bucket",
        "strong",
        "moderate",
        "sparse",
    ];

    // -- 1. DuckDB scan: enumerate EVERY table dynamically (robust to schema
    // drift), then scan each table's COLUMN NAMES and every ROW's serialized
    // cell text for a forbidden token. Test-support is the only place a raw
    // `duckdb::Connection` + raw SQL is acceptable (production reads go through
    // StoragePort). --
    let db_path = env.duckdb_path();
    assert!(
        db_path.exists(),
        "storage.duckdb.no_weight_or_bucket_column: expected DuckDB to exist at {} after a \
         weighted query; file missing",
        db_path.display()
    );
    let conn = duckdb::Connection::open(&db_path).unwrap_or_else(|err| {
        panic!(
            "open DuckDB at {} for the weight-not-persisted scan: {err}",
            db_path.display()
        )
    });

    let tables: Vec<String> = {
        let mut stmt = conn
            .prepare("SELECT table_name FROM information_schema.tables WHERE table_schema = 'main'")
            .expect("prepare information_schema.tables query");
        let rows = stmt
            .query_map([], |r| r.get::<_, String>(0))
            .expect("query main-schema table names");
        rows.map(|r| r.expect("read table name")).collect()
    };
    assert!(
        !tables.is_empty(),
        "storage.duckdb.no_weight_or_bucket_column: the main schema reported ZERO tables — the \
         scan would be vacuous (expected at least the claims/peer_claims index tables)"
    );

    for table in &tables {
        // A table itself must never be NAMED for a weight/bucket.
        assert_forbidden_token_absent(
            table,
            FORBIDDEN,
            &format!(
                "storage.duckdb.no_weight_or_bucket_column: a DuckDB table is named {table:?}"
            ),
        );

        // Cast EVERY column of EVERY row to text and concatenate, so the scan
        // covers both column NAMES (information_schema) and stored cell VALUES
        // without hard-coding any column list.
        let columns: Vec<String> = {
            let mut stmt = conn
                .prepare(
                    "SELECT column_name FROM information_schema.columns \
                     WHERE table_schema = 'main' AND table_name = ?",
                )
                .expect("prepare information_schema.columns query");
            let rows = stmt
                .query_map(duckdb::params![table], |r| r.get::<_, String>(0))
                .expect("query column names");
            rows.map(|r| r.expect("read column name")).collect()
        };
        for column in &columns {
            assert_forbidden_token_absent(
                column,
                FORBIDDEN,
                &format!(
                    "storage.duckdb.no_weight_or_bucket_column: table {table:?} has a column \
                     named {column:?}"
                ),
            );
        }

        // Concatenate every column cast to VARCHAR for each row; scan the text.
        let cast_list = columns
            .iter()
            .map(|c| format!("COALESCE(CAST(\"{c}\" AS VARCHAR), '')"))
            .collect::<Vec<_>>()
            .join(" || ' ' || ");
        if cast_list.is_empty() {
            continue;
        }
        let sql = format!("SELECT {cast_list} FROM \"{table}\"");
        let mut stmt = conn
            .prepare(&sql)
            .unwrap_or_else(|err| panic!("prepare row scan for table {table}: {err}"));
        let cells = stmt
            .query_map([], |r| r.get::<_, String>(0))
            .unwrap_or_else(|err| panic!("scan rows for table {table}: {err}"));
        for cell in cells {
            let text = cell.unwrap_or_else(|err| panic!("read row text for table {table}: {err}"));
            assert_forbidden_token_absent(
                &text,
                FORBIDDEN,
                &format!(
                    "storage.duckdb.no_weight_or_bucket_column: a stored row in table {table:?} \
                     contains a persisted weight/bucket token"
                ),
            );
        }
    }

    // -- 2. On-disk artifact scan: every `<cid>.json` under the own-claims dir
    // AND every peer-claims partition. The on-disk artifacts are the
    // authoritative claim store; none may carry a persisted weight/bucket. --
    for artifact in collect_claim_artifacts(env) {
        let contents = std::fs::read_to_string(&artifact).unwrap_or_else(|err| {
            panic!(
                "read claim artifact {} for weight scan: {err}",
                artifact.display()
            )
        });
        assert_forbidden_token_absent(
            &contents,
            FORBIDDEN,
            &format!(
                "storage.local_claim_store.no_weight_or_bucket_string: on-disk artifact {} \
                 contains a persisted weight/bucket token",
                artifact.display()
            ),
        );
    }
}

/// Assert NONE of the case-insensitive `forbidden` tokens appears in `haystack`.
/// `context` names the port-exposed slot being scanned for a precise failure.
pub(crate) fn assert_forbidden_token_absent(haystack: &str, forbidden: &[&str], context: &str) {
    let lowered = haystack.to_ascii_lowercase();
    for token in forbidden {
        assert!(
            !lowered.contains(&token.to_ascii_lowercase()),
            "{context}: found forbidden weight/bucket token {token:?} (Gate 4 \
             weight_and_bucket_never_persisted — weights are display-only, recomputed at query \
             time; WD-72/WD-89);\n--- scanned text ---\n{haystack}"
        );
    }
}

/// Recursively collect every `*.json` claim artifact under the local
/// share dir (`{home}/.local/share/openlore`), covering the own-claims dir
/// (`claims/`) AND every peer-claims partition (`peer_claims/<encoded_did>/`).
/// Used by [`assert_weight_not_persisted`] for the on-disk half of the scan.
pub(crate) fn collect_claim_artifacts(env: &TestEnv) -> Vec<PathBuf> {
    let share_root = env.home.join(".local").join("share").join("openlore");
    let mut out = Vec::new();
    collect_json_files(&share_root, &mut out);
    out
}

/// Depth-first walk of `dir`, appending every `*.json` file path to `acc`.
/// Absent directories are treated as empty (the strongest "no artifact" form).
pub(crate) fn collect_json_files(dir: &std::path::Path, acc: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.filter_map(|e| e.ok()) {
        let path = entry.path();
        if path.is_dir() {
            collect_json_files(&path, acc);
        } else if path.extension().is_some_and(|ext| ext == "json") {
            acc.push(path);
        }
    }
}

/// Universe-bound (Gate 1 `scoring_aggregate_preserves_attribution`): assert
/// the `--weighted --explain <subject>` breakdown for `subject` decomposes the
/// aggregate into EXACTLY the expected per-author per-cid contributions —
/// every contributing claim enumerated with its author DID + cid, no claim
/// merged into a faceless aggregate. `expected` pairs each contributing
/// (author_did, claim_cid) the breakdown MUST name. Port-exposed names:
/// `cli.graph_query.explain.contributions[subject]` (author+cid tuples).
///
/// SCAFFOLD: true (slice-04) — the anti-merging-in-aggregates behavioral gate
/// (extends slice-03 `assert_no_merged_rows_in_federated_output` to the
/// weighted aggregate surface).
pub fn assert_weight_decomposes_to_per_author(
    outcome: &CliOutcome,
    subject: &str,
    expected: &[(&str, &str)],
) {
    // SCAFFOLD: true (slice-04)
    let _ = (outcome, subject, expected);
    todo!(
        "DELIVER (slice-04): parse the --explain breakdown for `subject` into its (author_did, cid) \
         contribution tuples and assert it names EXACTLY the expected contributing claims — every \
         claim attributed, none merged into a faceless aggregate (Gate 1 \
         scoring_aggregate_preserves_attribution; WD-73/I-GRAPH-2)"
    )
}

/// Universe-bound (Gate 3 `sparse_renders_sparse`): assert the weighted output
/// renders `subject` with the `[SPARSE]` bucket AND the "based on N claims by M
/// authors" honesty line AND the lead-not-conclusion advice, and that NO
/// confidence was manufactured from the thin evidence. Port-exposed names:
/// `cli.graph_query.bucket[subject]`,
/// `cli.graph_query.sparse_honesty_line_present`.
///
/// SCAFFOLD: true (slice-04) — the load-bearing sparse-honesty gate (KPI-GRAPH-4).
pub fn assert_sparse_rendered_as_sparse(
    outcome: &CliOutcome,
    subject: &str,
    claim_count: usize,
    author_count: usize,
) {
    // SCAFFOLD: true (slice-04)
    let _ = (outcome, subject, claim_count, author_count);
    todo!(
        "DELIVER (slice-04): assert `subject` renders [SPARSE] with the verbatim 'based on \
         {{claim_count}} claim(s) by {{author_count}} author(s)' honesty line + lead-not-conclusion \
         advice, and NO confidence is manufactured from the thin evidence (Gate 3 \
         sparse_renders_sparse; WD-74/WD-90; KPI-GRAPH-4)"
    )
}

/// Universe-bound (Gate 2 `weight_equals_formula`): assert the
/// `--weighted --explain <subject>` running sum reproduces the displayed
/// adherence weight by hand — the breakdown's per-claim subtotals sum (within
/// f64 EPS) to the weight shown for `subject` in the ranked view. Port-exposed
/// names: `cli.graph_query.explain.running_sum[subject]`,
/// `cli.graph_query.weighted.displayed_weight[subject]`.
///
/// SCAFFOLD: true (slice-04) — the scoring-transparency reproduce-by-hand gate
/// (KPI-GRAPH-3); the layer-3 rendering counterpart of `scoring_core.rs` SC-1.
pub fn assert_explain_sums_to_weight(outcome: &CliOutcome, subject: &str) {
    // SCAFFOLD: true (slice-04)
    let _ = (outcome, subject);
    todo!(
        "DELIVER (slice-04): parse the --explain per-claim subtotals + the displayed weight for \
         `subject` from stdout and assert the running sum equals the displayed weight within f64 \
         EPS — the weight is reproducible by hand (Gate 2 weight_equals_formula; KPI-GRAPH-3)"
    )
}

/// Universe-bound (Gate 5 `traversal_invents_no_edges`): assert EVERY edge in a
/// `--traverse` output maps to a backing signed claim — for each displayed edge
/// cid, a `graph query --subject <project>` lookup resolves it to an existing
/// claim, and every edge carries the author DID of its backing claim. No
/// displayed edge lacks a backing signed claim (no fabrication/interpolation).
/// Port-exposed names: `cli.graph_query.traverse.edge_cids`,
/// `cli.graph_query.traverse.edge_cid_resolvable[cid]`.
///
/// SCAFFOLD: true (slice-04) — the auditability gate (WD-76/WD-91); the
/// traversal counterpart of the federated anti-merging assertion.
pub fn assert_every_edge_has_backing_claim(env: &TestEnv, traversal: &CliOutcome) {
    // Parse the `--object --traverse` tree into its edges. The renderer groups
    // edges under a `  project: <subject>` header; under each header every edge
    // is a `    author_did: <did>` line immediately followed by a
    // `    claim_cid:  <cid>` line (render.rs `render_one_traversal_edge`). We
    // recover (project_subject, author_did, claim_cid) for each edge so the
    // resolution probe knows which `--subject` lookup to run.
    let edges = parse_traversal_edges(&traversal.stdout);

    // Gate 5 is vacuously true over zero edges — but the rachel-spans-two-projects
    // fixture genuinely seeds cross-project edges, so an empty parse means the
    // tree did not render (or the format drifted), NOT "no edges to verify".
    assert!(
        !edges.is_empty(),
        "cli.graph_query.traverse.edge_cids: expected the traversal to render at least one edge \
         (the rachel-spans-two-projects fixture seeds cross-project edges); parsed none — the \
         backing-claim check would be vacuous;\n--- traversal stdout ---\n{}",
        traversal.stdout
    );

    // Resolve each project subject AT MOST ONCE. The fixture's claims are all
    // subscribed-PEER claims, so the bare own-only `--subject` honestly returns
    // empty (GQE-3 default-off) — the resolution probe must widen to the same
    // federated scope the traverse walk read under (WD-87), matching the GQE-23
    // depth-3 Gate-5 probe. The cache keeps the helper O(distinct projects)
    // subprocess calls instead of O(edges).
    let mut resolved: std::collections::HashMap<String, CliOutcome> =
        std::collections::HashMap::new();

    for edge in &edges {
        let lookup = resolved
            .entry(edge.project_subject.clone())
            .or_insert_with(|| {
                run_openlore(
                    env,
                    &[
                        "graph",
                        "query",
                        "--subject",
                        &edge.project_subject,
                        "--federated",
                    ],
                )
            });
        assert_eq!(
            lookup.status,
            0,
            "cli.graph_query.traverse.edge_cid_resolvable[{cid}]: the Gate-5 resolution probe \
             `graph query --subject {subject} --federated` must exit 0;\n--- stdout ---\n{}\n\
             --- stderr ---\n{}",
            lookup.stdout,
            lookup.stderr,
            cid = edge.claim_cid,
            subject = edge.project_subject,
        );

        // Gate 5 (traversal invents no edges): the rendered edge cid resolves to
        // a real signed claim — its `claim_cid` appears as an existing row in the
        // independent `--subject` lookup. A fabricated/interpolated edge would
        // carry a cid no claim row backs, and this `contains` would fail.
        assert!(
            lookup.stdout.contains(edge.claim_cid.as_str()),
            "cli.graph_query.traverse.edge_cid_resolvable[{cid}]: the traversal edge cid must \
             resolve to a real signed claim via `graph query --subject {subject} --federated` — \
             every displayed edge traces to a signed claim, none is fabricated (Gate 5 \
             traversal_invents_no_edges; WD-76/WD-91);\n--- subject-lookup stdout ---\n{}\n\
             --- traversal stdout ---\n{}",
            lookup.stdout,
            traversal.stdout,
            cid = edge.claim_cid,
            subject = edge.project_subject,
        );

        // Anti-merging (I-GRAPH-2 / WD-73): the edge carries the author DID of its
        // backing claim, and that same author is attributed in the resolved
        // subject lookup — the edge maps to THIS author's signed claim, never an
        // authorless aggregate.
        assert!(
            lookup.stdout.contains(edge.author_did.as_str()),
            "cli.graph_query.traverse.edge_cids: the traversal edge for cid {cid} carries author \
             DID {did}, which must also be attributed in the backing `--subject {subject} \
             --federated` lookup — the edge maps to that author's signed claim (anti-merging \
             I-GRAPH-2/WD-73);\n--- subject-lookup stdout ---\n{}\n--- traversal stdout ---\n{}",
            lookup.stdout,
            traversal.stdout,
            cid = edge.claim_cid,
            did = edge.author_did,
            subject = edge.project_subject,
        );
    }
}

/// One traversal edge recovered from a `--object --traverse` tree: the project
/// subject it groups under, the author DID of its backing claim, and the
/// backing signed-claim cid. The triple
/// [`assert_every_edge_has_backing_claim`] resolves against the store.
#[derive(Debug, Clone)]
pub(crate) struct TraversalEdge {
    project_subject: String,
    author_did: String,
    claim_cid: String,
}

/// Parse the edges out of a `graph query --object <philosophy> --traverse`
/// rendering (render.rs `render_traversal_from_seed`). The tree groups edges
/// under `  project: <subject>` headers; under each, every edge is an
/// `    author_did: <did>` line immediately followed by a `    claim_cid: <cid>`
/// line. Returns one [`TraversalEdge`] per rendered edge, in render order.
pub(crate) fn parse_traversal_edges(stdout: &str) -> Vec<TraversalEdge> {
    let mut edges = Vec::new();
    let mut current_project: Option<String> = None;
    let mut pending_author: Option<String> = None;

    for line in stdout.lines() {
        let trimmed = line.trim_start();
        if let Some(subject) = trimmed.strip_prefix("project:") {
            current_project = Some(subject.trim().to_string());
            pending_author = None;
        } else if let Some(did) = trimmed.strip_prefix("author_did:") {
            pending_author = Some(did.trim().to_string());
        } else if let Some(cid) = trimmed.strip_prefix("claim_cid:") {
            if let (Some(project_subject), Some(author_did)) =
                (current_project.clone(), pending_author.take())
            {
                edges.push(TraversalEdge {
                    project_subject,
                    author_did,
                    claim_cid: cid.trim().to_string(),
                });
            }
        }
    }
    edges
}
