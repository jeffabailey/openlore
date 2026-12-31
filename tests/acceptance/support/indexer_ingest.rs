use super::*;

// =============================================================================
// Slice-05 walking-skeleton beat-1 harness (step 03-01; AV-1).
//
// The AV-1 scenario drives the REAL `openlore-indexer ingest` binary against a
// FAKE network ingest source (a localhost HTTP fixture serving the ATProto
// `com.atproto.repo.listRecords` surface) + the slice-03 PLC pubkey seam, into
// a REAL separate `index.duckdb`. The bodies below are what AV-1 needs; the
// search-side helpers (`seed_network_index`/`IndexerHandle`) stay `todo!()`
// (AV-8+ own them).
//
// The HTTP fixture is hand-rolled over `std::net::TcpListener` (one fixed
// `listRecords` response) rather than `hyper`, because the cli test target's
// dev-deps do NOT include `hyper`/`http-body-util` (only the `openlore-test-
// support` crate links those, via its own `serve_http` methods). A bounded
// single-route HTTP/1.1 fixture is the thinnest path that keeps the real
// `reqwest`-based ingest adapter exercising real network I/O (DD-AV-2 / the
// Architecture-of-Reference fake-for-external rule). Mirrors the slice-03
// `PeerPds` runtime-ownership shape (RAII shutdown on drop).
// =============================================================================

/// The ATProto auth-scoped/private read surface the public-data-only indexer must
/// NEVER call (the AV-7 tripwire). `getRepo` is the canonical "give me the whole
/// repo including non-public records" sync endpoint; an auth-scoped `listRecords`
/// would carry an `Authorization` header. Either is a public-data-only violation.
pub(crate) const AUTH_SCOPED_TRIPWIRE_PATH: &str = "/xrpc/com.atproto.sync.getRepo";

/// One request the [`FakeIngestServer`] received, projected to the
/// public-data-only observable surface (AV-7): the request-target path and
/// whether the request carried an `Authorization` header. NEVER any claim
/// content — the universe is "which endpoints did the indexer touch, and did it
/// authenticate", not "what did it read".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordedIngestRequest {
    /// The request-target (e.g. `/xrpc/com.atproto.repo.listRecords?...`).
    pub path: String,
    /// `true` iff the request carried an `Authorization` header (the marker of
    /// an authenticated / auth-scoped read — forbidden, WD-105 / I-AV-4).
    pub had_authorization_header: bool,
}

impl RecordedIngestRequest {
    /// Whether this request hit the PUBLIC `listRecords` surface.
    pub fn is_public_list_records(&self) -> bool {
        self.path.starts_with("/xrpc/com.atproto.repo.listRecords")
    }

    /// Whether this request hit the auth-scoped/private tripwire surface.
    pub fn is_auth_scoped(&self) -> bool {
        self.path.starts_with(AUTH_SCOPED_TRIPWIRE_PATH)
    }
}

/// A bounded localhost HTTP fixture that serves the ATProto
/// `com.atproto.repo.listRecords` surface for a fixed set of fixture records.
///
/// Owns a background acceptor thread bound to an OS-assigned `127.0.0.1:0`
/// port; the URL is read back via [`FakeIngestServer::source_url`] and wired
/// into the `openlore-indexer` subprocess. Dropping the handle signals the
/// acceptor to stop — RAII per-scenario isolation (mirrors `PeerPds`).
///
/// ## Public-data-only request recording (AV-7 / WD-105)
///
/// Every request the acceptor receives is recorded into a shared
/// `Vec<RecordedIngestRequest>` (path + presence of an `Authorization` header),
/// observable after the ingest pass via [`FakeIngestServer::recorded_requests`].
/// [`FakeIngestServer::start_with_private_tripwire`] additionally hosts an
/// auth-scoped/private surface ([`AUTH_SCOPED_TRIPWIRE_PATH`]) that WOULD serve a
/// private record if the indexer ever called it — the AV-7 tripwire. A
/// public-data-only indexer hits ONLY the public `listRecords` path, with NO
/// `Authorization` header, and NEVER the tripwire.
pub struct FakeIngestServer {
    base_url: String,
    shutdown: std::sync::Arc<std::sync::atomic::AtomicBool>,
    /// Every request the acceptor has received (path + Authorization presence) —
    /// the AV-7 public-data-only universe. Shared with the acceptor thread.
    recorded: std::sync::Arc<std::sync::Mutex<Vec<RecordedIngestRequest>>>,
    join: Option<std::thread::JoinHandle<()>>,
    /// The repo DIDs the public records live in (from their `at://` URIs),
    /// comma-separated — what the indexer is told to enumerate (DWD-9).
    repo_dids: String,
    /// A hermetic PLC directory that 404s every DID: each repo DID is then
    /// unresolvable and read through this source as the indexer's fallback
    /// (relay origin, ADR-077) — never the live `plc.directory`.
    directory: openlore_test_support::FakeAtprotoNetwork,
}

