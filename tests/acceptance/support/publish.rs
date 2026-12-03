use super::*;

// =============================================================================
// serverless-philosophy-federation (ADR-062) — the opaque-instance publish
// harness. The ONLY faked boundary is the CLI↔Worker seam (`FakeInstance`);
// the CLI, claim-domain, lexicon and the local DuckDB store are all REAL.
// =============================================================================

pub use openlore_test_support::FakeInstance;

/// Run `openlore publish <args>` against `instance`. Mirrors [`run_openlore`]
/// (clean env + the slice-01 identity/PDS seams) and additionally wires
/// `OPENLORE_PUBLISH_ENDPOINT` to the double's dynamic URL — the fallback
/// publish target the CLI uses when no target has been registered via
/// `publish init` (so sad-path scenarios can aim at a posture without
/// registering it first).
pub fn run_openlore_publish(env: &TestEnv, args: &[&str], instance: &FakeInstance) -> CliOutcome {
    run_openlore_publish_with_token(env, args, instance, None)
}

/// The env seam carrying the per-instance owner write token to the CLI
/// (DV-4 / Q-SF-D2).
pub const PUBLISH_TOKEN_ENV: &str = "OPENLORE_PUBLISH_TOKEN";

/// [`run_openlore_publish`] with the owner write token set (`Some`) or
/// absent (`None`) in the CLI's otherwise clean environment.
pub fn run_openlore_publish_with_token(
    env: &TestEnv,
    args: &[&str],
    instance: &FakeInstance,
    write_token: Option<&str>,
) -> CliOutcome {
    let bin = assert_cmd::cargo::cargo_bin("openlore");
    let mut command = Command::new(&bin);
    command.env_clear();
    if let Some(token) = write_token {
        command.env(PUBLISH_TOKEN_ENV, token);
    }
    let output = command
        .arg("publish")
        .args(args)
        .env("OPENLORE_HOME", &env.home)
        .env("OPENLORE_DID", env.identity.author_did())
        .env("OPENLORE_KEY_SEED_HEX", &env.identity.seed_hex)
        .env("OPENLORE_PDS_ENDPOINT", env.pds.endpoint_url())
        .env("OPENLORE_PUBLISH_ENDPOINT", instance.endpoint_url())
        .env("PATH", std::env::var("PATH").unwrap_or_default())
        .stdin(Stdio::null())
        .output()
        .unwrap_or_else(|e| panic!("spawn openlore publish at {bin:?}: {e}"));
    CliOutcome {
        status: output.status.code().unwrap_or(-1),
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
    }
}

/// Port-exposed observable `config.publish_target`: the instance URL recorded
/// by `publish init` in `<config>/publish.toml`, or `None` when no target has
/// been registered. Reads the persisted config only — never the
/// `OPENLORE_PUBLISH_ENDPOINT` fallback seam, which is not a registration.
pub fn registered_publish_target(env: &TestEnv) -> Option<String> {
    let path = env
        .home
        .join(".config")
        .join("openlore")
        .join("publish.toml");
    let text = std::fs::read_to_string(&path).ok()?;
    let config: toml::Value = toml::from_str(&text)
        .unwrap_or_else(|err| panic!("{} is not valid TOML: {err}", path.display()));
    config
        .get("instance_url")
        .and_then(toml::Value::as_str)
        .map(str::to_string)
}

/// Universe-bound: a refused `publish init` names the refusal in plain words
/// (`message`) AND emits the structured `health.startup.refused` event for the
/// `publish` adapter carrying `reason_code` — and never claims a registration.
pub fn assert_init_refused_with(init: &CliOutcome, message: &str, reason_code: &str) {
    assert!(
        init.stderr.contains(message),
        "refused `publish init` must say {message:?} on stderr;\n--- stderr ---\n{}",
        init.stderr
    );
    let refusal: serde_json::Value = init
        .stderr
        .lines()
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
        .find(|event| event["event"] == "health.startup.refused")
        .unwrap_or_else(|| {
            panic!(
                "refused `publish init` must emit health.startup.refused;\n--- stderr ---\n{}",
                init.stderr
            )
        });
    assert_eq!(refusal["adapter"], "publish", "refusal adapter: {refusal}");
    assert_eq!(
        refusal["structured"]["reason_code"], reason_code,
        "refusal reason_code: {refusal}"
    );
    assert!(
        !init.stdout.contains("Registered publish target"),
        "a refused `publish init` must never report a registration;\n--- stdout ---\n{}",
        init.stdout
    );
}

/// Author ONE signed claim into the local store through the REAL `claim add`
/// verb (sign confirmed, publish-to-PDS declined) and return its Rust-minted
/// CID. This is a Given (precondition), never the expected end-state.
pub fn seed_one_signed_local_claim(env: &TestEnv, confidence: f64) -> String {
    let confidence_arg = format!("{confidence}");
    seed_repo_authority(env, "github:rust-lang/rust", None);
    let added = run_openlore_with_stdin(
        env,
        &[
            "claim",
            "add",
            "--subject",
            "github:rust-lang/rust",
            "--predicate",
            "embodiesPhilosophy",
            "--object",
            "org.openlore.philosophy.memory-safety",
            "--evidence",
            "https://www.rust-lang.org/",
            "--confidence",
            &confidence_arg,
        ],
        "\nN\n",
    );
    assert_eq!(
        added.status, 0,
        "seed_one_signed_local_claim: `claim add` must succeed;\n--- stdout ---\n{}\n--- stderr ---\n{}",
        added.stdout, added.stderr
    );
    signed_cid_from_stdout(&added.stdout)
}

