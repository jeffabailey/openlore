// -----------------------------------------------------------------------------
// Review-app rules (bluesky-claim-review-app, component-boundaries §5)
// -----------------------------------------------------------------------------
//
// The hosted review app is the THIRD composition root (ADR-072). It reaches a
// user's PDS only through the OAuth client (create-only, I-BRA-8) and keeps
// private state in its own owner-scoped store (ADR-074). Rules:
//
// * `review_app_capability_boundary` (dep graph): the app links none of the
//   CLI's store/PDS/viewer/publish or the indexer's server/store/query
//   adapters; `cli` / `openlore-indexer` link neither review adapter nor the
//   app; only the app (and exempt tooling) reaches the two review adapters.
// * `review_app_holds_no_signing_identity` (source scan of the app).
// * `user_repo_write_is_create_only` (source scan of the OAuth adapter).
// * `review_store_owner_scoped_sql` (SQL literals of the review store).
// * `review_app_log_field_allowlist` (tracing events in the app + adapters).

use super::*;

/// The two adapters only the review app may link.
const REVIEW_APP_ADAPTERS: &[&str] = &["adapter-atproto-oauth", "adapter-review-store"];

/// The CLI / indexer capabilities the review app must never reach.
/// Note (ADR-009): read-only `adapter-index-query` (HTTP XRPC client) is
/// permitted for `/search`; all store, server, and write adapters stay forbidden.
const REVIEW_APP_FORBIDDEN_DEPS: &[&str] = &[
    "adapter-duckdb",
    "adapter-atproto-pds",
    "adapter-publish-http",
    "adapter-http-viewer",
    "adapter-xrpc-query-server",
    "adapter-index-store",
];

/// Pure dep-graph check for the third root. A missing crate skips its arm.
pub fn check_review_app_capability_boundary(workspace: &Workspace) -> Vec<Violation> {
    let mut violations = Vec::new();
    if workspace.members.contains(REVIEW_APP_ROOT) {
        let transitive = workspace.transitive_deps(REVIEW_APP_ROOT);
        violations.extend(
            REVIEW_APP_FORBIDDEN_DEPS
                .iter()
                .filter(|dep| transitive.contains(**dep))
                .map(|dep| Violation {
                    package: REVIEW_APP_ROOT.to_string(),
                    forbidden: (*dep).to_string(),
                    rule: "openlore-review-app MUST NOT reach the CLI's store/PDS/viewer/publish \
                           or the indexer's server/store/query adapters (ADR-072 / I-BRA-7)",
                }),
        );
    }
    for root in ["cli", INDEXER_ROOT] {
        if !workspace.members.contains(root) {
            continue;
        }
        let transitive = workspace.transitive_deps(root);
        violations.extend(
            REVIEW_APP_ADAPTERS
                .iter()
                .chain([REVIEW_APP_ROOT].iter())
                .filter(|dep| transitive.contains(**dep))
                .map(|dep| Violation {
                    package: root.to_string(),
                    forbidden: (*dep).to_string(),
                    rule: "cli / openlore-indexer MUST NOT link the review app or its OAuth / \
                           private-store adapters (ADR-072: disjoint composition roots)",
                }),
        );
    }
    for member in &workspace.members {
        let exempt = member == REVIEW_APP_ROOT
            || ADAPTER_DEPENDENT_EXEMPT_MEMBERS.contains(&member.as_str())
            || REVIEW_APP_ADAPTERS.contains(&member.as_str());
        if exempt {
            continue;
        }
        let direct = workspace.deps.get(member).cloned().unwrap_or_default();
        violations.extend(
            REVIEW_APP_ADAPTERS
                .iter()
                .filter(|dep| direct.contains(**dep))
                .map(|dep| Violation {
                    package: member.clone(),
                    forbidden: (*dep).to_string(),
                    rule: "only openlore-review-app may depend on adapter-atproto-oauth / \
                           adapter-review-store (ADR-072)",
                }),
        );
    }
    violations
}

#[cfg(test)]
mod review_app_rule_tests {
    use super::*;
    use crate::check_arch::root_shape_test_support::*;

    #[test]
    fn the_review_app_reaching_a_cli_capability_is_a_violation() {
        for forbidden in REVIEW_APP_FORBIDDEN_DEPS {
            let mut rows = compliant();
            let leaked: &'static [&'static str] = Box::leak(Box::new([*forbidden]));
            rows[0] = ("openlore-review-app", leaked);
            let v = check_review_app_capability_boundary(&ws(&rows));
            assert!(
                v.iter()
                    .any(|x| x.package == "openlore-review-app" && x.forbidden == *forbidden),
                "{forbidden}: {v:?}"
            );
        }
    }

    #[test]
    fn cli_or_indexer_linking_a_review_adapter_is_a_violation() {
        for root in ["cli", "openlore-indexer"] {
            for guarded in [
                "adapter-atproto-oauth",
                "adapter-review-store",
                "openlore-review-app",
            ] {
                let mut rows = compliant();
                let leaked: &'static [&'static str] = Box::leak(Box::new([guarded]));
                rows.retain(|(n, _)| *n != root);
                rows.push((root, leaked));
                let v = check_review_app_capability_boundary(&ws(&rows));
                assert!(
                    v.iter()
                        .any(|x| x.package == root && x.forbidden == guarded),
                    "{root} -> {guarded}: {v:?}"
                );
            }
        }
    }

    #[test]
    fn another_crate_depending_on_a_review_adapter_is_a_violation() {
        let mut rows = compliant();
        rows.push(("viewer-domain", &["adapter-review-store"]));
        let v = check_review_app_capability_boundary(&ws(&rows));
        assert!(v
            .iter()
            .any(|x| x.package == "viewer-domain" && x.forbidden == "adapter-review-store"));
    }
}
