// -----------------------------------------------------------------------------
// `review_accounts_write_only_in_github_route` (component-boundaries §3, I-01)
// -----------------------------------------------------------------------------

use super::*;

/// The accounts write port's names: the port, its one method and the app's
/// slot holding it.
const REVIEW_ACCOUNTS_WRITE_TOKENS: &[&str] =
    &["GithubAccountsWrite", "add_or_reverify", "accounts_write"];

/// The one route allowed to add accounts.
pub const REVIEW_ACCOUNTS_WRITE_ROUTE: &str = "crates/openlore-review-app/src/routes/github.rs";

const REVIEW_ACCOUNTS_WRITE_EXEMPT_SOURCES: &[&str] = &[
    REVIEW_ACCOUNTS_WRITE_ROUTE,
    "crates/openlore-review-app/src/http.rs",
    "crates/openlore-review-app/src/wiring.rs",
];

/// Pure rule for one review-app source at `rel_path`: outside the GitHub
/// step's route and the composition root, every non-test line naming the
/// accounts write port, its method or its slot, as findings.
pub fn classify_review_accounts_write(rel_path: &str, source: &str) -> Vec<String> {
    if REVIEW_ACCOUNTS_WRITE_EXEMPT_SOURCES.contains(&rel_path) {
        return Vec::new();
    }
    REVIEW_ACCOUNTS_WRITE_TOKENS
        .iter()
        .filter_map(|token| {
            classify_cfg_gated_token(source, token).map(|line| {
                format!(
                    "review_accounts_write_only_in_github_route: {rel_path}: `{token}` in \
                     `{line}` — only {REVIEW_ACCOUNTS_WRITE_ROUTE} adds accounts (I-01)"
                )
            })
        })
        .collect()
}

/// Effect shell for `review_accounts_write_only_in_github_route`; a route
/// that does not call the write port is reported too, so the rule cannot
/// pass vacuously.
pub fn scan_review_accounts_write_only_in_github_route(
    workspace_root: &Path,
) -> anyhow::Result<Vec<String>> {
    let mut findings = Vec::new();
    for path in rust_sources_under(&workspace_root.join(REVIEW_APP_SOURCE_DIR)) {
        let rel_path = path
            .strip_prefix(workspace_root)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        findings.extend(classify_review_accounts_write(
            &rel_path,
            &std::fs::read_to_string(&path)?,
        ));
    }
    let route = std::fs::read_to_string(workspace_root.join(REVIEW_ACCOUNTS_WRITE_ROUTE))
        .unwrap_or_default();
    if !route.contains("add_or_reverify") {
        findings.push(format!(
            "review_accounts_write_only_in_github_route: {REVIEW_ACCOUNTS_WRITE_ROUTE} does not \
             call add_or_reverify — the rule would pass vacuously"
        ));
    }
    Ok(findings)
}

#[cfg(test)]
mod search_handler_read_only_tests {
    use super::*;

    #[test]
    fn the_accounts_write_port_is_named_only_by_the_github_route_and_the_root() {
        let holder = "fn add(app: &App) { app.accounts_write.add_or_reverify(o, l, 1, 3, t); }\n";
        let held_by_scan =
            classify_review_accounts_write("crates/openlore-review-app/src/scan.rs", holder);
        assert_eq!(held_by_scan.len(), 2, "{held_by_scan:?}");
        assert!(held_by_scan
            .iter()
            .all(|f| f.contains("review_accounts_write_only_in_github_route")));
        let port = "use ports::GithubAccountsWrite;\n";
        assert_eq!(
            classify_review_accounts_write("crates/openlore-review-app/src/routes/repos.rs", port)
                .len(),
            1
        );
        for exempt in REVIEW_ACCOUNTS_WRITE_EXEMPT_SOURCES {
            assert!(classify_review_accounts_write(exempt, holder).is_empty());
        }
        let test_only = "#[cfg(test)]\nmod tests {\n    fn seed(s: &S) { s.add_or_reverify(o, l, 1, 3, t); }\n}\n";
        assert!(classify_review_accounts_write(
            "crates/openlore-review-app/src/routes/review.rs",
            test_only
        )
        .is_empty());
    }
}
