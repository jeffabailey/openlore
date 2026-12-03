// -----------------------------------------------------------------------------
// Identity-link check rules (github-did-identity-link, ADR-085 §7 Enforcement)
// -----------------------------------------------------------------------------
//
// * `identity_link_checks_insert_only`: no production SQL updates, deletes or
//   truncates `identity_link_checks` outside the purge adapter — a check is a
//   recorded observation, and "latest" is a read, never an overwrite. Checked
//   per literal and per file, so SQL split across literals is caught too.
// * `identity_link_readers_hold_no_write_handle`: the `identity list` module
//   names no check-write or purge port (type, method or wiring slot), no
//   store, no `IdentityPort`, no `GithubPort` and not the whole `Wiring`; the
//   `infer people` module names no check-write or purge port, method or slot
//   (its `--sign` path holds signing by design). Neither — nor `identity
//   verify` — glob-imports, which would hide a forbidden name. The viewer
//   (`crates/adapter-http-viewer/src/**`, github-did-identity-link slice 4,
//   C-VL-1) names no check-write, purge or signing handle; its `GithubPort`
//   stays allowed (`POST /scrape` uses it).
// * `identity_link_purge_only_in_forget_verb`: the purge port, its method and
//   its wiring slot are named only by the `identity forget` verb, besides the
//   port's definition, its adapter and the composition root.
// * `identity_verify_holds_no_storage_or_signing_handle`: the `identity
//   verify` module reads lineage through `LinkLineageReadPort` only — it names
//   no `StoragePort`, no `IdentityPort` / signing or publish entry point, no
//   purge and not the whole `Wiring` (C-GDL-6). Its check-write and GitHub
//   handles are by design (it appends re-checks from fresh reads).

use super::*;

/// The insert-only check table.
const IDENTITY_LINK_CHECKS_TABLE: &str = "identity_link_checks";

/// Pure rule: `Some(excerpt)` iff one SQL literal names `identity_link_checks`
/// together with an `UPDATE` (an upsert's `DO UPDATE` included), `DELETE` or
/// `TRUNCATE`.
pub fn classify_identity_link_checks_literal(literal: &str) -> Option<String> {
    (contains_word(literal, IDENTITY_LINK_CHECKS_TABLE) && holds_rewriting_keyword(literal))
        .then(|| excerpt_of(literal))
}

/// Pure rule over one file's production literals: `Some(excerpt)` iff some
/// literal names `identity_link_checks` and some literal (the same or
/// another) holds a rewriting keyword — SQL assembled from split literals
/// (`concat!`, `format!`, a table-name const) cannot slip past the
/// per-literal rule. The excerpt is the first rewriting literal.
pub fn classify_identity_link_checks_source(literals: &[String]) -> Option<String> {
    let names_the_table = literals
        .iter()
        .any(|literal| contains_word(literal, IDENTITY_LINK_CHECKS_TABLE));
    let rewriting = literals
        .iter()
        .find(|literal| holds_rewriting_keyword(literal));
    names_the_table
        .then_some(rewriting)
        .flatten()
        .map(|literal| excerpt_of(literal))
}

