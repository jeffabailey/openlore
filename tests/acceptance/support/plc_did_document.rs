use super::*;

// =============================================================================
// Slice-05 (step 03-04; AV-4) — the REAL `z6Mk` PLC DID-document resolver fixture.
//
// The AV-4 gold path proves the indexer decodes the author's verification key via
// the production `claim_domain::decode_ed25519_multibase` path (NOT the slice-03
// `OPENLORE_PEER_PUBKEY_HEX_<did>` env seam). To exercise the REAL decode the
// indexer must resolve a DID document carrying a REAL `z6Mk...` value: this
// fixture serves the W3C DID document (with the `#org.openlore.application`
// verification method's real `publicKeyMultibase`) at `GET /<did>`, the canonical
// PLC-directory shape (ADR-026 §"Resolve the DID document"). The indexer is
// pointed at this fixture via `OPENLORE_INDEXER_PLC_ENDPOINT`; the env seam stays
// UNSET so a seam-only impl could NOT resolve (a seam-only pass is impossible by
// construction).
//
// Hand-rolled over `std::net::TcpListener` (same rationale as `FakeIngestServer`:
// the cli test target's dev-deps do not include `hyper`). It branches on the
// request path so each hosted DID resolves to its own DID document. RAII shutdown
// on drop mirrors `FakeIngestServer` / `PeerPds`.
// =============================================================================

/// A bounded localhost HTTP fixture that serves W3C DID documents (each carrying a
/// REAL `z6Mk...` `publicKeyMultibase`) at the PLC-directory path `GET /<did>`.
///
/// Owns a background acceptor thread bound to an OS-assigned `127.0.0.1:0` port;
/// the URL is read back via [`FakePlcResolver::endpoint_url`] and wired into the
/// `openlore-indexer` subprocess via `OPENLORE_INDEXER_PLC_ENDPOINT`. Dropping the
/// handle signals the acceptor to stop — RAII per-scenario isolation.
pub struct FakePlcResolver {
    base_url: String,
    shutdown: std::sync::Arc<std::sync::atomic::AtomicBool>,
    join: Option<std::thread::JoinHandle<()>>,
}

