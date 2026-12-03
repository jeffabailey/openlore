use super::*;

// =============================================================================
// slice-08 (viewer-network-search) `/search` render assertions — the HTML
// counterparts to the slice-05 stdout assertions (`assert_verified_marker_is_
// universal` / `assert_network_result_preserves_attribution`). The slice-05
// helpers parse `author_did:`-prefixed stdout LINES; the viewer renders HTML, so
// these scan the rendered BODY for the same OBSERVABLE facts (Mandate 8 universe
// = port-exposed rendered surface, never an internal struct field). Reused across
// the htmx-fragment + no-JS-full-page shapes (parity by construction).
// =============================================================================

/// Assert the slice-08 `/search` rendered HTML carries a `[verified]` marker for
/// every attributed author row and NEVER an `[unverified]` / "unknown signature"
/// state (I-NS-4 — verified-by-construction; the indexer is the verify gate, the
/// viewer has no second verification path). The HTML counterpart of
/// [`assert_verified_marker_is_universal`]. Universe (port-exposed rendered
/// surface): the rendered body contains `[verified]`; it never contains
/// `[unverified]` / "unknown signature". Each `expected_author` DID appears in the
/// body AND the `[verified]` marker count is at least the number of expected
/// author rows (every row carries it).
///
/// SCAFFOLD: true (slice-08).
pub fn assert_search_html_every_row_verified_and_attributed(body: &str, expected_authors: &[&str]) {
    // Every expected author DID is rendered (attribution — non-Option author_did,
    // I-NS-3; the viewer renders the SAME `did:plc:…#org.openlore.application`
    // shape the CLI search renders).
    for did in expected_authors {
        assert!(
            body.contains(did),
            "I-NS-3: the `/search` render must attribute a row to {did:?} (every \
             row carries its author_did); body was:\n{body}"
        );
    }
    // The `[verified]` marker is present at least once per expected author row
    // (verified-by-construction; I-NS-4) — and there are at least as many markers
    // as author rows so no rendered row is missing it.
    let verified_count = body.matches("[verified]").count();
    assert!(
        verified_count >= expected_authors.len() && verified_count > 0,
        "I-NS-4: every rendered result row must carry a [verified] marker \
         (expected at least {} markers, one per author row); found {verified_count}:\n{body}",
        expected_authors.len()
    );
    // There is NO unverified state on the surface (I-NS-4 — the viewer cannot
    // render an unverified result).
    for banned in ["[unverified]", "unknown signature"] {
        assert!(
            !body.contains(banned),
            "I-NS-4: the `/search` render must never show {banned:?} (verification \
             is an ingest precondition — there is no unverified state in the \
             viewer); body was:\n{body}"
        );
    }
}

/// Assert the slice-08 `/search` rendered HTML contains NO merged / faceless
/// "network consensus" row (I-NS-3 — anti-merging at network scale; the viewer
/// REUSES the slice-05 per-author `compose_results` with no second grouping
/// path). The HTML counterpart of the anti-merging scan inside
/// [`assert_network_result_preserves_attribution`]. Universe (port-exposed
/// rendered surface): the rendered body contains none of the merged-consensus
/// phrasings. The honesty FOOTER ("not a community consensus") is a PROMISE, not a
/// merged row, so it is excluded by scanning only for the merge ASSERTION
/// phrasings.
///
/// SCAFFOLD: true (slice-08).
pub fn assert_search_html_has_no_merged_consensus_row(body: &str) {
    let lowered = body.to_ascii_lowercase();
    for banned in [
        "authors agree",
        "the network says",
        "the network thinks",
        "network consensus",
    ] {
        assert!(
            !lowered.contains(banned),
            "I-NS-3 (anti-merging): the `/search` render must show NO merged / \
             faceless consensus row; found {banned:?} in body:\n{body}"
        );
    }
}