/// Every row `sql` selects from the local DuckDB store, decoded by `decode`.
/// `what` names the observable in panic messages. Test-support is the only
/// place raw SQL is acceptable.
pub(crate) fn query_local_store<T>(
    env: &TestEnv,
    what: &str,
    sql: &str,
    decode: impl FnMut(&duckdb::Row<'_>) -> duckdb::Result<T>,
) -> Vec<T> {
    let conn = duckdb::Connection::open(env.duckdb_path())
        .unwrap_or_else(|err| panic!("open DuckDB for {what}: {err}"));
    let mut stmt = conn
        .prepare(sql)
        .unwrap_or_else(|err| panic!("prepare {what}: {err}"));
    let rows = stmt
        .query_map([], decode)
        .unwrap_or_else(|err| panic!("query {what}: {err}"))
        .map(|row| row.unwrap_or_else(|err| panic!("decode {what}: {err}")))
        .collect();
    rows
}

/// Decode a row's first two columns as a `(String, String)` pair.
pub(crate) fn string_pair(row: &duckdb::Row<'_>) -> duckdb::Result<(String, String)> {
    Ok((row.get(0)?, row.get(1)?))
}

/// Port-exposed observable: the CIDs of the user's OWN local claims, sorted
/// (`local.claims`).
pub fn local_claim_cids(env: &TestEnv) -> Vec<String> {
    query_local_store(
        env,
        "local claim cids",
        "SELECT cid FROM claims ORDER BY cid",
        |row| row.get(0),
    )
}

/// Parse the `N/M CIDs verified` line `publish pull` prints and return `N`
/// (`cli.publish.verified_count`). An absent line (no pull has run) is 0.
pub fn publish_verified_count(stdout: &str) -> usize {
    stdout
        .lines()
        .find_map(|line| {
            let (verified, rest) = line.trim().split_once('/')?;
            rest.contains("verified")
                .then(|| verified.trim().parse::<usize>().ok())
                .flatten()
        })
        .unwrap_or(0)
}

/// Capture the WS-1 publish universe over PORT-EXPOSED observables only:
/// the double's committed record set, the CLI's pull report, and the local
/// store's row count.
pub fn capture_publish_universe(
    env: &TestEnv,
    instance: &FakeInstance,
    pull_stdout: &str,
) -> HashMap<String, String> {
    HashMap::from([
        (
            "instance.records.cids".to_string(),
            format!("{:?}", instance.stored_cids()),
        ),
        (
            "cli.publish.verified_count".to_string(),
            publish_verified_count(pull_stdout).to_string(),
        ),
        (
            "local.claims.row_count".to_string(),
            local_claim_cids(env).len().to_string(),
        ),
    ])
}

/// The WS-1 universe slot names (port-exposed).
pub fn publish_universe() -> HashSet<String> {
    [
        "instance.records.cids",
        "cli.publish.verified_count",
        "local.claims.row_count",
    ]
    .into_iter()
    .map(str::to_string)
    .collect()
}

/// Universe-bound: the instance holds the record VERBATIM under the
/// Rust-minted `cid` — the stored bytes, parsed by the shipped lexicon
/// VALIDATOR (independent of the CLI's pull path) and re-canonicalized by the
/// real `claim-domain`, recompute to exactly `cid`. The double never computed
/// it; Rust is the sole canonicalizer (ADR-062).
pub fn assert_instance_stores_cid(instance: &FakeInstance, cid: &str) {
    assert!(
        instance.stored_cids().iter().any(|c| c == cid),
        "instance must list {cid} in its manifest; got {:?}",
        instance.stored_cids()
    );
    let bytes = instance
        .record_bytes(cid)
        .unwrap_or_else(|| panic!("instance holds no record bytes under {cid}"));
    let body: serde_json::Value = serde_json::from_slice(&bytes)
        .unwrap_or_else(|e| panic!("stored record under {cid} is not JSON: {e}"));
    let lexicon_claim = lexicon::validate_claim_json(&body)
        .unwrap_or_else(|e| panic!("stored record under {cid} is not a lexicon claim: {e}"));
    let unsigned = claim_domain::UnsignedClaim {
        subject: lexicon_claim.subject,
        predicate: lexicon_claim.predicate,
        object: lexicon_claim.object,
        evidence: lexicon_claim.evidence,
        confidence: serde_json::from_value(serde_json::json!(lexicon_claim.confidence))
            .expect("confidence"),
        author_did: claim_domain::Did(lexicon_claim.author),
        composed_at: lexicon_claim.composed_at,
        references: lexicon_claim
            .references
            .iter()
            .map(|r| claim_domain::ClaimReference {
                ref_type: match r.ref_type.as_str() {
                    "retracts" => claim_domain::ReferenceType::Retracts,
                    "corrects" => claim_domain::ReferenceType::Corrects,
                    "counters" => claim_domain::ReferenceType::Counters,
                    _ => claim_domain::ReferenceType::Supersedes,
                },
                cid: claim_domain::Cid(r.cid.clone()),
            })
            .collect(),
        reason: lexicon_claim.reason,
    };
    let canonical = claim_domain::canonicalize(&unsigned).expect("canonicalize stored record");
    let recomputed = claim_domain::compute_cid(&canonical);
    assert_eq!(
        recomputed.0, cid,
        "the stored record bytes must recompute (in Rust) to the key they are stored under"
    );
}

/// Universe-bound: publishing is ADDITIVE — the user's own local claims are
/// exactly `before` (D-6; `local.claims`).
pub fn assert_local_claims_unchanged(env: &TestEnv, before: &[String]) {
    let after = local_claim_cids(env);
    assert_eq!(
        after, before,
        "publish must never mutate the local claim store (additive, D-6)"
    );
}

/// Port-exposed observable `local.store` at the byte level: every file under
/// the local data directory (`{home}/.local/share/openlore` — the DuckDB
/// store + the signed-claim files) keyed by its relative path, with its exact
/// bytes. Two equal snapshots mean the local store is byte-unchanged (D-6).
pub fn local_store_bytes(env: &TestEnv) -> std::collections::BTreeMap<PathBuf, Vec<u8>> {
    fn walk(
        root: &std::path::Path,
        dir: &std::path::Path,
        out: &mut std::collections::BTreeMap<PathBuf, Vec<u8>>,
    ) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.map(|e| e.expect("read local store dir entry")) {
            let path = entry.path();
            if path.is_dir() {
                walk(root, &path, out);
            } else {
                let bytes = std::fs::read(&path)
                    .unwrap_or_else(|e| panic!("read local store file {}: {e}", path.display()));
                out.insert(
                    path.strip_prefix(root).expect("under root").to_path_buf(),
                    bytes,
                );
            }
        }
    }
    let root = env.home.join(".local").join("share").join("openlore");
    let mut snapshot = std::collections::BTreeMap::new();
    walk(&root, &root, &mut snapshot);
    snapshot
}

