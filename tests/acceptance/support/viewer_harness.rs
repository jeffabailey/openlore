use super::*;

// =============================================================================
// Slice-06 (htmx-scraper-viewer) — the `openlore ui` viewer harness.
//
// DISTILL builds the doubles/harness for slice-06 the way slice-02 built
// FakeGithub: a `ViewerServer` spawn helper that drives the NEW long-running
// `openlore ui --port <P>` verb (ADR-028) as a subprocess, waits for readiness,
// and exposes `get` / `post_form` HTTP helpers over the returned HTML.
//
// Hexagonal discipline (hard requirement): scenarios drive the CLI driving port
// (`openlore ui` subprocess) + HTTP — NEVER the `viewer-domain` render fns
// directly (those are unit-level, exercised in DELIVER). The external GitHub API
// is the ONLY mocked boundary (reused `FakeGithub` via `GithubServer`); the local
// DuckDB store is REAL (BR-VIEW-4 — the SAME store the CLI writes).
//
// Layer placement (nw-tdd-methodology Layered Test Discipline matrix): every
// viewer scenario is a layer-3/layer-5 subprocess + real-I/O test — example-only
// (Mandate 11). Sad paths (unreadable store, unknown CID, zero candidates,
// network down) are enumerated explicitly, never PBT-generated.
//
// Build-before-run note (carry into DELIVER roadmap, mirrors the indexer ATs):
// `cargo test` does NOT rebuild a spawned binary automatically — the roadmap/run
// MUST `cargo build` the `openlore` bin before running these viewer ATs so the
// `ViewerServer` spawns the CURRENT `openlore ui`, not a stale one.
//
// SCAFFOLD: true (slice-06) — `ViewerServer::start` spawns `openlore ui` (resolved
// at RUNTIME via `assert_cmd::cargo_bin`), so this helper COMPILES now even though
// the `ui` verb does not exist yet; the scenarios fail at RUNTIME (correct RED).
// =============================================================================

/// One HTTP response from the viewer: the status code + the response body
/// (rendered HTML). The viewer is server-rendered HTML (ADR-028/029 — maud), so
/// `body` is the HTML the operator's browser would display.
#[derive(Debug, Clone)]
pub struct ViewerResponse {
    /// HTTP status code (200, 404, ...). Read-only views are 200; the `*` guided
    /// not-found route is 404 (DESIGN §5 route table).
    pub status: u16,
    /// The rendered HTML body the browser displays.
    pub body: String,
    /// The response `Content-Type` header, lowercased (empty when absent). The
    /// asset route (`/static/htmx.min.js`) serves a JS content-type; the page
    /// routes serve `text/html` — H-5a asserts the asset's JS-ish type on this
    /// observable header (the browser keys script execution off it).
    pub content_type: String,
}

impl ViewerResponse {
    /// Convenience: does the rendered HTML contain `needle`? (case-sensitive).
    /// Scenarios assert on OBSERVABLE rendered text (what the operator SEES),
    /// never internal struct fields (Mandate 8 universe = port-exposed surface).
    pub fn body_contains(&self, needle: &str) -> bool {
        self.body.contains(needle)
    }

    /// Does this response carry full-page CHROME? slice-06 full pages are complete
    /// maud documents that emit `<!DOCTYPE html>` + `<html>` + the `<title>OpenLore`
    /// chrome (viewer-domain `render_*_page`). An htmx FRAGMENT carries NONE of that
    /// — it is just the swap-target `<div id=...>` region. This is the observable
    /// discriminator the slice-07 scenarios assert on (I-HX-1): a fragment must NOT
    /// be a full page, and a no-JS response MUST be a full page.
    pub fn is_full_page(&self) -> bool {
        let lower = self.body.to_lowercase();
        lower.contains("<!doctype html>") && lower.contains("<html")
    }

    /// The inverse discriminator: a true htmx FRAGMENT has no full-page chrome
    /// (no `<!DOCTYPE html>`, no `<html>`, no `<head>`/`<title>` shell). Asserting
    /// `is_fragment()` on an `HX-Request` response proves the swap target was
    /// returned ALONE (NFR-HX-6 in-place feel; I-HX-1 shape selection).
    pub fn is_fragment(&self) -> bool {
        !self.is_full_page()
    }

    /// Does the rendered HTML reference an OFF-HOST URL to load the htmx library?
    /// The offline-first guarantee (I-HX-2 / US-HX-005) requires the htmx asset to
    /// be served by the viewer ITSELF (loopback `/static/htmx.min.js` or inlined) —
    /// NEVER a CDN. This scans for the well-known htmx CDN hosts; a `true` result is
    /// an offline-guarantee breach. Used by the no-CDN gold scenario.
    pub fn references_external_cdn(&self) -> bool {
        let lower = self.body.to_lowercase();
        [
            "unpkg.com",
            "cdn.jsdelivr.net",
            "jsdelivr",
            "cdnjs",
            "//cdn.",
        ]
        .iter()
        .any(|host| lower.contains(host))
    }

