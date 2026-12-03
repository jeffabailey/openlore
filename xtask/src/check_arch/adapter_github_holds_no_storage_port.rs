use super::*;

/// Ports that store, sign or publish — or write or purge an identity-link
/// check (UC-8: the verb records, the adapter only reads) — none may appear
/// in `adapter-github`.
const STORAGE_AND_IDENTITY_PORTS: &[&str] = &[
    "StoragePort",
    "PeerStoragePort",
    "StoreReadPort",
    "IndexStorePort",
    "ContributionLinkPort",
    "IdentityPort",
    "IdentityResolvePort",
    "PdsPort",
    "PublishPort",
    "IdentityLinkCheckWritePort",
    "IdentityLinkCheckPurgePort",
];

/// Pure rule: every non-comment line of an `adapter-github` source naming a
/// storage / identity port, as `line N: <code>` findings.
pub fn classify_adapter_github_port_reference(source: &str) -> Vec<String> {
    source
        .lines()
        .enumerate()
        .filter(|(_, line)| !line.trim_start().starts_with("//"))
        .filter_map(|(index, line)| {
            STORAGE_AND_IDENTITY_PORTS
                .iter()
                .find(|port| contains_word(line, port))
                .map(|port| format!("line {}: `{port}` in `{}`", index + 1, line.trim()))
        })
        .collect()
}

/// Effect shell for `adapter_github_holds_no_storage_port`.
pub fn scan_adapter_github_port_references(workspace_root: &Path) -> anyhow::Result<Vec<String>> {
    let mut findings = Vec::new();
    for path in rust_sources_under(&workspace_root.join("crates/adapter-github/src")) {
        let source = std::fs::read_to_string(&path)?;
        findings.extend(
            classify_adapter_github_port_reference(&source)
                .into_iter()
                .map(|finding| {
                    format!(
                        "{}: {finding} — adapter-github may name no storage / identity port; \
                         a scrape reads GitHub and nothing else \
                         (adapter_github_holds_no_storage_port, DDD-16 / I-SCR-1)",
                        path.display()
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

    // --- adapter_github_holds_no_storage_port (DDD-16 / I-SCR-1) ----------

    #[test]
    fn github_port_guard_fires_on_a_storage_or_identity_port_but_not_on_comments() {
        let source = "//! holds NO `StoragePort`/`IdentityPort` reference\n\
             use ports::GithubPort;\n\
             struct Leaky { links: Box<dyn ports::ContributionLinkPort> }\n\
             fn sign(id: &dyn IdentityPort) {}\n";
        let findings = classify_adapter_github_port_reference(source);
        assert_eq!(findings.len(), 2, "{findings:?}");
        assert!(
            findings[0].contains("line 3") && findings[0].contains("ContributionLinkPort"),
            "{findings:?}"
        );
        assert!(
            findings[1].contains("line 4") && findings[1].contains("IdentityPort"),
            "{findings:?}"
        );
    }

    #[test]
    fn github_port_guard_fires_on_an_identity_link_check_writer_or_purger() {
        let source = "use ports::IdentityLinkCheckReadPort;\n\
             struct Writer { checks: Box<dyn ports::IdentityLinkCheckWritePort> }\n\
             fn purge(purger: &dyn IdentityLinkCheckPurgePort) {}\n";
        let findings = classify_adapter_github_port_reference(source);
        assert_eq!(findings.len(), 2, "{findings:?}");
        assert!(
            findings[0].contains("line 2") && findings[0].contains("IdentityLinkCheckWritePort"),
            "{findings:?}"
        );
        assert!(
            findings[1].contains("line 3") && findings[1].contains("IdentityLinkCheckPurgePort"),
            "{findings:?}"
        );
    }

    #[test]
    fn github_port_scan_reports_a_violating_tree_and_passes_the_real_tree() {
        let violating = tempfile::tempdir().expect("tempdir");
        let src = violating.path().join("crates/adapter-github/src");
        std::fs::create_dir_all(&src).expect("mkdir");
        std::fs::write(
            src.join("client.rs"),
            "pub struct GithubAdapter { store: Box<dyn ports::StoragePort> }\n",
        )
        .expect("write");
        let findings = scan_adapter_github_port_references(violating.path()).expect("scan");
        assert_eq!(findings.len(), 1, "{findings:?}");
        assert!(
            findings[0].contains("client.rs") && findings[0].contains("StoragePort"),
            "{findings:?}"
        );

        assert_eq!(
            scan_adapter_github_port_references(real_workspace_root()).expect("scan real tree"),
            Vec::<String>::new(),
            "the real adapter-github names no storage / identity port"
        );
    }
}
