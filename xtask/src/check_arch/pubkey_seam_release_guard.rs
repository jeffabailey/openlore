// -----------------------------------------------------------------------------
// Pubkey-seam release-build guard rule (I-AV-6 / ADR-026)
// -----------------------------------------------------------------------------
//
// The slice-03 `OPENLORE_PEER_PUBKEY_HEX_<did>` env seam is RETAINED for tests
// but RELEASE-FORBIDDEN: production verification resolves + decodes the author's
// REAL PLC `z6Mk...` key (the pure `claim_domain::decode_ed25519_multibase`),
// never a key handed in via the environment. AV-4 (step 03-04) runs the REAL
// decode with the seam UNSET. Source-level contract (mirrors D-D20): every
// occurrence of the `OPENLORE_PEER_PUBKEY_HEX_` token must sit inside a
// `#[cfg(...)]`-gated item; an ungated occurrence would ship the env-var read in
// a release binary.

use super::*;

/// The release-forbidden pubkey-seam env-var PREFIX. The full var name appends a
/// per-DID suffix (`format!("OPENLORE_PEER_PUBKEY_HEX_{}", did)`), so the rule
/// keys on the prefix the source literal carries.
const PUBKEY_SEAM_TOKEN: &str = "OPENLORE_PEER_PUBKEY_HEX_";

/// A leaked pubkey-seam token — present in source but NOT behind a `#[cfg]` gate,
/// so it would compile into a release binary (I-AV-6 violation).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PubkeySeamViolation {
    /// The line (trimmed) where the ungated token appears.
    pub line: String,
}

/// Pure classifier for the pubkey-seam release-build guard (I-AV-6 / ADR-026).
/// Given the full source text of the verify-only adapter, return
/// `Some(violation)` iff the `OPENLORE_PEER_PUBKEY_HEX_` token appears inside an
/// item that is NOT cfg-gated (and would therefore ship the env-seam read in a
/// release binary). Mirrors [`classify_autoconfirm_guard`].
pub fn classify_pubkey_seam_guard(source: &str) -> Option<PubkeySeamViolation> {
    classify_cfg_gated_token(source, PUBKEY_SEAM_TOKEN).map(|line| PubkeySeamViolation { line })
}

/// The verify-only adapter source files the pubkey-seam guard scans (I-AV-6 /
/// ADR-026). Covers BOTH the slice-05 verify-only `IdentityResolvePort`
/// production resolve+decode path (`lib.rs`) AND `peer_resolve.rs` — the home of
/// the slice-03 `OPENLORE_PEER_PUBKEY_HEX_<did>` seam plus the slice-05
/// `resolve_verification_key` dispatcher's seam read.
///
/// BROADENED (ADR-026): the seam is RELEASE-FORBIDDEN. It is RETAINED for the
/// slice-03 + slice-05 debug acceptance tests, but every `OPENLORE_PEER_PUBKEY_HEX_`
/// read MUST be `#[cfg(debug_assertions)]`-gated so it compiles ONLY in debug/test
/// builds, never release (where resolution falls through to the REAL PLC `z6Mk...`
/// decode). An UNGATED read ANYWHERE in `adapter-atproto-did` — `lib.rs` OR
/// `peer_resolve.rs` — would ship the verification-bypass seam in a release binary
/// and fails the rule. The earlier `lib.rs`-only narrowing existed only to dodge
/// the then-ungated `peer_resolve.rs` seam; that seam is now gated, so the scan
/// covers it too.
const PUBKEY_SEAM_GUARDED_SOURCES: &[&str] = &[
    "crates/adapter-atproto-did/src/lib.rs",
    "crates/adapter-atproto-did/src/peer_resolve.rs",
];

/// Effect shell for the pubkey-seam release-build guard (I-AV-6 / ADR-026): scan
/// the verify-only resolve+decode path for an UNGATED `OPENLORE_PEER_PUBKEY_HEX_`
/// read. A missing file is "nothing to scan". Reads the source as text (not
/// `syn`) because the rule is brace-depth / cfg-attribute aware, like the
/// autoconfirm guard — comments are stripped by the classifier's own line filter.
///
/// Public so the broadened-scope integration test (`xtask/tests/pubkey_seam.rs`)
/// can drive it against a temp workspace-root and assert `peer_resolve.rs` is in
/// scope (the load-bearing scope axis of this rule).
pub fn scan_pubkey_seam_guard(workspace_root: &Path) -> anyhow::Result<Vec<String>> {
    let mut findings = Vec::new();
    for rel in PUBKEY_SEAM_GUARDED_SOURCES {
        let path = workspace_root.join(rel);
        if !path.is_file() {
            continue;
        }
        let src = std::fs::read_to_string(&path)?;
        if let Some(v) = classify_pubkey_seam_guard(&src) {
            findings.push(format!(
                "{}: `OPENLORE_PEER_PUBKEY_HEX_` seam read is NOT behind a `#[cfg(...)]` \
                 gate — it would ship in a release binary (I-AV-6 / ADR-026): {}",
                path.display(),
                v.line
            ));
        }
    }
    Ok(findings)
}
