// -----------------------------------------------------------------------------
// `indexer_guarded_clients_only` (ADR-077 §4, DD-IPF-5, R-IPF-7)
// -----------------------------------------------------------------------------

use super::*;

/// The unguarded HTTP-client constructors: a client built through them
/// resolves and connects without the transport policy (SSRF guard).
const INDEXER_UNGUARDED_CLIENT_TOKENS: &[&str] =
    &["AtProtoIngestAdapter::new", "IdentityLookup::new"];

/// Pure rule: every unguarded-client constructor in an item that is NOT
/// `#[cfg(...)]`-gated (test modules are exempt), as findings.
pub fn classify_indexer_unguarded_clients(source: &str) -> Vec<String> {
    INDEXER_UNGUARDED_CLIENT_TOKENS
        .iter()
        .filter_map(|token| {
            classify_cfg_gated_token(source, token).map(|line| format!("`{token}` in `{line}`"))
        })
        .collect()
}

/// Effect shell for `indexer_guarded_clients_only`, over both indexer roots.
/// Scanning no file at all is itself a finding (the rule must never pass
/// vacuously).
pub fn scan_indexer_guarded_clients_only(workspace_root: &Path) -> anyhow::Result<Vec<String>> {
    scan_sources_under(
        workspace_root,
        &[INDEXER_SOURCE_DIR, INDEXER_LAMBDA_SOURCE_DIR],
        "indexer_guarded_clients_only",
        classify_indexer_unguarded_clients,
        "the indexer wires only the ::guarded constructors (ADR-077 §4 SSRF guard)",
    )
}

#[cfg(test)]
mod indexer_origin_rule_tests {
    use super::*;

    // --- indexer_guarded_clients_only (ADR-077 §4) ---------------------------
    // bypass: closed-world token rule; one planted and one exempt source pin it.

    #[test]
    fn an_ungated_unguarded_client_in_the_indexer_is_a_violation() {
        let source = "fn wire() {\n    let a = AtProtoIngestAdapter::new(base);\n    \
                      let l = IdentityLookup::new(plc, plc);\n}\n";
        assert_eq!(classify_indexer_unguarded_clients(source).len(), 2);
    }

    #[test]
    fn guarded_constructors_and_test_only_unguarded_clients_are_allowed() {
        let source = "// AtProtoIngestAdapter::new in a comment\nfn wire() {\n    \
                      AtProtoIngestAdapter::guarded(base, policy)\n}\n\
                      #[cfg(test)]\nmod tests {\n    fn m() {\n        IdentityLookup::new(a, b);\n    }\n}\n";
        assert!(classify_indexer_unguarded_clients(source).is_empty());
    }

    #[test]
    fn the_real_indexer_wires_only_guarded_clients() {
        let root = locate_workspace_root().expect("workspace root");
        let findings = scan_indexer_guarded_clients_only(&root).expect("scan");
        assert!(findings.is_empty(), "{findings:?}");
    }

    /// A synthetic violation in the Lambda root reaches the shell's findings.
    #[test]
    fn an_unguarded_client_in_the_lambda_root_is_a_violation() {
        let tree = tempfile::tempdir().expect("temp dir");
        let dir = tree.path().join(INDEXER_LAMBDA_SOURCE_DIR);
        std::fs::create_dir_all(&dir).expect("source dir");
        std::fs::write(
            dir.join("pass.rs"),
            "fn wire() {\n    let l = IdentityLookup::new(plc, plc);\n}\n",
        )
        .expect("planted source");
        let findings = scan_indexer_guarded_clients_only(tree.path()).expect("scan");
        assert_eq!(findings.len(), 1, "{findings:?}");
    }

    #[test]
    fn the_guarded_clients_rule_refuses_to_pass_on_an_empty_tree() {
        let empty = std::env::temp_dir().join("openlore-xtask-no-indexer-sources");
        let findings = scan_indexer_guarded_clients_only(&empty).expect("scan");
        assert_eq!(findings.len(), 1, "{findings:?}");
    }
}
