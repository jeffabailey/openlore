use super::*;

/// A sealed test environment.
///
/// Holds an isolated `HOME` so XDG paths (`~/.config/openlore`,
/// `~/.local/share/openlore`) resolve under a temporary directory that
/// auto-cleans on drop.
///
/// One `TestEnv` per scenario. Multiple `TestEnv`s within one test
/// process do NOT share state (parallel-safe).
pub struct TestEnv {
    /// Owning handle to the tempdir; dropped when TestEnv is dropped.
    _tempdir: TempDir,
    /// Temporary HOME for this scenario. Auto-removed when the
    /// `TestEnv` is dropped.
    pub home: PathBuf,
    /// Fake PDS double (replaces `adapter-atproto-pds` for tests).
    pub pds: FakePds,
    /// Fake identity double (replaces `adapter-atproto-did` for tests).
    pub identity: FakeIdentity,
}

impl TestEnv {
    /// Spin up a fresh environment with no `~/.config/openlore` or
    /// `~/.local/share/openlore` directories.
    ///
    /// After `init()` the caller can invoke `openlore` via the
    /// subprocess helpers; the binary will write to `{home}/.config`
    /// and `{home}/.local/share`.
    pub fn fresh() -> Self {
        let tempdir = TempDir::new().expect("create tempdir for TestEnv");
        let home = tempdir.path().to_path_buf();
        Self {
            _tempdir: tempdir,
            home,
            pds: FakePds::start(),
            identity: FakeIdentity::jeff(),
        }
    }

    /// Convenience: a TestEnv that has already had `openlore init` run
    /// successfully. Most claim scenarios start here.
    ///
    /// Step 05-01 wires this for WS-1 only; subsequent claim scenarios
    /// will exercise it through the subprocess too.
    pub fn initialized() -> Self {
        Self::initialized_as(FakeIdentity::jeff())
    }

    /// [`TestEnv::initialized`] under a chosen signing identity (its DID +
    /// seed are what the binary is handed via `OPENLORE_DID` /
    /// `OPENLORE_KEY_SEED_HEX`).
    pub fn initialized_as(identity: FakeIdentity) -> Self {
        let env = Self {
            identity,
            ..Self::fresh()
        };
        let outcome = run_openlore(
            &env,
            &[
                "init",
                "--handle",
                "jeff.test",
                "--app-password",
                "fake-app-password",
            ],
        );
        if outcome.status != 0 {
            panic!(
                "TestEnv::initialized: openlore init failed (exit {}). \
                 stdout: {} stderr: {}",
                outcome.status, outcome.stdout, outcome.stderr
            );
        }
        env
    }

    /// Path to the local claims directory: `{home}/.local/share/openlore/claims/`.
    pub fn claims_dir(&self) -> PathBuf {
        self.home
            .join(".local")
            .join("share")
            .join("openlore")
            .join("claims")
    }

    /// Path to the local DuckDB file: `{home}/.local/share/openlore/openlore.duckdb`.
    pub fn duckdb_path(&self) -> PathBuf {
        self.home
            .join(".local")
            .join("share")
            .join("openlore")
            .join("openlore.duckdb")
    }

    /// Path to the identity config: `{home}/.config/openlore/identity.toml`.
    pub fn identity_toml_path(&self) -> PathBuf {
        self.home
            .join(".config")
            .join("openlore")
            .join("identity.toml")
    }
}

/// A test double for `adapter-atproto-pds`.
///
/// Step 05-01 binds this to `openlore_test_support::FakePds`. The real
/// adapter's behavior is mirrored; subsequent steps that need
/// `simulate_unreachable()` get it for free through the underlying
/// shared implementation.
///
/// Step 05-08 (Approach B per crafter design): owns a multi-threaded
/// tokio runtime + an in-process HTTP XRPC server bound to a random
/// `127.0.0.1` port. The server reuses `inner`'s record state via
/// `Arc`, so writes arriving from the `openlore` subprocess over
/// `OPENLORE_PDS_ENDPOINT=<url>` are visible to in-process assertions
/// via `records()` / `record_at()` / `record_count()` — one source of
/// truth across both surfaces. Dropping `FakePds` drops the runtime
/// which aborts the server task — RAII per-scenario isolation.
pub struct FakePds {
    inner: SharedFakePds,
    /// Live HTTP server handle. Dropped (and the server task aborted)
    /// when `TestEnv` is dropped — RAII isolation per scenario.
    http_handle: FakePdsHttpHandle,
    /// Owning handle to the multi-threaded tokio runtime backing the
    /// HTTP server. Held for the lifetime of `FakePds` so spawned tasks
    /// continue to make progress between `run_openlore_*` calls.
    /// `ManuallyDrop` + the explicit `Drop` impl below let us release
    /// the runtime on a background thread so we never block the test
    /// thread on shutdown.
    runtime: std::mem::ManuallyDrop<tokio::runtime::Runtime>,
}

/// One record as seen by the fake PDS.
#[derive(Debug, Clone)]
pub struct FakePdsRecord {
    pub collection: String,
    pub rkey: String,
    pub body: String, // canonical JSON
    pub author_did: String,
    /// `at://{author_did}/{collection}/{rkey}` — derived, stored for assertion convenience.
    pub at_uri: String,
}