/// The identity's 32-byte Ed25519 seed, decoded from its hex form.
pub(crate) fn identity_seed(identity: &FakeIdentity) -> [u8; 32] {
    (0..32)
        .map(|i| u8::from_str_radix(&identity.seed_hex[2 * i..2 * i + 2], 16).expect("seed hex"))
        .collect::<Vec<_>>()
        .try_into()
        .expect("32-byte seed")
}

/// Every form the signing key could take on the wire: the seed as hex
/// (both cases) and the raw seed / expanded keypair bytes (+ keypair hex).
pub(crate) fn key_material_forms(identity: &FakeIdentity) -> Vec<Vec<u8>> {
    let seed = identity_seed(identity);
    let keypair = ed25519_dalek::SigningKey::from_bytes(&seed).to_keypair_bytes();
    let keypair_hex: String = keypair.iter().map(|b| format!("{b:02x}")).collect();
    vec![
        identity.seed_hex.to_lowercase().into_bytes(),
        identity.seed_hex.to_uppercase().into_bytes(),
        seed.to_vec(),
        keypair.to_vec(),
        keypair_hex.clone().into_bytes(),
        keypair_hex.to_uppercase().into_bytes(),
    ]
}

pub(crate) fn contains_bytes(haystack: &[u8], needle: &[u8]) -> bool {
    haystack
        .windows(needle.len())
        .any(|window| window == needle)
}

/// Universe-bound (D-7, signing-incapable instance): NO request that crossed
/// the CLI↔instance seam carried `identity`'s signing key in any form — not
/// in the path, not in any header, not in the body.
pub fn assert_no_key_material_sent(instance: &FakeInstance, identity: &FakeIdentity) {
    let forms = key_material_forms(identity);
    for request in instance.recorded_requests() {
        let header_bytes: Vec<u8> = request
            .headers
            .iter()
            .flat_map(|(name, value)| format!("{name}: {value}\n").into_bytes())
            .collect();
        for (part, bytes) in [
            ("path", request.path.as_bytes()),
            ("headers", header_bytes.as_slice()),
            ("body", request.body.as_slice()),
        ] {
            assert!(
                !forms.iter().any(|form| contains_bytes(bytes, form)),
                "{} {} carried signing-key material in its {part} — the instance must never \
                 hold a signing key (D-7)",
                request.method,
                request.path
            );
        }
    }
}

/// Universe-bound (DV-4): the owner write token never appears in the CLI's
/// stdout or stderr — it is a secret, never echoed or logged.
pub fn assert_token_never_echoed(outcome: &CliOutcome, token: &str) {
    for (stream, text) in [("stdout", &outcome.stdout), ("stderr", &outcome.stderr)] {
        assert!(
            !text.contains(token),
            "the owner write token must never be echoed, but it appeared on {stream}"
        );
    }
}

/// Universe-bound (DV-4, ADR-062 §6 capability split): no READ (`GET`) that
/// crossed the CLI↔instance seam carried an `Authorization` header — the
/// owner token travels only on writes.
pub fn assert_reads_carry_no_credentials(instance: &FakeInstance) {
    let credentialed_reads: Vec<String> = instance
        .recorded_requests()
        .iter()
        .filter(|r| r.method == "GET")
        .filter(|r| r.headers.iter().any(|(name, _)| name == "authorization"))
        .map(|r| format!("{} {}", r.method, r.path))
        .collect();
    assert!(
        credentialed_reads.is_empty(),
        "reads are public and must never carry the write token; got {credentialed_reads:?}"
    );
}

/// Every non-`GET` request the instance received, as `METHOD /path`.
pub(crate) fn write_requests(instance: &FakeInstance) -> Vec<String> {
    instance
        .recorded_requests()
        .iter()
        .filter(|r| r.method != "GET")
        .map(|r| format!("{} {}", r.method, r.path))
        .collect()
}

/// Universe-bound: every request the instance received was a READ (`GET`) —
/// nothing was written to it, and it holds no records.
pub fn assert_instance_only_read(instance: &FakeInstance) {
    let writes = write_requests(instance);
    assert!(
        writes.is_empty(),
        "the instance must only be read, never written; got {writes:?}"
    );
    assert!(
        instance.stored_cids().is_empty(),
        "the instance must hold no records; got {:?}",
        instance.stored_cids()
    );
}

/// Universe-bound: `publish status` succeeded and names `instance_url`, its
/// derived `card_url`, and `reachability` (`reachable` / `unreachable`).
pub fn assert_status_reports(status: &CliOutcome, instance_url: &str, reachability: &str) {
    assert_eq!(
        status.status, 0,
        "`publish status` must succeed;\n--- stdout ---\n{}\n--- stderr ---\n{}",
        status.stdout, status.stderr
    );
    for expected in [
        format!("instance_url: {instance_url}"),
        format!("card_url: {instance_url}/"),
        format!("reachability: {reachability}"),
    ] {
        assert!(
            status.stdout.lines().any(|line| line.trim() == expected),
            "`publish status` stdout must contain the line {expected:?};\n--- stdout ---\n{}",
            status.stdout
        );
    }
}

/// GOLD FIXTURE (RT-4 float regression guard): the three f16-representable
/// confidences SPIKE-00 proved a re-encoding `putRecord` PDS corrupts. Each
/// must round-trip through the opaque transport with a byte-identical CID
/// (ADR-062 Alternatives + §3). The live-Worker mirror of this fixture is
/// `atproto/scripts/contract-roundtrip.sh` (publish-contract.yml).
pub fn gold_claims_confidence_0_half_1() -> [f64; 3] {
    [0.0, 0.5, 1.0]
}

// -----------------------------------------------------------------------------
// serverless-philosophy-federation slice-02 — bulk `publish push` (US-SF-003)
// -----------------------------------------------------------------------------

pub use openlore_test_support::PreloadedRecord;

/// Given: the user's OWN local graph of `count` distinct signed claims, written
/// through the PRODUCTION storage adapter (`adapter-duckdb`'s `StoragePort`,
/// the same write path `claim add` ends in) and signed by the env identity via
/// the real `claim-domain` pipeline (canonicalize → CID → sign). In-process so
/// a 42-claim graph costs one DB open, not 42 `claim add` subprocesses.
/// Returns the Rust-minted CIDs in seeding order. A precondition only — never
/// an expected end-state.
pub fn local_graph_of(env: &TestEnv, count: usize) -> Vec<String> {
    local_graph_at_confidence(env, count, 0.86)
}

