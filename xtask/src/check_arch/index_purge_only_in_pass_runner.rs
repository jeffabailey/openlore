// -----------------------------------------------------------------------------
// `index_purge_only_in_pass_runner` (ADR-082, B6, boundary rule 1)
// -----------------------------------------------------------------------------

use super::*;

/// The one module that may purge (D-STZ-42): the pass contract both the runner
/// and the Lambda root use, so the Lambda root need not depend on `pass_runner`.
const PURGE_CONTRACT_FILE: &str = "runner_contract.rs";

/// The purge capability, its plan, the contract's private entry point, and the
/// wiring field it must never live in (review M1: naming the entry point or
/// reaching for the field outside the contract is a finding, not just naming
/// the port).
const PURGE_CAPABILITY_TOKENS: &[&str] = &[
    "IndexPurgePort",
    "purge_author",
    "plan_purge",
    "purge_unlisted_authors",
    ".index_purge",
    "index_purge:",
];

/// A composition root may NAME the port to wire it and hand it to the
/// runner, never purge, plan, call the contract's entry point, or keep the
/// handle in the wiring.
const PURGE_CALL_TOKENS: &[&str] = &[
    "purge_author",
    "plan_purge",
    "purge_unlisted_authors",
    ".index_purge",
    "index_purge:",
];

/// The contract's purge entry point must stay private to it.
const RUNNER_PURGE_EXPORT_TOKENS: &[&str] = &[
    "pub fn purge_unlisted_authors",
    "pub(crate) fn purge_unlisted_authors",
];

/// The indexer's composition-root files.
const INDEXER_COMPOSITION_ROOT: &[&str] = &["main.rs", "run.rs"];

/// The Lambda root's composition-root file.
const INDEXER_LAMBDA_COMPOSITION_ROOT: &[&str] = &["main.rs"];

/// Pure rule over one indexer source's production part: the contract
/// ([`PURGE_CONTRACT_FILE`]) may purge but not export its entry point; the
/// composition root may name `IndexPurgePort`; no other module may name the
/// capability, the entry point or a purge field at all.
pub fn classify_index_purge_capability(file_name: &str, source: &str) -> Vec<String> {
    let tokens = if file_name == PURGE_CONTRACT_FILE {
        RUNNER_PURGE_EXPORT_TOKENS
    } else if INDEXER_COMPOSITION_ROOT.contains(&file_name) {
        PURGE_CALL_TOKENS
    } else {
        PURGE_CAPABILITY_TOKENS
    };
    classify_forbidden_tokens(production_part(source), tokens)
}

/// Pure rule over one Lambda root source: its `main.rs` may name
/// `IndexPurgePort` to wire it; no other module may name the capability.
fn classify_lambda_purge_capability(file_name: &str, source: &str) -> Vec<String> {
    let tokens = if INDEXER_LAMBDA_COMPOSITION_ROOT.contains(&file_name) {
        PURGE_CALL_TOKENS
    } else {
        PURGE_CAPABILITY_TOKENS
    };
    classify_forbidden_tokens(production_part(source), tokens)
}

/// The file name and text of each Rust source under `dir`.
fn named_sources(dir: &Path) -> anyhow::Result<Vec<(PathBuf, String, String)>> {
    rust_sources_under(dir)
        .into_iter()
        .map(|path| {
            let source = std::fs::read_to_string(&path)?;
            let file_name = path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            Ok((path, file_name, source))
        })
        .collect()
}

/// Effect shell for `index_purge_only_in_pass_runner`, over both roots. A tree
/// whose contract never purges is itself a finding (never passes vacuously).
pub fn scan_index_purge_only_in_pass_runner(workspace_root: &Path) -> anyhow::Result<Vec<String>> {
    const RULE: &str = "index_purge_only_in_pass_runner";
    let indexer = named_sources(&workspace_root.join(INDEXER_SOURCE_DIR))?;
    let lambda = named_sources(&workspace_root.join(INDEXER_LAMBDA_SOURCE_DIR))?;
    let contract_purges = indexer.iter().any(|(_, file_name, source)| {
        file_name == PURGE_CONTRACT_FILE && production_part(source).contains("purge_author")
    });
    let classified = |sources: &[(PathBuf, String, String)],
                      classify: fn(&str, &str) -> Vec<String>| {
        sources
            .iter()
            .flat_map(|(path, file_name, source)| {
                classify(file_name, source).into_iter().map(|finding| {
                    format!(
                        "{RULE}: {}: {finding} — only {PURGE_CONTRACT_FILE} may purge \
                         (ADR-082, D-STZ-42)",
                        path.display()
                    )
                })
            })
            .collect::<Vec<_>>()
    };
    let mut findings = classified(&indexer, classify_index_purge_capability);
    findings.extend(classified(&lambda, classify_lambda_purge_capability));
    if !contract_purges {
        findings.push(format!(
            "{RULE}: {PURGE_CONTRACT_FILE} under {INDEXER_SOURCE_DIR} does not call purge_author — \
             the rule would pass vacuously"
        ));
    }
    Ok(findings)
}

#[cfg(test)]
mod search_handler_read_only_tests {
    use super::*;