impl FakeIngestServer {
    /// Host `specs` (materialized to wire records via the REAL crypto in
    /// `RawRecordSpec::into_raw_record`) on a localhost `listRecords` surface.
    /// The adversarial postures are hosted VERBATIM — the indexer's gate, not
    /// this fixture, rejects them.
    ///
    /// No auth-scoped tripwire is hosted: a request to any path OTHER than the
    /// public `listRecords` surface returns 404 (AV-1..6 only PULL the public
    /// surface). Requests are still recorded so [`Self::recorded_requests`] is
    /// always observable.
    pub fn start(specs: Vec<openlore_test_support::RawRecordSpec>) -> Self {
        Self::start_inner(specs, Vec::new())
    }

    /// Host `public_specs` on the PUBLIC `listRecords` surface AND `private_specs`
    /// on the auth-scoped/private tripwire surface ([`AUTH_SCOPED_TRIPWIRE_PATH`])
    /// — the AV-7 public-data-only fixture (WD-105 / I-AV-4).
    ///
    /// The tripwire is a live route that WOULD serve the private records if the
    /// indexer ever called it; AV-7 asserts (via [`Self::recorded_requests`]) that
    /// the indexer hit ONLY the public surface with NO `Authorization` header and
    /// NEVER the tripwire — so the private records never enter the index.
    pub fn start_with_private_tripwire(
        public_specs: Vec<openlore_test_support::RawRecordSpec>,
        private_specs: Vec<openlore_test_support::RawRecordSpec>,
    ) -> Self {
        Self::start_inner(public_specs, private_specs)
    }

