// -----------------------------------------------------------------------------
// Viewer active-set-read fault-injection seam release-build guard
// (slice-16 / US-SF-001 / Theme E / C-7 / ADR-053 §Earned-Trust)
// -----------------------------------------------------------------------------
//
// The viewer fault-injection env seams exist ONLY to let acceptance scenarios
// INDUCE a mid-request read failure and observe the production graceful-degrade
// path:
//   - slice-16 `OPENLORE_VIEWER_FAIL_ACTIVE_SET_READ`: a `/search` active-set read
//     failure → empty set → all-NetworkUnfollowed (the slice-08 status quo).
//   - slice-17 `OPENLORE_VIEWER_FAIL_PEER_CLAIMS_COUNT`: a `GET /` peer-claims count
//     read failure → `.ok() → None → MISSING_COUNT_MARKER "—"` (ADR-054 D2; the other
//     two counts still render, the page stays 200, never a 5xx / fabricated 0).
//   - slice-18 `OPENLORE_VIEWER_FAIL_COUNTERED_COUNT`: a `GET /` + `GET /claims`
//     countered-own-claims count read failure → `.ok() → None → render_countered(None)
//     → "(— countered)"` (ADR-055 D4; the own-claims count + the `/claims` list rows
//     still render, the page stays 200, never a 5xx / fabricated "(0 countered)").
//   - slice-20 `OPENLORE_VIEWER_FAIL_OWN_DIDS_READ` + `OPENLORE_VIEWER_FAIL_CACHED_PEER_DIDS_READ`:
//     a `/search` own-DID / cached-peer-DID presence read failure → `unwrap_or_default()
//     → empty set` → that arm (`You` / `UnsubscribedCache`) degrades INDEPENDENTLY to
//     `NetworkUnfollowed` while the other arms still resolve (ADR-057 D4 — the OQ-1
//     escalation: the real-binary subprocess harness cannot inject a per-read `Err` via a
//     fake `StoreReadPort`, so each read gets its own DISTINCT cfg-gated fault token).
// Exactly like the ADR-026 pubkey seam, EACH fault injector is RELEASE-FORBIDDEN:
// every read of EACH token MUST sit behind a `#[cfg(debug_assertions)]` gate so it
// compiles ONLY in debug/test builds and can NEVER force a degrade in a release
// binary. An UNGATED read in the viewer would ship a fault-injection backdoor — a
// guard violation.

use super::*;

/// The release-forbidden viewer fault-injection env-var tokens — EACH must sit
/// behind a `#[cfg(debug_assertions)]` gate. The active-set-read token is slice-16;
/// the peer-claims-count token is slice-17 (ADR-054 D2); the countered-own-count token is
/// slice-18 (ADR-055 D4); the countered-PEER-count token is slice-19 (ADR-056 D4 — a 4th
/// DISTINCT token so the PEER count fails INDEPENDENTLY of the slice-18 own count). New
/// per-count/per-read fault seams append their token here so the ONE guard covers them all.
const VIEWER_FAIL_SEAM_TOKENS: &[&str] = &[
    "OPENLORE_VIEWER_FAIL_ACTIVE_SET_READ",
    "OPENLORE_VIEWER_FAIL_PEER_CLAIMS_COUNT",
    "OPENLORE_VIEWER_FAIL_COUNTERED_COUNT",
    "OPENLORE_VIEWER_FAIL_COUNTERED_PEER_COUNT",
    "OPENLORE_VIEWER_FAIL_OWN_DIDS_READ",
    "OPENLORE_VIEWER_FAIL_CACHED_PEER_DIDS_READ",
    "OPENLORE_VIEWER_FAIL_IDENTITY_LINKS",
];

/// The viewer source file the fault-seam guard scans.
const VIEWER_FAIL_SEAM_GUARDED_SOURCES: &[&str] = &["crates/adapter-http-viewer/src/lib.rs"];

/// Effect shell for the viewer fault-seam release-build guard (slice-16 / ADR-053 +
/// slice-17 / ADR-054): scan the viewer for an UNGATED read of ANY
/// [`VIEWER_FAIL_SEAM_TOKENS`] entry. Reuses the cfg-attribute-aware
/// [`classify_cfg_gated_token`] (same brace-depth / `#[cfg(...)]` discipline as the
/// pubkey + autoconfirm guards) once per token. A missing file is "nothing to scan".
pub fn scan_viewer_fail_seam_guard(workspace_root: &Path) -> anyhow::Result<Vec<String>> {
    let mut findings = Vec::new();
    for rel in VIEWER_FAIL_SEAM_GUARDED_SOURCES {
        let path = workspace_root.join(rel);
        if !path.is_file() {
            continue;
        }
        let src = std::fs::read_to_string(&path)?;
        for token in VIEWER_FAIL_SEAM_TOKENS {
            if let Some(line) = classify_cfg_gated_token(&src, token) {
                findings.push(format!(
                    "{}: `{token}` fault-injection seam read is NOT behind a `#[cfg(...)]` gate \
                     — it would ship a degrade backdoor in a release binary (slice-16 / ADR-053 \
                     + slice-17 / ADR-054 + slice-18 / ADR-055 §Earned-Trust): {}",
                    path.display(),
                    line
                ));
            }
        }
    }
    Ok(findings)
}
