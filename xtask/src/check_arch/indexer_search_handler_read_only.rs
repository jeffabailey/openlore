// -----------------------------------------------------------------------------
// `indexer_search_handler_read_only` (ADR-082/083, B7, DD-IXD-9)
// -----------------------------------------------------------------------------

use super::*;

/// Names of a write or purge capability on the index or its object: none may
/// appear in the indexer's search-handler module (FR-IXD-2: no request can
/// change the index) or in a read-only Lambda mode (D-STZ-38).
const SEARCH_HANDLER_WRITE_TOKENS: &[&str] = &[
    "IndexStorePort",
    "IndexPurgePort",
    "upsert",
    "purge",
    "publish_if_match",
    "put_last_pass",
    "IndexObjectPort",
    "IndexObjectWritePort",
];

/// The one capability the search handler holds.
const SEARCH_HANDLER_READ_PORT: &str = "IndexReadPort";

/// Lambda search calls `head` and `fetch_to` only; the pass record is the
/// probe's to read (D-STZ-38).
const LAMBDA_SEARCH_PASS_RECORD_READ: &str = "get_last_pass";

/// The Lambda root's two read-only modes.
const LAMBDA_SEARCH_MODULE: &str = "crates/openlore-indexer-lambda/src/search.rs";

const LAMBDA_PROBE_MODULE: &str = "crates/openlore-indexer-lambda/src/probe.rs";

/// Pure rule over one search-handler source: every non-comment line of its
/// production part naming a write capability, plus a finding when the module
/// does not hold `IndexReadPort`.
pub fn classify_search_handler_read_only(source: &str) -> Vec<String> {
    let production = production_part(source);
    let missing_read_port = (!production.contains(SEARCH_HANDLER_READ_PORT))
        .then(|| format!("does not hold `{SEARCH_HANDLER_READ_PORT}`"));
    classify_forbidden_tokens(production, SEARCH_HANDLER_WRITE_TOKENS)
        .into_iter()
        .chain(missing_read_port)
        .collect()
}

/// One pure read-only rule over a module's source.
type ReadOnlyRule = fn(&str) -> Vec<String>;

/// Pure rule over the Lambda search module: the search-handler rule, plus no
/// read of the pass record.
pub fn classify_lambda_search_read_only(source: &str) -> Vec<String> {
    let reads_the_pass_record =
        classify_forbidden_tokens(production_part(source), &[LAMBDA_SEARCH_PASS_RECORD_READ]);
    classify_search_handler_read_only(source)
        .into_iter()
        .chain(reads_the_pass_record)
        .collect()
}

/// Pure rule over the Lambda probe module: no write capability. It holds no
/// store, so it needs no `IndexReadPort`, and it alone reads the pass record.
pub fn classify_lambda_probe_read_only(source: &str) -> Vec<String> {
    classify_forbidden_tokens(production_part(source), SEARCH_HANDLER_WRITE_TOKENS)
}

