use super::*;

/// The identity-link predicate literal and its constant's name.
const LINK_PREDICATE_LITERAL: &str = "sameAs";

const LINK_PREDICATE_CONSTANT: &str = "LINK_PREDICATE";

/// Pure rule: does one production string literal name the link predicate?
pub fn classify_link_predicate_literal(literal: &str) -> Option<String> {
    contains_word(literal, LINK_PREDICATE_LITERAL).then(|| excerpt_of(literal))
}

/// One literal's text with each `format!` placeholder (`{}`, `{name}`,
/// `{0:?}`) replaced by the next of `fillers` (or nothing once they run
/// out); `{{` / `}}` read as braces.
fn fill_placeholders(literal: &str, fillers: &[String]) -> String {
    let mut filled = String::new();
    let mut fillers = fillers.iter();
    let mut chars = literal.chars().peekable();
    while let Some(c) = chars.next() {
        match (c, chars.peek()) {
            ('{', Some('{')) | ('}', Some('}')) => {
                filled.push(c);
                chars.next();
            }
            ('{', _) => {
                chars.by_ref().find(|&inner| inner == '}');
                filled.push_str(fillers.next().map_or("", String::as_str));
            }
            _ => filled.push(c),
        }
    }
    filled
}

/// The strings a split predicate could be assembled into: two adjacent
/// literals of the file (either order), any two literals of one macro call
/// (either order), one call's literals joined (`concat!`), and one call's
/// first literal with its placeholders filled by the rest (`format!`) —
/// placeholders removed everywhere else.
fn joined_literal_candidates(literals: &[String], macro_groups: &[Vec<String>]) -> Vec<String> {
    let bare = |literal: &String| fill_placeholders(literal, &[]);
    let pairs_of = |group: &[String]| -> Vec<String> {
        group
            .iter()
            .enumerate()
            .flat_map(|(i, first)| {
                group
                    .iter()
                    .enumerate()
                    .filter(move |(j, _)| *j != i)
                    .map(move |(_, second)| format!("{}{}", bare(first), bare(second)))
            })
            .collect()
    };
    let adjacent = literals.windows(2).flat_map(&pairs_of);
    let per_call = macro_groups.iter().flat_map(|group| {
        let joined = group.iter().map(bare).collect::<String>();
        let formatted = group
            .split_first()
            .map(|(template, args)| fill_placeholders(template, args));
        pairs_of(group)
            .into_iter()
            .chain(std::iter::once(joined))
            .chain(formatted)
    });
    adjacent.chain(per_call).collect()
}

/// Pure rule over one file's production literals: `Some(excerpt)` iff the
/// link predicate is assembled from split literals (`concat!("same",
/// "As")`, `format!("{}As", "same")`, two adjacent consts) — see
/// [`joined_literal_candidates`]. The excerpt is the assembled string.
pub fn classify_link_predicate_split(
    literals: &[String],
    macro_groups: &[Vec<String>],
) -> Option<String> {
    joined_literal_candidates(literals, macro_groups)
        .into_iter()
        .find(|joined| contains_word(joined, LINK_PREDICATE_LITERAL))
        .map(|joined| excerpt_of(&joined))
}