/// [`local_graph_of`], every claim signed at `confidence`. The same logical
/// records (author, subject, predicate, object) at a different confidence
/// mint different CIDs — the shape of a genuine pull conflict.
pub fn local_graph_at_confidence(env: &TestEnv, count: usize, confidence: f64) -> Vec<String> {
    let storage = open_local_store(env);
    (0..count)
        .map(|i| {
            let unsigned = unsigned_local_claim(
                env,
                &format!("github:maria/project-{i:03}"),
                "org.openlore.philosophy.local-first",
                &format!("https://github.com/maria/project-{i:03}"),
                confidence,
            );
            sign_and_store_local_claim(env, &storage, unsigned)
        })
        .collect()
}

/// Given: ONE signed claim `subject embodiesPhilosophy object` in the user's
/// own local store, through the same production pipeline as
/// [`local_graph_of`]. Two identities seeding the SAME `(subject, object)`
/// author byte-identical claim CONTENT that differs only in `author_did` —
/// the anti-merging precondition. Returns the Rust-minted CID.
pub fn seed_local_claim_about(env: &TestEnv, subject: &str, object: &str) -> String {
    let unsigned = unsigned_local_claim(env, subject, object, "https://example.org/evidence", 0.86);
    sign_and_store_local_claim(env, &open_local_store(env), unsigned)
}

pub(crate) fn open_local_store(env: &TestEnv) -> adapter_duckdb::DuckDbStorageAdapter {
    adapter_duckdb::DuckDbStorageAdapter::open(&env.duckdb_path())
        .unwrap_or_else(|err| panic!("open the local store: {err:?}"))
}

/// The env identity's application key id (`<did>#org.openlore.application`).
pub(crate) fn application_key_id(env: &TestEnv) -> String {
    format!("{}#org.openlore.application", env.identity.author_did())
}

pub(crate) fn unsigned_local_claim(
    env: &TestEnv,
    subject: &str,
    object: &str,
    evidence: &str,
    confidence: f64,
) -> claim_domain::UnsignedClaim {
    claim_domain::UnsignedClaim {
        subject: subject.to_string(),
        predicate: "embodiesPhilosophy".to_string(),
        object: object.to_string(),
        evidence: vec![evidence.to_string()],
        confidence: serde_json::from_value(serde_json::json!(confidence)).expect("confidence"),
        // The BARE DID, exactly as `claim add` writes it
        // (`IdentityPort::author_did`); the `#org.openlore.application` key
        // id lives only on the signature's verification method.
        author_did: claim_domain::Did(env.identity.author_did().to_string()),
        composed_at: "2026-05-25T12:00:00Z".to_string(),
        references: Vec::new(),
        reason: None,
    }
}

/// Canonicalize → CID → sign with the env identity's key → write through the
/// PRODUCTION `StoragePort`. Returns the CID.
pub(crate) fn sign_and_store_local_claim(
    env: &TestEnv,
    storage: &adapter_duckdb::DuckDbStorageAdapter,
    unsigned: claim_domain::UnsignedClaim,
) -> String {
    use ports::StoragePort;

    let signing_key = claim_domain::SigningKey(
        ed25519_dalek::SigningKey::from_bytes(&identity_seed(&env.identity))
            .to_bytes()
            .to_vec(),
    );
    let canonical = claim_domain::canonicalize(&unsigned).expect("canonicalize");
    let cid = claim_domain::compute_cid(&canonical);
    let mut signature = claim_domain::sign(&cid, &signing_key).expect("sign");
    signature.verification_method = application_key_id(env);
    let signed = claim_domain::SignedClaim {
        unsigned,
        signature,
    };
    storage
        .write_signed_claim(&signed)
        .unwrap_or_else(|err| panic!("store local claim {}: {err:?}", cid.0));
    cid.0
}

/// Given: a FakeInstance that ALREADY holds `cids` — each one's verbatim
/// lexicon-JSON record blob + committed display entry, built from the user's
/// own local signed claim by the SAME pure `publish-domain` functions a real
/// push uses (so the preloaded state is exactly what a prior push left).
pub fn instance_already_holding(env: &TestEnv, cids: &[String]) -> FakeInstance {
    let records: Vec<PreloadedRecord> = cids
        .iter()
        .map(|cid| {
            let signed = local_signed_claim(env, cid);
            PreloadedRecord {
                cid: cid.clone(),
                bytes: publish_domain::record_bytes_of(&signed).0,
                manifest_entry: serde_json::to_value(publish_domain::display_projection(&signed))
                    .expect("display entry serializes"),
            }
        })
        .collect();
    FakeInstance::with_records(records)
}

/// Read one of the user's own signed claims from its on-disk artifact (the
/// path the local `claims` row points at). Test-support raw SQL only.
pub(crate) fn local_signed_claim(env: &TestEnv, cid: &str) -> claim_domain::SignedClaim {
    let conn = duckdb::Connection::open(env.duckdb_path())
        .unwrap_or_else(|err| panic!("open DuckDB for claim artifact: {err}"));
    let artifact: String = conn
        .query_row(
            "SELECT artifact_path FROM claims WHERE cid = ?",
            duckdb::params![cid],
            |row| row.get(0),
        )
        .unwrap_or_else(|err| panic!("no local claim {cid}: {err}"));
    let bytes = std::fs::read(&artifact).unwrap_or_else(|err| panic!("read {artifact}: {err}"));
    serde_json::from_slice(&bytes).unwrap_or_else(|err| panic!("parse {artifact}: {err}"))
}

/// The counts `publish push` reports on its `pushed: P, skipped: S, verified:
/// V/T` summary line (`cli.publish.{pushed,skipped,verified}`), as strings
/// (`verified` keeps its `V/T` form). An absent line (no push has run) is
/// all-zero.
pub fn publish_push_counts(stdout: &str) -> (String, String, String) {
    summary_line(stdout, "pushed")
        .and_then(|line| {
            Some((
                summary_field(line, "pushed")?,
                summary_field(line, "skipped")?,
                summary_field(line, "verified")?,
            ))
        })
        .unwrap_or_else(|| ("0".to_string(), "0".to_string(), "0/0".to_string()))
}

