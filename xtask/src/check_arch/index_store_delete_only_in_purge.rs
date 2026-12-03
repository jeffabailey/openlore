// -----------------------------------------------------------------------------
// `index_store_delete_only_in_purge` (ADR-082, B6, boundary rule 2)
// -----------------------------------------------------------------------------

use super::*;

/// The index-store sources the delete rule scans.
const INDEX_STORE_SOURCE_DIR: &str = "crates/adapter-index-store/src";

/// The two upsert child clears that stay legal outside `purge*.rs`: an upsert
/// replaces one claim's evidence and outgoing references (whitespace-normalised).
const INDEX_STORE_CHILD_CLEARS: &[&str] = &[
    "DELETE FROM indexed_claim_evidence WHERE cid = ?",
    "DELETE FROM indexed_claim_references WHERE referencing_cid = ?",
];

/// Pure rule over one SQL literal of `file_name` in `adapter-index-store`:
/// `Some(excerpt)` iff it deletes, drops or truncates outside a `purge*.rs`
/// file and is not exactly one of the upsert's child clears.
pub fn classify_index_store_delete_literal(file_name: &str, literal: &str) -> Option<String> {
    let destructive = literal
        .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .any(|word| {
            DESTRUCTIVE_SQL_KEYWORDS
                .iter()
                .any(|keyword| word.eq_ignore_ascii_case(keyword))
        });
    let normalised = literal.split_whitespace().collect::<Vec<_>>().join(" ");
    (destructive
        && !file_name.starts_with("purge")
        && !INDEX_STORE_CHILD_CLEARS.contains(&normalised.as_str()))
    .then(|| excerpt_of(literal))
}

/// `syn` visitor collecting the string literals of PRODUCTION code, including
/// those inside macro bodies (`format!("DELETE …")`), so building SQL through
/// a macro cannot hide a statement from a rule.
struct MacroAwareLiteralCollector {
    literals: Vec<String>,
}

impl<'ast> Visit<'ast> for MacroAwareLiteralCollector {
    /// Doc comments and other attributes are not code.
    fn visit_attribute(&mut self, _attr: &'ast syn::Attribute) {}

    fn visit_item_mod(&mut self, item: &'ast syn::ItemMod) {
        if !is_test_only(&item.attrs) {
            syn::visit::visit_item_mod(self, item);
        }
    }

    fn visit_item_fn(&mut self, item: &'ast syn::ItemFn) {
        if !is_test_only(&item.attrs) {
            syn::visit::visit_item_fn(self, item);
        }
    }

    fn visit_macro(&mut self, mac: &'ast syn::Macro) {
        use syn::punctuated::Punctuated;
        if let Ok(args) =
            mac.parse_body_with(Punctuated::<syn::Expr, syn::Token![,]>::parse_terminated)
        {
            args.iter().for_each(|arg| self.visit_expr(arg));
        }
    }

    fn visit_lit_str(&mut self, lit: &'ast syn::LitStr) {
        self.literals.push(lit.value());
    }
}

/// Effect shell for `index_store_delete_only_in_purge`. A tree whose purge
/// module holds no DELETE is itself a finding (never passes vacuously).
pub fn scan_index_store_delete_only_in_purge(workspace_root: &Path) -> anyhow::Result<Vec<String>> {
    const RULE: &str = "index_store_delete_only_in_purge";
    let mut findings = Vec::new();
    let mut purge_deletes = 0usize;
    for path in rust_sources_under(&workspace_root.join(INDEX_STORE_SOURCE_DIR)) {
        let source = std::fs::read_to_string(&path)?;
        let file = syn::parse_file(&source)
            .map_err(|e| anyhow::anyhow!("syn parse {}: {e}", path.display()))?;
        let mut collector = MacroAwareLiteralCollector {
            literals: Vec::new(),
        };
        collector.visit_file(&file);
        let file_name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        if file_name.starts_with("purge") {
            purge_deletes += collector
                .literals
                .iter()
                .filter(|l| l.to_ascii_uppercase().contains("DELETE"))
                .count();
        }
        findings.extend(
            collector
                .literals
                .iter()
                .filter_map(|literal| classify_index_store_delete_literal(&file_name, literal))
                .map(|excerpt| {
                    format!(
                        "{RULE}: {}: destructive SQL outside purge*.rs: {excerpt} — only the \
                         purge module may delete from the index (ADR-082)",
                        path.display()
                    )
                }),
        );
    }
    if purge_deletes == 0 {
        findings.push(format!(
            "{RULE}: no DELETE in {INDEX_STORE_SOURCE_DIR}/purge*.rs — the rule would pass vacuously"
        ));
    }
    Ok(findings)
}

#[cfg(test)]
mod search_handler_read_only_tests {
    use super::*;

    // --- index_store_delete_only_in_purge / index_purge_only_in_pass_runner (ADR-082) ---
    // bypass: closed-world fixtures — each rule is a finite table of file kinds
    // (purge / other, runner / composition root / other) × statement kinds.

    #[test]
    fn index_store_destructive_sql_is_legal_only_in_purge_files_or_as_an_upsert_child_clear() {
        let table: [(&str, &str, bool); 7] = [
            (
                "lib.rs",
                "DELETE FROM indexed_claims WHERE author_did = ?",
                true,
            ),
            ("lib.rs", "drop table indexed_claims", true),
            ("schema.rs", "TRUNCATE indexed_claim_evidence", true),
            (
                "lib.rs",
                "DELETE FROM indexed_claim_evidence\n   WHERE cid = ?",
                false,
            ),
            (
                "lib.rs",
                "DELETE FROM indexed_claim_references WHERE referencing_cid = ?",
                false,
            ),
            (
                "purge.rs",
                "DELETE FROM indexed_claims WHERE author_did = $1",
                false,
            ),
            ("lib.rs", "SELECT deleted_at FROM indexed_claims", false),
        ];
        for (file, literal, violation) in table {
            assert_eq!(
                classify_index_store_delete_literal(file, literal).is_some(),
                violation,
                "{file}: {literal}"
            );
        }
    }

    #[test]
    fn a_delete_built_by_a_macro_is_still_seen() {
        let file = syn::parse_file(
            "fn f(c: &C) { c.execute(&format!(\"DELETE FROM indexed_claims WHERE {X}\"), []); }\n\
             /// DELETE in a doc comment is not code\nfn g() {}\n\
             #[cfg(test)] mod tests { fn t() { let _ = \"DROP TABLE x\"; } }",
        )
        .expect("parse");
        let mut collector = MacroAwareLiteralCollector {
            literals: Vec::new(),
        };
        collector.visit_file(&file);
        assert_eq!(
            collector.literals,
            vec!["DELETE FROM indexed_claims WHERE {X}".to_string()]
        );
    }
}