impl FakePlcResolver {
    /// Host the real-`z6Mk` DID document(s) for `dids` (each derived via the
    /// deterministic `FixtureKeypair`), serving each at `GET /<did>`.
    pub fn start(dids: &[&str]) -> Self {
        use std::io::Write;
        use std::net::TcpListener;
        use std::sync::atomic::Ordering;

        // Materialize, ONCE at construction, a map from request path (`/<did>`)
        // to the canonical DID-document JSON body carrying the real z6Mk value.
        let docs: std::collections::HashMap<String, String> = dids
            .iter()
            .map(|did| {
                let fixture = openlore_test_support::did_doc_for(did);
                let body = did_document_json(&fixture);
                (format!("/{did}"), body)
            })
            .collect();

        let listener = TcpListener::bind("127.0.0.1:0").expect("FakePlcResolver: bind 127.0.0.1:0");
        listener
            .set_nonblocking(true)
            .expect("FakePlcResolver: set_nonblocking");
        let local_addr = listener.local_addr().expect("FakePlcResolver: local_addr");
        let base_url = format!("http://{local_addr}");

        let shutdown = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let shutdown_for_thread = std::sync::Arc::clone(&shutdown);

        let join = std::thread::Builder::new()
            .name("fake-plc-resolver".to_string())
            .spawn(move || {
                while !shutdown_for_thread.load(Ordering::SeqCst) {
                    match listener.accept() {
                        Ok((mut stream, _peer)) => {
                            // The listener is non-blocking (to poll the shutdown
                            // flag), but the ACCEPTED stream inherits non-blocking
                            // mode on some platforms (macOS). Force it BLOCKING so
                            // we reliably read the full HTTP request head until
                            // `\r\n\r\n` before routing — a partial/empty read
                            // would otherwise parse an empty path and return 404.
                            let _ = stream.set_nonblocking(false);
                            let request = read_http_request_head(&mut stream);
                            // Parse the request-target out of the request line
                            // (`GET /<did> HTTP/1.1`). The path is percent-encoded
                            // by the client (DIDs carry `:`), so decode it before
                            // looking it up.
                            let path = request
                                .lines()
                                .next()
                                .and_then(|line| line.split_whitespace().nth(1))
                                .map(percent_decode_path)
                                .unwrap_or_default();
                            let response = match docs.get(&path) {
                                Some(body) => format!(
                                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n\
                                     Content-Length: {}\r\nConnection: close\r\n\r\n{}",
                                    body.len(),
                                    body
                                ),
                                None => "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\
                                     Connection: close\r\n\r\n"
                                    .to_string(),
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
            .expect("FakePlcResolver: spawn acceptor thread");

        Self {
            base_url,
            shutdown,
            join: Some(join),
        }
    }

    /// The `http://127.0.0.1:<port>` base URL the indexer resolves DID documents
    /// from (wired via `OPENLORE_INDEXER_PLC_ENDPOINT`).
    pub fn endpoint_url(&self) -> &str {
        &self.base_url
    }
}

impl Drop for FakePlcResolver {
    fn drop(&mut self) {
        self.shutdown
            .store(true, std::sync::atomic::Ordering::SeqCst);
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

/// Render a W3C DID document JSON carrying the fixture's REAL `z6Mk...`
/// `publicKeyMultibase` on the `#org.openlore.application` verification method —
/// the exact shape the production resolve path parses (ADR-026 §"Locate the
/// verification method").
pub(crate) fn did_document_json(fixture: &openlore_test_support::DidDocFixture) -> String {
    serde_json::json!({
        "id": fixture.did,
        "alsoKnownAs": [format!("at://{}.test", short_handle(&fixture.did))],
        "verificationMethod": [{
            "id": fixture.key_id.0,
            "type": "Multikey",
            "controller": fixture.did,
            "publicKeyMultibase": fixture.public_key_multibase,
        }],
        // No `#atproto_pds` service: this fixture serves verification keys only,
        // so the indexer cannot resolve a PDS here and reads the repo through
        // the configured source as its fallback (ADR-077).
    })
    .to_string()
}

/// A short handle stem from a DID (`did:plc:priya-test` → `priya-test`).
pub(crate) fn short_handle(did: &str) -> String {
    did.rsplit(':').next().unwrap_or(did).to_string()
}

/// Decode the `%XX` escapes a client puts in the request-target so DID `:` (and
/// any other reserved char) round-trips back to the raw DID for the lookup.
pub(crate) fn percent_decode_path(path: &str) -> String {
    let bytes = path.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hi = (bytes[i + 1] as char).to_digit(16);
            let lo = (bytes[i + 2] as char).to_digit(16);
            if let (Some(hi), Some(lo)) = (hi, lo) {
                out.push((hi * 16 + lo) as u8);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Run `openlore-indexer <args>` against a fake ingest `source_url` and a fixture
/// PLC resolver `plc_endpoint` — with the slice-03 pubkey seam UNSET (AV-4 gold
/// path). Forces the indexer down the REAL `z6Mk` PLC-document resolve + decode
/// path (a seam-only impl could not resolve any key → would reject every record).
///
/// Mirrors [`run_openlore_indexer_with_source`] but threads
/// `OPENLORE_INDEXER_PLC_ENDPOINT` instead of any `OPENLORE_PEER_PUBKEY_HEX_<did>`
/// seam. `env_clear()` guarantees the seam is absent.
///
/// ## Test-isolation contract (load-bearing under full-workspace `cargo test`)
///
/// `env_clear()` is what keeps the `OPENLORE_PEER_PUBKEY_HEX_<did>` seam UNSET
/// (AV-4's whole point: prove the REAL `z6Mk` PLC decode ran, not the seam). But
/// `env_clear()` ALSO drops the per-scenario `OPENLORE_HOME` — and without it the
/// indexer's `default_index_path()` would fall back to a `OPENLORE_HOME`-anchored
/// (and ultimately CWD-anchored) SHARED default `index.duckdb`, colliding with
/// other cli test binaries' indexer state when many run concurrently. So after
/// `env_clear()` we RE-SET, in this exact order, the per-scenario isolation the
/// indexer needs so it uses its OWN tempdir-backed index — never a shared default:
///   - `OPENLORE_HOME`               → this scenario's `TestEnv` tempdir home;
///   - `OPENLORE_INDEXER_INDEX_PATH` → the scenario's SEPARATE `index.duckdb`
///     under that home (the indexer reads this FIRST, so even if the
///     `OPENLORE_HOME` fallback regressed the index path stays isolated);
///   - `OPENLORE_INDEXER_SOURCE_URL` / `OPENLORE_INDEXER_PLC_ENDPOINT` → this
///     scenario's fake source + fixture PLC resolver.
/// The seam stays UNSET (NOT re-set) — re-introducing it would defeat AV-4.
/// This mirrors [`run_openlore_indexer_with_source`]'s clean-env-plus-isolation
/// discipline. Removing any of these `.env(...)` lines reintroduces the
/// full-workspace flake.
pub fn run_openlore_indexer_with_plc_resolver(
    env: &TestEnv,
    args: &[&str],
    source: &FakeIngestServer,
    plc_endpoint: &str,
) -> CliOutcome {
    let bin = resolve_workspace_bin("openlore-indexer");
    let output = Command::new(&bin)
        .args(args)
        .env_clear()
        // Per-scenario isolation re-set after env_clear() — see the contract above.
        // (The OPENLORE_PEER_PUBKEY_HEX_<did> seam is deliberately NOT re-set.)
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
        .env("OPENLORE_INDEXER_SOURCE_URL", source.source_url())
        .env("OPENLORE_INDEXER_REPO_DIDS", source.repo_dids())
        .env("OPENLORE_INDEXER_PLC_ENDPOINT", plc_endpoint)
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

/// One indexed row, projected from `index.duckdb` for assertions (port-exposed
/// observable surface of the ingest pass — never an internal store struct).
#[derive(Debug, Clone, PartialEq)]
pub struct IndexedRow {
    pub author_did: String,
    pub cid: String,
    pub subject: String,
    pub object: String,
    pub verified_against: String,
}

/// Read every `indexed_claims` row attributed to `author_did` from the
/// indexer's `index.duckdb` (read-only; the AV-1 "is it searchable?" assertion).
/// Test-support is the only place raw SQL is acceptable; production goes through
/// `IndexStorePort`. Returns rows with a NON-`Option` `author_did` (mirrors the
/// type-level anti-merging contract; we SELECT `author_did` explicitly).
pub fn read_indexed_claims_by_object(env: &TestEnv, object: &str) -> Vec<IndexedRow> {
    let db_path = index_duckdb_path(env);
    let conn = duckdb::Connection::open(&db_path).unwrap_or_else(|err| {
        panic!(
            "open index.duckdb at {} for AV-1 searchable assertion: {err}",
            db_path.display()
        )
    });
    let mut stmt = conn
        .prepare(
            "SELECT author_did, cid, subject, object, verified_against \
             FROM indexed_claims WHERE object = ?",
        )
        .unwrap_or_else(|err| panic!("prepare indexed_claims read: {err}"));
    let rows = stmt
        .query_map(duckdb::params![object], |row| {
            Ok(IndexedRow {
                author_did: row.get(0)?,
                cid: row.get(1)?,
                subject: row.get(2)?,
                object: row.get(3)?,
                verified_against: row.get(4)?,
            })
        })
        .unwrap_or_else(|err| panic!("query indexed_claims by object: {err}"));
    rows.map(|r| r.expect("decode indexed_claims row"))
        .collect()
}

/// Read every `indexed_claims` row attributed to `author_did` (the Contributor
/// search dimension) from the indexer's `index.duckdb`. Mirrors
/// [`read_indexed_claims_by_object`] for the AV-3 search-across-every-dimension
/// absence assertion. Test-support is the only place raw SQL is acceptable;
/// production goes through `IndexStorePort::query_by_contributor`.
pub fn read_indexed_claims_by_contributor(env: &TestEnv, author_did: &str) -> Vec<IndexedRow> {
    read_indexed_rows_where(env, "author_did = ?", author_did)
}

/// Read every `indexed_claims` row for `subject` (the Subject search dimension).
/// Mirrors [`read_indexed_claims_by_object`]. Production goes through
/// `IndexStorePort::query_by_subject`.
pub fn read_indexed_claims_by_subject(env: &TestEnv, subject: &str) -> Vec<IndexedRow> {
    read_indexed_rows_where(env, "subject = ?", subject)
}

/// Read EVERY `indexed_claims` CID (no filter) — the universe of what is actually
/// in the index, used by the AV-3 absence assertion to prove the three
/// adversarial CIDs produced NO row.
pub fn read_all_indexed_cids(env: &TestEnv) -> Vec<String> {
    let db_path = index_duckdb_path(env);
    let conn = duckdb::Connection::open(&db_path).unwrap_or_else(|err| {
        panic!(
            "open index.duckdb at {} for AV-3 row-count assertion: {err}",
            db_path.display()
        )
    });
    let mut stmt = conn
        .prepare("SELECT cid FROM indexed_claims")
        .unwrap_or_else(|err| panic!("prepare all-cids read: {err}"));
    let rows = stmt
        .query_map([], |row| row.get::<_, String>(0))
        .unwrap_or_else(|err| panic!("query all indexed cids: {err}"));
    rows.map(|r| r.expect("decode cid")).collect()
}

/// Shared single-bind `indexed_claims` projection used by the dimension readers.
pub(crate) fn read_indexed_rows_where(
    env: &TestEnv,
    where_clause: &str,
    bind: &str,
) -> Vec<IndexedRow> {
    let db_path = index_duckdb_path(env);
    let conn = duckdb::Connection::open(&db_path).unwrap_or_else(|err| {
        panic!(
            "open index.duckdb at {} for AV-3 dimension read: {err}",
            db_path.display()
        )
    });
    let sql = format!(
        "SELECT author_did, cid, subject, object, verified_against \
         FROM indexed_claims WHERE {where_clause}"
    );
    let mut stmt = conn
        .prepare(&sql)
        .unwrap_or_else(|err| panic!("prepare dimension read: {err}"));
    let rows = stmt
        .query_map(duckdb::params![bind], |row| {
            Ok(IndexedRow {
                author_did: row.get(0)?,
                cid: row.get(1)?,
                subject: row.get(2)?,
                object: row.get(3)?,
                verified_against: row.get(4)?,
            })
        })
        .unwrap_or_else(|err| panic!("query indexed_claims by dimension: {err}"));
    rows.map(|r| r.expect("decode indexed_claims row"))
        .collect()
}

/// Universe-bound: "the indexer's `index.duckdb` contains NO table whose name
/// implies a merged / consensus / aggregate / summary projection across authors".
/// Port-exposed name: `index_storage.schema.no_merge_table_present`.
///
/// The load-bearing ABSENCE (WD-103 / I-AV-2): the ADR-025 schema is exactly
/// `indexed_claims` + `indexed_claim_evidence` + `indexed_claim_references` +
/// `index_schema_version` — NONE of which is a cross-author merge. Aggregates
/// (`distinct_author_count`) are composed in the PURE `appview-domain` core at
/// QUERY time, NEVER stored as a merged row. This is the structural complement
/// to the type-level (ports non-`Option` `author_did`) + behavioral (AV-9)
/// anti-merging layers. Introspects the live `information_schema.tables` rather
/// than asserting against a hard-coded allow-list so a future merge table CANNOT
/// slip in unnoticed. Test-support is the only place raw SQL is acceptable.
pub fn assert_no_merged_consensus_table(env: &TestEnv) {
    let db_path = index_duckdb_path(env);
    let conn = duckdb::Connection::open(&db_path).unwrap_or_else(|err| {
        panic!(
            "open index.duckdb at {} for no-merge-schema assertion: {err}",
            db_path.display()
        )
    });
    let mut stmt = conn
        .prepare(
            "SELECT table_name FROM information_schema.tables \
             WHERE table_schema NOT IN ('information_schema', 'pg_catalog')",
        )
        .unwrap_or_else(|err| panic!("prepare schema introspection: {err}"));
    let table_names: Vec<String> = stmt
        .query_map([], |row| row.get::<_, String>(0))
        .unwrap_or_else(|err| panic!("query information_schema.tables: {err}"))
        .map(|r| r.expect("decode table_name"))
        .collect();

    // Any table whose name suggests a cross-author roll-up is forbidden — the
    // absence IS the WD-103 design. Substring match (case-insensitive) so a
    // `claim_consensus` or `author_aggregate` variant is caught too.
    const BANNED_SUBSTRINGS: &[&str] = &["consensus", "merged", "aggregate", "summary"];
    for name in &table_names {
        let lowered = name.to_ascii_lowercase();
        for banned in BANNED_SUBSTRINGS {
            assert!(
                !lowered.contains(banned),
                "anti-merging at ingest (WD-103 / I-AV-2): index.duckdb must contain NO \
                 merge/consensus/aggregate table; found table {name:?} matching banned \
                 substring {banned:?}. The full table set was: {table_names:?}"
            );
        }
    }
}

/// Universe-bound (AV-7 / WD-105 / I-AV-4): "the indexer's ingest pass touched
/// ONLY the PUBLIC `listRecords` surface — every recorded request hit
/// `com.atproto.repo.listRecords` with NO `Authorization` header, the indexer
/// made AT LEAST one such public read, and it NEVER hit the auth-scoped/private
/// tripwire". Port-exposed name: `ingest_source.requests.public_only`.
///
/// This is the ingest-side half of the public-data honesty contract: the indexer
/// reads only the unauthenticated public surface — no auth-scoped read, no
/// Authorization header — so private records can never enter the index. The
/// search-side user-visible banner is AV-10 (`appview_search.rs`).
pub fn assert_ingest_read_public_records_only(source: &FakeIngestServer) {
    let requests = source.recorded_requests();

    // The indexer must actually have pulled the public surface (otherwise the
    // "no auth-scoped call" witness would be vacuously true on a no-op).
    let public_reads = requests
        .iter()
        .filter(|r| r.is_public_list_records())
        .count();
    assert!(
        public_reads >= 1,
        "expected the indexer to PULL the public listRecords surface at least once \
         (public-data-only ingest, WD-105); recorded requests: {requests:?}"
    );

    // EVERY request the indexer made must be the PUBLIC listRecords surface — no
    // auth-scoped/private endpoint was ever called (the tripwire never fired).
    let auth_scoped: Vec<&RecordedIngestRequest> =
        requests.iter().filter(|r| r.is_auth_scoped()).collect();
    assert!(
        auth_scoped.is_empty(),
        "public-data-only violation (WD-105 / I-AV-4): the indexer hit the \
         auth-scoped/private tripwire surface — it must read ONLY the public \
         listRecords surface; offending requests: {auth_scoped:?}"
    );

    // NO request carried an Authorization header — the public surface is read
    // UNAUTHENTICATED (an Authorization header is the marker of an auth-scoped
    // read even against the listRecords path).
    let authenticated: Vec<&RecordedIngestRequest> = requests
        .iter()
        .filter(|r| r.had_authorization_header)
        .collect();
    assert!(
        authenticated.is_empty(),
        "public-data-only violation (WD-105 / I-AV-4): the indexer sent an \
         Authorization header — it must read the public surface UNAUTHENTICATED; \
         offending requests: {authenticated:?}"
    );

    // Every recorded request must be the public surface (defense-in-depth: catches
    // any OTHER non-public path the indexer might reach for).
    for request in &requests {
        assert!(
            request.is_public_list_records(),
            "public-data-only violation (WD-105 / I-AV-4): the indexer reached a \
             non-public endpoint {:?}; it must read ONLY the public listRecords \
             surface",
            request.path
        );
    }
}