/// The first (trimmed) stdout line of a `name: value, name: value, …` summary
/// whose first field is `first_field`.
pub(crate) fn summary_line<'a>(stdout: &'a str, first_field: &str) -> Option<&'a str> {
    stdout
        .lines()
        .map(str::trim)
        .find(|line| line.starts_with(&format!("{first_field}: ")))
}

/// The value of field `name` on a `name: value, name: value, …` summary line.
pub(crate) fn summary_field(line: &str, name: &str) -> Option<String> {
    line.split(',')
        .find_map(|part| part.trim().strip_prefix(&format!("{name}: ")))
        .map(str::to_string)
}

/// Capture the PP-1 bulk-push universe over PORT-EXPOSED observables only:
/// the double's committed record set (sorted), the CLI's push report counts,
/// and the local store's row count.
pub fn capture_push_universe(
    env: &TestEnv,
    instance: &FakeInstance,
    push_stdout: &str,
) -> HashMap<String, String> {
    let (pushed, skipped, verified) = publish_push_counts(push_stdout);
    let mut instance_cids = instance.stored_cids();
    instance_cids.sort();
    HashMap::from([
        (
            "instance.records.cids".to_string(),
            format!("{instance_cids:?}"),
        ),
        ("cli.publish.pushed".to_string(), pushed),
        ("cli.publish.skipped".to_string(), skipped),
        ("cli.publish.verified".to_string(), verified),
        (
            "local.claims.row_count".to_string(),
            local_claim_cids(env).len().to_string(),
        ),
    ])
}

/// The PP-1 universe slot names (port-exposed).
pub fn push_universe() -> HashSet<String> {
    [
        "instance.records.cids",
        "cli.publish.pushed",
        "cli.publish.skipped",
        "cli.publish.verified",
        "local.claims.row_count",
    ]
    .into_iter()
    .map(str::to_string)
    .collect()
}

/// Capture the PP-4 local-claims universe (D-6): the row count, the sorted
/// CID set, and a fingerprint of every byte under the local data directory
/// ([`local_store_bytes`] — the DuckDB store + the signed-claim files).
pub fn capture_local_claims_universe(env: &TestEnv) -> HashMap<String, String> {
    use std::hash::{Hash, Hasher};
    let cids = local_claim_cids(env);
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    local_store_bytes(env).hash(&mut hasher);
    HashMap::from([
        ("local.claims.row_count".to_string(), cids.len().to_string()),
        ("local.claims.cids".to_string(), format!("{cids:?}")),
        (
            "local.claims.bytes".to_string(),
            format!("{:016x}", hasher.finish()),
        ),
    ])
}

/// The PP-4 universe slot names (port-exposed).
pub fn local_claims_universe() -> HashSet<String> {
    [
        "local.claims.row_count",
        "local.claims.cids",
        "local.claims.bytes",
    ]
    .into_iter()
    .map(str::to_string)
    .collect()
}

// -----------------------------------------------------------------------------
// serverless-philosophy-federation slice-03 — `publish pull` reconcile (US-SF-004)
// -----------------------------------------------------------------------------

/// The counts `publish pull` reports on its reconcile summary line
/// (`cli.publish_pull.{matched,overwritten}`): `matched` keeps its `M/P` form.
/// An absent line (no pull has run) reads as `("0/0", "0")`.
pub fn publish_pull_counts(stdout: &str) -> (String, String) {
    summary_line(stdout, "matched")
        .and_then(|line| {
            Some((
                summary_field(line, "matched")?,
                summary_field(line, "overwritten")?,
            ))
        })
        .unwrap_or_else(|| ("0/0".to_string(), "0".to_string()))
}

/// Capture the PR-1 pull-reconcile universe over PORT-EXPOSED observables
/// only: the local store's sorted CID set (DuckDB read) and the CLI's
/// reconcile report counts.
pub fn capture_pull_universe(env: &TestEnv, pull_stdout: &str) -> HashMap<String, String> {
    let (matched, overwritten) = publish_pull_counts(pull_stdout);
    HashMap::from([
        (
            "local.claims.cids".to_string(),
            format!("{:?}", local_claim_cids(env)),
        ),
        ("cli.publish_pull.matched".to_string(), matched),
        ("cli.publish_pull.overwritten".to_string(), overwritten),
    ])
}

/// The PR-1 universe slot names (port-exposed).
pub fn pull_universe() -> HashSet<String> {
    [
        "local.claims.cids",
        "cli.publish_pull.matched",
        "cli.publish_pull.overwritten",
    ]
    .into_iter()
    .map(str::to_string)
    .collect()
}

/// Port-exposed observable `local.claims.author_by_cid`: every row of the
/// user's OWN local `claims` table keyed by CID, with the `author_did` it is
/// attributed to.
pub fn local_claim_authors(env: &TestEnv) -> std::collections::BTreeMap<String, String> {
    query_local_store(
        env,
        "local claim authors",
        "SELECT cid, author_did FROM claims ORDER BY cid",
        string_pair,
    )
    .into_iter()
    .collect()
}

/// Parse the `conflicts: C` field of `publish pull`'s reconcile summary line
/// (`cli.publish_pull.conflicts`). An absent line (no pull has run) is `0`.
pub fn publish_pull_conflicts(stdout: &str) -> String {
    summary_line(stdout, "matched")
        .and_then(|line| summary_field(line, "conflicts"))
        .unwrap_or_else(|| "0".to_string())
}

/// Capture the PR-3 conflict universe over PORT-EXPOSED observables only: the
/// local store's sorted CID set and byte fingerprint (D-6: pull never
/// overwrites) and the CLI's reported conflict count.
pub fn capture_pull_conflict_universe(env: &TestEnv, pull_stdout: &str) -> HashMap<String, String> {
    let mut universe = capture_local_claims_universe(env);
    universe.remove("local.claims.row_count");
    universe.insert(
        "cli.publish_pull.conflicts".to_string(),
        publish_pull_conflicts(pull_stdout),
    );
    universe
}

/// The PR-3 universe slot names (port-exposed).
pub fn pull_conflict_universe() -> HashSet<String> {
    [
        "local.claims.cids",
        "local.claims.bytes",
        "cli.publish_pull.conflicts",
    ]
    .into_iter()
    .map(str::to_string)
    .collect()
}

