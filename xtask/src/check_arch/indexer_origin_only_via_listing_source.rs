// -----------------------------------------------------------------------------
// `indexer_origin_only_via_listing_source` (ADR-077, DD-IPF-12)
// -----------------------------------------------------------------------------

use super::*;

/// Tokens that would let the indexer derive a record's origin without going
/// through `appview_domain::origin_of(ListingSource)`.
const INDEXER_ORIGIN_BYPASS_TOKENS: &[&str] = &["RecordOrigin::of", "RecordOrigin::AuthorPds"];

/// Pure rule: every origin-bypass token in an item that is NOT
/// `#[cfg(...)]`-gated (test modules are exempt), as findings.
pub fn classify_indexer_origin_bypass(source: &str) -> Vec<String> {
    INDEXER_ORIGIN_BYPASS_TOKENS
        .iter()
        .filter_map(|token| {
            classify_cfg_gated_token(source, token).map(|line| format!("`{token}` in `{line}`"))
        })
        .collect()
}

/// Effect shell for `indexer_origin_only_via_listing_source`. Scanning no
/// file at all is itself a finding (the rule must never pass vacuously).
pub fn scan_indexer_origin_only_via_listing_source(
    workspace_root: &Path,
) -> anyhow::Result<Vec<String>> {
    scan_indexer_sources(
        workspace_root,
        "indexer_origin_only_via_listing_source",
        classify_indexer_origin_bypass,
        "the indexer derives origin only through appview_domain::origin_of(ListingSource) \
         (ADR-077)",
    )
}

#[cfg(test)]
mod indexer_origin_rule_tests {
    use super::*;

    // --- indexer_origin_only_via_listing_source (ADR-077) ------------------

    #[test]
    fn an_ungated_origin_bypass_in_the_indexer_is_a_violation() {
        let source = "fn gate() {\n    let o = RecordOrigin::of(a, b);\n}\n\
                      fn trust() -> RecordOrigin {\n    RecordOrigin::AuthorPds\n}\n";
        assert_eq!(classify_indexer_origin_bypass(source).len(), 2);
    }

    #[test]
    fn origin_bypass_tokens_in_tests_and_comments_are_allowed() {
        let source = "// RecordOrigin::of in a comment\nfn gate() {\n    origin_of(s, f)\n}\n\
                      #[cfg(test)]\nmod tests {\n    fn m() {\n        RecordOrigin::of(a, b);\n    }\n}\n";
        assert!(classify_indexer_origin_bypass(source).is_empty());
    }

    #[test]
    fn the_real_indexer_derives_origin_only_through_the_listing_source() {
        let root = locate_workspace_root().expect("workspace root");
        let findings = scan_indexer_origin_only_via_listing_source(&root).expect("scan");
        assert!(findings.is_empty(), "{findings:?}");
    }

    #[test]
    fn the_indexer_origin_rule_refuses_to_pass_on_an_empty_tree() {
        let empty = std::env::temp_dir().join("openlore-xtask-no-indexer-sources");
        let findings = scan_indexer_origin_only_via_listing_source(&empty).expect("scan");
        assert_eq!(findings.len(), 1, "{findings:?}");
    }
}