    fn start_inner(
        public_specs: Vec<openlore_test_support::RawRecordSpec>,
        private_specs: Vec<openlore_test_support::RawRecordSpec>,
    ) -> Self {
        use std::io::{Read, Write};
        use std::net::TcpListener;
        use std::sync::atomic::Ordering;

        // Materialize the public + private `listRecords`-shaped JSON bodies ONCE
        // at construction (deterministic; no per-request work).
        let public_body = list_records_body(public_specs);
        let private_body = list_records_body(private_specs);
        let repo_dids = repo_dids_of(&public_body);

        let listener =
            TcpListener::bind("127.0.0.1:0").expect("FakeIngestServer: bind 127.0.0.1:0");
        listener
            .set_nonblocking(true)
            .expect("FakeIngestServer: set_nonblocking");
        let local_addr = listener.local_addr().expect("FakeIngestServer: local_addr");
        let base_url = format!("http://{local_addr}");

        let shutdown = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let shutdown_for_thread = std::sync::Arc::clone(&shutdown);
        let recorded = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let recorded_for_thread = std::sync::Arc::clone(&recorded);

        let join = std::thread::Builder::new()
            .name("fake-ingest-source".to_string())
            .spawn(move || {
                let ok_response = |body: &str| {
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n\
                         Content-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    )
                };
                while !shutdown_for_thread.load(Ordering::SeqCst) {
                    match listener.accept() {
                        Ok((mut stream, _peer)) => {
                            // The listener is non-blocking (to poll the shutdown
                            // flag), but the ACCEPTED stream inherits non-blocking
                            // mode on some platforms (macOS). Force it BLOCKING so
                            // we reliably read the full request header block before
                            // routing — a partial/empty read would otherwise parse
                            // an empty path and misroute (the flake root cause).
                            let _ = stream.set_nonblocking(false);
                            let request = read_http_request_head(&mut stream);
                            let path = request
                                .lines()
                                .next()
                                .and_then(|line| line.split_whitespace().nth(1))
                                .unwrap_or_default()
                                .to_string();
                            let had_authorization_header = request.lines().any(|line| {
                                line.to_ascii_lowercase().starts_with("authorization:")
                            });
                            if let Ok(mut log) = recorded_for_thread.lock() {
                                log.push(RecordedIngestRequest {
                                    path: path.clone(),
                                    had_authorization_header,
                                });
                            }

                            // Route on the path: the auth-scoped tripwire serves
                            // the private body (it WOULD leak if the indexer ever
                            // called it — the AV-7 tripwire); EVERY other request
                            // (the public listRecords surface, and the empty-path
                            // fallback for an unparseable read) serves the public
                            // body. The indexer only legitimately PULLs the public
                            // listRecords surface, so the public body is the safe
                            // default — never a 404 that would spuriously fail a
                            // healthy PULL under parallel load.
                            let response = if path.starts_with(AUTH_SCOPED_TRIPWIRE_PATH) {
                                ok_response(&private_body)
                            } else {
                                ok_response(&listing_of_requested_repo(&public_body, &path))
                            };
                            let _ = stream.write_all(response.as_bytes());
                            let _ = stream.flush();
                        }
                        Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                            std::thread::sleep(std::time::Duration::from_millis(5));
                        }
                        Err(_) => return,
                    }
                }
            })
            .expect("FakeIngestServer: spawn acceptor thread");

        Self {
            base_url,
            shutdown,
            recorded,
            join: Some(join),
            repo_dids,
            directory: openlore_test_support::FakeAtprotoNetwork::directory_only(),
        }
    }

    /// The hermetic PLC directory the indexer resolves repo DIDs against
    /// (wired via `OPENLORE_INDEXER_PLC_ENDPOINT`); it knows no DID.
    pub fn directory_url(&self) -> &str {
        self.directory.directory_url()
    }

    /// The comma-separated repo DIDs the hosted public records live in.
    pub fn repo_dids(&self) -> &str {
        &self.repo_dids
    }

    /// The `http://127.0.0.1:<port>` base URL the indexer's ingest adapter PULLs
    /// `listRecords` from (wired via `OPENLORE_INDEXER_SOURCE_URL`).
    pub fn source_url(&self) -> &str {
        &self.base_url
    }

    /// Every request the fixture received during the ingest pass (path +
    /// Authorization presence). The AV-7 public-data-only observable surface —
    /// inspect after the ingest pass to prove the indexer touched ONLY the public
    /// `listRecords` surface with NO `Authorization` header and NEVER the
    /// auth-scoped tripwire. Returns a snapshot (the lock is not held).
    pub fn recorded_requests(&self) -> Vec<RecordedIngestRequest> {
        self.recorded
            .lock()
            .map(|log| log.clone())
            .unwrap_or_default()
    }

    /// The number of requests that hit the auth-scoped/private tripwire surface
    /// ([`AUTH_SCOPED_TRIPWIRE_PATH`]). MUST be zero for a public-data-only
    /// indexer (WD-105 / I-AV-4).
    pub fn auth_scoped_call_count(&self) -> usize {
        self.recorded_requests()
            .iter()
            .filter(|r| r.is_auth_scoped())
            .count()
    }
}

/// Read an HTTP/1.1 request's head (request line + headers, up to the blank
/// `\r\n\r\n`) from a BLOCKING stream. Robust against the request arriving in
/// multiple TCP segments under parallel load — we keep reading until the header
/// terminator is seen (or the peer closes / a bounded cap is hit), so the
/// request-target path + the `Authorization` header are reliably parsed. Returns
/// the decoded head as a `String`. (We only inspect the head; the request body —
/// `listRecords`/`getRepo` are GETs — is irrelevant.)
pub(crate) fn read_http_request_head(stream: &mut std::net::TcpStream) -> String {
    use std::io::Read;
    let mut acc: Vec<u8> = Vec::with_capacity(1024);
    let mut chunk = [0u8; 1024];
    // Cap total reads so a malformed peer can never wedge the acceptor thread.
    for _ in 0..16 {
        match stream.read(&mut chunk) {
            Ok(0) => break, // peer closed
            Ok(n) => {
                acc.extend_from_slice(&chunk[..n]);
                if acc.windows(4).any(|w| w == b"\r\n\r\n") {
                    break; // full header block received
                }
            }
            Err(_) => break,
        }
    }
    String::from_utf8_lossy(&acc).into_owned()
}