// -----------------------------------------------------------------------------
// serverless-philosophy-federation slice-04 — the public read-only card (US-SF-005)
// -----------------------------------------------------------------------------
//
// THE CARD CONTRACT (ADR-062 §1; shared by the `atproto/src/card.ts` Worker
// render, the `FakeInstance` mirror, and `atproto/scripts/contract-roundtrip.sh`):
//
// * `GET /` → `200`, `content-type: text/html; charset=utf-8`, a restrictive
//   `content-security-policy` (the card needs no script).
// * One row per committed manifest entry, in manifest order, exactly
//   `<li class="claim" data-cid="…" data-author="…">` — ONE author per row
//   (anti-merging: there is no merged/consensus row shape).
// * An empty manifest renders the explicit empty-state marker
//   `<p class="empty-state">no claims published yet</p>` and zero rows.
// * No authoring/edit control: no `<form`, `<button`, `<input`, `<textarea`,
//   `<select`, `contenteditable`, and no `<script`.
// * Every manifest field is HTML-escaped (`& < > " '`).

/// The row opening tag every card row starts with (contract, see above).
pub const CARD_ROW_PREFIX: &str = "<li class=\"claim\" data-cid=\"";

/// The explicit empty-state text of a card with no published claims.
pub const CARD_EMPTY_STATE: &str = "no claims published yet";

/// Markup that would give a visitor an authoring / editing surface (or run
/// code) — none may appear on the read-only card (D-7).
pub(crate) const CARD_AUTHORING_MARKERS: [&str; 7] = [
    "<form",
    "<button",
    "<input",
    "<textarea",
    "<select",
    "contenteditable",
    "<script",
];

/// One card row as a visitor sees it: the claim's CID and its ONE author.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct CardRow {
    pub cid: String,
    pub author_did: String,
}

/// The public card as served at `GET /` — the port-exposed observable
/// `card.*` Universe (status, rows, controls, merged rows, empty state).
#[derive(Debug, Clone)]
pub struct PublicCard {
    pub status: u16,
    pub content_type: String,
    /// The served `content-security-policy` header (empty when absent).
    pub content_security_policy: String,
    pub body: String,
    /// `card.rows[*]` in render order.
    pub rows: Vec<CardRow>,
    /// `card.controls.authoring` — every authoring marker found (empty = none).
    pub authoring_controls: Vec<&'static str>,
    /// `card.rows.merged_count` — rows (structurally) attributed to anything
    /// but exactly one author DID.
    pub merged_count: usize,
    /// The explicit empty-state marker is present.
    pub shows_empty_state: bool,
}

/// Undo the card's HTML attribute escaping (`& < > " '`).
pub(crate) fn html_unescape(text: &str) -> String {
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&amp;", "&")
}

/// Parse one row's `data-cid` / `data-author` from the text right after
/// [`CARD_ROW_PREFIX`].
pub(crate) fn parse_card_row(after_prefix: &str) -> Option<CardRow> {
    let (cid, rest) = after_prefix.split_once('"')?;
    let author = rest.strip_prefix(" data-author=\"")?.split_once('"')?.0;
    Some(CardRow {
        cid: html_unescape(cid),
        author_did: html_unescape(author),
    })
}

/// Is one card row (its `<li …>` opening tag + content up to `</li>`) a
/// MERGED row — i.e. NOT attributed to exactly one author DID? Structural,
/// never a text match: a claim whose own words say "consensus" is still one
/// attributed row. Merged = not exactly one `data-author` attribute, an
/// author value that is not a single DID, or more than one author label.
pub(crate) fn is_merged_card_row(row_markup: &str) -> bool {
    let opening_tag = row_markup
        .split_once('>')
        .map_or(row_markup, |(tag, _)| tag);
    let author_attributes: Vec<&str> = opening_tag
        .split(" data-author=\"")
        .skip(1)
        .filter_map(|after| after.split_once('"').map(|(value, _)| value))
        .collect();
    let single_did = |value: &str| {
        let author = html_unescape(value);
        author.starts_with("did:") && !author.contains([' ', ','])
    };
    let author_labels = row_markup.matches("class=\"author\"").count();
    !(author_attributes.len() == 1 && single_did(author_attributes[0]) && author_labels <= 1)
}

/// Every claim row's markup: from each `<li` whose opening tag carries the
/// `claim` class (whatever else it carries) to its `</li>`.
pub(crate) fn card_row_markups(body: &str) -> Vec<&str> {
    body.split("<li")
        .skip(1)
        .map(|after| after.split_once("</li>").map_or(after, |(row, _)| row))
        .filter(|row| {
            let opening_tag = row.split_once('>').map_or(*row, |(tag, _)| tag);
            opening_tag.contains("class=\"claim")
        })
        .collect()
}

/// Parse a served card body against the card contract.
pub fn parse_public_card(status: u16, content_type: String, body: String) -> PublicCard {
    let rows: Vec<CardRow> = body
        .split(CARD_ROW_PREFIX)
        .skip(1)
        .filter_map(parse_card_row)
        .collect();
    let merged_count = card_row_markups(&body)
        .into_iter()
        .filter(|row| is_merged_card_row(row))
        .count();
    let lowered = body.to_lowercase();
    let authoring_controls = CARD_AUTHORING_MARKERS
        .into_iter()
        .filter(|marker| lowered.contains(marker))
        .collect();
    PublicCard {
        status,
        content_type,
        content_security_policy: String::new(),
        shows_empty_state: body
            .contains(&format!("<p class=\"empty-state\">{CARD_EMPTY_STATE}</p>")),
        rows,
        authoring_controls,
        merged_count,
        body,
    }
}

/// When anyone opens the card: an anonymous `GET /` (no token, no
/// credentials) against `instance`, parsed against the card contract.
pub fn open_public_card(instance: &FakeInstance) -> PublicCard {
    let url = format!("{}/", instance.endpoint_url());
    let response = shared_http_client()
        .get(&url)
        .send()
        .unwrap_or_else(|err| panic!("GET {url}: {err}"));
    let status = response.status().as_u16();
    let content_type = content_type_of(&response);
    let content_security_policy = response
        .headers()
        .get("content-security-policy")
        .and_then(|value| value.to_str().ok())
        .unwrap_or("")
        .to_string();
    let body = response
        .text()
        .unwrap_or_else(|err| panic!("read card body from {url}: {err}"));
    PublicCard {
        content_security_policy,
        ..parse_public_card(status, content_type, body)
    }
}