/// Assert a slice-08 `/search` rendered body (fragment OR full page) shows the
/// counter SHOWN-not-applied (OD-AV-7 / I-NS-3) on the browser surface: the
/// countered claim C STILL renders verbatim (its author DID + object + the
/// `[verified]` marker are present — NOT filtered, merged, or over-ridden) AND C's
/// row carries an inline counter-annotation NAMING the countering author DID
/// (`countered by <K.author>`). The HTML counterpart of the slice-05 CLI gate
/// [`assert_counter_annotation_shown_not_applied`]: same shown-not-applied
/// discipline, projected to the viewer's rendered markup. No filter/down-weight
/// language appears.
///
/// SCAFFOLD: true (slice-08).
pub fn assert_search_html_counter_shown_not_applied(
    body: &str,
    countered_author: &str,
    countered_object: &str,
    counter_author: &str,
) {
    // 1. C is STILL shown verbatim — its author attribution, its object, and the
    //    `[verified]` marker are all present (the counter never removes/merges C).
    assert!(
        body.contains(countered_author),
        "I-NS-3: the countered claim's author row must STILL be attributed \
         ({countered_author:?}) — counter SHOWN, never applied; body was:\n{body}"
    );
    assert!(
        body.contains(countered_object),
        "I-NS-3: the countered claim must STILL be shown verbatim (object \
         {countered_object:?} present — NOT filtered/merged/over-ridden); body \
         was:\n{body}"
    );
    assert!(
        body.contains("[verified]"),
        "I-NS-4: the countered row must STILL carry the [verified] marker (it is a \
         verified attributed result; the counter is an annotation, not a filter); \
         body was:\n{body}"
    );

    // 2. C's row carries an INLINE counter-annotation naming the COUNTERING author
    //    (`countered by <K.author>`) — the counter is SHOWN on the countered row.
    assert!(
        body.contains(&format!("countered by {counter_author}")),
        "I-NS-3 / OD-AV-7: the countered row must carry an inline counter-annotation \
         'countered by {counter_author}' (counter SHOWN, never applied); body \
         was:\n{body}"
    );

    // 3. The counter is SHOWN, NEVER applied: no filter/down-weight language.
    let lowered = body.to_ascii_lowercase();
    for banned in [
        "filtered out",
        "down-weighted",
        "suppressed",
        "hidden by counter",
    ] {
        assert!(
            !lowered.contains(banned),
            "I-NS-3: the counter must be SHOWN, never APPLIED — found {banned:?} in \
             the rendered body (OD-AV-7 shown-not-applied); body was:\n{body}"
        );
    }
}

/// Assert a slice-08 `/search` rendered body (fragment OR full page) leaks NO
/// transport internals — the degradation no-leak gate (I-NS-2). The viewer counter-
/// part of the slice-06 `/scrape` V-S4 negative-needle scan: a down/unconfigured
/// index renders the FIXED plain-language `Unavailable` notice and NEVER an HTTP
/// status, "connection refused" / "timed out" / "DNS" jargon, a raw URL, or a
/// stack trace. Universe (port-exposed rendered surface): the body contains NONE
/// of the leaked-internal needles. Reused for BOTH shapes (the unit-variant render
/// is identical across fragment + full page — I-NS-2 / WD-NS-4).
///
/// SCAFFOLD: true (slice-08).
pub fn assert_search_html_leaks_no_transport_internals(body: &str) {
    let lowered = body.to_ascii_lowercase();
    for leaked_internal in [
        "connection refused",
        "connecterror",
        "timed out",
        "dns",
        "503",
        "502",
        "500",
        "http://127.0.0.1",
        "panicked at",
        "no such host",
        "econnrefused",
    ] {
        assert!(
            !lowered.contains(&leaked_internal.to_lowercase()),
            "I-NS-2: the `/search` Unavailable render must leak NO transport \
             internals ({leaked_internal:?}) — a fixed plain-language notice only \
             (the SearchState::Unavailable unit variant cannot interpolate a \
             transport string); body was:\n{body}"
        );
    }
}

