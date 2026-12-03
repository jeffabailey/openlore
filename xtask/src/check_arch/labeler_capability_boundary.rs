use super::*;

/// Fifth composition root (`openlore-labeler`, ADR-001 / Core-3 / ADR-023).
const LABELER_ROOT: &str = "openlore-labeler";

/// Pure core for the Bluesky philosophy labeler.
const LABELER_DOMAIN: &str = "labeler-domain";

/// Capabilities `openlore-labeler` must never reach: local store, PDS write,
/// OAuth, review store, publish, viewer, indexer HTTP server, ingest, GitHub,
/// Lambda S3 adapter, or any other composition root.
const LABELER_FORBIDDEN_DEPS: &[&str] = &[
    "adapter-duckdb",
    "adapter-atproto-pds",
    "adapter-atproto-oauth",
    "adapter-review-store",
    "adapter-publish-http",
    "adapter-http-viewer",
    "adapter-xrpc-query-server",
    "adapter-atproto-ingest",
    "adapter-github",
    "adapter-s3-index-object",
    "openlore-indexer",
    "openlore-indexer-lambda",
    "openlore-review-app",
    "cli",
];

/// Pure dep-graph check for the fifth root (`openlore-labeler`) and Core-3 /
/// ADR-023 isolation from `openlore-indexer`, `openlore-indexer-lambda`,
/// `openlore-review-app`, and `cli`.
pub fn check_labeler_capability_boundary(workspace: &Workspace) -> Vec<Violation> {
    let mut violations = Vec::new();
    if workspace.members.contains(LABELER_ROOT) {
        let transitive = workspace.transitive_deps(LABELER_ROOT);
        violations.extend(
            LABELER_FORBIDDEN_DEPS
                .iter()
                .filter(|dep| transitive.contains(**dep))
                .map(|dep| Violation {
                    package: LABELER_ROOT.to_string(),
                    forbidden: (*dep).to_string(),
                    rule: "openlore-labeler MUST NOT reach write/PDS/local-store/OAuth/ingest/indexer crates (ADR-001 / Core-3)",
                }),
        );
    }
    for root in [
        COMPOSITION_ROOT,
        INDEXER_ROOT,
        INDEXER_LAMBDA_ROOT,
        REVIEW_APP_ROOT,
    ] {
        if !workspace.members.contains(root) {
            continue;
        }
        let transitive = workspace.transitive_deps(root);
        for forbidden in [LABELER_ROOT, LABELER_DOMAIN] {
            if transitive.contains(forbidden) {
                violations.push(Violation {
                    package: root.to_string(),
                    forbidden: forbidden.to_string(),
                    rule: "cli / openlore-indexer / openlore-indexer-lambda / openlore-review-app MUST NOT link openlore-labeler or labeler-domain (Core-3 / ADR-023)",
                });
            }
        }
    }
    violations
}