/// An anonymous (no token, no credentials) `GET <path>` against `instance`:
/// the `(status, body)` any visitor would observe.
pub fn anonymous_get(instance: &FakeInstance, path: &str) -> (u16, String) {
    let url = format!("{}{path}", instance.endpoint_url());
    let response = shared_http_client()
        .get(&url)
        .send()
        .unwrap_or_else(|err| panic!("GET {url}: {err}"));
    let status = response.status().as_u16();
    let body = response
        .text()
        .unwrap_or_else(|err| panic!("read body from {url}: {err}"));
    (status, body)
}

/// An anonymous (token-less) write attempt — `PUT /records/<cid>` with a
/// committing manifest-entry header — returning the status the instance
/// answers with. The DV-4 counterpart of the public reads.
pub fn anonymous_write_status(instance: &FakeInstance, cid: &str) -> u16 {
    let url = format!("{}/records/{cid}", instance.endpoint_url());
    shared_http_client()
        .put(&url)
        .header(
            "x-openlore-manifest-entry",
            format!("{{\"cid\":\"{cid}\",\"author_did\":\"did:plc:visitor\"}}"),
        )
        .body("visitor bytes")
        .send()
        .unwrap_or_else(|err| panic!("PUT {url}: {err}"))
        .status()
        .as_u16()
}

/// Universe-bound (D-7, signing-incapable instance, READ side): nothing the
/// instance SERVES to an anonymous visitor — the card (`GET /`) and the
/// manifest (`GET /manifest`) — carries `identity`'s signing key in any form.
pub fn assert_no_key_material_served(instance: &FakeInstance, identity: &FakeIdentity) {
    let forms = key_material_forms(identity);
    for path in ["/", "/manifest"] {
        let (status, body) = anonymous_get(instance, path);
        assert_eq!(status, 200, "GET {path} must be 200;\n{body}");
        assert!(
            !forms
                .iter()
                .any(|form| contains_bytes(body.as_bytes(), form)),
            "GET {path} served signing-key material — the instance must never hold a \
             signing key (D-7)"
        );
    }
}

/// Universe-bound: the card is a valid, read-only, anti-merging card — `200`
/// HTML, no authoring control, no merged/consensus row.
pub fn assert_card_is_read_only_and_unmerged(card: &PublicCard) {
    assert_eq!(card.status, 200, "GET / must be 200;\n{}", card.body);
    assert!(
        card.content_type.starts_with("text/html"),
        "the card must be HTML; got {:?}",
        card.content_type
    );
    assert!(
        card.authoring_controls.is_empty(),
        "the card must offer no authoring/edit control (D-7); found {:?};\n{}",
        card.authoring_controls,
        card.body
    );
    assert_eq!(
        card.merged_count, 0,
        "the card must show no merged/consensus row (ADR-016, KPI-SF-3);\n{}",
        card.body
    );
}

/// The card rows the user's own pushed `cids` must render as: each attributed
/// to the `author_did` its local claim carries, sorted.
pub fn expected_card_rows(env: &TestEnv, cids: &[String]) -> Vec<CardRow> {
    let authors = local_claim_authors(env);
    let mut rows: Vec<CardRow> = cids
        .iter()
        .map(|cid| CardRow {
            cid: cid.clone(),
            author_did: authors
                .get(cid)
                .unwrap_or_else(|| panic!("no local claim {cid}"))
                .clone(),
        })
        .collect();
    rows.sort();
    rows
}

// -----------------------------------------------------------------------------
// serverless-philosophy-federation slice-05 — cross-instance pull (US-SF-006)
//
// The J-003 `peer add` / `peer pull` flow reused verbatim; the ONLY delta is
// the transport: the peer's DID resolves to her Cloudflare instance
// (`FakeInstance::for_peer`) instead of a bsky PDS (`PeerPds`).
// -----------------------------------------------------------------------------

/// The peer every cross-instance scenario pulls from.
pub const RACHEL_DID: &str = "did:plc:rachel-test";
/// Rachel's deterministic Ed25519 seed (same as the slice-03 PP-* scenarios).
pub const RACHEL_SEED: [u8; 32] = [7u8; 32];
/// A second peer for the multi-peer fault-isolation scenario (CI-3).
pub const TOBIAS_DID: &str = "did:plc:tobias-test";
/// Tobias's deterministic Ed25519 seed (distinct from Rachel's).
pub const TOBIAS_SEED: [u8; 32] = [9u8; 32];

/// One peer's REAL-signed claims in BOTH transport shapes, index-aligned:
/// the J-003 PDS record view and the opaque-instance record (verbatim
/// lexicon-JSON blob keyed by its Rust-minted CID + committed manifest entry).
pub struct PeerInstanceRecords {
    pub pds_records: Vec<FakePeerRecord>,
    pub instance_records: Vec<PreloadedRecord>,
    pub pubkey_hex: String,
}

/// Build `count` distinct REAL-signed claims authored by `peer_did` (same
/// crypto as [`build_verifiable_peer_records_with_objects`]) in both shapes.
pub fn build_verifiable_peer_instance_records(
    peer_did: &str,
    peer_seed: [u8; 32],
    count: usize,
) -> PeerInstanceRecords {
    let objects: Vec<String> = (0..count)
        .map(|i| format!("org.openlore.philosophy.cross-instance-{i}"))
        .collect();
    let object_refs: Vec<&str> = objects.iter().map(String::as_str).collect();
    let (pds_records, pubkey_hex) =
        build_verifiable_peer_records_with_objects(peer_did, peer_seed, &object_refs);
    let instance_records = pds_records.iter().map(instance_record_of).collect();
    PeerInstanceRecords {
        pds_records,
        instance_records,
        pubkey_hex,
    }
}

/// A peer PDS record as the opaque instance holds it after the peer's own
/// `publish push`: the verbatim lexicon-JSON bytes under the CID + the
/// manifest v1 display entry.
pub fn instance_record_of(record: &FakePeerRecord) -> PreloadedRecord {
    let body = &record.body;
    PreloadedRecord {
        cid: record.rkey.clone(),
        bytes: serde_json::to_vec(body).expect("peer record body serializes"),
        manifest_entry: serde_json::json!({
            "cid": record.rkey,
            "author_did": body["author"],
            "subject": body["subject"],
            "predicate": body["predicate"],
            "object": body["object"],
            "confidence": body["confidence"],
            "composed_at": body["composedAt"],
        }),
    }
}