    /// Does the response's `Content-Type` advertise JavaScript? The browser keys
    /// `<script src>` execution off the served type, so the local htmx asset MUST
    /// arrive as a JS-ish content-type (`application/javascript` or the legacy
    /// `text/javascript`) — H-5a (US-HX-005 / FR-HX-6). The optional `; charset`
    /// suffix is tolerated (we match the media-type prefix).
    pub fn content_type_looks_like_javascript(&self) -> bool {
        self.content_type.contains("application/javascript")
            || self.content_type.contains("text/javascript")
    }
}

/// A handle to a REAL long-running `openlore ui --port 0` process bound to a
/// localhost EPHEMERAL port (`:0`, read back — parallel-safe per the slice-05
/// indexer-serve precedent). Owns the child process; killed on drop (RAII
/// per-scenario isolation, mirroring `IndexerHandle` / `FakePds` / `PeerPds`).
///
/// The viewer reads the SAME `OPENLORE_HOME`-resolved DuckDB the CLI verbs write
/// (BR-VIEW-4) and, for `/scrape`, reaches GitHub through the
/// `OPENLORE_GITHUB_API_BASE` seam (so the reused `FakeGithub` double serves the
/// live harvest). The `base_url()` is `http://127.0.0.1:<ephemeral-port>`.
///
/// SCAFFOLD: true (slice-06) — DELIVER spawns `openlore ui --port 0`, reads the
/// bound port back from the `viewer.serve.listening` event (mirrors
/// `indexer.serve.listening`), polls a TCP connect until the listener accepts,
/// and exposes `get` / `post_form`.
pub struct ViewerServer {
    /// `http://127.0.0.1:<ephemeral-port>` — the base URL the scenario issues
    /// HTTP GET/POST against. Read back from the spawned `ui` process's
    /// `viewer.serve.listening` event (the bound `:0` address).
    base_url: String,
    /// The live `openlore ui` child process. Killed on drop so the bound port is
    /// released (RAII per-scenario isolation; the ephemeral `:0` port keeps
    /// parallel scenarios disjoint).
    child: std::process::Child,
    /// The `GithubServer` double kept alive for the viewer process's lifetime so
    /// the `/scrape` route's `OPENLORE_GITHUB_API_BASE` seam stays reachable.
    /// `None` for store-only scenarios that never exercise `/scrape`. Held so the
    /// double's port stays bound; dropped (releasing it) with the handle.
    _github: Option<GithubServer>,
    /// The `IndexerHandle` for the slice-08 `/search` route's network index
    /// (slice-05 reuse). Kept alive for the viewer process's lifetime so the
    /// REAL `openlore-indexer serve` the viewer queries (via
    /// `OPENLORE_INDEXER_URL`) stays bound. `None` for store-only / `/scrape`
    /// scenarios that never exercise `/search`, AND for the slice-08
    /// `Unavailable` scenarios that point the viewer at a CLOSED port (the env
    /// var carries a freed `ClosedIndexerPort` URL, but no live serve is held).
    /// Held so the indexer's port stays bound; dropped (releasing it) with the
    /// handle.
    _indexer: Option<IndexerHandle>,
    /// Every stdout line the viewer printed before `viewer.serve.listening`
    /// (its startup events, e.g. the slice-4 `viewer.identity_links.probe`).
    startup_lines: Vec<String>,
}

impl ViewerServer {
    /// Start a `openlore ui --port 0` viewer over the env's REAL store, with NO
    /// `/scrape` GitHub seam wired (store-only scenarios: `/claims`,
    /// `/claims/{cid}`, `/peer-claims`). Waits until the listener accepts a
    /// connection, then exposes `base_url()`.
    ///
    /// SCAFFOLD: true (slice-06).
    pub fn start(env: &TestEnv) -> Self {
        Self::start_inner(
            env, None, None, None, false, false, false, false, false, false,
        )
    }

    /// Start a `openlore ui --port 0` viewer over the env's REAL store AND wire the
    /// `/scrape` route at the supplied `FakeGithub` double (via the
    /// `OPENLORE_GITHUB_API_BASE` seam, exactly as `run_openlore_scrape` does).
    /// Used by the live-scrape scenarios (US-VIEW-005). The double is kept alive
    /// for the viewer's lifetime.
    ///
    /// SCAFFOLD: true (slice-06).
    pub fn start_with_github(env: &TestEnv, github: GithubServer) -> Self {
        Self::start_inner(
            env,
            Some(github),
            None,
            None,
            false,
            false,
            false,
            false,
            false,
            false,
        )
    }

