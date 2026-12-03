use super::*;

/// The `identity list` verb module and what it may not name.
const IDENTITY_LIST_SOURCE: &str = "crates/cli/src/verbs/identity_list.rs";

const IDENTITY_LIST_FORBIDDEN_TOKENS: &[&str] = &[
    "IdentityLinkCheckWritePort",
    "IdentityLinkCheckPurgePort",
    "record_check",
    "purge_subject",
    "identity_link_check_writes",
    "identity_link_check_purge",
    "StoragePort",
    "DuckDbStorageAdapter",
    "IdentityPort",
    "GithubPort",
    // github-proof-social-accounts: a listing shows what this reader already
    // recorded, so it reaches no public resolver either (ADR-085 §6).
    "IdentityLookupPort",
    "identity_lookup",
    "Wiring",
];

/// The `infer people` verb module and what it may not name: the check-write
/// and purge ports, their methods and their wiring slots.
const INFER_PEOPLE_SOURCE: &str = "crates/cli/src/verbs/infer_people.rs";

const INFER_PEOPLE_FORBIDDEN_TOKENS: &[&str] = &[
    "IdentityLinkCheckWritePort",
    "IdentityLinkCheckPurgePort",
    "record_check",
    "purge_subject",
    "identity_link_check_writes",
    "identity_link_check_purge",
];

const VIEWER_ADAPTER_FORBIDDEN_TOKENS: &[&str] = &[
    "IdentityLinkCheckWritePort",
    "IdentityLinkCheckPurgePort",
    "record_check",
    "purge_subject",
    "identity_link_check_writes",
    "identity_link_check_purge",
    "IdentityPort",
    "sign_and_keep",
    "publish_signed_claim",
];