/// Effect shell for `identity_link_compose_only_via_proven_link`: outside
/// `claim-domain::identity_link`, no production source under `crates/*/src`
/// names the `sameAs` literal or the link-predicate constant — a link is
/// composed only through `LinkDraft` and selected only through the
/// `identity_link` predicate API (ADR-085 Enforcement, Q-RM-4).
pub fn scan_identity_link_compose_only_via_proven_link(
    workspace_root: &Path,
) -> anyhow::Result<Vec<String>> {
    let allowed = workspace_root.join(IDENTITY_LINK_SOURCE);
    let mut findings = Vec::new();
    for path in rust_sources_under(&workspace_root.join("crates")) {
        if path == allowed || !path.components().any(|c| c.as_os_str() == "src") {
            continue;
        }
        let collected = production_literals(&path)?;
        let per_literal: Vec<String> = collected
            .literals
            .iter()
            .filter_map(|literal| classify_link_predicate_literal(literal))
            .map(|excerpt| format!("the `{LINK_PREDICATE_LITERAL}` literal in \"{excerpt}\""))
            .collect();
        let literal_findings = if per_literal.is_empty() {
            classify_link_predicate_split(&collected.literals, &collected.macro_groups)
                .map(|joined| {
                    format!(
                        "the `{LINK_PREDICATE_LITERAL}` literal assembled from split literals \
                         as \"{joined}\""
                    )
                })
                .into_iter()
                .collect()
        } else {
            per_literal
        };
        let constant_findings =
            classify_forbidden_words(&std::fs::read_to_string(&path)?, &[LINK_PREDICATE_CONSTANT]);
        findings.extend(
            literal_findings
                .into_iter()
                .chain(constant_findings)
                .map(|finding| {
                    format!(
                        "{}: {finding} — only {IDENTITY_LINK_SOURCE} names the link predicate; compose through \
                         `LinkDraft` and select through `link_predicate()` \
                         (identity_link_compose_only_via_proven_link, ADR-085 Enforcement)",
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

    #[test]
    fn compose_only_scan_reports_the_predicate_split_across_literals() {
        let violating = tempfile::tempdir().expect("tempdir");
        let verbs = violating.path().join("crates/cli/src/verbs");
        std::fs::create_dir_all(&verbs).expect("mkdir");
        for (name, body) in [
            (
                "concat_split.rs",
                "fn p() -> &'static str { concat!(\"same\", \"As\") }\n",
            ),
            (
                "format_split.rs",
                "fn p() -> String { format!(\"{}As\", \"same\") }\n",
            ),
            (
                "format_infix.rs",
                "fn p() -> String { format!(\"sa{}As\", \"me\") }\n",
            ),
            (
                "const_split.rs",
                "const A: &str = \"same\";\nconst B: &str = \"As\";\n",
            ),
            (
                "innocent.rs",
                "fn p() -> String { format!(\"{} same {}\", \"As\", \"x\") }\n",
            ),
        ] {
            std::fs::write(verbs.join(name), body).expect("write");
        }
        let findings =
            scan_identity_link_compose_only_via_proven_link(violating.path()).expect("scan");
        for name in [
            "concat_split.rs",
            "format_split.rs",
            "format_infix.rs",
            "const_split.rs",
        ] {
            assert!(
                findings
                    .iter()
                    .any(|f| f.contains(name) && f.contains("assembled from split literals")),
                "{name}: {findings:?}"
            );
        }
        assert_eq!(findings.len(), 4, "{findings:?}");
    }

    // --- identity_link_compose_only_via_proven_link (ADR-085 Enforcement) ---

    #[test]
    fn compose_only_scan_reports_the_predicate_outside_identity_link_and_passes_the_real_tree() {
        let violating = tempfile::tempdir().expect("tempdir");
        let domain = violating.path().join("crates/claim-domain/src");
        let verbs = violating.path().join("crates/cli/src/verbs");
        std::fs::create_dir_all(&domain).expect("mkdir");
        std::fs::create_dir_all(&verbs).expect("mkdir");
        std::fs::write(
            domain.join("identity_link.rs"),
            "const LINK_PREDICATE: &str = \"sameAs\";\n",
        )
        .expect("write");
        std::fs::write(
            verbs.join("identity_link.rs"),
            "fn compose() -> &'static str { \"sameAs\" }\n\
             fn select() -> &'static str { claim_domain::identity_link::LINK_PREDICATE }\n\
             #[cfg(test)]\nmod tests {\n    const FIXTURE: &str = \"sameAs\";\n}\n",
        )
        .expect("write");
        std::fs::write(
            verbs.join("claim_add.rs"),
            "fn predicate() -> &'static str { \"adheres_to\" }\n",
        )
        .expect("write");
        let findings =
            scan_identity_link_compose_only_via_proven_link(violating.path()).expect("scan");
        assert_eq!(findings.len(), 2, "{findings:?}");
        assert!(
            findings
                .iter()
                .all(|f| f.contains("crates/cli/src/verbs/identity_link.rs")),
            "{findings:?}"
        );
        assert!(
            findings.iter().any(|f| f.contains("`sameAs` literal")),
            "{findings:?}"
        );
        assert!(
            findings.iter().any(|f| f.contains("`LINK_PREDICATE`")),
            "{findings:?}"
        );

        assert_eq!(
            scan_identity_link_compose_only_via_proven_link(real_workspace_root())
                .expect("scan real tree"),
            Vec::<String>::new(),
            "only claim-domain::identity_link names the link predicate"
        );
    }
}
