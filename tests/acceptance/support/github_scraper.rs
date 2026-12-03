use super::*;

/// The GitHub request budget of a scrape, shared by every driving port (the
/// CLI and the viewer), so a port cannot drift from it: a person target
/// (`user`) reads its public profile once and nothing else; a repo target
/// (`owner/repo`) reads its repo record once (resolve and harvest share it).
/// U-OOS-9: the repo authority observation that follows the harvest
/// (ADR-087 §6: the record and its authority file, always both, never the
/// harvest's body) is not the harvest's read and is not counted.
#[allow(dead_code)]
pub fn assert_target_record_read_once(seen_paths: &[String], target: &str) {
    match target.split_once('/') {
        None => assert_eq!(
            seen_paths,
            [format!("/users/{target}")],
            "a person scrape asks GitHub only for the public profile, once"
        ),
        Some(_) => {
            let record = format!("/repos/{target}");
            let authority_file = format!("{record}/contents/.github/openlore-authority");
            let harvest_end = seen_paths
                .iter()
                .rposition(|path| {
                    path.starts_with(&format!("{record}/")) && *path != authority_file
                })
                .map_or(seen_paths.len(), |last_harvest_read| last_harvest_read + 1);
            let reads = seen_paths[..harvest_end]
                .iter()
                .filter(|path| **path == record)
                .count();
            assert_eq!(reads, 1, "{record} is read once: {seen_paths:?}");
        }
    }
}

// =============================================================================
// Slice-02 (github-scraper) support extensions — SCAFFOLD: true
// =============================================================================
//
// DISTILL slice-02 declares the assertion-helper SIGNATURES the scrape_*
// scenarios need; DELIVER materializes the bodies (todo!() until then). The
// scrape verb is driven through the `OPENLORE_GITHUB_API_BASE` seam (the
// FakeGithub base URL) + the optional `GITHUB_TOKEN` env-var (WD-63),
// mirroring how the slice-03 peer verbs use `OPENLORE_PEER_PDS_ENDPOINT_<did>`.
//
// Re-export the FakeGithub double + fixtures flat so the scrape_* files name
// them via `use support::*` (matching how the slice-03 peer doubles surface).
pub use openlore_test_support::fake_github::{
    FakeAuthMode, FakeContributor, FakeContributorsPosture, FakeGithub, FakeGithubErrorPosture,
    FakeGithubHttpHandle, FakeOwnedRepo, FakePerson, FakeTargetKind, FIXTURE_REJECTED_PAT,
    FIXTURE_REPO_TARGET, FIXTURE_USER_TARGET, FIXTURE_VALID_PAT,
};

/// A running `FakeGithub` in-process HTTP server, owning its own tokio
/// runtime so the synchronous acceptance tests can stand it up + read its
/// base URL without an `async` test body.
///
/// Mirrors the [`FakePds`] / [`PeerPds`] wrappers exactly: a dedicated
/// multi-threaded runtime block-ons [`FakeGithub::serve_http`], and the
/// runtime is released on a background thread at drop so the test thread
/// never blocks on a parked `accept()` (the macOS shutdown hazard the other
/// two wrappers already work around).
///
/// Step 03-01 materializes this for SG-1 (the slice-02 walking skeleton).
pub struct GithubServer {
    fake: FakeGithub,
    http_handle: FakeGithubHttpHandle,
    runtime: std::mem::ManuallyDrop<tokio::runtime::Runtime>,
}

impl GithubServer {
    /// Start the supplied `FakeGithub` posture on an in-process HTTP server
    /// bound to a random `127.0.0.1` port.
    pub fn start(fake: FakeGithub) -> Self {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_io()
            .enable_time()
            .thread_name("fake-github-rt")
            .build()
            .expect("GithubServer::start: build tokio multi_thread runtime");
        let http_handle = runtime.block_on(fake.serve_http());
        Self {
            fake,
            http_handle,
            runtime: std::mem::ManuallyDrop::new(runtime),
        }
    }

    /// The `http://127.0.0.1:<port>` base URL to feed the `openlore`
    /// subprocess via `OPENLORE_GITHUB_API_BASE`.
    pub fn base_url(&self) -> &str {
        self.http_handle.base_url()
    }

    /// The underlying `FakeGithub` (for `seen_paths` / `saw_token`
    /// observation in the sad-path scenarios).
    pub fn fake(&self) -> &FakeGithub {
        &self.fake
    }
}