/// A byte-DIVERGENT copy of `record`: same key and manifest entry, but the
/// stored bytes carry a different `confidence` — so a Rust recompute of the
/// returned bytes yields a CID different from the key it is listed under.
pub fn byte_divergent(record: &PreloadedRecord) -> PreloadedRecord {
    let mut body: serde_json::Value =
        serde_json::from_slice(&record.bytes).expect("instance record is JSON");
    body["confidence"] = serde_json::json!(0.123);
    PreloadedRecord {
        bytes: serde_json::to_vec(&body).expect("divergent body serializes"),
        ..record.clone()
    }
}

/// Given: `env`'s user subscribed to `peer_did` through the REAL `peer add`
/// and pulled `earlier` of the peer's claims through the shipped J-003 PDS
/// transport, back when the peer's DID resolved to a bsky PDS. Asserts the
/// precondition; the PDS double is released afterwards (the peer has since
/// moved to her own instance).
pub fn subscribe_and_pull_earlier_from_pds(
    env: &TestEnv,
    peer_did: &str,
    earlier: Vec<FakePeerRecord>,
    peer_pubkey_hex: &str,
) {
    let expected = earlier.len();
    let pds = PeerPds::for_peer(peer_did, earlier);
    let added = run_openlore_with_peer_resolver(
        env,
        &["peer", "add", peer_did],
        peer_did,
        pds.endpoint_url(),
    );
    assert_eq!(
        added.status, 0,
        "peer add precondition must succeed;\n--- stdout ---\n{}\n--- stderr ---\n{}",
        added.stdout, added.stderr
    );
    let pulled = run_openlore_pull(
        env,
        &["peer", "pull"],
        peer_did,
        pds.endpoint_url(),
        peer_pubkey_hex,
    );
    assert_eq!(
        pulled.status, 0,
        "earlier PDS pull precondition must succeed;\n--- stdout ---\n{}\n--- stderr ---\n{}",
        pulled.stdout, pulled.stderr
    );
    assert_peer_claims_attributed_to(env, peer_did, expected);
}

/// Given: `env`'s user subscribed to `peer_did` through the REAL `peer add`,
/// with the peer's DID resolving to `instance`.
pub fn subscribe_to_peer_instance(env: &TestEnv, peer_did: &str, instance: &FakeInstance) {
    let added = run_openlore_with_peer_resolver(
        env,
        &["peer", "add", peer_did],
        peer_did,
        instance.endpoint_url(),
    );
    assert_eq!(
        added.status, 0,
        "peer add precondition must succeed;\n--- stdout ---\n{}\n--- stderr ---\n{}",
        added.stdout, added.stderr
    );
}

/// Port-exposed observable `peer_storage.claims`: every `peer_claims` row as
/// `(cid, author_did)`, sorted by CID.
pub fn peer_claim_rows(env: &TestEnv) -> Vec<(String, String)> {
    query_local_store(
        env,
        "peer claim rows",
        "SELECT cid, author_did FROM peer_claims ORDER BY cid",
        string_pair,
    )
}

/// The universe slot naming the peer-claims row count attributed to `did`.
pub fn peer_row_count_slot(did: &str) -> String {
    format!("peer_storage.claims.row_count_by_author[{did}]")
}

/// Capture the CI-1 / CI-4 universe (CM-E) over port-exposed observables:
/// the peer-claims rows attributed to `peer_did`, and the user's OWN
/// `author_claims` row count + CID set.
pub fn capture_cross_instance_pull_universe(
    env: &TestEnv,
    peer_did: &str,
) -> HashMap<String, String> {
    let attributed = peer_claim_rows(env)
        .iter()
        .filter(|(_, author)| author == peer_did)
        .count();
    let own_cids = local_claim_cids(env);
    HashMap::from([
        (peer_row_count_slot(peer_did), attributed.to_string()),
        (
            "author_claims.row_count".to_string(),
            own_cids.len().to_string(),
        ),
        ("author_claims.cids".to_string(), format!("{own_cids:?}")),
    ])
}

/// The CI-1 / CI-4 universe slot names (port-exposed).
pub fn cross_instance_pull_universe(peer_did: &str) -> HashSet<String> {
    HashSet::from([
        peer_row_count_slot(peer_did),
        "author_claims.row_count".to_string(),
        "author_claims.cids".to_string(),
    ])
}

/// The test-side oracle: the CID Rust recomputes from record bytes an
/// instance returned (lexicon decode re-canonicalizes through claim-domain),
/// and the bare DID of the author the bytes were signed as.
pub fn recompute_record(bytes: &[u8]) -> (String, String) {
    let wire: serde_json::Value = serde_json::from_slice(bytes).expect("record bytes are JSON");
    let signed = lexicon::decode_signed_claim(&wire).expect("record bytes are a signed claim");
    let author = signed.unsigned.author_did.0;
    let bare = author
        .split_once('#')
        .map_or(author.as_str(), |(did, _)| did)
        .to_string();
    (signed.signature.signed_cid.0, bare)
}

/// Universe-bound: the instance served `GET /records/<cid>` for `cid` — the
/// record's bytes crossed the opaque read.
pub fn assert_instance_served_record(instance: &FakeInstance, cid: &str) {
    let path = format!("/records/{cid}");
    assert!(
        instance
            .recorded_requests()
            .iter()
            .any(|r| r.method == "GET" && r.path == path),
        "expected the pull to read {path} through the opaque transport; requests: {:?}",
        instance
            .recorded_requests()
            .iter()
            .map(|r| format!("{} {}", r.method, r.path))
            .collect::<Vec<_>>()
    );
}

/// Universe-bound: the peer instance was only ever READ (every request a
/// `GET`) — the pull holds no write capability toward it.
pub fn assert_peer_instance_only_read(instance: &FakeInstance) {
    let writes = write_requests(instance);
    assert!(
        writes.is_empty(),
        "a peer pull must never write to the peer's instance; got {writes:?}"
    );
}