/// The distinct repo DIDs (first-seen order) of a `listRecords` body's
/// `at://<did>/<collection>/<rkey>` URIs, comma-separated.
pub(crate) fn repo_dids_of(list_records_body: &str) -> String {
    let body: serde_json::Value = serde_json::from_str(list_records_body).unwrap_or_default();
    let mut dids: Vec<String> = Vec::new();
    for record in body["records"].as_array().into_iter().flatten() {
        let repo = record["uri"]
            .as_str()
            .and_then(|uri| uri.strip_prefix("at://"))
            .and_then(|rest| rest.split('/').next())
            .unwrap_or_default()
            .to_string();
        if !repo.is_empty() && !dids.contains(&repo) {
            dids.push(repo);
        }
    }
    dids.join(",")
}

/// What a real `listRecords` answers: only the records of the `repo=` the
/// request names (every record when the request names none).
pub(crate) fn listing_of_requested_repo(list_records_body: &str, path: &str) -> String {
    let requested = path
        .split_once('?')
        .map(|(_, query)| query)
        .unwrap_or_default()
        .split('&')
        .find_map(|pair| pair.strip_prefix("repo="))
        .map(|repo| repo.replace("%3A", ":").replace("%3a", ":"));
    let Some(repo) = requested else {
        return list_records_body.to_string();
    };
    let mut body: serde_json::Value = serde_json::from_str(list_records_body).unwrap_or_default();
    if let Some(records) = body["records"].as_array_mut() {
        let prefix = format!("at://{repo}/");
        records.retain(|record| {
            record["uri"]
                .as_str()
                .is_some_and(|uri| uri.starts_with(&prefix))
        });
    }
    body.to_string()
}

/// Materialize a `listRecords`-shaped JSON body from `specs` (each run through
/// the REAL crypto via `RawRecordSpec::into_raw_record`). Shared by the public +
/// private surfaces of [`FakeIngestServer`].
pub(crate) fn list_records_body(specs: Vec<openlore_test_support::RawRecordSpec>) -> String {
    let records: Vec<serde_json::Value> = specs
        .into_iter()
        .map(|spec| raw_record_to_list_records_view(&spec.into_raw_record()))
        .collect();
    serde_json::json!({
        "records": records,
        "cursor": serde_json::Value::Null,
    })
    .to_string()
}