    #[test]
    fn only_the_pass_runner_may_purge_and_the_composition_root_may_only_wire_the_port() {
        let wires = "let purge: Arc<dyn IndexPurgePort> = store;\n";
        let purges = "purge.purge_author(&did.0);\n";
        let plans = "let plan = plan_purge(&listed, authors);\n";
        let in_tests =
            "#[cfg(test)]\nmod tests { fn t(p: &dyn IndexPurgePort) { p.purge_author(\"x\"); } }\n";
        for source in [wires, purges, plans] {
            assert!(classify_index_purge_capability("runner_contract.rs", source).is_empty());
        }
        assert!(classify_index_purge_capability("run.rs", wires).is_empty());
        assert_eq!(classify_index_purge_capability("run.rs", purges).len(), 1);
        assert_eq!(classify_index_purge_capability("main.rs", plans).len(), 1);
        for name in ["control.rs", "health.rs", "search_handler.rs"] {
            assert_eq!(
                classify_index_purge_capability(name, wires).len(),
                1,
                "{name}"
            );
            assert_eq!(
                classify_index_purge_capability(name, purges).len(),
                1,
                "{name}"
            );
            assert!(
                classify_index_purge_capability(name, in_tests).is_empty(),
                "{name}"
            );
        }
    }

    /// Review M1: the rule proves more than the port's absence — the runner's
    /// entry point and a purge handle kept in the wiring are findings outside
    /// the runner, and the runner may not export its entry point.
    #[test]
    fn the_purge_entry_point_and_handle_are_findings_outside_the_runner() {
        let table: [(&str, &str, usize); 9] = [
            (
                "ingest_pass.rs",
                "match purge_unlisted_authors(purge.as_ref(), repo_dids) {\n",
                1,
            ),
            (
                "ingest_pass.rs",
                "let Some(purge) = &wiring.index_purge else {\n",
                1,
            ),
            (
                "ingest_pass.rs",
                "match purge.purge_unlisted(repo_dids) {\n",
                0,
            ),
            (
                "run.rs",
                "    pub index_purge: Option<SharedIndexPurge>,\n",
                1,
            ),
            (
                "run.rs",
                "use crate::runner_contract::purge_unlisted_authors;\n",
                1,
            ),
            ("run.rs", "check_probe(\"index_purge\", purge.probe())\n", 0),
            (
                "runner_contract.rs",
                "pub fn purge_unlisted_authors(p: &P) {}\n",
                1,
            ),
            (
                "runner_contract.rs",
                "fn purge_unlisted_authors(p: &P) {}\n",
                0,
            ),
            ("runner_contract.rs", "purge.purge_author(&did.0);\n", 0),
        ];
        for (file, source, findings) in table {
            assert_eq!(
                classify_index_purge_capability(file, source).len(),
                findings,
                "{file}: {source}"
            );
        }
    }

    #[test]
    fn the_purge_rules_pass_on_the_real_tree_and_refuse_a_vacuous_one() {
        let root = locate_workspace_root().expect("workspace root");
        assert_eq!(
            scan_index_store_delete_only_in_purge(&root).expect("scan"),
            Vec::<String>::new()
        );
        assert_eq!(
            scan_index_purge_only_in_pass_runner(&root).expect("scan"),
            Vec::<String>::new()
        );
        let empty = std::env::temp_dir().join("openlore-xtask-no-index-sources");
        assert_eq!(
            scan_index_store_delete_only_in_purge(&empty)
                .expect("scan")
                .len(),
            1
        );
        assert_eq!(
            scan_index_purge_only_in_pass_runner(&empty)
                .expect("scan")
                .len(),
            1
        );
    }

    /// D-STZ-42: the purge moved out of the runner, so only the contract module
    /// may purge, in the indexer alone; the Lambda root's `main.rs` may wire the
    /// port and nothing else there may name it. Scanned on a planted tree, so a
    /// violation really reaches the shell's findings.
    #[test]
    fn a_purge_outside_the_runner_contract_is_refused_on_either_root() {
        const PURGES: &str = "fn go(p: &P) { p.purge_author(\"did\"); }\n";
        const WIRES: &str = "let purge: Arc<dyn IndexPurgePort> = store;\n";
        const INDEXER: &str = "crates/openlore-indexer/src";
        const LAMBDA: &str = "crates/openlore-indexer-lambda/src";
        let scan = |planted: &[(&str, &str, &str)]| {
            let tree = tempfile::tempdir().expect("temp dir");
            for (dir, file, source) in planted {
                let dir = tree.path().join(dir);
                std::fs::create_dir_all(&dir).expect("source dir");
                std::fs::write(dir.join(file), source).expect("planted source");
            }
            scan_index_purge_only_in_pass_runner(tree.path()).expect("scan")
        };
        let contract = (INDEXER, "runner_contract.rs", PURGES);

        assert_eq!(scan(&[contract]), Vec::<String>::new());
        let table: [((&str, &str, &str), usize); 8] = [
            ((INDEXER, "pass_runner.rs", PURGES), 1),
            ((INDEXER, "ingest_pass.rs", PURGES), 1),
            ((LAMBDA, "pass.rs", PURGES), 1),
            ((LAMBDA, "pass.rs", WIRES), 1),
            ((LAMBDA, "main.rs", WIRES), 0),
            ((LAMBDA, "main.rs", PURGES), 1),
            ((LAMBDA, "run.rs", WIRES), 1),
            ((LAMBDA, "runner_contract.rs", PURGES), 1),
        ];
        for (planted, findings) in table {
            let found = scan(&[contract, planted]);
            assert_eq!(found.len(), findings, "{planted:?}: {found:?}");
        }

        for tree in [
            vec![(INDEXER, "pass_runner.rs", PURGES)],
            vec![(LAMBDA, "runner_contract.rs", PURGES)],
            vec![(
                INDEXER,
                "runner_contract.rs",
                "#[cfg(test)]\nmod tests { fn t(p: &P) { p.purge_author(\"x\"); } }\n",
            )],
        ] {
            assert!(
                scan(&tree)
                    .iter()
                    .any(|finding| finding.contains("pass vacuously")),
                "{tree:?}"
            );
        }
    }
}