impl Drop for GithubServer {
    fn drop(&mut self) {
        // SAFETY: ManuallyDrop::take is sound because we only call it here in
        // the Drop impl and never again. Releasing the runtime on a
        // background thread keeps the test thread from blocking on a parked
        // accept() during teardown (same pattern as FakePds / PeerPds).
        let rt = unsafe { std::mem::ManuallyDrop::take(&mut self.runtime) };
        let _ = std::thread::Builder::new()
            .name("fake-github-shutdown".to_string())
            .spawn(move || drop(rt));
    }
}

/// Run `openlore scrape github <target> ...` against a `FakeGithub` HTTP
/// double, injecting its base URL via `OPENLORE_GITHUB_API_BASE` (the
/// test-only seam). No stdin; for `--sign` flows that need to drive the
/// chained compose/sign/publish prompts use
/// [`run_openlore_scrape_with_stdin`].
///
/// Mirrors [`run_openlore`] (clean env + the slice-01 stub seams + the
/// in-process FakePds endpoint) and adds the `OPENLORE_GITHUB_API_BASE`
/// seam pointing at the FakeGithub server. Step 03-01 materializes this for
/// SG-1.
pub fn run_openlore_scrape(env: &TestEnv, args: &[&str], github_base_url: &str) -> CliOutcome {
    let bin = assert_cmd::cargo::cargo_bin("openlore");
    let output = Command::new(&bin)
        .args(args)
        .env_clear()
        .env("OPENLORE_HOME", &env.home)
        .env("OPENLORE_DID", env.identity.author_did())
        .env("OPENLORE_KEY_SEED_HEX", &env.identity.seed_hex)
        .env("OPENLORE_PDS_ENDPOINT", env.pds.endpoint_url())
        .env("OPENLORE_GITHUB_API_BASE", github_base_url)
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

/// Run `openlore scrape github <target> --sign ...` against a `FakeGithub`
/// HTTP double, feeding `stdin_lines` (newline-joined) at the chained
/// compose/sign/publish prompts. Used by the SS-* sign scenarios.
///
/// Mirrors [`run_openlore_scrape`] (clean env + the slice-01 stub seams +
/// the in-process FakePds endpoint + the `OPENLORE_GITHUB_API_BASE` seam)
/// and additionally pipes `stdin_lines` so the `--sign` compose editor +
/// the two-prompt sign/publish flow can be driven byte-for-byte. The
/// unbuffered byte-at-a-time stdin reader in `crate::io` keeps each prompt
/// in lockstep with the wire (same pattern the slice-01 two-prompt flow uses).
pub fn run_openlore_scrape_with_stdin(
    env: &TestEnv,
    args: &[&str],
    github_base_url: &str,
    stdin_lines: &str,
) -> CliOutcome {
    use std::io::Write;

    let bin = assert_cmd::cargo::cargo_bin("openlore");
    let mut cmd = Command::new(&bin);
    cmd.args(args)
        .env_clear()
        .env("OPENLORE_HOME", &env.home)
        .env("OPENLORE_DID", env.identity.author_did())
        .env("OPENLORE_KEY_SEED_HEX", &env.identity.seed_hex)
        .env("OPENLORE_PDS_ENDPOINT", env.pds.endpoint_url())
        .env("OPENLORE_GITHUB_API_BASE", github_base_url)
        .env("PATH", std::env::var("PATH").unwrap_or_default())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let mut child = cmd
        .spawn()
        .unwrap_or_else(|e| panic!("spawn openlore at {bin:?}: {e}"));
    if !stdin_lines.is_empty() {
        let stdin = child.stdin.as_mut().expect("stdin pipe");
        stdin
            .write_all(stdin_lines.as_bytes())
            .expect("write stdin");
    }
    drop(child.stdin.take());

    let output = child.wait_with_output().expect("wait_with_output");
    CliOutcome {
        status: output.status.code().unwrap_or(-1),
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
    }
}

/// Recover the published claim's CID from a publish success block. The
/// renderer emits `Published claim <cid>.` (or `Claim <cid> already
/// published.`); this parses the CID token so universe-bound assertions can
/// target the exact record without the test hard-coding a CID.
pub fn published_cid_from_stdout(stdout: &str) -> String {
    for line in stdout.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("Published claim ") {
            return rest.trim_end_matches('.').trim().to_string();
        }
        if let Some(rest) = trimmed.strip_prefix("Claim ") {
            if let Some(cid) = rest.strip_suffix(" already published.") {
                return cid.trim().to_string();
            }
        }
    }
    panic!(
        "could not find a 'Published claim <cid>.' line in stdout to recover the CID; \
         \n--- stdout ---\n{stdout}"
    );
}