    /// Start a `openlore ui --port 0` viewer over the env's REAL store AND wire the
    /// NEW slice-08 `/search` route at the supplied REAL network index — by
    /// threading the slice-05 `OPENLORE_INDEXER_URL` seam (the SAME env-var the
    /// `openlore search` CLI verb reads, `run_openlore_search`) at the
    /// `IndexerHandle`'s ephemeral serve URL. The handle owns a REAL
    /// `openlore-indexer serve` over a seeded `index.duckdb` (`seed_network_index`);
    /// it is kept alive for the viewer's lifetime so the index the viewer queries
    /// stays bound. Used by the REACHABLE-indexer `/search` scenarios (US-NS-001/
    /// 002/003 + the trust framing of US-NS-004). Mirrors `start_with_github` — the
    /// ONLY delta is the env-var seam wired.
    ///
    /// The indexer is the ONLY mocked-boundary surface (a REAL slice-05 binary over
    /// a fixture corpus — NOT a hand-rolled HTTP double; the verified/attributed
    /// rows come from the production ingest+serve path). The local DuckDB store
    /// stays REAL and UNTOUCHED by `/search` (read-only — proven by the gold
    /// guardrail). NO signing key enters the viewer process (I-NS-1).
    ///
    /// SCAFFOLD: true (slice-08) — `start_inner` is `todo!()`; DELIVER materializes
    /// the spawn + readiness exactly as it does for `start_with_github`, adding only
    /// the `OPENLORE_INDEXER_URL` env-var thread.
    pub fn start_with_indexer(env: &TestEnv, indexer: IndexerHandle) -> Self {
        let url = indexer.indexer_url();
        Self::start_inner(
            env,
            None,
            Some(url),
            Some(indexer),
            false,
            false,
            false,
            false,
            false,
            false,
        )
    }

    /// Start a `openlore ui --port 0` viewer whose `/search` route is wired to an
    /// UNREACHABLE indexer: `OPENLORE_INDEXER_URL` is set to the supplied
    /// `ClosedIndexerPort`'s FREED localhost port (connect-refused by construction —
    /// no live serve, no hang). This is the slice-08 graceful-degradation seam for
    /// the `SearchState::Unavailable` arm when the index is configured-but-down
    /// (US-NS-004 Example 3). The handler must map the soft `Unreachable` outcome to
    /// the fixed plain-language `Unavailable` notice — never a crash/hang/leak. The
    /// closed port is reserved by the CALLER and kept alive for the URL's lifetime.
    ///
    /// SCAFFOLD: true (slice-08).
    pub fn start_with_unreachable_indexer(env: &TestEnv, closed: &ClosedIndexerPort) -> Self {
        Self::start_inner(
            env,
            None,
            Some(closed.indexer_url().to_string()),
            None,
            false,
            false,
            false,
            false,
            false,
            false,
        )
    }

    /// Shared spawn + readiness core. Spawns the REAL `openlore ui --port 0`
    /// binary (resolved at runtime via `assert_cmd::cargo_bin` — so this COMPILES
    /// before the `ui` verb exists), threads the SAME clean env-seams the other
    /// subprocess helpers use (`OPENLORE_HOME` so the viewer opens the env's REAL
    /// DuckDB; optionally `OPENLORE_GITHUB_API_BASE` for `/scrape`), reads the
    /// bound `:0` port back off stdout, and polls a TCP connect until the
    /// listener accepts.
    ///
    /// SCAFFOLD: true (slice-06) — body is `todo!()`; DELIVER materializes it the
    /// way `spawn_indexer_serve` materializes the indexer's long-running serve.
    pub(crate) fn start_inner(
        env: &TestEnv,
        github: Option<GithubServer>,
        indexer_url: Option<String>,
        indexer: Option<IndexerHandle>,
        fail_active_set_read: bool,
        fail_peer_claims_count: bool,
        fail_countered_count: bool,
        fail_countered_peer_count: bool,
        fail_own_dids_read: bool,
        fail_cached_peer_dids_read: bool,
    ) -> Self {
        Self::start_inner_with_env(
            env,
            github,
            indexer_url,
            indexer,
            fail_active_set_read,
            fail_peer_claims_count,
            fail_countered_count,
            fail_countered_peer_count,
            fail_own_dids_read,
            fail_cached_peer_dids_read,
            &[],
        )
    }