/// Make the env's REAL store file UNREADABLE by the viewer (US-VIEW-001 Ex 3 /
/// AC-001.4 — "is another process using it?"). Returns a guard whose `Drop`
/// restores access (so the tempdir cleanup still works). The startup probe
/// (ADR-030 §Earned-Trust step 1) surfaces this as a `health.startup.refused`
/// at `openlore ui` start — a plain-language refusal, never a per-request stack
/// trace.
///
/// SCAFFOLD: materialized (slice-06, step 01-04). Holds a second DuckDB
/// `Connection` open against the SAME `openlore.duckdb` file. DuckDB takes an
/// exclusive file lock per open handle, so while this guard is alive the viewer
/// process's own `Connection::open` of the same file fails with a lock conflict —
/// exactly the "another process is using it" condition US-VIEW-001 Example 3
/// describes. The lock (and the guard's connection) is released on `Drop`, so the
/// `TestEnv` tempdir cleanup still succeeds afterwards.
pub fn make_store_unreadable(env: &TestEnv) -> StoreLockGuard {
    let db_path = env.duckdb_path();
    // `TestEnv::initialized()` has already run `openlore init`, which created and
    // migrated the file, so this is a re-open of an EXISTING store — the same
    // operation the viewer attempts. Holding it open denies the viewer the lock.
    let lock = duckdb::Connection::open(&db_path).unwrap_or_else(|err| {
        panic!(
            "make_store_unreadable: could not take the holding lock on {}: {err}",
            db_path.display()
        )
    });
    StoreLockGuard { _lock: lock }
}

/// RAII guard returned by [`make_store_unreadable`]; holds the conflicting DuckDB
/// open handle so the viewer cannot acquire the file lock. Dropping it releases
/// the lock, restoring store readability so the `TestEnv` tempdir can clean up.
pub struct StoreLockGuard {
    /// The held DuckDB connection whose exclusive file lock blocks the viewer.
    /// Dropped (releasing the lock) when the guard goes out of scope.
    _lock: duckdb::Connection,
}

/// Try to start `openlore ui` over an UNREADABLE store and capture the startup
/// refusal outcome (exit code + stderr) WITHOUT spawning a long-running server.
/// The viewer refuses to serve (WIRE→PROBE→USE; ADR-009/030) with a plain-language
/// message naming the store path — NOT a raw stack trace (NFR-VIEW-6). Used by the
/// unreadable-store scenario (V-4).
///
/// SCAFFOLD: materialized (slice-06, step 01-04). Spawns the REAL `openlore ui
/// --port 0` binary over the env's (now unreadable) store, threading the SAME
/// clean env-seams `ViewerServer::start_inner` uses so the viewer resolves the
/// env's REAL DuckDB. Because the store is locked, the viewer walks WIRE→PROBE
/// (ADR-009/030), refuses BEFORE binding a serve loop, and exits — so
/// `wait_with_output()` returns promptly (no long-running server to kill). The
/// captured stdout carries the structured `health.startup.refused` event line;
/// stderr carries the plain-language refusal.
pub fn run_openlore_ui_expecting_startup_refusal(env: &TestEnv) -> CliOutcome {
    let bin = assert_cmd::cargo::cargo_bin("openlore");
    let output = Command::new(&bin)
        .args(["ui", "--port", "0"])
        .env_clear()
        .env("OPENLORE_HOME", &env.home)
        .env("OPENLORE_DID", env.identity.author_did())
        .env("OPENLORE_KEY_SEED_HEX", &env.identity.seed_hex)
        .env("OPENLORE_PDS_ENDPOINT", env.pds.endpoint_url())
        .env("PATH", std::env::var("PATH").unwrap_or_default())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .unwrap_or_else(|e| panic!("spawn `openlore ui --port 0` at {bin:?}: {e}"));

    CliOutcome {
        status: output.status.code().unwrap_or(-1),
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
    }
}
