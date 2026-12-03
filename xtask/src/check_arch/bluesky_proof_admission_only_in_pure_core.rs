// -----------------------------------------------------------------------------
// Bluesky-proof admission (github-proof-social-accounts, ADR-ADR-002)
// -----------------------------------------------------------------------------
//
// * `bluesky_proof_admission_only_in_pure_core`: the profile HOST literal
//   (`bsky.app`) and the profile PATH literal (`/profile/`) appear in exactly
//   one production source, `crates/claim-domain/src/identity_link.rs`, plus
//   test support. No adapter, route or verb parses or builds a `bsky.app`
//   profile URL: every admission rule is one pure, total function there, so a
//   look-alike host can never be admitted by a second, laxer parser.

use super::*;

/// The one production source allowed to name the Bluesky profile host and
/// path (the same module `IDENTITY_LINK_SOURCE` names).
const BLUESKY_ADMISSION_SOURCE: &str = IDENTITY_LINK_SOURCE;

/// Test doubles serve the real endpoints' shapes, so they name the host too.
const BLUESKY_LITERAL_ALLOWED_CRATES: &[&str] = &["crates/test-support/"];

/// Pure rule over ONE production literal: `Some(excerpt)` iff it names the
/// Bluesky profile host or the profile path. `bsky.app` counts AS the host —
/// bare or under `www.`, the two forms a profile link may carry — and not as
/// somebody else's subdomain: `cdn.bsky.app` and `public.api.bsky.app` are
/// other hosts serving another concern (the review app's CSP), and naming
/// one proves nothing about a profile.
pub fn classify_bluesky_profile_literal(literal: &str) -> Option<String> {
    let names_the_host = literal
        .match_indices("bsky.app")
        .any(|(at, _)| matches!(host_prefix_before(literal, at), "" | "www."));
    (names_the_host || literal.contains("/profile/")).then(|| excerpt_of(literal))
}

/// The labels of the hostname that end at `at`: the run of host characters
/// (letters, digits, `-`, `.`) immediately before it. Empty when the host
/// starts there (`https://bsky.app`, or the bare host).
fn host_prefix_before(literal: &str, at: usize) -> &str {
    let before = &literal[..at];
    let start = before
        .char_indices()
        .rev()
        .take_while(|(_, c)| c.is_ascii_alphanumeric() || *c == '-' || *c == '.')
        .last()
        .map_or(at, |(index, _)| index);
    &before[start..]
}

/// Effect shell for `bluesky_proof_admission_only_in_pure_core`: scans EVERY
/// production source under `crates/*/src`, so a member added later is
/// covered, and reports each violating path.
pub fn scan_bluesky_proof_admission_only_in_pure_core(
    workspace_root: &Path,
) -> anyhow::Result<Vec<String>> {
    let allowed = workspace_root.join(BLUESKY_ADMISSION_SOURCE);
    let mut findings = Vec::new();
    for path in crate_sources(workspace_root) {
        let rel_path = workspace_relative(workspace_root, &path);
        if path == allowed
            || BLUESKY_LITERAL_ALLOWED_CRATES
                .iter()
                .any(|crate_dir| rel_path.starts_with(crate_dir))
        {
            continue;
        }
        findings.extend(
            production_literals(&path)?
                .literals
                .iter()
                .filter_map(|literal| classify_bluesky_profile_literal(literal))
                .map(|excerpt| {
                    format!(
                        "{rel_path}: the Bluesky profile host or path in \"{excerpt}\" — only \
                         {BLUESKY_ADMISSION_SOURCE} admits a bsky.app profile link; build one \
                         with `bluesky_profile_url` and parse one with `bluesky_profile_ref` \
                         (bluesky_proof_admission_only_in_pure_core, ADR-ADR-002)"
                    )
                }),
        );
    }
    Ok(findings)
}
