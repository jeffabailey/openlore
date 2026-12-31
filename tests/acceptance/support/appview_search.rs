use super::*;

// =============================================================================
// Slice-05 (appview-search) support extensions — SCAFFOLD: true
// =============================================================================
//
// SCAFFOLD: true (slice-05)
//
// Slice-05 introduces the FIRST network service + the FIRST cross-process
// boundary + the FIRST adversarial-input external boundary. Unlike slice-04 (no
// new fake), it needs hermetic doubles for the two new external surfaces (per
// the Architecture of Reference: driven-external -> fake):
//   - `FakeIngestSource`: a bounded fixture network ingest source hosting a
//     `listRecords`-style enumeration, carrying the adversarial set (unsigned /
//     tampered-signature / cid-mismatch) + valid signed records (DD-AV-2/DD-AV-11).
//   - a fixture PLC DID-document resolver carrying a REAL `z6Mk...` (a known test
//     keypair) so the ADR-026 decode runs the REAL decode path (the AV-4 gold).
// The B1 CLI<->indexer boundary is exercised against a REAL `openlore-indexer
// serve` over LOCALHOST bound to an EPHEMERAL `:0` port (read back; parallel-safe,
// DEVOPS open-q 8) — the production composition root (Pillar 3). The funnel
// (AV-19/AV-22) reuses the slice-03 `PeerPds` + `peer add`/`peer pull` verbatim.
//
// Per DD-AV-10 (symmetric with slice-04 DD-GRAPH-10): the load-bearing assertion
// helpers carry a `todo!()` body with a precise contract docstring; the
// SIGNATURES are correct NOW so every slice-05 test file compiles and reaches its
// own `todo!()` (RED, not BROKEN) AFTER DELIVER's bootstrap step lands the
// production crates + the `fixtures_ingest.rs` recipes + the harness bodies
// (DD-AV-13). The universe entries each helper names MUST be port-exposed (CLI
// stdout substrings, indexed-row author_did sets, ingest counters, exit codes,
// the openlore.duckdb byte-unchanged guard) — NEVER internal store/compose struct
// fields (Mandate 8).

/// A named network-index fixture: the precondition corpus a slice-05 scenario
/// seeds into the REAL `index.duckdb` (via the ingest harness) before exercising
/// `openlore search` / `openlore-indexer`. Each variant maps to a worked example
/// in user-stories.md / data-models.md.
///
/// SCAFFOLD: true (slice-05) — DELIVER fills each variant's concrete seeding
/// recipe (which `RawRecordSpec`s the `FakeIngestSource` hosts, which authors are
/// followed vs unfollowed, which PLC `z6Mk` keys resolve) in `fixtures_ingest.rs`.
#[derive(Debug, Clone)]
pub enum NetworkIndexFixture {
    /// US-AV-002 Example 1: 12 verified reproducible-builds claims across 7
    /// subjects by 9 authors, incl. Priya (did:plc:priya-test, UNFOLLOWED, bazel
    /// 0.82) + Rachel (did:plc:rachel-test, SUBSCRIBED peer, nixpkgs 0.88).
    ReproducibleBuildsNineAuthorsUnfollowed,
    /// US-AV-002 Example 2 / AVC-5: github:denoland/deno + dependency-pinning by
    /// two UNFOLLOWED authors (Priya 0.70, Sven 0.65) — the identical-content
    /// zero-merge fixture.
    DenoDependencyPinningTwoUnfollowedAuthors,
    /// US-AV-001 walking-skeleton beat-1: ONE valid signed Priya claim (bazel,
    /// reproducible-builds, 0.82) + a resolvable real-z6Mk DID-doc.
    SingleVerifiedPriyaClaim,
    /// US-AV-001 / AV-3 release gate: the adversarial set (unsigned +
    /// tampered-signature + cid-mismatch) PLUS one valid signed record, on the
    /// same author surface — the verified-before-index reject fixture.
    AdversarialSetPlusOneValid,
    /// US-AV-003 Example 1: did:plc:priya-test authors 8 verified claims across 6
    /// subjects (bazel x2, buck2, nixpkgs, pants, please, ninja); Maria unfollowed.
    PriyaEightClaimsSixSubjects,
    /// US-AV-003 Example 2: github:bazelbuild/bazel with verified claims from 5
    /// DISTINCT network authors (the subject-survey anti-merging fixture).
    BazelFiveDistinctAuthors,
    /// US-AV-003 Example 4 / US-AV-005 Ex2: a corpus including Rachel
    /// (did:plc:rachel-test) whom the user ALREADY follows (subscribed-peer label).
    IncludesAlreadyFollowedRachel,
    /// US-AV-005 Example 1 funnel: Priya's verified network claim (unfollowed) +
    /// a slice-03 `PeerPds` hosting her claims for the post-`peer add` pull.
    PriyaDiscoverableAndPullable,
    /// US-AV-002 / OD-AV-7: a claim C + a later indexed claim K that references C
    /// with ref_type=counters (the counter-shown-not-applied fixture).
    CounteredClaimPlusCounter,
    /// US-AV-004 Example 1: Priya's verified bazel/reproducible-builds claim with
    /// a known cid (bafy...k2) for the `--show` inspect fixture.
    PriyaShowableVerifiedRecord,
}

/// A handle to a REAL `openlore-indexer serve` running on a localhost EPHEMERAL
/// port (bound `:0`, read back). Owns the child process (and its tokio runtime
/// inside the spawned binary); the CLI's `[appview] indexer_url` is pointed at
/// `indexer_url()`. Mirrors the slice-01 `FakePds` / slice-03 `PeerPds`
/// runtime-ownership pattern (the server is released on drop).
///
/// SCAFFOLD: true (slice-05) — DELIVER spawns `openlore-indexer serve` over the
/// seeded `index.duckdb` on an ephemeral port (DEVOPS open-q 8 parallel-safety),
/// reads back the bound port, and exposes `indexer_url()` for the CLI to query.
pub struct IndexerHandle {
    /// The `http://127.0.0.1:<ephemeral-port>` URL the CLI's `indexer_url` points
    /// at — read back from the spawned `serve` process's
    /// `indexer.serve.listening` event.
    url: String,
    /// The live `openlore-indexer serve` child process. Killed on drop (RAII
    /// per-scenario isolation), mirroring the `FakePds` / `PeerPds` pattern.
    child: std::process::Child,
    /// The ingest source kept alive for the serve process's startup gauntlet (the
    /// `ingest_source.probe()` requires a reachable source URL). The corpus is
    /// already ingested; serve only reads the index, but the wire→probe→use gate
    /// (ADR-009) probes every wired adapter. Held so the source's port stays bound
    /// for the serve process's lifetime; dropped (releasing the port) with the
    /// handle.
    _source: FakeIngestServer,
}

impl IndexerHandle {
    /// The `http://127.0.0.1:<ephemeral-port>` URL the CLI's `[appview]
    /// indexer_url` is pointed at.
    pub fn indexer_url(&self) -> String {
        self.url.clone()
    }
}

