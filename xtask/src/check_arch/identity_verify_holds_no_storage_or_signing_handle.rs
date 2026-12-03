use super::*;

/// The `identity verify` verb module and what it may not name: the whole
/// store, signing and publishing, the purge, and the whole wiring.
const IDENTITY_VERIFY_SOURCE: &str = "crates/cli/src/verbs/identity_verify.rs";

const IDENTITY_VERIFY_FORBIDDEN_TOKENS: &[&str] = &[
    "StoragePort",
    "IdentityPort",
    "sign_and_keep",
    "publish_signed_claim",
    "PdsPort",
    "IdentityLinkCheckPurgePort",
    "purge_subject",
    "identity_link_check_purge",
    "Wiring",
];

/// Effect shell for `identity_verify_holds_no_storage_or_signing_handle`.
pub fn scan_identity_verify_holds_no_storage_or_signing_handle(
    workspace_root: &Path,
) -> anyhow::Result<Vec<String>> {
    let path = workspace_root.join(IDENTITY_VERIFY_SOURCE);
    if !path.is_file() {
        return Ok(Vec::new());
    }
    let source = std::fs::read_to_string(&path)?;
    Ok(reader_findings(&source, IDENTITY_VERIFY_FORBIDDEN_TOKENS)
        .into_iter()
        .map(|finding| {
            format!(
                "{IDENTITY_VERIFY_SOURCE}: {finding} — `identity verify` reads lineage \
                     through LinkLineageReadPort and holds no store, signing, publish or purge \
                     handle (identity_verify_holds_no_storage_or_signing_handle, C-GDL-6)"
            )
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::check_arch::test_support::*;

    // --- identity_verify_holds_no_storage_or_signing_handle (C-GDL-6) ------

    #[test]
    fn verify_scan_reports_store_signing_publish_purge_or_wiring_and_passes_the_real_tree() {
        let violating = tempfile::tempdir().expect("tempdir");
        let verbs = violating.path().join("crates/cli/src/verbs");
        std::fs::create_dir_all(&verbs).expect("mkdir");
        std::fs::write(
            verbs.join("identity_verify.rs"),
            "// never a StoragePort here\n\
             use ports::{GithubPort, IdentityLinkCheckWritePort, LinkLineageReadPort};\n\
             fn lineage(s: &dyn StoragePort, id: &dyn IdentityPort, pds: &dyn PdsPort) {}\n\
             fn sign(w: &crate::wiring::Wiring) { sign_and_keep(w); publish_signed_claim(w); }\n\
             fn erase(p: &dyn IdentityLinkCheckPurgePort) { p.purge_subject(\"d\"); }\n\
             fn slot(w: &W) { w.identity_link_check_purge; }\n",
        )
        .expect("write");
        let findings = scan_identity_verify_holds_no_storage_or_signing_handle(violating.path())
            .expect("scan");
        assert_eq!(
            findings.len(),
            IDENTITY_VERIFY_FORBIDDEN_TOKENS.len(),
            "{findings:?}"
        );
        for token in IDENTITY_VERIFY_FORBIDDEN_TOKENS {
            assert!(
                findings.iter().any(|f| f.contains(&format!("`{token}`"))),
                "{token}: {findings:?}"
            );
        }
        for allowed in [
            "GithubPort",
            "IdentityLinkCheckWritePort",
            "LinkLineageReadPort",
        ] {
            assert!(
                !findings.iter().any(|f| f.contains(&format!("`{allowed}`"))),
                "{allowed} is held by design: {findings:?}"
            );
        }

        assert_eq!(
            scan_identity_verify_holds_no_storage_or_signing_handle(real_workspace_root())
                .expect("scan real tree"),
            Vec::<String>::new(),
            "the real verify verb holds the narrow handles only"
        );
    }
}
