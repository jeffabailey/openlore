// `contribution_links_append_only` + `adapter_github_holds_no_storage_port`
// (contributor-philosophy-inference DDD-5 / DDD-16).
//
// The `contribution_links` table is append-only: a link is added or refreshed
// by the snapshot upsert (`INSERT … ON CONFLICT … DO UPDATE`) and never
// deleted, dropped, truncated or rewritten by a bare `UPDATE`. And the
// GitHub adapter — the scraper's only network edge — names no storage or
// identity port, so a scrape can never write or sign on its own.

use super::*;

/// The append-only table the rule guards.
const CONTRIBUTION_LINKS_TABLE: &str = "contribution_links";

/// Pure rule: `Some(excerpt)` iff one SQL literal names `contribution_links`
/// together with a `DELETE` / `DROP` / `TRUNCATE`, or with an `UPDATE` that
/// is not the upsert's `DO UPDATE` arm.
pub fn classify_contribution_links_literal(literal: &str) -> Option<String> {
    if !contains_word(literal, CONTRIBUTION_LINKS_TABLE) {
        return None;
    }
    let words: Vec<String> = literal
        .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .filter(|word| !word.is_empty())
        .map(str::to_ascii_uppercase)
        .collect();
    let destructive = words
        .iter()
        .any(|word| DESTRUCTIVE_SQL_KEYWORDS.contains(&word.as_str()));
    let bare_update = words
        .iter()
        .enumerate()
        .any(|(index, word)| word == "UPDATE" && (index == 0 || words[index - 1] != "DO"));
    (destructive || bare_update).then(|| excerpt_of(literal))
}

/// Effect shell for `contribution_links_append_only`: classify every
/// production SQL literal of `adapter-duckdb`.
pub fn scan_contribution_links_append_only(workspace_root: &Path) -> anyhow::Result<Vec<String>> {
    let mut findings = Vec::new();
    for path in rust_sources_under(&workspace_root.join("crates/adapter-duckdb/src")) {
        let source = std::fs::read_to_string(&path)?;
        let file = syn::parse_file(&source)
            .map_err(|e| anyhow::anyhow!("syn parse {}: {e}", path.display()))?;
        let mut collector = ProductionLiteralCollector::default();
        collector.visit_file(&file);
        findings.extend(
            collector
                .literals
                .iter()
                .filter_map(|literal| classify_contribution_links_literal(literal))
                .map(|excerpt| {
                    format!(
                        "{}: SQL deletes, drops, truncates or bare-updates `contribution_links`, \
                         which is append-only — only the snapshot upsert may write it \
                         (contribution_links_append_only, DDD-5 / DDD-16): {excerpt}",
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

    // --- contribution_links_append_only (DDD-5 / DDD-16) ------------------

    #[test]
    fn append_only_guard_fires_on_every_destructive_statement_against_the_links() {
        for synthetic in [
            "DELETE FROM contribution_links WHERE repo_key = ?",
            "drop table contribution_links",
            "TRUNCATE contribution_links",
            "UPDATE contribution_links SET first_observed_at = ?",
            "update contribution_links\n   set rank = 1",
        ] {
            assert!(
                classify_contribution_links_literal(synthetic).is_some(),
                "must fire on: {synthetic}"
            );
        }
    }

    #[test]
    fn append_only_guard_allows_the_upsert_reads_and_other_tables() {
        for allowed in [
            "INSERT INTO contribution_links (repo_key) VALUES (?) \
             ON CONFLICT (repo_key, person_key) DO UPDATE SET rank = excluded.rank",
            "SELECT rank FROM contribution_links WHERE repo_key = ?",
            "CREATE TABLE IF NOT EXISTS contribution_links (repo_key VARCHAR)",
            "DELETE FROM claims WHERE cid = ?",
            "UPDATE schema_version SET version = 5",
        ] {
            assert_eq!(
                classify_contribution_links_literal(allowed),
                None,
                "must allow: {allowed}"
            );
        }
    }

    #[test]
    fn append_only_scan_reports_production_sql_ignores_test_modules_and_passes_the_real_tree() {
        let violating = tempfile::tempdir().expect("tempdir");
        let src = violating.path().join("crates/adapter-duckdb/src");
        std::fs::create_dir_all(&src).expect("mkdir");
        std::fs::write(
            src.join("links.rs"),
            "const PRUNE: &str = \"DELETE FROM contribution_links WHERE rank > 30\";\n\
             #[cfg(test)]\n\
             mod tests {\n\
                 const RESET: &str = \"DROP TABLE contribution_links\";\n\
             }\n",
        )
        .expect("write");
        let findings = scan_contribution_links_append_only(violating.path()).expect("scan");
        assert_eq!(
            findings.len(),
            1,
            "only the production DELETE: {findings:?}"
        );
        assert!(findings[0].contains("links.rs"), "{findings:?}");

        assert_eq!(
            scan_contribution_links_append_only(real_workspace_root()).expect("scan real tree"),
            Vec::<String>::new(),
            "the real adapter only upserts contribution_links"
        );
    }
}