/// Effect shell for `indexer_search_handler_read_only`: every
/// `crates/openlore-indexer/src/*search*.rs`, and the Lambda search and probe
/// modules. Finding no search-handler module is itself a finding, and a missing
/// Lambda mode is an error (the rule must never pass vacuously).
pub fn scan_indexer_search_handler_read_only(workspace_root: &Path) -> anyhow::Result<Vec<String>> {
    const RULE: &str = "indexer_search_handler_read_only";
    let handlers: Vec<PathBuf> = rust_sources_under(&workspace_root.join(INDEXER_SOURCE_DIR))
        .into_iter()
        .filter(|path| {
            path.file_name()
                .is_some_and(|name| name.to_string_lossy().contains("search"))
        })
        .collect();
    if handlers.is_empty() {
        return Ok(vec![format!(
            "{RULE}: no search-handler module (*search*.rs) under {INDEXER_SOURCE_DIR} — \
             the rule would pass vacuously"
        )]);
    }
    let lambda_modes: [(PathBuf, ReadOnlyRule); 2] = [
        (
            workspace_root.join(LAMBDA_SEARCH_MODULE),
            classify_lambda_search_read_only,
        ),
        (
            workspace_root.join(LAMBDA_PROBE_MODULE),
            classify_lambda_probe_read_only,
        ),
    ];
    let self_host_handlers = handlers
        .into_iter()
        .map(|path| (path, classify_search_handler_read_only as ReadOnlyRule));
    let mut findings = Vec::new();
    for (path, classify) in self_host_handlers.chain(lambda_modes) {
        let source = std::fs::read_to_string(&path)
            .map_err(|error| anyhow::anyhow!("{RULE}: {}: {error}", path.display()))?;
        findings.extend(classify(&source).into_iter().map(|finding| {
            format!(
                "{RULE}: {}: {finding} — a read-only mode holds the read port only (B7, D-STZ-38)",
                path.display()
            )
        }));
    }
    Ok(findings)
}

#[cfg(test)]
mod search_handler_read_only_tests {
    //! `indexer_search_handler_read_only` (B7). State-delta over the declared
    //! universe {each write-capability token} x {planted line position}: planting
    //! one token on a code line adds exactly one finding; a comment line or the
    //! test module adds none.

    use super::*;

    use proptest::prelude::*;

    const CLEAN: &str = "use ports::IndexReadPort;\n\
                         fn handle(reads: &dyn IndexReadPort) {\n    let _ = reads;\n}\n";

    fn plant(line: &str, at: usize) -> String {
        let mut lines: Vec<&str> = CLEAN.lines().collect();
        lines.insert(at.min(lines.len()), line);
        lines.join("\n")
    }

    proptest! {
        #[test]
        fn a_planted_write_token_on_a_code_line_is_exactly_one_finding(
            token in proptest::sample::select(SEARCH_HANDLER_WRITE_TOKENS),
            at in 0..5usize,
        ) {
            let before = classify_search_handler_read_only(CLEAN);
            let after = classify_search_handler_read_only(&plant(&format!("    let w = {token};"), at));
            prop_assert!(before.is_empty(), "{:?}", before);
            prop_assert_eq!(after.len(), 1, "{:?}", after);
            prop_assert!(after[0].contains(token));
        }

        #[test]
        fn a_write_token_in_a_comment_or_the_test_module_is_no_finding(
            token in proptest::sample::select(SEARCH_HANDLER_WRITE_TOKENS),
            at in 0..5usize,
        ) {
            let commented = plant(&format!("    // {token}"), at);
            let test_only = format!("{CLEAN}#[cfg(test)]\nmod tests {{ fn t() {{ {token}; }} }}\n");
            prop_assert!(classify_search_handler_read_only(&commented).is_empty());
            prop_assert!(classify_search_handler_read_only(&test_only).is_empty());
        }
    }

    // bypass: single example — the read-port requirement is one boolean fact.
    #[test]
    fn a_search_handler_without_the_read_port_is_a_finding() {
        let findings = classify_search_handler_read_only("fn handle() {}\n");
        assert_eq!(findings.len(), 1, "{findings:?}");
    }

    // bypass: single example — integration over the REAL tree (wiring, not an invariant).
    #[test]
    fn the_real_search_handler_is_read_only() {
        let root = locate_workspace_root().expect("workspace root");
        let findings = scan_indexer_search_handler_read_only(&root).expect("scan");
        assert!(findings.is_empty(), "{findings:?}");
    }

    // bypass: single example — the non-vacuity guard on an empty tree.
    #[test]
    fn the_read_only_rule_refuses_to_pass_without_a_search_handler() {
        let empty = std::env::temp_dir().join("openlore-xtask-no-search-handler");
        let findings = scan_indexer_search_handler_read_only(&empty).expect("scan");
        assert_eq!(findings.len(), 1, "{findings:?}");
    }
}