impl FakePds {
    /// Start the fake PDS and spin up its in-process HTTP XRPC server.
    ///
    /// The HTTP server binds to `127.0.0.1` on an OS-assigned port. The
    /// URL is exposed via [`FakePds::endpoint_url`] so the test harness
    /// can wire it into the subprocess as `OPENLORE_PDS_ENDPOINT`. The
    /// server's backing record store is the same `Arc`-shared state the
    /// in-process port methods read — assertions on `records()` /
    /// `record_at()` observe the union of in-process writes AND HTTP
    /// writes from the spawned `openlore` binary.
    pub fn start() -> Self {
        // A dedicated multi-threaded runtime per FakePds so the HTTP
        // server can accept connections concurrently with whatever the
        // test thread is doing (spawning `openlore` subprocesses,
        // reading their stdout, etc).
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_io()
            .enable_time()
            .thread_name("fake-pds-rt")
            .build()
            .expect("FakePds::start: build tokio multi_thread runtime");
        let inner = SharedFakePds::for_did("did:plc:test-jeff");
        let http_handle = runtime.block_on(inner.serve_http());

        Self {
            inner,
            http_handle,
            runtime: std::mem::ManuallyDrop::new(runtime),
        }
    }

    /// Base URL of the in-process HTTP XRPC server (e.g.
    /// `http://127.0.0.1:54321`). Pass this to the `openlore` subprocess
    /// via `OPENLORE_PDS_ENDPOINT` so it talks to the fake.
    pub fn endpoint_url(&self) -> &str {
        &self.http_handle.base_url
    }

    /// All records the fake has accepted so far.
    pub fn records(&self) -> Vec<FakePdsRecord> {
        self.inner
            .records()
            .into_iter()
            .map(|r| FakePdsRecord {
                collection: r.collection,
                rkey: r.rkey,
                body: r.body.to_string(),
                author_did: r.author_did,
                at_uri: r.at_uri,
            })
            .collect()
    }

    /// Find one record by its at-uri.
    pub fn record_at(&self, at_uri: &str) -> Option<FakePdsRecord> {
        self.inner.record_at(at_uri).map(|r| FakePdsRecord {
            collection: r.collection,
            rkey: r.rkey,
            body: r.body.to_string(),
            author_did: r.author_did,
            at_uri: r.at_uri,
        })
    }

    /// Inject an "unreachable" failure mode: subsequent `create_record`
    /// calls return a network-error shape that the production adapter
    /// classifies as `PdsError::Unreachable`. Used by WS-10.
    pub fn simulate_unreachable(&mut self) {
        self.inner.simulate_unreachable();
    }

    /// Restore normal operation after `simulate_unreachable`.
    pub fn restore(&mut self) {
        self.inner.restore();
    }
}

impl Drop for FakePds {
    fn drop(&mut self) {
        // SAFETY: ManuallyDrop::take is sound because we only call it
        // here in the Drop impl and never again. Moving the runtime
        // onto a background thread lets the test thread proceed even
        // if a runtime worker is still parking on an accept() call.
        // Without this, tokio's blocking shutdown would deadlock on
        // the listening socket on some platforms (notably macOS).
        let rt = unsafe { std::mem::ManuallyDrop::take(&mut self.runtime) };
        let _ = std::thread::Builder::new()
            .name("fake-pds-shutdown".to_string())
            .spawn(move || drop(rt));
    }
}

/// A test double for `adapter-atproto-did`.
///
/// Holds a known test DID (`did:plc:test-jeff`) and a deterministic
/// Ed25519 keypair. The OpenLore binary uses the same seed (via
/// `OPENLORE_KEY_SEED_HEX`) so signatures cross-verify against the
/// shared `openlore_test_support::FakeIdentity` keypair byte-for-byte.
pub struct FakeIdentity {
    inner: SharedFakeIdentity,
    /// 32-byte Ed25519 seed encoded as 64-char lowercase hex. Passed to
    /// the binary via `OPENLORE_KEY_SEED_HEX` so the in-binary adapter
    /// derives the same keypair the test double uses.
    pub seed_hex: String,
}

impl FakeIdentity {
    /// Construct the canonical fake identity used across slice-01 tests.
    ///
    /// Seed: 32 zero bytes (matches `openlore_test_support::FakeIdentity::jeff`).
    pub fn jeff() -> Self {
        Self {
            inner: SharedFakeIdentity::jeff(),
            seed_hex: "0".repeat(64),
        }
    }

    /// A second known identity used by anxiety-scenario tests that
    /// involve Maria (US-002 Example 3, US-003 Example 2, WS-10).
    pub fn maria() -> Self {
        // Maria's seed is 32 bytes of 0x01 per the shared FakeIdentity.
        let seed_hex: String = "01".repeat(32);
        Self {
            inner: SharedFakeIdentity::maria(),
            seed_hex,
        }
    }

    /// The raw author DID (without the key fragment).
    pub fn author_did(&self) -> &str {
        &self.inner.author_did().0
    }
}
