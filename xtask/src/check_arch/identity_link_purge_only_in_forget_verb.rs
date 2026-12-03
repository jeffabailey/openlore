use super::*;

/// The purge capability's names: the port, its one method and the composition
/// root's slot holding it.
const IDENTITY_LINK_PURGE_TOKENS: &[&str] = &[
    "IdentityLinkCheckPurgePort",
    "purge_subject",
    "identity_link_check_purge",
];

/// The `identity forget` verb module — the one consumer of the purge.
const IDENTITY_FORGET_SOURCE: &str = "crates/cli/src/verbs/identity_forget.rs";

/// The sources allowed to name the purge: its definition and re-export
/// (ports), its adapter (adapter-duckdb), the composition root and dispatch
/// (cli wiring/lib), and the forget verb itself.
const IDENTITY_LINK_PURGE_EXEMPT_SOURCES: &[&str] = &[
    "crates/ports/src/identity_link_check.rs",
    "crates/ports/src/lib.rs",
    IDENTITY_LINK_PURGE_SOURCE,
    "crates/cli/src/wiring.rs",
    "crates/cli/src/lib.rs",
    IDENTITY_FORGET_SOURCE,
];

/// Effect shell for `identity_link_purge_only_in_forget_verb`: outside the
/// exempt sources, no production source under `crates/*/src` names the purge
/// port, its method or its wiring slot; a tree whose forget verb does not name
/// the port is reported too, so the rule cannot pass vacuously.
pub fn scan_identity_link_purge_only_in_forget_verb(
    workspace_root: &Path,
) -> anyhow::Result<Vec<String>> {
    const RULE: &str = "identity_link_purge_only_in_forget_verb";
    let exempt: Vec<PathBuf> = IDENTITY_LINK_PURGE_EXEMPT_SOURCES
        .iter()
        .map(|rel| workspace_root.join(rel))
        .collect();
    let mut findings = Vec::new();
    for path in rust_sources_under(&workspace_root.join("crates")) {
        if exempt.contains(&path) || !path.components().any(|c| c.as_os_str() == "src") {
            continue;
        }
        findings.extend(
            classify_forbidden_words(&std::fs::read_to_string(&path)?, IDENTITY_LINK_PURGE_TOKENS)
                .into_iter()
                .map(|finding| {
                    format!(
                        "{RULE}: {}: {finding} — only {IDENTITY_FORGET_SOURCE} may hold the \
                         check purge (C-GDL-5, ADR-085 §7)",
                        path.display()
                    )
                }),
        );
    }
    let forget_source =
        std::fs::read_to_string(workspace_root.join(IDENTITY_FORGET_SOURCE)).unwrap_or_default();
    if classify_forbidden_words(&forget_source, &["IdentityLinkCheckPurgePort"]).is_empty() {
        findings.push(format!(
            "{RULE}: {IDENTITY_FORGET_SOURCE} does not hold IdentityLinkCheckPurgePort — \
             the rule would pass vacuously"
        ));
    }
    Ok(findings)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::check_arch::test_support::*;

    // --- identity_link_purge_only_in_forget_verb (ADR-085 §7, C-GDL-5) ------

    #[test]
    fn purge_scan_reports_the_purge_outside_the_forget_verb_and_passes_the_real_tree() {
        let violating = tempfile::tempdir().expect("tempdir");
        let root = violating.path();
        let write = |rel: &str, body: &str| {
            let path = root.join(rel);
            std::fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
            std::fs::write(path, body).expect("write");
        };
        let names_the_purge = "fn forget(p: &dyn IdentityLinkCheckPurgePort, w: &Wiring) {\n    \
             p.purge_subject(\"did:plc:x\");\n    \
             w.identity_link_check_purge.as_ref();\n}\n";
        for exempt in IDENTITY_LINK_PURGE_EXEMPT_SOURCES {
            write(exempt, names_the_purge);
        }
        write("crates/cli/src/verbs/identity_verify.rs", names_the_purge);
        write(
            "crates/review-app/src/routes.rs",
            "// an IdentityLinkCheckPurgePort is never held here\n\
             fn erase(w: &Wiring) { w.identity_link_check_purge.purge_subject(\"d\"); }\n",
        );

        let findings = scan_identity_link_purge_only_in_forget_verb(root).expect("scan");
        let named = |path: &str, token: &str| {
            findings
                .iter()
                .any(|f| f.contains(path) && f.contains(&format!("`{token}`")))
        };
        assert_eq!(findings.len(), 5, "{findings:?}");
        for token in IDENTITY_LINK_PURGE_TOKENS {
            assert!(
                named("crates/cli/src/verbs/identity_verify.rs", token),
                "{token}: {findings:?}"
            );
        }
        assert!(
            named(
                "crates/review-app/src/routes.rs",
                "identity_link_check_purge"
            ),
            "{findings:?}"
        );
        assert!(
            named("crates/review-app/src/routes.rs", "purge_subject"),
            "{findings:?}"
        );

        let no_forget = tempfile::tempdir().expect("tempdir");
        std::fs::create_dir_all(no_forget.path().join("crates/cli/src/verbs")).expect("mkdir");
        let vacuous = scan_identity_link_purge_only_in_forget_verb(no_forget.path()).expect("scan");
        assert_eq!(vacuous.len(), 1, "{vacuous:?}");
        assert!(vacuous[0].contains("vacuously"), "{vacuous:?}");

        assert_eq!(
            scan_identity_link_purge_only_in_forget_verb(real_workspace_root())
                .expect("scan real tree"),
            Vec::<String>::new(),
            "only identity forget holds the purge"
        );
    }
}