impl Drop for FakeIngestServer {
    fn drop(&mut self) {
        self.shutdown
            .store(true, std::sync::atomic::Ordering::SeqCst);
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

/// Serialize a `ports::RawRecord` into the ATProto `listRecords` record view
/// (`{uri, cid, value}`) the indexer's ingest adapter parses. `value` is the
/// lexicon claim JSON (`author`/`composedAt`/nested `signature:{kid,alg,sig}`);
/// `cid` echoes the published CID so the adapter's recompute-vs-published gate
/// has the published value (the SAME wire shape the slice-03 peer PDS uses).
pub fn raw_record_to_list_records_view(record: &ports::RawRecord) -> serde_json::Value {
    let claim = &record.raw_payload.unsigned;
    let sig = &record.raw_payload.signature;
    let references: Vec<serde_json::Value> = claim
        .references
        .iter()
        .map(|r| {
            serde_json::json!({
                "type": reference_type_wire(r.ref_type),
                "cid": r.cid.0,
            })
        })
        .collect();
    let value = serde_json::json!({
        "subject": claim.subject,
        "predicate": claim.predicate,
        "object": claim.object,
        "evidence": claim.evidence,
        "confidence": confidence_as_f64(&claim.confidence),
        "author": claim.author_did.0,
        "composedAt": claim.composed_at,
        "references": references,
        "signature": {
            "kid": sig.verification_method,
            "alg": "EdDSA",
            "sig": base64url_no_pad(&sig.signature_bytes),
        }
    });
    serde_json::json!({
        "uri": format!("at://{}/org.openlore.claim/{}", bare_repo_did(&claim.author_did.0), record.published_cid.0),
        "cid": record.published_cid.0,
        "value": value,
    })
}

/// The repo DID an app-signed author identity lives in: the DID without its
/// `#fragment` (`did:plc:priya-test#org.openlore.application` → `did:plc:priya-test`).
/// The record's author keeps its fragment; repos and `at://` URIs never carry one.
pub(crate) fn bare_repo_did(author: &str) -> &str {
    author.split('#').next().unwrap_or(author)
}

/// Map a `claim_domain::ReferenceType` to its lexicon wire token.
pub(crate) fn reference_type_wire(ref_type: claim_domain::ReferenceType) -> &'static str {
    match ref_type {
        claim_domain::ReferenceType::Retracts => "retracts",
        claim_domain::ReferenceType::Corrects => "corrects",
        claim_domain::ReferenceType::Counters => "counters",
        claim_domain::ReferenceType::Supersedes => "supersedes",
    }
}

/// Read the numeric confidence out of the domain `Confidence` wrapper via its
/// transparent serde representation (the inner field is crate-private; the same
/// trick the fixtures + the pure ingest gate use).
pub(crate) fn confidence_as_f64(confidence: &claim_domain::Confidence) -> f64 {
    serde_json::to_value(confidence)
        .ok()
        .and_then(|v| v.as_f64())
        .expect("Confidence serializes transparently as a JSON number")
}

/// Path to the indexer's SEPARATE `index.duckdb` for this scenario, under
/// `env.home` (the indexer's own data dir — NOT the user's `openlore.duckdb`).
pub fn index_duckdb_path(env: &TestEnv) -> PathBuf {
    env.home
        .join(".local")
        .join("share")
        .join("openlore-indexer")
        .join("index.duckdb")
}

/// Run `openlore-indexer <args>` (the SECOND binary) against a fake ingest
/// `source_url` + the slice-03 PLC pubkey seam(s) for `pubkey_seams`
/// (`(did, pubkey_hex)`), writing its index to [`index_duckdb_path`].
///
/// The indexer reads its config from env-var seams (the test analog of its
/// `config.toml`, mirroring the CLI's `OPENLORE_*` seams):
///   - `OPENLORE_INDEXER_INDEX_PATH`  — the SEPARATE `index.duckdb` path;
///   - `OPENLORE_INDEXER_SOURCE_URL`  — the fake `listRecords` source URL;
///   - `OPENLORE_PEER_PUBKEY_HEX_<did>` — the per-DID verify-key seam (slice-03).
pub fn run_openlore_indexer_with_source(
    env: &TestEnv,
    args: &[&str],
    source: &FakeIngestServer,
    pubkey_seams: &[(&str, &str)],
) -> CliOutcome {
    let bin = resolve_workspace_bin("openlore-indexer");
    let mut cmd = Command::new(&bin);
    cmd.args(args)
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
        // The source is the FALLBACK: the hermetic directory knows no repo DID,
        // so every DID is read through it (relay origin, ADR-077).
        .env("OPENLORE_INDEXER_SOURCE_URL", source.source_url())
        .env("OPENLORE_INDEXER_PLC_ENDPOINT", source.directory_url())
        .env("OPENLORE_INDEXER_REPO_DIDS", source.repo_dids())
        .env("PATH", std::env::var("PATH").unwrap_or_default());
    for (did, pubkey_hex) in pubkey_seams {
        cmd.env(peer_pubkey_env_var(did), pubkey_hex);
    }
    let output = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .unwrap_or_else(|e| panic!("spawn openlore-indexer at {bin:?}: {e}"));
    CliOutcome {
        status: output.status.code().unwrap_or(-1),
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
    }
}

/// Run `openlore-indexer <args>` against a substrate whose fsync is a SILENT
/// NO-OP — the container substrate lie (DESIGN §6.3). The index store's
/// fsync-honesty probe MUST detect the lie and REFUSE to start.
///
/// We cannot reliably mount a real tmpfs/overlayfs/DrvFs across CI + macOS +
/// Linux, so the substrate lie is injected through a seam the index-store probe
/// honors: `OPENLORE_INDEXER_FORCE_FSYNC_NOOP=1` makes the probe treat the
/// durability medium as a fsync no-op (the SAME pragmatic limitation the
/// slice-01 `adapter-duckdb` fsync probe documents inline — userspace cannot
/// fully detect a kernel-side silent no-op without kernel cooperation). The
/// REAL fsync round-trip arm still runs; this seam only forces the no-op verdict
/// the probe would reach on a lying substrate.
///
/// Mirrors [`run_openlore_indexer_with_source`]'s clean-env discipline; the
/// `source_url` is wired so a wiring construction never fails for the wrong
/// reason (the probe, not the source, drives the refusal).
pub fn run_openlore_indexer_with_fsync_lying_store(
    env: &TestEnv,
    args: &[&str],
    source_url: &str,
) -> CliOutcome {
    let bin = resolve_workspace_bin("openlore-indexer");
    // A hermetic directory that knows no DID — never the live plc.directory.
    let directory = openlore_test_support::FakeAtprotoNetwork::directory_only();
    let output = Command::new(&bin)
        .args(args)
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
        .env("OPENLORE_INDEXER_SOURCE_URL", source_url)
        .env("OPENLORE_INDEXER_PLC_ENDPOINT", directory.directory_url())
        // The substrate lie: force the index-store fsync-honesty probe to reach
        // the no-op verdict (storage.fsync_unhonored) it would reach on a real
        // tmpfs/overlayfs/DrvFs durability no-op.
        .env("OPENLORE_INDEXER_FORCE_FSYNC_NOOP", "1")
        .env("PATH", std::env::var("PATH").unwrap_or_default())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .unwrap_or_else(|e| panic!("spawn openlore-indexer at {bin:?}: {e}"));
    CliOutcome {
        status: output.status.code().unwrap_or(-1),
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
    }
}

/// Parse the single `health.startup.refused` event from an indexer's stderr (the
/// DevOps observability contract: one structured JSON line per startup refusal).
/// Returns the parsed JSON value so AV-6 can assert on the `reason` +
/// `structured.event` fields. Panics with the full stderr if no such event is
/// present (a refusal that emits no `health.startup.refused` is itself a failure).
///
/// Port-exposed surface: the `health.startup.refused` event, NOT any internal
/// probe-struct field. Mirrors the AV-3 `indexer.ingest.rejected` line-scan.
pub fn parse_health_startup_refused(outcome: &CliOutcome) -> serde_json::Value {
    outcome
        .stderr
        .lines()
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
        .find(|event| event["event"] == "health.startup.refused")
        .unwrap_or_else(|| {
            panic!(
                "expected a health.startup.refused event in stderr; got:\n--- stdout ---\n{}\n\
                 --- stderr ---\n{}",
                outcome.stdout, outcome.stderr
            )
        })
}

/// Universe-bound: "the indexer ran NO ingest pass and served NO query — its
/// SEPARATE `index.duckdb` holds ZERO indexed rows (or was never created)".
/// Port-exposed name: `index_storage.indexed_claims.row_count` (== 0).
///
/// The wire → probe → use proof (ADR-009): a startup refusal must happen BEFORE
/// any ingest/serve work, so the index must be empty. Absent (never created) is
/// the strongest form of "no work"; a present-but-empty `indexed_claims` table
/// also proves no row was indexed. Any indexed row is a wire→use-without-probe
/// violation. Test-support is the only place raw SQL is acceptable.
pub fn assert_indexer_did_no_work(env: &TestEnv) {
    let db_path = index_duckdb_path(env);
    if !db_path.exists() {
        // Never created — the refusal happened before the store was opened/written.
        return;
    }
    let conn = duckdb::Connection::open(&db_path).unwrap_or_else(|err| {
        panic!(
            "open index.duckdb at {} for AV-6 no-work assertion: {err}",
            db_path.display()
        )
    });
    // The table may not exist if the refusal happened before migrations; treat a
    // missing table as zero work too.
    let indexed: i64 = conn
        .query_row("SELECT count(*) FROM indexed_claims", [], |r| r.get(0))
        .unwrap_or(0);
    assert_eq!(
        indexed, 0,
        "wire → probe → use (ADR-009): the indexer must REFUSE to start BEFORE any \
         ingest pass — index.duckdb must hold ZERO indexed_claims rows, but found \
         {indexed}. A failing probe must do NO work."
    );
}