    /// github-did-identity-link slice 4 (DISTILL 2026-10-19): start a viewer over
    /// the env's REAL store with extra env seams — the pinned clock
    /// (`OPENLORE_TEST_NOW`), the GitHub base (`OPENLORE_GITHUB_API_BASE`, so a
    /// request the viewer made would reach the `FakeGithubAccounts` log) and the
    /// identity-link read fault seam — and, when `indexer` is given, `/search`
    /// wired to it. Vocabulary: `support::viewer_identities::open_viewer`.
    pub fn start_with_env(
        env: &TestEnv,
        indexer: Option<IndexerHandle>,
        extra_env: &[(&str, String)],
    ) -> Self {
        let indexer_url = indexer.as_ref().map(|i| i.indexer_url());
        Self::start_inner_with_env(
            env,
            None,
            indexer_url,
            indexer,
            false,
            false,
            false,
            false,
            false,
            false,
            extra_env,
        )
    }

    /// Every stdout line the viewer printed before it reported its bound
    /// address (its startup events).
    pub fn startup_lines(&self) -> &[String] {
        &self.startup_lines
    }

    fn start_inner_with_env(
        env: &TestEnv,
        github: Option<GithubServer>,
        indexer_url: Option<String>,
        indexer: Option<IndexerHandle>,
        fail_active_set_read: bool,
        fail_peer_claims_count: bool,
        fail_countered_count: bool,
        fail_countered_peer_count: bool,
        fail_own_dids_read: bool,
        fail_cached_peer_dids_read: bool,
        extra_env: &[(&str, String)],
    ) -> Self {
        use std::io::{BufRead, BufReader};

        let bin = assert_cmd::cargo::cargo_bin("openlore");
        let mut cmd = Command::new(&bin);
        cmd.args(["ui", "--port", "0"])
            .env_clear()
            // OPENLORE_HOME so the viewer opens the env's REAL DuckDB — the SAME
            // store the CLI verbs write (BR-VIEW-4, Pillar 3).
            .env("OPENLORE_HOME", &env.home)
            .env("OPENLORE_DID", env.identity.author_did())
            .env("OPENLORE_KEY_SEED_HEX", &env.identity.seed_hex)
            .env("OPENLORE_PDS_ENDPOINT", env.pds.endpoint_url())
            .env("PATH", std::env::var("PATH").unwrap_or_default())
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        // The `/scrape` route reaches GitHub through the OPENLORE_GITHUB_API_BASE
        // seam (US-VIEW-005). Store-only scenarios pass `None` and never set it.
        if let Some(github) = &github {
            cmd.env("OPENLORE_GITHUB_API_BASE", github.base_url());
        }
        // The NEW slice-08 `/search` route reaches the network index through the
        // OPENLORE_INDEXER_URL seam (the SAME slice-05 env-var seam the `openlore
        // search` CLI verb reads — OD-NS-6). When `indexer_url` is `Some`, the
        // viewer's index-query port resolves to that URL: a REAL serve (reachable)
        // or a freed/closed port (unreachable → SearchState::Unavailable). When
        // `None`, the env var is UNSET — the UNCONFIGURED degradation case
        // (US-NS-001 Ex 2 / US-NS-004): the handler must yield Unavailable WITHOUT
        // attempting a network call (I-NS-2).
        if let Some(url) = &indexer_url {
            cmd.env("OPENLORE_INDEXER_URL", url);
        }
        // slice-16 (US-SF-001 / Theme E / C-7 / ADR-053 §Earned-Trust): the TEST-ONLY
        // mid-request active-set-read fault-injection seam. When set, the viewer's
        // effect-shell `active_set_read_with_fault_seam` (a `#[cfg(debug_assertions)]`
        // gate, release-forbidden + xtask-guarded) substitutes a genuine read `Err`,
        // forcing the PRODUCTION degrade path (`Err → empty set → all-NetworkUnfollowed`,
        // the slice-08 status quo) — never a crash/blank/5xx/leak.
        if fail_active_set_read {
            cmd.env("OPENLORE_VIEWER_FAIL_ACTIVE_SET_READ", "1");
        }
        // slice-17 (US-LD-000/001 / Theme 4 / C-2 CARDINAL / WD-LD-2 / WD-LD-8 / ADR-054 D2):
        // the TEST-ONLY GET / peer-claims-count fault-injection seam. When set, the viewer's
        // landing effect shell substitutes a genuine `Err(StoreReadError)` for the REAL
        // `count_peer_claims()` read, forcing the PRODUCTION per-count degrade (`Err → .ok()
        // → None → MISSING_COUNT_MARKER "—"`, ADR-054 D2) — the own-claims + active-peer
        // counts STILL resolve, the nav hub renders in full, the page stays 200 (never a
        // 5xx / blank / raw stack trace). Mirrors the slice-16
        // `OPENLORE_VIEWER_FAIL_ACTIVE_SET_READ` seam discipline (a
        // `#[cfg(debug_assertions)]`-gated, release-forbidden, xtask-guarded effect-shell
        // seam materialized by DELIVER); chosen per the slice-16 SF-8 precedent because the
        // viewer holds ONE long-lived DuckDB connection taken at startup, so there is no
        // readily-available mid-request per-count read-failure seam in the slice-06/15
        // harness. DISTILL scaffolds the OBSERVABLE missing-number contract; DELIVER
        // materializes the per-count fault seam with the SAME observable target.
        if fail_peer_claims_count {
            cmd.env("OPENLORE_VIEWER_FAIL_PEER_CLAIMS_COUNT", "1");
        }
        // slice-18 (US-CC-000/001/002 / Theme 4 / C-2 / C-5 CARDINAL / WD-CC-2/6 / ADR-055
        // D4): the TEST-ONLY GET / + GET /claims COUNTERED-count fault-injection seam. When
        // set, the viewer's landing + claims effect shells substitute a genuine
        // `Err(StoreReadError)` for the REAL `count_countered_own_claims()` read, forcing the
        // PRODUCTION per-count degrade (`Err → .ok() → None → render_countered(None) →
        // "(— countered)"`, ADR-055 D4) — the own-claims "12" + the other landing counts + the
        // nav hub + the `/claims` rows STILL resolve, the page stays 200 (never a 5xx / blank /
        // raw stack trace), and a fabricated "(0 countered)" is unrepresentable (the shell maps
        // a failed read to `None`, never `Some(0)`). Mirrors the slice-17
        // `OPENLORE_VIEWER_FAIL_PEER_CLAIMS_COUNT` seam discipline VERBATIM (a
        // `#[cfg(debug_assertions)]`-gated, release-forbidden, xtask-guarded effect-shell seam
        // materialized by DELIVER) — chosen per the slice-16 SF-8 / slice-17 LD-DEGRADE
        // precedent because the viewer holds ONE long-lived DuckDB connection taken at startup,
        // so there is no readily-available mid-request per-count read-failure seam in the
        // slice-06/15 harness. DISTILL scaffolds the OBSERVABLE missing-marker contract; DELIVER
        // materializes the per-count fault seam with the SAME observable target.
        if fail_countered_count {
            cmd.env("OPENLORE_VIEWER_FAIL_COUNTERED_COUNT", "1");
        }
        // slice-19 (US-PC-000/001/002 / Theme 4 / C-2 / C-5 CARDINAL / WD-PC-2/6 / ADR-056
        // D4): the TEST-ONLY GET / + GET /peer-claims COUNTERED-PEER-count fault-injection
        // seam. When set, the viewer's landing + peer-claims effect shells substitute a
        // genuine `Err(StoreReadError)` for the REAL `count_countered_peer_claims()` read,
        // forcing the PRODUCTION per-count degrade (`Err → .ok() → None → render_countered(None)
        // → "(— countered)"`, ADR-056 D4) — the peer-claims "4" + the slice-18 own line
        // "12 own claims (3 countered)" + the other landing counts + the nav hub + the
        // `/peer-claims` rows + slice-13 per-row flags STILL resolve, the page stays 200 (never
        // a 5xx / blank / raw stack trace), and a fabricated "(0 countered)" is unrepresentable
        // (the shell maps a failed read to `None`, never `Some(0)`). A 4th DISTINCT token (NOT
        // a reuse of the slice-18 `OPENLORE_VIEWER_FAIL_COUNTERED_COUNT`) so the PEER count can
        // fail INDEPENDENTLY of the own count — the missing≠zero AT asserts the slice-18 own
        // line stays untouched while only the peer count degrades (WD-PC-7, ADR-056 D4).
        // Mirrors the slice-18 `OPENLORE_VIEWER_FAIL_COUNTERED_COUNT` seam discipline VERBATIM
        // (a `#[cfg(debug_assertions)]`-gated, release-forbidden, xtask-guarded effect-shell
        // seam materialized by DELIVER + appended to the xtask `VIEWER_FAIL_SEAM_TOKENS` guard)
        // — chosen per the slice-16 SF-8 / slice-17/18 degrade precedent because the viewer
        // holds ONE long-lived DuckDB connection taken at startup, so there is no
        // readily-available mid-request per-count read-failure seam in the slice-06/15 harness.
        // DISTILL scaffolds the OBSERVABLE missing-marker contract; DELIVER materializes the
        // per-count fault seam with the SAME observable target.
        if fail_countered_peer_count {
            cmd.env("OPENLORE_VIEWER_FAIL_COUNTERED_PEER_COUNT", "1");
        }
        // slice-20 (US-FS-001/002 / Theme F / C-8 / WD-FS-4 / ADR-057 D4 — the OQ-1
        // escalation): the TEST-ONLY per-read presence-read fault-injection seams. The
        // real-`openlore ui`-subprocess harness CANNOT inject a per-read `Err` via a fake
        // `StoreReadPort` (the viewer holds ONE long-lived DuckDB connection taken at
        // startup), so D-4's NO-new-seam default does not hold and the conditional
        // escalation FIRES: each new `/search` LOCAL presence read gets its OWN DISTINCT
        // `#[cfg(debug_assertions)]`-gated, release-forbidden, xtask-guarded env seam so
        // the arm degrades INDEPENDENTLY. When `fail_own_dids_read` is set, the viewer's
        // `own_dids_read_with_fault_seam` substitutes a genuine `Err`, forcing the
        // PRODUCTION `unwrap_or_default() → empty own set → no `You` arm` degrade (the
        // active + cached reads STILL succeed). When `fail_cached_peer_dids_read` is set,
        // `cached_peer_dids_read_with_fault_seam` does the same for the cached-peer read →
        // empty cached set → a soft-removed peer falls through to `NetworkUnfollowed` (his
        // arm's slice-16 fallback) while the own + active arms STILL resolve — never a
        // crash / blank / 5xx / leaked error. Mirrors the slice-16
        // `OPENLORE_VIEWER_FAIL_ACTIVE_SET_READ` seam discipline VERBATIM.
        if fail_own_dids_read {
            cmd.env("OPENLORE_VIEWER_FAIL_OWN_DIDS_READ", "1");
        }
        if fail_cached_peer_dids_read {
            cmd.env("OPENLORE_VIEWER_FAIL_CACHED_PEER_DIDS_READ", "1");
        }
        for (key, value) in extra_env {
            cmd.env(key, value);
        }

        let mut child = cmd
            .spawn()
            .unwrap_or_else(|e| panic!("spawn `openlore ui --port 0` at {bin:?}: {e}"));

        // Read the bound-address event off stdout. The serve process prints
        // `{"event":"viewer.serve.listening","addr":"127.0.0.1:<port>"}` once
        // bound (mirrors `indexer.serve.listening`).
        // Drain stderr on its own thread too (review: a full stderr pipe would
        // block the viewer); the text is kept for the startup-failure message.
        let stderr_text = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
        if let Some(stderr) = child.stderr.take() {
            let sink = std::sync::Arc::clone(&stderr_text);
            std::thread::spawn(move || {
                for line in BufReader::new(stderr).lines() {
                    let Ok(line) = line else { break };
                    if let Ok(mut text) = sink.lock() {
                        text.push_str(&line);
                        text.push('\n');
                    }
                }
            });
        }
        let stdout = child.stdout.take().expect("openlore ui: stdout pipe");
        // Drain stdout on its own thread for the viewer's whole life: the pipe
        // stays open (a later write never meets a closed pipe) and the startup
        // wait below has a deadline instead of a blocking `read_line`.
        let (lines_tx, lines_rx) = std::sync::mpsc::channel::<String>();
        std::thread::spawn(move || {
            let reader = BufReader::new(stdout);
            for line in reader.lines() {
                let Ok(line) = line else { break };
                // After startup nobody listens; keep draining regardless.
                let _ = lines_tx.send(line);
            }
        });
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
        let mut addr: Option<String> = None;
        let mut startup_lines: Vec<String> = Vec::new();
        while addr.is_none() {
            let left = deadline.saturating_duration_since(std::time::Instant::now());
            let Ok(line) = lines_rx.recv_timeout(left) else {
                break; // deadline passed, or EOF — the viewer exited before binding
            };
            let line = line.trim().to_string();
            match serde_json::from_str::<serde_json::Value>(&line) {
                Ok(event) if event["event"] == "viewer.serve.listening" => {
                    addr = event["addr"].as_str().map(str::to_string);
                }
                _ => startup_lines.push(line),
            }
        }
        let addr = addr.unwrap_or_else(|| {
            let _ = child.kill();
            let _ = child.wait();
            std::thread::sleep(std::time::Duration::from_millis(100));
            let err = stderr_text.lock().map(|t| t.clone()).unwrap_or_default();
            panic!("`openlore ui` did not report a bound address on stdout; stderr: {err}");
        });

        // Poll a TCP connect until the listener accepts (the readiness signal
        // means bound; this confirms the accept loop is live before the first
        // GET). ~5s budget.
        let socket: std::net::SocketAddr = addr
            .parse()
            .unwrap_or_else(|e| panic!("viewer reported an unparseable addr {addr:?}: {e}"));
        for _ in 0..50 {
            if std::net::TcpStream::connect_timeout(&socket, std::time::Duration::from_millis(100))
                .is_ok()
            {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }

        Self {
            base_url: format!("http://{addr}"),
            child,
            _github: github,
            _indexer: indexer,
            startup_lines,
        }
    }

    /// The `http://127.0.0.1:<ephemeral-port>` base URL the scenario issues HTTP
    /// requests against.
    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    /// Issue an HTTP `GET <base_url><path>` and return the status + rendered HTML
    /// body. `path` includes the leading slash and any query string (e.g.
    /// `/claims?page=2`). Uses the workspace `reqwest` blocking client (the same
    /// HTTP client the indexer ATs use to reach the localhost serve).
    ///
    /// SCAFFOLD: true (slice-06).
    pub fn get(&self, path: &str) -> ViewerResponse {
        let url = format!("{}{}", self.base_url, path);
        let response = shared_http_client()
            .get(&url)
            .send()
            .unwrap_or_else(|e| panic!("GET {url}: {e}"));
        let status = response.status().as_u16();
        let content_type = content_type_of(&response);
        let body = response
            .text()
            .unwrap_or_else(|e| panic!("read body of GET {url}: {e}"));
        ViewerResponse {
            status,
            body,
            content_type,
        }
    }

    /// Issue an HTTP `POST <base_url><path>` with `fields` as an
    /// `application/x-www-form-urlencoded` body (the `/scrape` target form), and
    /// return the status + rendered HTML. The form is how the operator submits a
    /// scrape target on the Live Scrape view (DESIGN §5 — POST /scrape).
    ///
    /// SCAFFOLD: true (slice-06).
    pub fn post_form(&self, path: &str, fields: &[(&str, &str)]) -> ViewerResponse {
        let url = format!("{}{}", self.base_url, path);
        let response = shared_http_client()
            .post(&url)
            .form(fields)
            .send()
            .unwrap_or_else(|e| panic!("POST {url}: {e}"));
        let status = response.status().as_u16();
        let content_type = content_type_of(&response);
        let body = response
            .text()
            .unwrap_or_else(|e| panic!("read body of POST {url}: {e}"));
        ViewerResponse {
            status,
            body,
            content_type,
        }
    }

    /// Issue an HTTP `GET <base_url><path>` WITH the `HX-Request: true` header —
    /// the slice-07 htmx (FRAGMENT) shape driver (ADR-035, OD-HX-6). A mirror of
    /// [`get`](Self::get); the ONLY delta is the added header. The header is what
    /// the htmx library sets on swap-driven requests; ADR-033's `Shape::from_request`
    /// keys on its PRESENCE (the value `"true"` matches real htmx for fidelity, but
    /// is not load-bearing). Under this header the viewer returns ONLY the swap-
    /// target region (no chrome, no `<!DOCTYPE html>`), per I-HX-1.
    ///
    /// The companion no-header [`get`](Self::get) stays the no-JS / full-page driver
    /// (curl / bookmark / direct URL / JS-off), so the slice-06 corpus that uses it
    /// is byte-unaffected (I-HX-4).
    pub fn get_htmx(&self, path: &str) -> ViewerResponse {
        let url = format!("{}{}", self.base_url, path);
        let response = shared_http_client()
            .get(&url)
            .header("HX-Request", "true")
            .send()
            .unwrap_or_else(|e| panic!("GET (htmx) {url}: {e}"));
        let status = response.status().as_u16();
        let content_type = content_type_of(&response);
        let body = response
            .text()
            .unwrap_or_else(|e| panic!("read body of GET (htmx) {url}: {e}"));
        ViewerResponse {
            status,
            body,
            content_type,
        }
    }

    /// Issue an HTTP `GET <base_url><path>` WITH the htmx `hx-boost` request headers
    /// — the slice-21 persistent-left-nav (BOOSTED FULL-PAGE) shape driver (ADR-058
    /// D3). A mirror of [`get_htmx`](Self::get_htmx); the delta is that a boosted nav
    /// click carries BOTH `HX-Request: true` AND `HX-Boosted: true` (plus the
    /// `HX-Target: viewer-main` the boosted `<nav>` sets), so `Shape::from_request`
    /// (ADR-058 D3) takes the NEW prior arm — `HX-Boosted` present -> `FullPage` — and
    /// returns the COMPLETE page (so the client can `hx-select="#viewer-main"` the
    /// content region), NOT the bare fragment the tab/paging `hx-get`s (which send
    /// `HX-Request` only) receive. On a boosted response the effect shell ALSO appends
    /// the out-of-band `<ul id="viewer-nav-items" hx-swap-oob="innerHTML">` copy that
    /// updates the active marker in place (ADR-058 D5). The value `"true"` matches
    /// real htmx for fidelity; `Shape::from_request` keys on the header's PRESENCE.
    pub fn get_boosted(&self, path: &str) -> ViewerResponse {
        let url = format!("{}{}", self.base_url, path);
        let response = shared_http_client()
            .get(&url)
            .header("HX-Request", "true")
            .header("HX-Boosted", "true")
            .header("HX-Target", "viewer-main")
            .send()
            .unwrap_or_else(|e| panic!("GET (boosted) {url}: {e}"));
        let status = response.status().as_u16();
        let content_type = content_type_of(&response);
        let body = response
            .text()
            .unwrap_or_else(|e| panic!("read body of GET (boosted) {url}: {e}"));
        ViewerResponse {
            status,
            body,
            content_type,
        }
    }

    /// Issue an HTTP `POST <base_url><path>` form-urlencoded WITH the
    /// `HX-Request: true` header — the slice-07 htmx scrape-results (FRAGMENT) shape
    /// driver (ADR-035, US-HX-003). A mirror of [`post_form`](Self::post_form); the
    /// ONLY delta is the added header. Under this header `POST /scrape` returns ONLY
    /// the `#scrape-results` region swapped below the form (candidates / zero-
    /// candidate / network-down guidance), with NO surrounding chrome and NO sign
    /// control (BR-HX-4 / I-SCR-1). The companion no-header [`post_form`](Self::post_form)
    /// stays the no-JS full-page driver.
    pub fn post_form_htmx(&self, path: &str, fields: &[(&str, &str)]) -> ViewerResponse {
        let url = format!("{}{}", self.base_url, path);
        let response = shared_http_client()
            .post(&url)
            .header("HX-Request", "true")
            .form(fields)
            .send()
            .unwrap_or_else(|e| panic!("POST (htmx) {url}: {e}"));
        let status = response.status().as_u16();
        let content_type = content_type_of(&response);
        let body = response
            .text()
            .unwrap_or_else(|e| panic!("read body of POST (htmx) {url}: {e}"));
        ViewerResponse {
            status,
            body,
            content_type,
        }
    }
}

/// A process-wide shared blocking HTTP client for the viewer acceptance tests.
///
/// Flake fix (CONTEXT.md "312-claim pagination AT can time out under parallel
/// load" + "cross-binary ephemeral-port flake in viewer_graph_traversal"): the
/// four `ViewerServer` request helpers previously called
/// `reqwest::blocking::Client::new()` on EVERY request. Each construction spins
/// up its OWN single-threaded Tokio runtime + connection pool + TLS backend —
/// pure per-request overhead that, on a CI box saturated by many acceptance
/// binaries running in parallel, pushed a plain localhost GET past the old 10s
/// safety-net timeout (both flakes are green in isolation, so the cause is
/// contention, not logic). One shared client reuses a warm connection pool
/// across every request in the process — the reqwest-documented recommended
/// usage. The 30s timeout is a genuine-hang guard (a wedged server still fails
/// deterministically), NOT a latency assertion, so a slow-under-load response
/// now passes instead of flaking. `reqwest::blocking::Client` is `Send + Sync +
/// Clone`, so sharing it across cargo's parallel test threads is safe.
pub(crate) fn shared_http_client() -> &'static reqwest::blocking::Client {
    static CLIENT: std::sync::OnceLock<reqwest::blocking::Client> = std::sync::OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::blocking::Client::builder()
            .timeout(std::time::Duration::from_secs(30))
            // Disable idle-connection reuse. Sharing ONE client removes the
            // expensive per-request cost (a fresh Tokio runtime per
            // `Client::new()`), but a warm keep-alive pool would reintroduce the
            // "ephemeral-port" hazard: `ViewerServer` A binds port P, is dropped
            // (child killed, P freed), then `ViewerServer` B is later assigned the
            // SAME P — a pooled idle socket to A's dead process could be handed to a
            // request meant for B, surfacing as a connection reset. `0` idle sockets
            // per host means every request opens a fresh TCP connection (cheap; the
            // runtime is already warm), matching the OLD per-request behavior while
            // shedding only the construction overhead.
            .pool_max_idle_per_host(0)
            .build()
            .expect("build the shared acceptance-test HTTP client")
    })
}

/// Read the `Content-Type` header off a blocking reqwest response, lowercased
/// (empty when absent). Called BEFORE `.text()` consumes the response. The
/// asset route (H-5a) is the only place this is load-bearing today; pulled out
/// so all four drivers populate `ViewerResponse::content_type` identically.
pub(crate) fn content_type_of(response: &reqwest::blocking::Response) -> String {
    response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_lowercase()
}

impl Drop for ViewerServer {
    fn drop(&mut self) {
        // Kill the `openlore ui` process so the bound ephemeral port is released —
        // RAII per-scenario isolation (mirrors IndexerHandle / FakePds / PeerPds).
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
