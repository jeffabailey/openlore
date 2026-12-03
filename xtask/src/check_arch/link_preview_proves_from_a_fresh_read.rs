use super::*;

/// The review app's link preview route and what it may not name: the stored
/// GitHub verification (the port and its methods). The proof of a link is
/// the route's own fresh read, never the `github_links` row (C-GDL-10,
/// ADR-085 §2, U-26). Nor the claim-publish path (F-03, 03-05): the link
/// confirm admits its plan only through `restore_link_plan`, never
/// `restore_plan`, the queue's `owner_can_publish` gate, or the suggestion
/// state change of `mark_published` / `change_state`. The executor that
/// writes the confirmed link (`execute_link`) is held to the same rule.
const LINK_PREVIEW_ROUTE_SOURCES: &[&str] = &[
    "crates/openlore-review-app/src/routes/github_link.rs",
    "crates/openlore-review-app/src/executor.rs",
];

const LINK_PREVIEW_ROUTE_FORBIDDEN_TOKENS: &[&str] = &[
    "GithubLinkPort",
    "github_link",
    "record_verified_link",
    "mark_link_unverified",
    "restore_plan",
    "owner_can_publish",
    "mark_published",
    "change_state",
];

/// Effect shell for `link_preview_proves_from_a_fresh_read`.
pub fn scan_link_preview_proves_from_a_fresh_read(
    workspace_root: &Path,
) -> anyhow::Result<Vec<String>> {
    let mut findings = Vec::new();
    for relative in LINK_PREVIEW_ROUTE_SOURCES {
        let path = workspace_root.join(relative);
        anyhow::ensure!(
            path.is_file(),
            "{relative}: missing — link_preview_proves_from_a_fresh_read scans it; \
             a moved or renamed source must be renamed in LINK_PREVIEW_ROUTE_SOURCES too"
        );
        let source = std::fs::read_to_string(&path)?;
        findings.extend(
            reader_findings(&source, LINK_PREVIEW_ROUTE_FORBIDDEN_TOKENS)
                .into_iter()
                .map(|finding| {
                    format!(
                        "{relative}: {finding} — the link preview and confirm \
                         prove the link from their own fresh GitHub read, never read the stored \
                         verification and never take the claim-publish path \
                         (link_preview_proves_from_a_fresh_read, C-GDL-10 / U-26 / F-03)"
                    )
                }),
        );
    }
    Ok(findings)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::check_arch::test_support::*;

    // --- link_preview_proves_from_a_fresh_read (C-GDL-10, U-26) -------------

    #[test]
    fn link_preview_scan_reports_the_stored_verification_and_passes_the_real_tree() {
        let violating = tempfile::tempdir().expect("tempdir");
        let routes = violating
            .path()
            .join("crates/openlore-review-app/src/routes");
        std::fs::create_dir_all(&routes).expect("mkdir");
        std::fs::write(
            routes.join("github_link.rs"),
            "// the github_link row is never the proof\n\
             use ports::{GithubPort, PublishPlanPort};\n\
             fn row(links: &dyn GithubLinkPort) { links.github_link(\"d\"); }\n\
             fn keep(app: &App) { app.links.record_verified_link(\"d\", \"l\", 1, t); }\n\
             fn lapse(app: &App) { app.links.mark_link_unverified(\"d\", \"v\"); }\n\
             use review_domain::link_plan::restore_link_plan;\n\
             fn as_claim(d: &str, s: &P) { restore_plan(d, s); }\n\
             fn gate(app: &App, d: &str, k: &K) -> bool { owner_can_publish(app, d, k) }\n\
             fn moved(app: &App, p: &P) { mark_published(app, p); }\n\
             fn state(app: &App) { app.review_write.change_state(a, b, c, d, e); }\n",
        )
        .expect("write");
        std::fs::write(
            violating
                .path()
                .join("crates/openlore-review-app/src/executor.rs"),
            "",
        )
        .expect("write");
        let findings = scan_link_preview_proves_from_a_fresh_read(violating.path()).expect("scan");
        assert_eq!(
            findings.len(),
            LINK_PREVIEW_ROUTE_FORBIDDEN_TOKENS.len(),
            "{findings:?}"
        );
        for token in LINK_PREVIEW_ROUTE_FORBIDDEN_TOKENS {
            assert!(
                findings.iter().any(|f| f.contains(&format!("`{token}`"))),
                "{token}: {findings:?}"
            );
        }
        for allowed in ["GithubPort", "PublishPlanPort", "restore_link_plan"] {
            assert!(
                !findings.iter().any(|f| f.contains(&format!("`{allowed}`"))),
                "{allowed} is held by design: {findings:?}"
            );
        }

        assert_eq!(
            scan_link_preview_proves_from_a_fresh_read(real_workspace_root())
                .expect("scan real tree"),
            Vec::<String>::new(),
            "the real link preview route proves from its own fresh read"
        );
    }

    #[test]
    fn link_preview_scan_holds_the_link_executor_to_the_same_rule() {
        let violating = tempfile::tempdir().expect("tempdir");
        let src = violating.path().join("crates/openlore-review-app/src");
        std::fs::create_dir_all(src.join("routes")).expect("mkdir");
        std::fs::write(src.join("routes/github_link.rs"), "").expect("write");
        std::fs::write(
            src.join("executor.rs"),
            "use review_domain::link_plan::LinkPlan;\n\
             async fn execute_link(app: &App, plan: &LinkPlan) {\n\
                 app.links.github_link(plan.owner_did());\n\
                 mark_published(app, plan);\n\
             }\n",
        )
        .expect("write");
        let findings = scan_link_preview_proves_from_a_fresh_read(violating.path()).expect("scan");
        assert_eq!(findings.len(), 2, "{findings:?}");
        for token in ["github_link", "mark_published"] {
            assert!(
                findings.iter().any(|f| f
                    .starts_with("crates/openlore-review-app/src/executor.rs:")
                    && f.contains(&format!("`{token}`"))),
                "{token}: {findings:?}"
            );
        }
        assert!(
            !findings.iter().any(|f| f.contains("`LinkPlan`")),
            "{findings:?}"
        );
    }

    /// N5: a scanned source that is missing is an error, never a silent pass.
    #[test]
    fn link_preview_scan_refuses_a_missing_source() {
        let workspace = tempfile::tempdir().expect("tempdir");
        let routes = workspace
            .path()
            .join("crates/openlore-review-app/src/routes");
        std::fs::create_dir_all(&routes).expect("mkdir");
        std::fs::write(routes.join("github_link.rs"), "").expect("write");

        let error = scan_link_preview_proves_from_a_fresh_read(workspace.path())
            .expect_err("a missing source is an error");

        assert!(
            error
                .to_string()
                .contains("crates/openlore-review-app/src/executor.rs: missing"),
            "{error}"
        );
    }
}