/// Run `openlore scrape github <target> ...` with a `GITHUB_TOKEN` PAT set
/// in the child env (WD-63 env-var seam) alongside the FakeGithub base URL.
/// Used by the SA-* auth scenarios.
///
/// Mirrors [`run_openlore_scrape`] exactly (clean env + the slice-01 stub
/// seams + the in-process FakePds endpoint + the `OPENLORE_GITHUB_API_BASE`
/// seam) and ADDITIONALLY sets `GITHUB_TOKEN` so `adapter-github` reads the
/// authenticated posture (WD-63 env-var-only PAT). The token leaves the test
/// ONLY into the child's env; the no-token-leak assertion verifies it never
/// surfaces in the captured output.
pub fn run_openlore_scrape_with_token(
    env: &TestEnv,
    args: &[&str],
    github_base_url: &str,
    github_token: &str,
) -> CliOutcome {
    let bin = assert_cmd::cargo::cargo_bin("openlore");
    let output = Command::new(&bin)
        .args(args)
        .env_clear()
        .env("OPENLORE_HOME", &env.home)
        .env("OPENLORE_DID", env.identity.author_did())
        .env("OPENLORE_KEY_SEED_HEX", &env.identity.seed_hex)
        .env("OPENLORE_PDS_ENDPOINT", env.pds.endpoint_url())
        .env("OPENLORE_GITHUB_API_BASE", github_base_url)
        .env("GITHUB_TOKEN", github_token)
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

/// Universe-bound (gate `scraper_never_persists_unsigned`, KPI-SCR-2):
/// assert the human-gate held at the storage layer — running `scrape github`
/// without `--sign` persists no claim (contribution links — unsigned local
/// observations, contributor-philosophy-inference ADR-063 — MAY be recorded;
/// they are not claims and are not checked here). Port-exposed
/// universe: `author_claims.row_count == 0`, `pds.records.len == 0`,
/// `claims_dir.artifact_count == 0`. The load-bearing human-gate proof.
///
/// SCAFFOLD: true — DELIVER materializes this (and MAY migrate it to an
/// explicit `assert_state_delta(before, after, universe, expected)` form per
/// DD-SCR-10, mirroring slice-03's `assert_purge_state_delta`).
pub fn assert_no_claim_persisted(env: &TestEnv) {
    // (1) Zero `claims` rows in DuckDB. The DB file may not exist at all when
    // the scrape ran without `--sign` (no write path ever opened it) — that
    // is the strongest possible form of "zero rows", so treat absence as 0.
    let db_path = env.duckdb_path();
    if db_path.exists() {
        let conn = duckdb::Connection::open(&db_path).unwrap_or_else(|err| {
            panic!(
                "open DuckDB at {} for no-claim-persisted assertion: {err}",
                db_path.display()
            )
        });
        // The `claims` table itself may not exist if no migration ran; a
        // failed query is therefore also "zero rows".
        let row_count: i64 = conn
            .query_row("SELECT count(*) FROM claims", [], |r| r.get(0))
            .unwrap_or(0);
        assert_eq!(
            row_count, 0,
            "scraper_never_persists_unsigned (KPI-SCR-2): running `scrape github` without \
             --sign must write ZERO rows to the `claims` table; got {row_count}"
        );
    }

    // (2) Zero PDS create_record calls (the publish-layer half of the gate).
    assert_no_pds_call_was_made(env);

    // (3) Zero claim artifact files under claims_dir.
    assert_no_local_claim_files_exist(env);
}

/// Universe-bound (gate `candidate_names_source_signal`, KPI-SCR-3): assert
/// each numbered candidate's source-signal line names the expected signal.
/// `expected` pairs each candidate index (1-based) with a substring that
/// MUST appear on its source-signal line (auditability; I-SCR-4).
///
/// SCAFFOLD: true — DELIVER materializes this in step 07-01.
pub fn assert_candidate_names_signal(outcome: &CliOutcome, expected: &[(usize, &str)]) {
    // SCAFFOLD: true
    let _ = (outcome, expected);
    todo!(
        "DELIVER (slice-02): assert each numbered candidate's source-signal line names its \
         originating signal substring (candidate_names_source_signal gate)"
    )
}

/// Universe-bound (gate `candidate_confidence_no_autoinflate`, KPI-SCR-2,
/// proposal half): assert EVERY rendered candidate displays the expected
/// numeric confidence + bucket label, and no candidate displays a confidence
/// above 0.3 (WD-52 / I-SCR-3).
///
/// Materialized (step 04-03).
pub fn assert_candidate_confidence(outcome: &CliOutcome, expected: f64, bucket_label: &str) {
    assert_eq!(
        outcome.status, 0,
        "scrape must exit 0 before its candidate confidences can be asserted; \
         \n--- stdout ---\n{}\n--- stderr ---\n{}",
        outcome.stdout, outcome.stderr
    );

    let stdout = &outcome.stdout;

    // The render layer prints, per candidate:
    //   confidence  : 0.25 (speculative)
    // where the numeric form mirrors serde's minimal-decimal rendering (e.g.
    // `0.25`) and the bucket label is the WD-10 compose-time display bucket.
    // We pin BOTH the exact displayed line AND the parsed numeric value so the
    // no-auto-inflate guardrail (<= 0.3) is enforced over EVERY candidate, not
    // just the literal string match.
    let expected_numeric = serde_json::to_value(expected)
        .map(|value| value.to_string())
        .expect("expected confidence value is well-formed");
    let expected_line = format!("confidence  : {expected_numeric} ({bucket_label})");

    // Collect every rendered candidate's `confidence  :` line. The renderer
    // emits exactly one per candidate, so this IS the per-candidate universe.
    let confidence_lines: Vec<&str> = stdout
        .lines()
        .map(str::trim)
        .filter(|line| line.starts_with("confidence  :"))
        .collect();

    assert!(
        !confidence_lines.is_empty(),
        "expected at least one rendered candidate confidence line \
         (`confidence  : ...`) in the candidate list; \n--- stdout ---\n{stdout}"
    );

    for line in &confidence_lines {
        // Exact display contract: confidence shows `expected (bucket_label)`.
        assert_eq!(
            *line, expected_line,
            "every candidate's confidence must display as {expected_line:?} \
             (candidate_confidence_no_autoinflate, proposal half — WD-52 / I-SCR-3); \
             \n--- offending line ---\n{line}\n--- full stdout ---\n{stdout}"
        );

        // No-auto-inflate guardrail: parse the displayed numeric and prove it
        // is never proposed above 0.3 (KPI-SCR-2), independent of the label.
        let numeric_text = line
            .trim_start_matches("confidence  :")
            .split('(')
            .next()
            .map(str::trim)
            .unwrap_or("");
        let numeric: f64 = numeric_text.parse().unwrap_or_else(|err| {
            panic!(
                "candidate confidence {numeric_text:?} must parse as a number \
                 to enforce the no-auto-inflate ceiling: {err}; \n--- line ---\n{line}"
            )
        });
        assert!(
            numeric <= 0.3,
            "no candidate may be proposed with confidence above 0.3 \
             (candidate_confidence_no_autoinflate, KPI-SCR-2); got {numeric} on line {line:?}; \
             \n--- full stdout ---\n{stdout}"
        );
    }
}

/// Universe-bound (gate `candidate_confidence_no_autoinflate`, sign half):
/// assert the signed-from-scraper claim at `cid` recorded EXACTLY the
/// expected numeric confidence (no auto-inflation between proposal and sign
/// unless the human edited it). Port-exposed name:
/// `claims/<cid>.json::confidence`.
///
/// SCAFFOLD: true — DELIVER materializes this in step 07-01.
pub fn assert_candidate_confidence_unchanged(env: &TestEnv, cid: &str, expected: f64) {
    let artifact_path = env.claims_dir().join(format!("{cid}.json"));
    let json_bytes = std::fs::read(&artifact_path).unwrap_or_else(|e| {
        panic!(
            "expected signed-from-scraper claim file at {}; got {e}",
            artifact_path.display()
        )
    });
    let signed: claim_domain::SignedClaim =
        serde_json::from_slice(&json_bytes).unwrap_or_else(|e| {
            panic!(
                "could not deserialize signed claim at {}: {e}\n--- file ---\n{}",
                artifact_path.display(),
                String::from_utf8_lossy(&json_bytes)
            )
        });

    // Confidence is a crate-private-wrapped f64; round-trip through serde to
    // read its numeric value (the same trick test-support uses to build it).
    let actual: f64 = serde_json::to_value(signed.unsigned.confidence)
        .ok()
        .and_then(|v| v.as_f64())
        .unwrap_or_else(|| {
            panic!(
                "could not read numeric confidence from signed claim at {}",
                artifact_path.display()
            )
        });
    assert!(
        (actual - expected).abs() < f64::EPSILON,
        "expected signed claim {cid} to record confidence {expected} \
         (sign-time half of candidate_confidence_no_autoinflate); got {actual}"
    );
}

/// Universe-bound (gate `scraper_reuses_slice01_publish_path`, I-SCR-6):
/// assert the signed-from-scraper claim at `cid` was published via the SAME
/// `VerbClaimPublish` path as a hand-authored claim — exactly ONE record on
/// the user's OWN PDS under the user's OWN author DID at-uri, no parallel
/// publish path. Port-exposed names: `pds.records.len`,
/// `pds.records[at_uri].author_did`.
///
/// SCAFFOLD: true — DELIVER materializes this in step 07-01.
pub fn assert_scraper_reuses_slice01_publish_path(env: &TestEnv, cid: &str) {
    // The signed-from-scraper claim is the user's OWN artifact: it lands on
    // the user's OWN PDS under the user's OWN bare author DID at-uri, exactly
    // as a hand-authored `claim add` claim would. The bare DID (no
    // `#fragment` signing-key locator) is what the publish path records.
    let bare_author_did = env
        .identity
        .author_did()
        .split('#')
        .next()
        .unwrap_or_else(|| env.identity.author_did())
        .to_string();
    let expected_at_uri = format!("at://{bare_author_did}/org.openlore.claim/{cid}");

    // Exactly ONE record on the user's OWN PDS — proving the single-publish
    // path ran once (no parallel/forked publish that would double-post or
    // post under a different author DID).
    let records = env.pds.records();
    assert_eq!(
        records.len(),
        1,
        "scraper_reuses_slice01_publish_path (I-SCR-6 / WD-66): the user's OWN PDS must \
         hold EXACTLY ONE record after `--sign` (no parallel publish path); got {}: {:?}",
        records.len(),
        records
    );

    // ... and that one record is the signed claim, at the user's own at-uri,
    // published via the slice-01 VerbClaimPublish path (rkey == CID; FR-2/FR-3).
    let record = &records[0];
    assert_eq!(
        record.at_uri, expected_at_uri,
        "the published record must live at the user's OWN at-uri {expected_at_uri} \
         (published via the slice-01 path); got {}",
        record.at_uri
    );
    assert_eq!(
        record.collection, "org.openlore.claim",
        "the published record must be in the org.openlore.claim collection; got {}",
        record.collection
    );
}

/// Universe-bound (gate `scraper_only_reads_public_data`, KPI-SCR-4 —
/// release-blocking): assert the production code hit ONLY public-endpoint
/// allowlist paths against the FakeGithub double — NO private/authenticated-
/// private endpoint was reached. Reads `FakeGithub::seen_paths()`.
///
/// SCAFFOLD: true — DELIVER materializes this in step 07-01.
pub fn assert_only_public_endpoints_called(github: &FakeGithub) {
    // SCAFFOLD: true
    let _ = github;
    todo!(
        "DELIVER (slice-02): assert every FakeGithub::seen_paths() entry is on the public \
         GitHub endpoint allowlist — no private path was ever called \
         (scraper_only_reads_public_data gate, KPI-SCR-4 release-blocking)"
    )
}

/// Assert the token VALUE never appears in any captured output line
/// (US-SCR-004 no-token-leak). Pairs with `FakeGithub::saw_token(token)`
/// returning true (the production code DID send it) so the test proves auth
/// happened WITHOUT the value ever surfacing to stdout/stderr.
///
/// Materialized (step 04-06).
pub fn assert_token_value_absent(outcome: &CliOutcome, token: &str) {
    assert!(
        !outcome.stdout.contains(token),
        "no-token-leak (US-SCR-004): the PAT value must NEVER appear in stdout; \
         \n--- offending token ---\n{token}\n--- stdout ---\n{}",
        outcome.stdout
    );
    assert!(
        !outcome.stderr.contains(token),
        "no-token-leak (US-SCR-004): the PAT value must NEVER appear in stderr; \
         \n--- offending token ---\n{token}\n--- stderr ---\n{}",
        outcome.stderr
    );
}