/// Effect shell for `identity_link_readers_hold_no_write_handle`.
pub fn scan_identity_link_readers_hold_no_write_handle(
    workspace_root: &Path,
) -> anyhow::Result<Vec<String>> {
    let mut findings = Vec::new();
    for (rel_path, tokens) in [
        (IDENTITY_LIST_SOURCE, IDENTITY_LIST_FORBIDDEN_TOKENS),
        (INFER_PEOPLE_SOURCE, INFER_PEOPLE_FORBIDDEN_TOKENS),
    ] {
        let path = workspace_root.join(rel_path);
        if !path.is_file() {
            continue;
        }
        let source = std::fs::read_to_string(&path)?;
        findings.extend(reader_findings(&source, tokens).into_iter().map(|finding| {
            format!(
                "{rel_path}: {finding} — a reader holds no check-write, purge, signing \
                         or GitHub handle (identity_link_readers_hold_no_write_handle, ADR-085 §7)"
            )
        }));
    }
    for path in rust_sources_under(&workspace_root.join(VIEWER_ADAPTER_SOURCES)) {
        let source = std::fs::read_to_string(&path)?;
        let rel_path = path
            .strip_prefix(workspace_root)
            .unwrap_or(&path)
            .display()
            .to_string();
        findings.extend(
            classify_forbidden_words(&source, VIEWER_ADAPTER_FORBIDDEN_TOKENS)
                .into_iter()
                .map(|finding| {
                    format!(
                        "{rel_path}: {finding} — the viewer shows linked identities holding no \
                         check-write, purge or signing handle \
                         (identity_link_readers_hold_no_write_handle, C-VL-1)"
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

    // --- identity_link_readers_hold_no_write_handle (ADR-085 §7) ------------

    #[test]
    fn reader_scan_reports_write_purge_signing_or_github_handles_and_passes_the_real_tree() {
        let violating = tempfile::tempdir().expect("tempdir");
        let verbs = violating.path().join("crates/cli/src/verbs");
        std::fs::create_dir_all(&verbs).expect("mkdir");
        std::fs::write(
            verbs.join("identity_list.rs"),
            "// never an IdentityPort here\n\
             use ports::{IdentityLinkCheckReadPort, IdentityLinkCheckWritePort};\n\
             fn run(wiring: &crate::wiring::Wiring) {}\n\
             fn sign(id: &dyn IdentityPort, gh: &dyn GithubPort, p: &dyn IdentityLinkCheckPurgePort) {}\n",
        )
        .expect("write");
        std::fs::write(
            verbs.join("infer_people.rs"),
            "fn sign(id: &dyn IdentityPort) {}\n\
             fn note(w: &dyn IdentityLinkCheckWritePort) {}\n",
        )
        .expect("write");
        let findings =
            scan_identity_link_readers_hold_no_write_handle(violating.path()).expect("scan");
        let named = |path: &str, token: &str| {
            findings
                .iter()
                .any(|f| f.starts_with(path) && f.contains(&format!("`{token}`")))
        };
        assert_eq!(findings.len(), 6, "{findings:?}");
        for token in [
            "IdentityLinkCheckWritePort",
            "Wiring",
            "IdentityPort",
            "GithubPort",
            "IdentityLinkCheckPurgePort",
        ] {
            assert!(named(IDENTITY_LIST_SOURCE, token), "{token}: {findings:?}");
        }
        assert!(
            named(INFER_PEOPLE_SOURCE, "IdentityLinkCheckWritePort"),
            "{findings:?}"
        );
        assert!(
            !named(INFER_PEOPLE_SOURCE, "IdentityPort"),
            "--sign is exempt: {findings:?}"
        );

        assert_eq!(
            scan_identity_link_readers_hold_no_write_handle(real_workspace_root())
                .expect("scan real tree"),
            Vec::<String>::new(),
            "the real readers hold read handles only"
        );
    }

    #[test]
    fn reader_scan_covers_the_viewer_adapter() {
        let violating = tempfile::tempdir().expect("tempdir");
        let viewer = violating
            .path()
            .join("crates/adapter-http-viewer/src/routes");
        std::fs::create_dir_all(&viewer).expect("mkdir");
        std::fs::write(
            viewer.join("links.rs"),
            "// an IdentityLinkCheckWritePort in a comment is no handle\n\
             use ports::{GithubPort, IdentityLinkCheckReadPort, IdentityLinkCheckWritePort};\n\
             fn erase(p: &dyn IdentityLinkCheckPurgePort) { p.purge_subject(\"d\"); }\n\
             fn sign(id: &dyn IdentityPort) {}\n",
        )
        .expect("write");
        let findings =
            scan_identity_link_readers_hold_no_write_handle(violating.path()).expect("scan");
        let named = |token: &str| {
            findings.iter().any(|f| {
                f.starts_with("crates/adapter-http-viewer/src/routes/links.rs")
                    && f.contains(&format!("`{token}`"))
            })
        };
        for token in [
            "IdentityLinkCheckWritePort",
            "IdentityLinkCheckPurgePort",
            "purge_subject",
            "IdentityPort",
        ] {
            assert!(named(token), "{token}: {findings:?}");
        }
        assert!(!named("GithubPort"), "/scrape keeps GitHub: {findings:?}");
        assert!(!named("IdentityLinkCheckReadPort"), "{findings:?}");
        assert_eq!(findings.len(), 4, "{findings:?}");

        assert_eq!(
            scan_identity_link_readers_hold_no_write_handle(real_workspace_root())
                .expect("scan real tree"),
            Vec::<String>::new(),
            "the real viewer holds read handles only"
        );
    }

    #[test]
    fn reader_scan_reports_method_calls_field_access_and_glob_imports() {
        let violating = tempfile::tempdir().expect("tempdir");
        let verbs = violating.path().join("crates/cli/src/verbs");
        std::fs::create_dir_all(&verbs).expect("mkdir");
        std::fs::write(
            verbs.join("identity_list.rs"),
            "use ports::*;\n\
             fn note(w: &W) { w.identity_link_check_writes.record_check(&c); }\n\
             fn erase(w: &W) { w.identity_link_check_purge.purge_subject(\"d\"); }\n\
             fn store(s: &dyn StoragePort, d: DuckDbStorageAdapter) {}\n",
        )
        .expect("write");
        std::fs::write(
            verbs.join("infer_people.rs"),
            "use crate::wiring::{*};\n\
             fn note(w: &W) { w.identity_link_check_writes.record_check(&c); }\n\
             fn erase(w: &W) { w.identity_link_check_purge.purge_subject(\"d\"); }\n\
             fn store(s: &dyn StoragePort) {}\n",
        )
        .expect("write");
        let findings =
            scan_identity_link_readers_hold_no_write_handle(violating.path()).expect("scan");
        let named = |path: &str, token: &str| {
            findings
                .iter()
                .any(|f| f.starts_with(path) && f.contains(&format!("`{token}`")))
        };
        let globbed = |path: &str| {
            findings
                .iter()
                .any(|f| f.starts_with(path) && f.contains("glob import"))
        };
        for token in [
            "record_check",
            "identity_link_check_writes",
            "purge_subject",
            "identity_link_check_purge",
            "StoragePort",
            "DuckDbStorageAdapter",
        ] {
            assert!(named(IDENTITY_LIST_SOURCE, token), "{token}: {findings:?}");
        }
        for token in [
            "record_check",
            "identity_link_check_writes",
            "purge_subject",
            "identity_link_check_purge",
        ] {
            assert!(named(INFER_PEOPLE_SOURCE, token), "{token}: {findings:?}");
        }
        assert!(
            !named(INFER_PEOPLE_SOURCE, "StoragePort"),
            "infer people reads the store by design: {findings:?}"
        );
        assert!(globbed(IDENTITY_LIST_SOURCE), "{findings:?}");
        assert!(globbed(INFER_PEOPLE_SOURCE), "{findings:?}");
        assert_eq!(findings.len(), 12, "{findings:?}");

        std::fs::write(
            verbs.join("identity_verify.rs"),
            "// use ports::*; in a comment is no import\nuse claim_domain::identity_link::*;\n",
        )
        .expect("write");
        let verify_findings =
            scan_identity_verify_holds_no_storage_or_signing_handle(violating.path())
                .expect("scan");
        assert_eq!(verify_findings.len(), 1, "{verify_findings:?}");
        assert!(verify_findings[0].contains("line 2: glob import"));
    }
}