impl Drop for IndexerHandle {
    fn drop(&mut self) {
        // Kill the serve process so the bound port is released — RAII per-scenario
        // isolation (the ephemeral `:0` port keeps parallel scenarios disjoint).
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Map a [`NetworkIndexFixture`] to the corpus of `RawRecordSpec`s the
/// `FakeIngestServer` hosts. AV-8 (the walking skeleton) wires the headline
/// `ReproducibleBuildsNineAuthorsUnfollowed` corpus; other variants register the
/// same shape in later steps.
pub(crate) fn fixture_corpus(
    fixture: &NetworkIndexFixture,
) -> Vec<openlore_test_support::RawRecordSpec> {
    use openlore_test_support::*;
    match fixture {
        NetworkIndexFixture::ReproducibleBuildsNineAuthorsUnfollowed => {
            corpus_reproducible_builds_nine_authors()
        }
        NetworkIndexFixture::DenoDependencyPinningTwoUnfollowedAuthors => {
            corpus_deno_dependency_pinning_two_authors()
        }
        NetworkIndexFixture::SingleVerifiedPriyaClaim => vec![fixture_ingest_valid_signed()],
        NetworkIndexFixture::AdversarialSetPlusOneValid => {
            fixture_ingest_adversarial_set_plus_one_valid()
        }
        NetworkIndexFixture::PriyaEightClaimsSixSubjects => {
            corpus_priya_eight_claims_six_subjects()
        }
        NetworkIndexFixture::BazelFiveDistinctAuthors => corpus_bazel_five_distinct_authors(),
        NetworkIndexFixture::IncludesAlreadyFollowedRachel => {
            corpus_includes_already_followed_rachel()
        }
        NetworkIndexFixture::CounteredClaimPlusCounter => corpus_countered_claim_plus_counter(),
        other => panic!(
            "seed_network_index: corpus for fixture {other:?} not yet materialized (04-01 \
             wires only the AV-8 headline corpus; later steps add the rest)"
        ),
    }
}

/// US-AV-003 Example 4 / US-AV-005 Ex2 corpus: did:plc:rachel-test authors
/// several verified network claims across subjects. Used by AV-18 — Maria
/// ALREADY follows Rachel (a slice-03 `peer add`), so a `--contributor
/// github:rachel` search labels every one of Rachel's network rows
/// "(subscribed peer)" (resolved CLI-side against Maria's peer_subscriptions —
/// the index is per-user-neutral) and shows NO redundant follow affordance.
///
/// Built inline from the public `RawRecordSpec::valid` builder against
/// `RACHEL_DID` (the contributor query matches the indexed
/// `did:plc:rachel-test#org.openlore.application` author_did exactly), so the
/// trail is a substantive multi-claim survey (the subscribed-peer label + the
/// affordance-suppression must hold on EVERY row).
pub(crate) fn corpus_includes_already_followed_rachel() -> Vec<openlore_test_support::RawRecordSpec>
{
    use openlore_test_support::{RawRecordSpec, RACHEL_DID};
    let entries = [
        (
            "github:NixOS/nixpkgs",
            "org.openlore.philosophy.reproducible-builds",
            0.88,
        ),
        (
            "github:NixOS/nixpkgs",
            "org.openlore.philosophy.dependency-pinning",
            0.81,
        ),
        (
            "github:rust-lang/cargo",
            "org.openlore.philosophy.dependency-pinning",
            0.91,
        ),
        (
            "github:guix/guix",
            "org.openlore.philosophy.reproducible-builds",
            0.76,
        ),
    ];
    entries
        .iter()
        .map(|(subject, object, conf)| RawRecordSpec::valid(RACHEL_DID, subject, object, *conf))
        .collect()
}

/// US-AV-002 / OD-AV-7 corpus (AV-25): claim C (Priya, bazel, reproducible-builds,
/// 0.82) PLUS a LATER indexed claim K (Sven) that REFERENCES C with
/// `ref_type=counters`. Both are VERIFIED (`RawRecordSpec::valid` runs the real
/// crypto). K asserts the SAME object as C so a `--object reproducible-builds`
/// search returns BOTH rows — the render reconstructs the
/// `countered-by <K.cid> (by <K.author_did>)` annotation from K's `references`
/// (pointing at C) + K's own `author_did`, and C is STILL present (shown, NEVER
/// applied — OD-AV-7 / I-AV-9; mirrors slice-04 WD-85).
///
/// K's reference target is C's PUBLISHED CID, computed by running C's spec through
/// the SAME real crypto (`into_raw_record().published_cid`) the ingest gate
/// recomputes — so the `indexed_claim_references.referenced_cid` K carries matches
/// the `indexed_claims.cid` C is indexed under (the same-store JOIN key).
pub(crate) fn corpus_countered_claim_plus_counter() -> Vec<openlore_test_support::RawRecordSpec> {
    use openlore_test_support::{RawRecordSpec, PRIYA_DID, SVEN_DID};
    let object = "org.openlore.philosophy.reproducible-builds";

    // Claim C — the countered claim (Priya, bazel). Verified; appears as a result.
    let c = RawRecordSpec::valid(PRIYA_DID, "github:bazelbuild/bazel", object, 0.82);

    // C's PUBLISHED CID (the same-store JOIN key K references) — computed by
    // running C's spec through the REAL crypto, exactly as the ingest gate does.
    let c_cid = c.clone().into_raw_record().published_cid;

    // Claim K — the countering claim (Sven). Verified; carries a typed
    // `Counters` reference to C's CID. Same object so it co-appears in the search
    // result set, giving the render K's author_did + cid to attribute the counter.
    let k = RawRecordSpec::valid(SVEN_DID, "github:bazelbuild/bazel", object, 0.40)
        .with_reference(claim_domain::ReferenceType::Counters, &c_cid.0);

    vec![c, k]
}

/// The distinct author DIDs present in a corpus, each paired with its fixture
/// keypair public-key hex (the slice-03 pubkey seam the indexer verifies against).
pub(crate) fn corpus_pubkey_seams(
    specs: &[openlore_test_support::RawRecordSpec],
) -> Vec<(String, String)> {
    let mut seen: HashSet<String> = HashSet::new();
    let mut seams: Vec<(String, String)> = Vec::new();
    for spec in specs {
        let did = spec.author_did.clone();
        if seen.insert(did.clone()) {
            let kp = openlore_test_support::FixtureKeypair::for_did(&did);
            seams.push((did, hex_lower(&kp.verifying_key.0)));
        }
    }
    seams
}

/// Seed the network index for a scenario: host the fixture's records on a
/// `FakeIngestServer`, run a REAL `openlore-indexer ingest` pass to populate a
/// REAL `index.duckdb`, then start a REAL `openlore-indexer serve` over an
/// EPHEMERAL localhost port (`:0`, read back from the `indexer.serve.listening`
/// event), returning the [`IndexerHandle`]. The slice-05 precondition seam (no
/// live network). Point the CLI's `indexer_url` at `handle.indexer_url()` via
/// [`run_openlore_search`].
pub fn seed_network_index(env: &TestEnv, fixture: NetworkIndexFixture) -> IndexerHandle {
    seed_network_index_from_specs(env, fixture_corpus(&fixture))
}

/// Seed the network index from an EXPLICIT corpus of `RawRecordSpec`s (the
/// fixture-agnostic core of [`seed_network_index`]): host the records on a
/// `FakeIngestServer`, run a REAL `openlore-indexer ingest` pass into the REAL
/// `index.duckdb`, then spawn a REAL `openlore-indexer serve` over the SAME index
/// on an ephemeral localhost port. Used directly by AV-28's SECOND ingest pass to
/// re-seed the SAME index with a GROWN corpus (the original claims + two more
/// matching ones) and re-serve it, proving the share link re-runs the QUERY
/// against the CURRENT index (US-AV-006 Ex4 / I-AV-8).
pub fn seed_network_index_from_specs(
    env: &TestEnv,
    specs: Vec<openlore_test_support::RawRecordSpec>,
) -> IndexerHandle {
    let seams = corpus_pubkey_seams(&specs);
    let seam_refs: Vec<(&str, &str)> = seams
        .iter()
        .map(|(d, k)| (d.as_str(), k.as_str()))
        .collect();

    // 1. Host the records + run the one-shot ingest pass into the REAL index.duckdb.
    // The ingest gate de-dups by CID (INSERT OR REPLACE; adapter-index-store
    // `upsert_is_idempotent_by_cid`), so re-ingesting a GROWN corpus (the original
    // records PLUS new ones) idempotently replaces the originals and ADDS the new —
    // the index ends with exactly the union (AV-28's second ingest grows the set).
    let source = FakeIngestServer::start(specs);
    let ingest = run_openlore_indexer_with_source(env, &["ingest"], &source, &seam_refs);
    assert_eq!(
        ingest.status, 0,
        "seed_network_index: `openlore-indexer ingest` must exit 0. stdout: {} stderr: {}",
        ingest.stdout, ingest.stderr
    );

    // 2. Spawn a long-running `openlore-indexer serve` over the SAME index.duckdb,
    // bound to an ephemeral localhost port. The source is kept alive (in the
    // handle) so the serve startup gauntlet's `ingest_source.probe()` passes (the
    // wire→probe→use gate probes every wired adapter, ADR-009). Read the bound port
    // back from the `indexer.serve.listening` event the serve process prints.
    spawn_indexer_serve(env, source)
}

/// AV-28 (US-AV-006 Ex4 / I-AV-8) — run a SECOND `openlore-indexer ingest` pass
/// that adds two MORE verified matching claims to the SAME `index.duckdb`, then
/// re-serve it; returns the NEW [`IndexerHandle`] the re-opened link queries.
///
/// `current` is the handle from the FIRST [`seed_network_index`]; it is consumed
/// (taken by value) so its serve process is KILLED and its index file lock is
/// RELEASED before the second ingest opens the SAME file (DuckDB takes an
/// exclusive lock per file — the serve handle must let go first). `more_specs` is
/// the additional matching corpus; it is unioned with the headline
/// reproducible-builds corpus (the SAME corpus the FIRST seed used) so the second
/// ingest produces the original rows PLUS the new ones (the ingest gate de-dups by
/// CID, so the originals are idempotently replaced, never duplicated).
///
/// The re-spawned serve opens a FRESH connection over the now-grown index, so the
/// re-opened share link — which re-runs the QUERY against the CURRENT index (the
/// 05-13 live resolver) — sees the two new rows. The link encoded the QUERY, not a
/// frozen snapshot (KPI-AV-6 / I-AV-8).
///
/// Universe (port-exposed): the re-served index holds the union corpus; the
/// re-opened link resolves to that CURRENT set (the count grows by the number of
/// new matching claims), each new row attributed + `[verified]`, no merged view.
pub fn ingest_more_matching_claims_and_respawn(
    env: &TestEnv,
    current: IndexerHandle,
    more_specs: Vec<openlore_test_support::RawRecordSpec>,
) -> IndexerHandle {
    // Drop the FIRST serve handle FIRST: killing its serve process releases the
    // exclusive DuckDB lock on index.duckdb (and frees the old FakeIngestServer
    // port) so the SECOND ingest pass can open the SAME file for writing. Without
    // this, the second ingest's `Connection::open` would conflict with the live
    // serve handle's open connection (DuckDB is single-writer per file).
    drop(current);

    // The SECOND ingest's hosted corpus = the headline reproducible-builds corpus
    // (the SAME set the FIRST seed used) UNIONED with the new matching claims. The
    // ingest gate de-dups by CID, so the originals are idempotently re-indexed
    // (not duplicated) and the new claims are ADDED — the index grows by exactly
    // `more_specs.len()`.
    let mut union = openlore_test_support::corpus_reproducible_builds_nine_authors();
    union.extend(more_specs);

    // Re-ingest into the SAME index.duckdb (under the same `env.home`) and re-serve.
    seed_network_index_from_specs(env, union)
}

/// AV-28 — the two MORE verified matching claims the SECOND ingest pass adds: two
/// NEW distinct authors each asserting the headline object
/// (`org.openlore.philosophy.reproducible-builds`), so a re-opened
/// `--object reproducible-builds` link grows from 9 attributed rows to 11. Both
/// are `RawRecordSpec::valid` (the REAL crypto runs; they pass the verify-before-
/// index gate), so each new row renders attributed + `[verified]`.
pub fn av28_two_more_matching_claims() -> Vec<openlore_test_support::RawRecordSpec> {
    use openlore_test_support::RawRecordSpec;
    let object = "org.openlore.philosophy.reproducible-builds";
    vec![
        RawRecordSpec::valid(
            "did:plc:author10-test",
            "github:void/voidlinux",
            object,
            0.69,
        ),
        RawRecordSpec::valid(
            "did:plc:author11-test",
            "github:alpine/aports",
            object,
            0.73,
        ),
    ]
}

/// Spawn `openlore-indexer serve` over `env`'s `index.duckdb` on an ephemeral
/// localhost port, returning an [`IndexerHandle`] whose `indexer_url()` is read
/// back from the serve process's `indexer.serve.listening` stdout event. `source`
/// is kept alive for the serve process's startup probe gauntlet.
pub(crate) fn spawn_indexer_serve(env: &TestEnv, source: FakeIngestServer) -> IndexerHandle {
    use std::io::{BufRead, BufReader};

    let bin = resolve_workspace_bin("openlore-indexer");
    let mut child = Command::new(&bin)
        .arg("serve")
        .env_clear()
        .env("OPENLORE_HOME", &env.home)
        .env("OPENLORE_INDEXER_INDEX_PATH", index_duckdb_path(env))
        // ADR-016 D9: a GitHub that calls this scenario's repos public, so
        // the gate lets the claims the scenario is about into the index.
        .env(
            crate::support::indexer_gate_var::API_BASE,
            crate::support::harness_public_github().base_url(),
        )
        .env(
            crate::support::indexer_gate_var::TOKEN,
            crate::support::HARNESS_GATE_TOKEN,
        )
        // indexer-per-did-pds-fetch (DD-IPF-5): the TEST-ONLY seam that lets a
        // debug indexer reach the http://127.0.0.1 fakes.
        .env("OPENLORE_INDEXER_ALLOW_LOOPBACK_HTTP", "1")
        // A hermetic directory that knows no DID — never the live plc.directory.
        .env("OPENLORE_INDEXER_PLC_ENDPOINT", source.directory_url())
        // Point serve at the reachable source so the wire→probe→use gauntlet's
        // ingest-source probe passes (serve reads the index; it does not re-ingest
        // here — the corpus is already indexed).
        .env("OPENLORE_INDEXER_SOURCE_URL", source.source_url())
        // Bind an ephemeral localhost port (parallel-safe; DEVOPS open-q 8).
        .env("OPENLORE_INDEXER_LISTEN_ADDR", "127.0.0.1:0")
        .env("PATH", std::env::var("PATH").unwrap_or_default())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap_or_else(|e| panic!("spawn openlore-indexer serve at {bin:?}: {e}"));

    // Read the bound-address event off stdout. The serve process prints
    // `{"event":"indexer.serve.listening","addr":"127.0.0.1:<port>"}` once bound.
    let stdout = child
        .stdout
        .take()
        .expect("openlore-indexer serve: stdout pipe");
    let mut reader = BufReader::new(stdout);
    let mut addr: Option<String> = None;
    for _ in 0..50 {
        let mut line = String::new();
        match reader.read_line(&mut line) {
            Ok(0) => break, // EOF — serve exited before binding
            Ok(_) => {
                if let Ok(event) = serde_json::from_str::<serde_json::Value>(line.trim()) {
                    if event["event"] == "indexer.serve.listening" {
                        if let Some(a) = event["addr"].as_str() {
                            addr = Some(a.to_string());
                            break;
                        }
                    }
                }
            }
            Err(_) => break,
        }
    }
    let addr = addr.unwrap_or_else(|| {
        let _ = child.kill();
        let mut err = String::new();
        if let Some(mut stderr) = child.stderr.take() {
            use std::io::Read;
            let _ = stderr.read_to_string(&mut err);
        }
        panic!("openlore-indexer serve did not report a bound address on stdout; stderr: {err}");
    });

    IndexerHandle {
        url: format!("http://{addr}"),
        child,
        _source: source,
    }
}

/// Run `openlore <args>` with the CLI's `indexer_url` pointed at `indexer` (the
/// localhost `openlore-indexer serve` URL from [`IndexerHandle::indexer_url`]).
/// Mirrors [`run_openlore`]'s clean-env discipline + adds the
/// `OPENLORE_INDEXER_URL` seam the `search` verb reads. Used by the AV-8 network
/// search scenario.
pub fn run_openlore_search(env: &TestEnv, args: &[&str], indexer: &IndexerHandle) -> CliOutcome {
    let bin = assert_cmd::cargo::cargo_bin("openlore");
    let output = Command::new(&bin)
        .args(args)
        .env_clear()
        .env("OPENLORE_HOME", &env.home)
        .env("OPENLORE_DID", env.identity.author_did())
        .env("OPENLORE_KEY_SEED_HEX", &env.identity.seed_hex)
        .env("OPENLORE_PDS_ENDPOINT", env.pds.endpoint_url())
        .env("OPENLORE_INDEXER_URL", indexer.indexer_url())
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

/// Run `openlore-indexer <args>` (the SECOND binary) with the indexer's own
/// config + index dir under `env.home`. Returns the [`CliOutcome`]. Used by the
/// US-AV-001 infra scenarios (ingest/serve/help/capability-boundary).
///
/// SCAFFOLD: true (slice-05) — DELIVER wires `assert_cmd::cargo_bin("openlore-
/// indexer")` against the indexer config + the FakeIngestSource + the fixture
/// PLC resolver env seams (the indexer-side analog of `run_openlore`).
pub fn run_openlore_indexer(env: &TestEnv, args: &[&str]) -> CliOutcome {
    // SCAFFOLD: true (slice-05)
    let _ = (env, args);
    todo!(
        "DELIVER (slice-05): run `openlore-indexer <args>` via \
         assert_cmd::cargo_bin against the indexer config + FakeIngestSource + \
         fixture PLC resolver seams; capture status/stdout/stderr."
    )
}

/// Assert the slice-05 network-search anti-merging contract over a `search`
/// stdout (the slice-03/04 discipline carried to network scale): count the
/// attributed result rows for `(subject, object)`; assert it equals
/// `expected_rows` AND that NO line matches a merged/consensus/"N authors
/// agree"/mean-confidence template, EXCLUDING the footer's "distinct authors"
/// count line from the row count. The behavioral layer of I-AV-2 (AV-9/AV-16/AV-27).
///
/// SCAFFOLD: true (slice-05) — universe (port-exposed): the count of attributed
/// rows for the pair; the author-set of those rows; absence of any merged row;
/// the footer distinct-author count. NEVER an internal compose struct field.
pub fn assert_network_result_preserves_attribution(
    stdout: &str,
    _subject: &str,
    _object: &str,
    expected_rows: usize,
    expected_authors: &[&str],
) {
    // The attributed-row universe: each `author_did:` line in the output is one
    // attributed result row. (The footer's "distinct author(s)" count line is a
    // SUMMARY, not a row — it never starts with `author_did:`, so it is excluded
    // by construction.)
    let author_rows: Vec<&str> = stdout
        .lines()
        .map(|l| l.trim())
        .filter(|l| l.starts_with("author_did:"))
        .collect();
    assert_eq!(
        author_rows.len(),
        expected_rows,
        "expected {expected_rows} attributed rows (one author_did per row); got {}:\n{stdout}",
        author_rows.len()
    );

    // Every expected author appears as an attributed row author.
    for expected in expected_authors {
        assert!(
            author_rows.iter().any(|row| row.contains(expected)),
            "expected an attributed row for author {expected:?}; rows:\n{author_rows:?}\n\
             full output:\n{stdout}"
        );
    }

    // NO merged/consensus row anywhere (the cardinal anti-merging gate, I-AV-2).
    // The content-frozen no-merge GUARANTEE footer legitimately says "No claims
    // are merged" + "not a community consensus" — those are the PROMISE, not a
    // merged row, so they are excluded from the merge-detection scan.
    let banned_substrings = ["authors agree", "the network says", "the network thinks"];
    for line in stdout.lines() {
        let lowered = line.to_ascii_lowercase();
        for banned in &banned_substrings {
            assert!(
                !lowered.contains(banned),
                "anti-merging (I-AV-2): no merged/consensus row may appear; found {banned:?} \
                 in line {line:?}\nfull output:\n{stdout}"
            );
        }
    }
}

/// Assert every result row in a `search` stdout carries a `[verified]` marker and
/// that NO row shows `[unverified]` / `unknown signature` (the universal-marker
/// construction guarantee; I-AV-1; AV-11).
///
/// SCAFFOLD: true (slice-05) — universe (port-exposed): for every result row,
/// row contains "[verified]"; the strings "[unverified]"/"unknown signature"
/// never appear.
pub fn assert_verified_marker_is_universal(stdout: &str) {
    // Count the attributed result rows (one `author_did:` line each) and the
    // `[verified]` markers; every row must carry the marker (verified-before-index,
    // I-AV-1 — there is no `[unverified]` state).
    let row_count = stdout
        .lines()
        .filter(|l| l.trim().starts_with("author_did:"))
        .count();
    let verified_count = stdout.matches("[verified]").count();
    assert!(
        row_count > 0,
        "expected at least one attributed result row to assert the universal \
         [verified] marker over; got none:\n{stdout}"
    );
    assert_eq!(
        verified_count, row_count,
        "I-AV-1: every result row ({row_count}) must carry a [verified] marker; \
         found {verified_count} markers:\n{stdout}"
    );
    for banned in &["[unverified]", "unknown signature"] {
        assert!(
            !stdout.contains(banned),
            "I-AV-1: no row may show {banned:?} (verification is an ingest \
             precondition — there is no unverified state):\n{stdout}"
        );
    }
}

/// Assert the OD-AV-7 counter-shown-not-applied render contract over a `search`
/// stdout (AV-25 / I-AV-9): the countered claim C (`countered_cid`, authored by
/// `countered_author`) is STILL present as an attributed result row AND its row
/// carries the counter annotation `countered-by <counter_cid> (by <counter_author>)`
/// — the counter is SHOWN, never applied as a filter / removal / down-weight
/// (mirrors slice-04 WD-85). Universe (port-exposed): presence of C's attributed
/// row; the counter annotation on C's row; C NOT filtered (its row is rendered as
/// a normal verified attributed row).
pub fn assert_counter_annotation_shown_not_applied(
    stdout: &str,
    countered_cid: &str,
    countered_author: &str,
    counter_cid: &str,
    counter_author: &str,
) {
    // 1. C is STILL present — its attributed row (author + cid) is rendered (NOT
    //    filtered / dropped). The countered row survives the counter (OD-AV-7).
    assert!(
        stdout.contains(&format!("author_did: {countered_author}")),
        "AV-25: the countered claim's author row must STILL be present (shown, not \
         filtered): expected an `author_did: {countered_author}` row:\n{stdout}"
    );
    assert!(
        stdout.contains(&format!("cid:        {countered_cid}")),
        "AV-25: the countered claim C ({countered_cid}) must STILL appear as a \
         result row (NOT filtered/dropped/down-weighted — OD-AV-7 shown-not-applied):\n{stdout}"
    );

    // 2. C's row carries the counter annotation naming the COUNTERING claim K's cid
    //    + its author (countered-by <K.cid> (by <K.author>)). The counter is SHOWN.
    assert!(
        stdout.contains(&format!("countered-by {counter_cid} (by {counter_author})")),
        "AV-25: the countered row must carry the counter annotation \
         'countered-by {counter_cid} (by {counter_author})' (OD-AV-7 / I-AV-9 — \
         counter SHOWN, never applied):\n{stdout}"
    );

    // 3. The counter is SHOWN, NEVER applied: NO filtering/down-weighting language
    //    appears (the countered claim is not hidden, dimmed, or removed).
    for banned in &[
        "filtered out",
        "down-weighted",
        "suppressed",
        "hidden by counter",
    ] {
        assert!(
            !stdout.to_ascii_lowercase().contains(banned),
            "AV-25: the counter must be SHOWN, never APPLIED — found {banned:?} in the \
             output (OD-AV-7 shown-not-applied / WD-119 default):\n{stdout}"
        );
    }
}

/// Assert a `search` stdout reports a VALID EMPTY dimension result with a
/// near-match suggestion (US-AV-002 Ex 4 / AV-12): it NAMES the queried object
/// ("No network claims found for object <typo>") AND offers the closest known
/// object as a "Did you mean <near>?" line. The empty result is NOT an error
/// (exit 0) — distinct from the `--show`-absent-cid usage error (non-zero).
///
/// Universe (port-exposed): stdout states the empty-for-object message naming
/// the typo, AND the near-match "Did you mean <near>?" line; no attributed result
/// row exists (it was an empty result).
pub fn assert_empty_with_near_match_suggestion(stdout: &str, queried: &str, near_match: &str) {
    // 1. The empty result NAMES the queried object (self-explanatory message).
    assert!(
        stdout.contains(&format!("No network claims found for object {queried}")),
        "AV-12: the empty result must NAME the queried object \
         ('No network claims found for object {queried}'):\n{stdout}"
    );
    // 2. The near-match suggestion line offers the closest known object (AVC-8).
    assert!(
        stdout.contains(&format!("Did you mean {near_match}?")),
        "AV-12: the empty result must offer the near-match suggestion \
         ('Did you mean {near_match}?'):\n{stdout}"
    );
    // 3. It was genuinely EMPTY — no attributed result row was rendered.
    assert!(
        !stdout
            .lines()
            .any(|line| line.trim().starts_with("author_did:")),
        "AV-12: an empty result must render NO attributed `author_did:` row:\n{stdout}"
    );
}

/// Assert a `search` stdout reports a VALID EMPTY CONTRIBUTOR result (US-AV-003 Ex3
/// / AV-17): it NAMES the queried contributor handle ("no network claims found for
/// contributor <handle>") and is genuinely empty (no attributed result row). Unlike
/// the object dimension (AV-12), the contributor empty path offers NO near-match
/// suggestion — a contributor either publishes OpenLore claims or does not; there is
/// no "Did you mean <near>?" guess. The empty result is NOT an error (exit 0).
///
/// Universe (port-exposed): stdout states the empty-for-contributor message naming
/// the handle (case-insensitive on the leading "No"); NO "Did you mean" suggestion
/// line; no attributed `author_did:` row exists (it was an empty result).
pub fn assert_empty_contributor_message(stdout: &str, handle: &str) {
    // 1. The empty result NAMES the queried contributor handle. Compare
    // case-insensitively on the message prefix so the renderer's "No network claims
    // found for contributor <handle>" satisfies the spec's "no network claims found
    // for contributor <handle>" phrasing regardless of leading capitalization.
    let lowered = stdout.to_ascii_lowercase();
    let expected = format!("no network claims found for contributor {handle}").to_ascii_lowercase();
    assert!(
        lowered.contains(&expected),
        "AV-17: the empty contributor result must NAME the queried contributor \
         ('no network claims found for contributor {handle}'):\n{stdout}"
    );
    // 2. The contributor empty path offers NO near-match suggestion (distinct from
    // the object dimension's AV-12 "Did you mean <near>?" line).
    assert!(
        !stdout.contains("Did you mean"),
        "AV-17: an empty contributor result must NOT offer a near-match suggestion \
         (a contributor is absent, not a typo):\n{stdout}"
    );
    // 3. It was genuinely EMPTY — no attributed result row was rendered.
    assert!(
        !stdout
            .lines()
            .any(|line| line.trim().starts_with("author_did:")),
        "AV-17: an empty contributor result must render NO attributed `author_did:` row:\n{stdout}"
    );
}

/// Assert a `search` stdout prints the public-data banner UP FRONT (before the
/// first result row): public-signed-only + verified-before-indexing +
/// nothing-private-read/aggregated (I-AV-4 / KPI-AV-5; AV-10).
///
/// SCAFFOLD: true (slice-05) — universe (port-exposed): the banner present AND
/// positioned before the first result row.
pub fn assert_public_data_banner_precedes_results(stdout: &str) {
    // The content-frozen search public-data banner (KPI-AV-5 / I-AV-4): a stable
    // recognizable substring of `render::SEARCH_PUBLIC_DATA_BANNER`.
    const BANNER_SUBSTR: &str = "Discovery indexes ONLY public, signed claims";
    let banner_pos = stdout.find(BANNER_SUBSTR).unwrap_or_else(|| {
        panic!(
            "expected the public-data banner ({BANNER_SUBSTR:?}) in the search \
             output (KPI-AV-5 / I-AV-4):\n{stdout}"
        )
    });
    // The banner must PRECEDE the first attributed result row.
    let first_row_pos = stdout
        .match_indices("author_did:")
        .next()
        .map(|(idx, _)| idx);
    if let Some(row_pos) = first_row_pos {
        assert!(
            banner_pos < row_pos,
            "the public-data banner must PRECEDE the first result row \
             (banner at {banner_pos}, first row at {row_pos}):\n{stdout}"
        );
    }
    // The banner asserts the three honesty facts (public-only + verified-before-
    // indexing + nothing-private).
    assert!(
        stdout.contains("verified before indexing"),
        "the banner must assert verified-before-indexing:\n{stdout}"
    );
    assert!(
        stdout.contains("Nothing private is read or aggregated"),
        "the banner must assert nothing-private-read/aggregated:\n{stdout}"
    );
}

/// Assert a `search` stdout proves the B1 localhost transport was REACHED (AV-14;
/// the positive complement to AV-13's soft-degradation): a result was returned
/// over the real `openlore-indexer serve` localhost HTTP/XRPC port (NOT the SOFT
/// `Unreachable` local-only degradation), the rendered result is NON-EMPTY +
/// ATTRIBUTED (every attributed row carries `author_did:` AND `[verified]`), and
/// the wire carried per-result `author_did` end-to-end (D-D36 / WD-115). The
/// distinct rendered rows can only exist if the transport preserved each row's
/// attribution.
///
/// Universe (port-exposed): the ABSENCE of the `Unreachable` degradation message
/// (the transport reached the serve port); ≥1 attributed `author_did:` row; every
/// such row carries `[verified]`.
pub fn assert_transport_reached_serve_port(stdout: &str) {
    // The transport was REACHED — NOT the SOFT `Unreachable` local-only
    // degradation (AV-13's "Network index unavailable" soft path). A result over
    // the wire is the positive complement: if `search` had degraded, it would
    // print the local-only pointer instead of attributed rows.
    assert!(
        !stdout.contains("Network index unavailable"),
        "B1 (AV-14): the search must REACH the real localhost serve port — it must \
         NOT fall to the SOFT `Unreachable` local-only degradation:\n{stdout}"
    );

    // A NON-EMPTY attributed result: ≥1 row, each carrying `author_did:` (the wire
    // preserved attribution end-to-end — D-D36). The transport returned a result.
    let author_rows: Vec<&str> = stdout
        .lines()
        .map(|line| line.trim())
        .filter(|line| line.starts_with("author_did:"))
        .collect();
    assert!(
        !author_rows.is_empty(),
        "B1 (AV-14): the transport must return a NON-EMPTY attributed result (≥1 \
         `author_did:` row); a result was NOT returned over the localhost serve \
         port:\n{stdout}"
    );

    // Every attributed row carries `[verified]` (the wire `verified_against` drives
    // the universal marker; I-AV-1) AND the wire carried per-result `author_did`
    // (anti-merging across the transport, D-D36). Reuse the universal-marker gate.
    assert_verified_marker_is_universal(stdout);
}

/// The set of attributed result rows (each `author_did:` line, trimmed) in a
/// `search` stdout — the port-exposed per-author attribution surface. Used to
/// compare a re-run (link-resolved) result against the original query's (AV-27).
pub(crate) fn attributed_author_rows(stdout: &str) -> Vec<String> {
    stdout
        .lines()
        .map(|line| line.trim().to_string())
        .filter(|line| line.starts_with("author_did:"))
        .collect()
}

/// Assert the AV-27 / US-AV-006 Ex2 share-boundary round-trip (KPI-AV-6 /
/// KPI-AV-2 / I-AV-8): opening a shared link RE-RUNS the encoded query, so the
/// `resolved` stdout's per-author attributed rows MATCH the `original` query's
/// rows (same authors, same `[verified]` marks), with NO merged consensus row and
/// the same `peer add` follow affordance for unfollowed authors. The link encoded
/// the QUERY (deterministic per AVC-3b), NOT a snapshot — the resolver re-composes
/// per-author rows from scratch (anti-merging across the share boundary).
///
/// Universe (port-exposed): the resolved result's set of attributed `author_did:`
/// rows == the original query's set; every resolved row carries `[verified]`; NO
/// merged/consensus row in the resolved output; the `openlore peer add` follow
/// affordance present (for the unfollowed-author corpus). NEVER an internal field.
pub fn assert_resolved_link_matches_original_query(original: &str, resolved: &str) {
    // 1. The re-run preserves attribution: the resolved output's set of attributed
    //    author rows EQUALS the original query's set (same authors, same per-author
    //    rows). The link re-ran the QUERY, so the re-composition is deterministic
    //    (AVC-3b) — same authors, same count, NOT a stale/lossy snapshot.
    let mut original_rows = attributed_author_rows(original);
    let mut resolved_rows = attributed_author_rows(resolved);
    assert!(
        !resolved_rows.is_empty(),
        "AV-27: the resolved link must re-run the query to a NON-EMPTY attributed \
         result (>=1 `author_did:` row):\nresolved:\n{resolved}"
    );
    original_rows.sort();
    resolved_rows.sort();
    assert_eq!(
        resolved_rows, original_rows,
        "AV-27: opening the shared link must RE-RUN the query to the SAME per-author \
         attributed rows as the original query (same authors, same [verified] marks). \
         original rows: {original_rows:?}\nresolved rows: {resolved_rows:?}\n\
         original output:\n{original}\nresolved output:\n{resolved}"
    );

    // 2. Every resolved row carries `[verified]`; NO `[unverified]`/unknown-signature
    //    state (the universal-marker guarantee survives the share boundary, I-AV-1).
    assert_verified_marker_is_universal(resolved);

    // 3. NO merged/consensus row in the resolved output (anti-merging across the
    //    share boundary, I-AV-2/KPI-AV-2). The no-merge GUARANTEE footer is the
    //    PROMISE, not a merged row, so it is excluded from the merge-detection scan.
    for banned in &["authors agree", "the network says", "the network thinks"] {
        for line in resolved.lines() {
            assert!(
                !line.to_ascii_lowercase().contains(banned),
                "AV-27 (anti-merging, I-AV-2): no merged/consensus row may appear in \
                 the resolved result; found {banned:?} in line {line:?}\nresolved:\n{resolved}"
            );
        }
    }

    // 4. The same `peer add` follow affordance is present for unfollowed authors —
    //    the discovery->federation funnel (WD-110 / I-AV-7) survives the share
    //    boundary (the resolver re-renders via the SAME network-result renderer).
    assert!(
        resolved.contains("openlore peer add"),
        "AV-27: the resolved result must carry the same `openlore peer add <did>` \
         follow affordance for unfollowed authors:\nresolved:\n{resolved}"
    );
}

/// Assert the AV-28 / US-AV-006 Ex4 query-encoding-NOT-snapshot contract across an
/// INDEX CHANGE (KPI-AV-6 / I-AV-8): after a SECOND ingest pass adds matching
/// claims, re-opening the SAME share link RE-RUNS the encoded query against the
/// CURRENT index, so the resolved result set GREW by `grew_by` rows relative to
/// the `original` pre-ingest result — it includes the newly-ingested claims rather
/// than resolving to a frozen snapshot. Each newly-present author in `new_authors`
/// appears as an attributed row; every row carries `[verified]`; NO merged/
/// consensus row collapses authors into a stored merged view.
///
/// The cardinal AV-28 disprover: if the link resolved to a STALE snapshot the
/// resolved row count would still equal the original (no growth) — this helper
/// fails. The growth proves the link encoded the QUERY, re-run live against the
/// CURRENT index (the 05-13 resolver), never a frozen result set.
///
/// Universe (port-exposed): the resolved attributed-row count == the original's +
/// `grew_by` (CURRENT, not frozen); each `new_authors` DID present as an attributed
/// row; every resolved row `[verified]`; no merged view. NEVER an internal field.
pub fn assert_resolved_link_grew_to_current_results(
    original: &str,
    resolved: &str,
    grew_by: usize,
    new_authors: &[&str],
) {
    let original_rows = attributed_author_rows(original);
    let resolved_rows = attributed_author_rows(resolved);

    // 1. The resolved set GREW by exactly `grew_by` — the link re-ran the QUERY
    //    against the CURRENT (post-ingest) index, never a frozen pre-ingest
    //    snapshot. A stale snapshot would keep the original count (growth == 0).
    assert_eq!(
        resolved_rows.len(),
        original_rows.len() + grew_by,
        "AV-28: re-opening the link after a SECOND ingest must RE-RUN the query \
         against the CURRENT index — the resolved attributed-row count must GROW by \
         {grew_by} (from {} to {}), proving the link encodes the QUERY, not a frozen \
         snapshot (US-AV-006 Ex4 / KPI-AV-6 / I-AV-8). original rows: {original_rows:?}\n\
         resolved rows: {resolved_rows:?}\noriginal output:\n{original}\n\
         resolved output:\n{resolved}",
        original_rows.len(),
        original_rows.len() + grew_by
    );

    // 2. The original result set is PRESERVED across the index change — every
    //    pre-ingest attributed row is STILL present in the re-run (the new ingest
    //    ADDED claims; it did not drop or replace the original attribution). This
    //    rules out a lossy "replace the snapshot" path masquerading as growth.
    for original_row in &original_rows {
        assert!(
            resolved_rows.contains(original_row),
            "AV-28: the re-run must PRESERVE every original attributed row across the \
             index change (the second ingest ADDS, never drops); missing \
             {original_row:?} from the resolved rows: {resolved_rows:?}"
        );
    }

    // 3. Each NEWLY-ingested author appears as an attributed row in the re-run —
    //    the link surfaced the CURRENT claims, each attributed (anti-merging
    //    preserved across the share boundary AND the index change, I-AV-8/KPI-AV-2).
    for new_author in new_authors {
        assert!(
            resolved_rows.iter().any(|row| row.contains(new_author)),
            "AV-28: the re-opened link must include the newly-ingested claim by \
             {new_author:?} as an ATTRIBUTED row (the link re-runs the query against \
             the CURRENT index); resolved rows: {resolved_rows:?}\nresolved output:\n{resolved}"
        );
    }

    // 4. Every resolved row carries `[verified]`; NO `[unverified]`/unknown-signature
    //    state — the universal-marker guarantee holds for the new rows too (the new
    //    claims passed the verify-before-index gate; I-AV-1).
    assert_verified_marker_is_universal(resolved);

    // 5. NO merged/consensus row collapses authors into a stored merged view (the
    //    link NEVER resolves to a merged snapshot that loses attribution; I-AV-8 /
    //    KPI-AV-2). The no-merge GUARANTEE footer is the PROMISE, not a merged row.
    for banned in &["authors agree", "the network says", "the network thinks"] {
        for line in resolved.lines() {
            assert!(
                !line.to_ascii_lowercase().contains(banned),
                "AV-28 (anti-merging, I-AV-8): the link must never resolve to a merged \
                 snapshot that loses attribution; found {banned:?} in line {line:?}\n\
                 resolved:\n{resolved}"
            );
        }
    }
}

/// Extract the `cid:` value rendered for the FIRST result row whose attribution
/// block names `author_substr` (e.g. `did:plc:priya-test`) and whose `subject:`
/// line names `subject_substr` (e.g. `github:bazelbuild/bazel`) in an AV-8-style
/// `search --object` stdout. Used by AV-23 to capture a REAL cid the result list
/// emitted, then `--show` it (chaining off the same search the user just ran).
///
/// The renderer emits each row as `author_did:` then `subject:` / `object:` /
/// `confidence:` / `evidence:` / `cid:` lines (render::render_one_network_row), so
/// the cid for the matched (author, subject) row is the next `cid:` line AFTER the
/// matching `author_did:`+`subject:` pair. Port-exposed: parses only the rendered
/// stdout (the CLI driving-port observable), never an internal struct.
pub fn cid_from_search_row(stdout: &str, author_substr: &str, subject_substr: &str) -> String {
    let lines: Vec<&str> = stdout.lines().collect();
    let mut in_matching_author = false;
    let mut subject_seen = false;
    for line in &lines {
        let trimmed = line.trim();
        if trimmed.starts_with("author_did:") {
            in_matching_author = trimmed.contains(author_substr);
            subject_seen = false;
            continue;
        }
        if !in_matching_author {
            continue;
        }
        if trimmed.starts_with("subject:") {
            subject_seen = trimmed.contains(subject_substr);
            continue;
        }
        if subject_seen && trimmed.starts_with("cid:") {
            return trimmed.trim_start_matches("cid:").trim().to_string();
        }
    }
    panic!(
        "cid_from_search_row: no rendered row found for author {author_substr:?} + \
         subject {subject_substr:?} in search output:\n{stdout}"
    );
}

/// Assert the AV-24 `--show <cid>` absent-cid USAGE-ERROR contract (US-AV-004 Ex4):
/// `--show`ing a CID NOT in the current result set is a usage error — the CLI exits
/// NON-ZERO (deliberately distinct from the empty-search exit-0, AV-12/AV-17, so the
/// user can tell a typo'd `--show` from an empty query) AND names the absent `cid`
/// in the content-frozen "CID ... is not in this search result." message PLUS the
/// remediation hint ("Run the search without --show to list results, then --show a
/// listed CID."). The production verb prints this on the SearchOutcome's stdout.
///
/// Universe (port-exposed, asserted against the `--show` outcome): the NON-ZERO exit
/// code; the "CID <cid> is not in this search result" usage message; the
/// run-without-`--show` remediation hint. Never an internal struct field.
pub fn assert_show_absent_cid_usage_error(outcome: &CliOutcome, absent_cid: &str) {
    // 1. NON-ZERO exit — the ONE non-zero sad path on the search surface (distinct
    //    from the empty-result exit-0; the user can tell a typo'd --show from an
    //    empty query, US-AV-004 Ex4).
    assert_ne!(
        outcome.status, 0,
        "AV-24: `--show <absent cid>` must exit NON-ZERO (a usage error, distinct \
         from the empty-search exit-0). \n--- stdout ---\n{}\n--- stderr ---\n{}",
        outcome.stdout, outcome.stderr
    );

    // 2. The usage message NAMES the absent cid + states it is not in this search
    //    result. The verb writes the SearchOutcome stdout, so the message lands
    //    there; scan both surfaces so the assertion stays robust to the boundary.
    let surfaces = format!("{}\n{}", outcome.stdout, outcome.stderr);
    assert!(
        surfaces.contains(&format!("CID {absent_cid} is not in this search result")),
        "AV-24: the usage error must name the absent cid + state it is not in this \
         search result ('CID {absent_cid} is not in this search result'). \
         \n--- stdout ---\n{}\n--- stderr ---\n{}",
        outcome.stdout,
        outcome.stderr
    );

    // 3. The remediation hint — re-run the search WITHOUT --show to list results,
    //    then --show a LISTED cid (the user-visible recovery path).
    assert!(
        surfaces
            .contains("Run the search without --show to list results, then --show a listed CID."),
        "AV-24: the usage error must carry the remediation hint ('Run the search \
         without --show to list results, then --show a listed CID.'). \
         \n--- stdout ---\n{}\n--- stderr ---\n{}",
        outcome.stdout,
        outcome.stderr
    );
}

/// Assert the AV-23 `--show <cid>` trust-inspection contract (US-AV-004 Ex1 /
/// KPI-AV-3): the output prints the FULL record (subject / object / confidence /
/// evidence / author DID) PLUS the content-frozen
/// `Signature: VERIFIED against <author_did>` line AND the
/// `CID: <cid> (recomputed, matches published record)` line — the SAME pure-core
/// verification result the indexer computed at ingest (no second path). The
/// caller separately asserts the read-only (no-local-mutation) property.
///
/// Universe (port-exposed, asserted against the `--show` stdout): the full record
/// fields + the Signature-VERIFIED line + the CID-recomputed-matches line. Never
/// an internal struct field.
pub fn assert_show_inspects_verified_record(
    stdout: &str,
    cid: &str,
    expected_subject: &str,
    expected_object: &str,
    expected_confidence: &str,
    expected_author_did: &str,
) {
    // The full record fields — surfaced for the trust inspection.
    assert!(
        stdout.contains(&format!("subject:     {expected_subject}"))
            || stdout.contains(&format!("subject: {expected_subject}")),
        "--show must print the full record subject {expected_subject:?}:\n{stdout}"
    );
    assert!(
        stdout.contains(expected_object),
        "--show must print the record object {expected_object:?}:\n{stdout}"
    );
    assert!(
        stdout.contains(expected_confidence),
        "--show must print the record confidence {expected_confidence:?}:\n{stdout}"
    );
    assert!(
        stdout.contains(expected_author_did),
        "--show must print the record author DID {expected_author_did:?}:\n{stdout}"
    );

    // The Signature-VERIFIED line names the author DID (the verification result the
    // indexer computed at ingest — no second path).
    assert!(
        stdout.contains(&format!(
            "Signature: VERIFIED against {expected_author_did}"
        )),
        "--show must print 'Signature: VERIFIED against {expected_author_did}' \
         (the stored ingest verification result; no second path):\n{stdout}"
    );

    // The CID-recomputed-matches line names the inspected cid.
    assert!(
        stdout.contains(&format!(
            "CID: {cid} (recomputed, matches published record)"
        )),
        "--show must print 'CID: {cid} (recomputed, matches published record)' \
         (the cid the indexer recomputed + matched at ingest):\n{stdout}"
    );
}

/// Assert that none of the `adversarial_cids` appears anywhere in the index
/// (`index.duckdb` rows) NOR in any `search` result — the verified-before-index
/// reject contract (I-AV-1 / KPI-AV-3; AV-3). `env` locates the index store; the
/// search outputs are the rendered observable.
///
/// SCAFFOLD: true (slice-05) — universe (port-exposed): the adversarial cids
/// absent from indexed_claims AND absent from every search result; the valid cid
/// present + searchable.
pub fn assert_unverified_claims_never_indexed_nor_searchable(
    env: &TestEnv,
    adversarial: &[SearchAnchors],
    valid: &SearchAnchors,
) {
    // 1. The index holds EXACTLY one row — the valid record. The three
    //    adversarial records produced NO row (the load-bearing count, WD-104).
    let all_cids = read_all_indexed_cids(env);
    assert_eq!(
        all_cids.len(),
        1,
        "KPI-AV-3: index.duckdb must contain EXACTLY the one valid record; the \
         three adversarial records must produce NO row. Found cids: {all_cids:?}"
    );
    assert_eq!(
        all_cids[0], valid.cid,
        "KPI-AV-3: the single indexed row must be the VALID record's cid"
    );

    // 2. Each adversarial CID is absent from indexed_claims AND from a search
    //    across EVERY dimension (object / subject / contributor). A search must
    //    NEVER surface any of the three (the cardinal disprover).
    for adv in adversarial {
        assert!(
            !all_cids.contains(&adv.cid),
            "KPI-AV-3: adversarial cid {} must be ABSENT from indexed_claims; \
             present cids: {all_cids:?}",
            adv.cid
        );
        for (dimension, rows) in search_every_dimension(env, adv) {
            assert!(
                rows.iter().all(|r| r.cid != adv.cid),
                "KPI-AV-3: a search by {dimension} must NEVER return adversarial \
                 cid {}; it leaked into the {dimension} search result: {rows:?}",
                adv.cid
            );
        }
    }

    // 3. The valid record IS searchable across every dimension, attributed, with
    //    a non-empty verified_against (the false-positive direction: the good
    //    claim must NOT be silently dropped — KPI-AV-3 cuts both ways).
    for (dimension, rows) in search_every_dimension(env, valid) {
        let found = rows.iter().find(|r| r.cid == valid.cid).unwrap_or_else(|| {
            panic!(
                "KPI-AV-3 (false-positive guard): the VALID record must be \
                 searchable by {dimension}; it was NOT returned. rows: {rows:?}"
            )
        });
        assert_eq!(
            found.author_did, valid.author_did,
            "the valid row must be attributed to its author across {dimension}"
        );
        assert!(
            !found.verified_against.is_empty(),
            "verified_against must never be empty on the valid indexed row \
             (WD-104), but was empty in the {dimension} search result"
        );
    }
}

/// The per-record search anchors (the values a search keys on across every
/// `SearchDimension` — object / subject / contributor) plus the record's CID.
/// Port-exposed observable surface; never an internal store field.
#[derive(Debug, Clone)]
pub struct SearchAnchors {
    pub cid: String,
    pub object: String,
    pub subject: String,
    /// The signed-payload author DID (the `#fragment` form stored in the row).
    pub author_did: String,
}

/// Search the index across EVERY `SearchDimension` for one record's anchors,
/// returning `(dimension_label, rows)` per dimension. Used by the AV-3
/// search-absence + search-presence assertions.
pub(crate) fn search_every_dimension(
    env: &TestEnv,
    anchors: &SearchAnchors,
) -> Vec<(&'static str, Vec<IndexedRow>)> {
    vec![
        (
            "object",
            read_indexed_claims_by_object(env, &anchors.object),
        ),
        (
            "subject",
            read_indexed_claims_by_subject(env, &anchors.subject),
        ),
        (
            "contributor",
            read_indexed_claims_by_contributor(env, &anchors.author_did),
        ),
    ]
}

/// Assert the user's `openlore.duckdb` is byte-unchanged across an
/// `openlore-indexer` run (the capability boundary: the indexer holds no
/// local-store handle; ADR-023 / I-AV-5; AV-5). Snapshot before, run, compare.
///
/// SCAFFOLD: true (slice-05) — universe (port-exposed): openlore.duckdb
/// bytes/mtime unchanged; only index.duckdb written.
pub fn assert_local_store_untouched_by_indexer(env: &TestEnv, run: impl FnOnce()) {
    // SCAFFOLD: true (slice-05)
    let _ = (env, run);
    todo!(
        "DELIVER (slice-05): snapshot openlore.duckdb bytes; run the indexer \
         closure; assert openlore.duckdb byte-unchanged and only index.duckdb \
         written (ADR-023 / I-AV-5 capability boundary)."
    )
}

/// A parsed shareable link emitted by `openlore search --share`. SCAFFOLD: true.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShareLink {
    pub dimension: String,
    pub value: String,
}

/// The `openlore://search?` scheme+authority prefix every share link carries.
pub(crate) const SHARE_LINK_PREFIX: &str = "openlore://search?";

/// Result-payload / snapshot tokens that MUST NEVER appear inside a share link —
/// the link encodes the QUERY (dimension+value) only, never a frozen result
/// snapshot (I-AV-8 / KPI-AV-6). If any of these leak into the link's
/// query-string the share is a snapshot, not a query encoding.
pub(crate) const SNAPSHOT_PAYLOAD_TOKENS: &[&str] = &[
    "author_did",
    "[verified]",
    "cid",
    "confidence",
    "results",
    "snapshot",
];

/// Parse the `openlore://search?<dimension>=<value>` link from a `--share`
/// stdout, asserting it encodes ONLY the query dimension+value (NO result
/// payload / NO snapshot; I-AV-8; AV-26/AV-29).
///
/// The link is emitted on a `Shareable link: <link>` line. The parser extracts
/// the single `<dimension>=<value>` query parameter and asserts the query-string
/// carries NO result-payload / snapshot token ([`SNAPSHOT_PAYLOAD_TOKENS`]) — the
/// share encodes the QUERY only, never a frozen result set. Returns the parsed
/// [`ShareLink`] so the caller can pin the exact dimension + value.
///
/// universe (port-exposed): the link's encoded dimension + value; the absence of
/// any result/snapshot payload in the link.
pub fn parse_and_assert_query_encoding_share_link(stdout: &str) -> ShareLink {
    // Find the `openlore://search?...` link anywhere in stdout (it is emitted on
    // the `Shareable link: <link>` line). The link is whitespace-delimited.
    let link = stdout
        .split_whitespace()
        .find(|token| token.starts_with(SHARE_LINK_PREFIX))
        .unwrap_or_else(|| {
            panic!("expected an `openlore://search?<dim>=<value>` share link in stdout:\n{stdout}")
        });

    // The query string is everything after the `openlore://search?` prefix.
    let query = link
        .strip_prefix(SHARE_LINK_PREFIX)
        .expect("link starts with the share prefix");

    // The query encodes EXACTLY ONE `<dimension>=<value>` parameter — no result
    // payload, no snapshot. A second `&`-separated parameter would be extra state.
    assert!(
        !query.contains('&'),
        "the share link must encode a SINGLE query parameter (dimension=value), \
         never a multi-field snapshot — got `{query}`"
    );

    // NO result-payload / snapshot token may appear in the query string — the link
    // encodes the QUERY, not a frozen result set (I-AV-8 / KPI-AV-6).
    for token in SNAPSHOT_PAYLOAD_TOKENS {
        assert!(
            !query.contains(token),
            "the share link must NOT carry a result-payload/snapshot token \
             (`{token}`) — it encodes the QUERY only, never a snapshot. link: {link}"
        );
    }

    let (dimension, value) = query.split_once('=').unwrap_or_else(|| {
        panic!("the share link query must be `<dimension>=<value>` — got `{query}`")
    });
    assert!(
        !dimension.is_empty() && !value.is_empty(),
        "the share link must encode a non-empty dimension AND value — got `{query}`"
    );

    ShareLink {
        dimension: dimension.to_string(),
        value: value.to_string(),
    }
}