/// Effect shell for `identity_link_checks_insert_only`: every production SQL
/// literal under `crates/*/src`, the purge adapter excepted.
pub fn scan_identity_link_checks_insert_only(workspace_root: &Path) -> anyhow::Result<Vec<String>> {
    let purge_source = workspace_root.join(IDENTITY_LINK_PURGE_SOURCE);
    let mut findings = Vec::new();
    for path in rust_sources_under(&workspace_root.join("crates")) {
        if path == purge_source || !path.components().any(|c| c.as_os_str() == "src") {
            continue;
        }
        let literals = production_literals(&path)?.literals;
        let per_literal: Vec<String> = literals
            .iter()
            .filter_map(|literal| classify_identity_link_checks_literal(literal))
            .collect();
        let excerpts = if per_literal.is_empty() {
            classify_identity_link_checks_source(&literals)
                .into_iter()
                .collect()
        } else {
            per_literal
        };
        findings.extend(excerpts.into_iter().map(|excerpt| {
            format!(
                "{}: SQL updates, deletes or truncates `identity_link_checks`, which is \
                         insert-only — only {IDENTITY_LINK_PURGE_SOURCE} may delete checks \
                         (identity_link_checks_insert_only, ADR-085 §7): {excerpt}",
                path.display()
            )
        }));
    }
    Ok(findings)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::check_arch::test_support::*;

    // --- identity_link_checks_insert_only (ADR-085 §7) ----------------------

    #[test]
    fn insert_only_guard_fires_on_every_rewrite_of_the_checks_and_allows_inserts_and_reads() {
        for synthetic in [
            "UPDATE identity_link_checks SET verdict = 'verified'",
            "DELETE FROM identity_link_checks WHERE subject_did = ?",
            "truncate identity_link_checks",
            "INSERT INTO identity_link_checks (subject_did) VALUES (?) \
             ON CONFLICT (subject_did) DO UPDATE SET verdict = excluded.verdict",
        ] {
            assert!(
                classify_identity_link_checks_literal(synthetic).is_some(),
                "must fire on: {synthetic}"
            );
        }
        for allowed in [
            "INSERT INTO identity_link_checks (subject_did) VALUES (?)",
            "SELECT verdict FROM identity_link_checks WHERE subject_did = ?",
            "CREATE INDEX IF NOT EXISTS idx_identity_link_checks_link ON identity_link_checks (subject_did)",
            "DELETE FROM claims WHERE cid = ?",
        ] {
            assert_eq!(
                classify_identity_link_checks_literal(allowed),
                None,
                "must allow: {allowed}"
            );
        }
    }

    #[test]
    fn insert_only_scan_reports_a_rewrite_outside_the_purge_adapter_and_passes_the_real_tree() {
        let violating = tempfile::tempdir().expect("tempdir");
        let src = violating.path().join("crates/adapter-duckdb/src");
        std::fs::create_dir_all(&src).expect("mkdir");
        let delete =
            "const FORGET: &str = \"DELETE FROM identity_link_checks WHERE subject_did = ?\";\n";
        std::fs::write(src.join("identity_link_checks.rs"), delete).expect("write");
        std::fs::write(src.join("identity_link_purge.rs"), delete).expect("write");
        std::fs::write(
            src.join("other.rs"),
            "#[cfg(test)]\nmod tests {\n    const RESET: &str = \"DELETE FROM identity_link_checks\";\n}\n",
        )
        .expect("write");
        let findings = scan_identity_link_checks_insert_only(violating.path()).expect("scan");
        assert_eq!(
            findings.len(),
            1,
            "only the non-purge production DELETE: {findings:?}"
        );
        assert!(
            findings[0].contains("identity_link_checks.rs"),
            "{findings:?}"
        );

        assert_eq!(
            scan_identity_link_checks_insert_only(real_workspace_root()).expect("scan real tree"),
            Vec::<String>::new(),
            "the real tree only inserts and reads identity_link_checks"
        );
    }

    #[test]
    fn insert_only_scan_reports_a_rewrite_split_across_literals() {
        let split = [
            "DELETE FROM ".to_string(),
            "identity_link_checks".to_string(),
        ];
        assert_eq!(classify_identity_link_checks_literal(&split[0]), None);
        assert_eq!(classify_identity_link_checks_literal(&split[1]), None);
        assert!(classify_identity_link_checks_source(&split).is_some());
        assert_eq!(
            classify_identity_link_checks_source(&[
                "SELECT verdict FROM identity_link_checks".to_string(),
                "INSERT INTO identity_link_checks VALUES (?)".to_string(),
            ]),
            None
        );

        let violating = tempfile::tempdir().expect("tempdir");
        let src = violating.path().join("crates/adapter-duckdb/src");
        std::fs::create_dir_all(&src).expect("mkdir");
        std::fs::write(
            src.join("sneaky.rs"),
            "const TABLE: &str = \"identity_link_checks\";\n\
             fn forget() -> String { format!(\"{} {TABLE} WHERE subject_did = ?\", \"DELETE FROM\") }\n",
        )
        .expect("write");
        std::fs::write(
            src.join("unrelated.rs"),
            "const PUBLISHED: &str = \"UPDATE claims SET at_uri = ? WHERE cid = ?\";\n",
        )
        .expect("write");
        let findings = scan_identity_link_checks_insert_only(violating.path()).expect("scan");
        assert_eq!(findings.len(), 1, "{findings:?}");
        assert!(findings[0].contains("sneaky.rs"), "{findings:?}");
    }
}
