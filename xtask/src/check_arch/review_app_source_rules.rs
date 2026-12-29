use super::*;

/// Names the review app's sources must never contain (ADR-072 / D-5): the
/// claim-signing identity port, the OS keychain, a signing key type.
const REVIEW_APP_SIGNING_TOKENS: &[&str] = &["IdentityPort", "keyring", "SigningKey"];

/// XRPC verbs the OAuth adapter must never contain (I-BRA-8): only creates.
const NON_CREATE_REPO_VERBS: &[&str] = &["deleteRecord", "putRecord", "applyWrites"];

/// Tables keyed by `owner_did` in `review-app.duckdb` (ADR-074; v2:
/// ADR-088 §9).
const REVIEW_OWNER_TABLES: &[&str] = &[
    "accounts",
    "github_links",
    "github_accounts",
    "repo_choices",
    "imported_repos",
    "scan_run_repos",
    "suggestions",
    "scan_runs",
    "plans",
    "oauth_sessions",
    "web_sessions",
];

/// Pure SQL rule for one review-store literal in `file_name`. Owner-table
/// SQL must name `owner_did`; `kpi_counters` must never name it; `DELETE`
/// lives only in the purge / expiry / removal modules, and a removal
/// `DELETE` on `suggestions` must name `state = 'pending'` (ADR-088 §8).
pub fn classify_review_store_sql_literal(file_name: &str, literal: &str) -> Option<String> {
    let sql = literal.to_ascii_lowercase();
    let is_sql = ["select ", "insert ", "update ", "delete ", "create table"]
        .iter()
        .any(|k| sql.contains(k));
    if !is_sql {
        return None;
    }
    if sql.contains("kpi_counters") {
        return sql
            .contains("owner_did")
            .then(|| format!("kpi_counters SQL names an owner: {}", excerpt_of(literal)));
    }
    let names_owner_table = REVIEW_OWNER_TABLES.iter().any(|t| sql.contains(t));
    if names_owner_table && !sql.contains("create table") && !sql.contains("owner_did") {
        return Some(format!(
            "owner-table SQL is not scoped by owner_did: {}",
            excerpt_of(literal)
        ));
    }
    if !sql.contains("delete ") {
        return None;
    }
    let is_removal = file_name.contains("removal");
    if !(file_name.contains("purge") || file_name.contains("expiry") || is_removal) {
        return Some(format!(
            "DELETE outside the purge / expiry / removal modules: {}",
            excerpt_of(literal)
        ));
    }
    // A removal ends the sessions ONE GitHub account opened (ADR-003 §1),
    // so its session DELETE must name the opener as well as the owner —
    // without it the same statement would end every session of hers.
    if is_removal && sql.contains("web_sessions") && !sql.contains("opened_github_user_id") {
        return Some(format!(
            "a removal DELETE on web_sessions does not name opened_github_user_id: {}",
            excerpt_of(literal)
        ));
    }
    let deletes_suggestions = sql.contains("suggestions");
    (is_removal && deletes_suggestions && !sql.contains("state = 'pending'")).then(|| {
        format!(
            "a removal DELETE on suggestions does not name state = 'pending': {}",
            excerpt_of(literal)
        )
    })
}

/// Handlers that must reach NO private state, with the names they may
/// therefore never say: the file, relative to the app's `src`, and the
/// identifiers it must not name.
///
/// `App` is the composition root's whole port set, `review_ports` the crate
/// of private-store ports; a handler naming either could read a pending
/// suggestion, a declined one or a plan. The public repo page says
/// "inferred from public signals", so it is given public read ports alone
/// and that promise holds by construction (ADR-014 D2).
const PUBLIC_PAGE_HANDLERS: &[(&str, &[&str])] =
    &[("routes/repo_page.rs", &["App", "review_ports"])];

/// Pure rule: every production line of `source` that names one of `tokens`
/// as a WHOLE identifier (so `Approve` is not read as `App`). Comment lines
/// and the file's test module are not production code.
pub fn classify_private_state_names(source: &str, tokens: &[&str]) -> Vec<String> {
    production_part(source)
        .lines()
        .enumerate()
        .filter(|(_, line)| {
            let trimmed = line.trim_start();
            !(trimmed.starts_with("//") || trimmed.starts_with("/*") || trimmed.starts_with('*'))
        })
        .flat_map(|(index, line)| {
            let identifiers: Vec<&str> = line
                .split(|c: char| !(c.is_alphanumeric() || c == '_'))
                .collect();
            tokens
                .iter()
                .filter(move |token| identifiers.contains(&(**token)))
                .map(move |token| {
                    format!("line {}: names `{token}` in `{}`", index + 1, line.trim())
                })
        })
        .collect()
}

/// Field names a tracing event in the review app must never use (DV-BRA-9).
const FORBIDDEN_LOG_FIELDS: &[&str] = &[
    "token",
    "access_token",
    "refresh_token",
    "bio",
    "subject",
    "object",
    "evidence",
    "text",
    "handle",
    "did",
    "cookie",
    "code",
    "jwk",
];

const TRACING_EVENT_MACROS: &[&str] = &[
    "info!(", "warn!(", "error!(", "debug!(", "trace!(", "event!(",
];

/// Pure: every tracing-event line that records a forbidden field name.
pub fn classify_log_fields(source: &str) -> Vec<String> {
    source
        .lines()
        .enumerate()
        .filter(|(_, line)| TRACING_EVENT_MACROS.iter().any(|m| line.contains(m)))
        .filter_map(|(index, line)| {
            FORBIDDEN_LOG_FIELDS
                .iter()
                .find(|field| {
                    [
                        format!("{field} ="),
                        format!("{field}="),
                        format!("?{field}"),
                        format!("%{field}"),
                    ]
                    .iter()
                    .any(|shape| {
                        [" ", "(", ","]
                            .iter()
                            .any(|lead| line.contains(&format!("{lead}{shape}")))
                    })
                })
                .map(|field| {
                    format!(
                        "line {}: forbidden log field `{field}` in `{}`",
                        index + 1,
                        line.trim()
                    )
                })
        })
        .collect()
}

/// Effect shell: every review-app source rule over the real tree.
pub fn scan_review_app_rules(workspace_root: &Path) -> anyhow::Result<Vec<String>> {
    let app = workspace_root.join("crates/openlore-review-app/src");
    let oauth = workspace_root.join("crates/adapter-atproto-oauth/src");
    let store = workspace_root.join("crates/adapter-review-store/src");
    let mut findings = Vec::new();
    for path in rust_sources_under(&app) {
        let source = std::fs::read_to_string(&path)?;
        findings.extend(
            classify_forbidden_tokens(&source, REVIEW_APP_SIGNING_TOKENS)
                .into_iter()
                .map(|f| {
                    format!(
                        "{}: {f} — the review app holds no signing identity \
                         (review_app_holds_no_signing_identity, ADR-072 / D-5)",
                        path.display()
                    )
                }),
        );
    }
    for (handler, forbidden) in PUBLIC_PAGE_HANDLERS {
        let path = app.join(handler);
        let Ok(source) = std::fs::read_to_string(&path) else {
            // A listed handler that is gone is a finding, never a silent
            // pass: the rule would otherwise disappear with the file.
            findings.push(format!(
                "{}: the public page handler this rule names is missing — a handler \
                 listed in PUBLIC_PAGE_HANDLERS must exist and be scanned \
                 (public_page_handlers_hold_no_private_state, ADR-014 D2)",
                path.display()
            ));
            continue;
        };
        findings.extend(
            classify_private_state_names(&source, forbidden)
                .into_iter()
                .map(|f| {
                    format!(
                        "{}: {f} — a public page handler reaches no private state: it takes \
                         public read ports, never the composition root's port set or a \
                         review-store port (public_page_handlers_hold_no_private_state, \
                         ADR-014 D2)",
                        path.display()
                    )
                }),
        );
    }
    for path in rust_sources_under(&oauth) {
        let source = std::fs::read_to_string(&path)?;
        findings.extend(
            classify_forbidden_tokens(&source, NON_CREATE_REPO_VERBS)
                .into_iter()
                .map(|f| {
                    format!(
                        "{}: {f} — user-repo writes are create-only \
                         (user_repo_write_is_create_only, I-BRA-8)",
                        path.display()
                    )
                }),
        );
    }
    for path in rust_sources_under(&store) {
        let source = std::fs::read_to_string(&path)?;
        let file = syn::parse_file(&source)
            .map_err(|e| anyhow::anyhow!("syn parse {}: {e}", path.display()))?;
        let mut collector = StringLiteralCollector {
            literals: Vec::new(),
        };
        collector.visit_file(&file);
        let file_name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        findings.extend(
            collector
                .literals
                .iter()
                .filter_map(|literal| classify_review_store_sql_literal(&file_name, literal))
                .map(|f| {
                    format!(
                        "{}: {f} (review_store_owner_scoped_sql, I-BRA-1 / ADR-074)",
                        path.display()
                    )
                }),
        );
    }
    for path in [&app, &oauth, &store]
        .into_iter()
        .flat_map(|dir| rust_sources_under(dir))
    {
        let source = std::fs::read_to_string(&path)?;
        findings.extend(classify_log_fields(&source).into_iter().map(|f| {
            format!(
                "{}: {f} (review_app_log_field_allowlist, DV-BRA-9 / NFR-BRA-2)",
                path.display()
            )
        }));
    }
    Ok(findings)
}

#[cfg(test)]
mod review_app_rule_tests {
    use super::*;

    #[test]
    fn a_signing_identity_in_the_app_is_a_finding() {
        for token in REVIEW_APP_SIGNING_TOKENS {
            let source =
                format!("use ports::Other;\nlet k = {token}::new();\n// {token} in a comment\n");
            let findings = classify_forbidden_tokens(&source, REVIEW_APP_SIGNING_TOKENS);
            assert_eq!(findings.len(), 1, "{token}: {findings:?}");
        }
        assert!(classify_forbidden_tokens(
            "let key = ClientKey::generate();",
            REVIEW_APP_SIGNING_TOKENS
        )
        .is_empty());
    }

    #[test]
    fn a_non_create_repo_verb_in_the_oauth_adapter_is_a_finding() {
        for verb in NON_CREATE_REPO_VERBS {
            let source = format!("let nsid = \"com.atproto.repo.{verb}\";\n");
            assert_eq!(
                classify_forbidden_tokens(&source, NON_CREATE_REPO_VERBS).len(),
                1
            );
        }
        assert!(classify_forbidden_tokens(
            "let nsid = \"com.atproto.repo.createRecord\";",
            NON_CREATE_REPO_VERBS
        )
        .is_empty());
    }

    #[test]
    fn owner_table_sql_without_owner_scope_is_a_finding() {
        for table in REVIEW_OWNER_TABLES {
            let unscoped = format!("SELECT * FROM {table} WHERE id = ?");
            let scoped = format!("SELECT * FROM {table} WHERE owner_did = ?");
            let ddl = format!("CREATE TABLE IF NOT EXISTS {table} (x INT)");
            assert!(
                classify_review_store_sql_literal("lib.rs", &unscoped).is_some(),
                "{table}"
            );
            assert!(
                classify_review_store_sql_literal("lib.rs", &scoped).is_none(),
                "{table}"
            );
            assert!(
                classify_review_store_sql_literal("schema.rs", &ddl).is_none(),
                "{table}"
            );
        }
    }

    #[test]
    fn kpi_counters_naming_an_owner_is_a_finding() {
        let owned = "CREATE TABLE kpi_counters (day DATE, owner_did VARCHAR)";
        let anonymous = "INSERT INTO kpi_counters (day, event, count) VALUES (?, ?, 1)";
        assert!(classify_review_store_sql_literal("schema.rs", owned).is_some());
        assert!(classify_review_store_sql_literal("kpi.rs", anonymous).is_none());
    }

    #[test]
    fn delete_outside_purge_or_expiry_is_a_finding() {
        let delete = "DELETE FROM plans WHERE owner_did = ?";
        assert!(classify_review_store_sql_literal("lib.rs", delete).is_some());
        assert!(classify_review_store_sql_literal("purge.rs", delete).is_none());
        assert!(classify_review_store_sql_literal("expiry.rs", delete).is_none());
        assert!(classify_review_store_sql_literal("removal.rs", delete).is_none());
    }

    #[test]
    fn a_removal_delete_of_suggestions_must_name_pending() {
        let pending_only =
            "DELETE FROM suggestions WHERE owner_did = ? AND state = 'pending' AND source_account_id = ?";
        let every_state = "DELETE FROM suggestions WHERE owner_did = ? AND source_account_id = ?";
        assert!(classify_review_store_sql_literal("removal.rs", pending_only).is_none());
        assert!(classify_review_store_sql_literal("removal.rs", every_state).is_some());
        assert!(classify_review_store_sql_literal("purge.rs", every_state).is_none());
    }

    /// ADR-014 D2: a public page handler naming the root's port set or a
    /// review-store port is a finding; a word that merely contains one of
    /// those names, a comment and the file's own test module are not.
    #[test]
    fn a_public_page_handler_naming_private_state_is_a_finding() {
        let forbidden: &[&str] = &["App", "review_ports"];
        for named in [
            "pub(crate) async fn page(app: &Arc<App>) -> Reply {",
            "use review_ports::ReviewStateRead;",
            "    let read: &dyn review_ports::ReviewStateRead = app_read;",
        ] {
            assert_eq!(
                classify_private_state_names(named, forbidden).len(),
                1,
                "{named}"
            );
        }
        let clean = "let reply = approve(Approve::new(), AppSettings::default(), apply_ports);\n\
                     // App and review_ports in a comment\n\
                     /// App in a doc comment\n\
                     let review_ports_like = ports.github;\n";
        assert!(
            classify_private_state_names(clean, forbidden).is_empty(),
            "{:?}",
            classify_private_state_names(clean, forbidden)
        );
        // The file's test module is not production code.
        let tested = "fn page() {}\n#[cfg(test)]\nmod tests {\n    use crate::http::App;\n}\n";
        assert!(classify_private_state_names(tested, forbidden).is_empty());
    }

    /// The row is WIRED into the scan, not only pure: over a tree whose
    /// public page handler names the root's port set and a review-store
    /// port, `scan_review_app_rules` reports it; over a tree where that
    /// handler is missing, it reports the missing file rather than passing
    /// silently.
    #[test]
    fn the_scan_reports_a_public_page_handler_that_reaches_private_state() {
        let violating = tempfile::tempdir().expect("tempdir");
        let src = violating.path().join("crates/openlore-review-app/src");
        std::fs::create_dir_all(src.join("routes")).expect("mkdir");
        std::fs::write(
            src.join("routes/repo_page.rs"),
            "use crate::http::App;\n\
             use review_ports::ReviewStateRead;\n\
             async fn page(app: &App) -> Reply { app.review_read.pending() }\n",
        )
        .expect("write");
        let findings = scan_review_app_rules(violating.path()).expect("scan");
        assert!(
            findings
                .iter()
                .filter(|f| f.contains("repo_page.rs"))
                .count()
                >= 2,
            "{findings:?}"
        );
        for named in ["`App`", "`review_ports`"] {
            assert!(
                findings
                    .iter()
                    .any(|f| f.contains("repo_page.rs") && f.contains(named)),
                "{named}: {findings:?}"
            );
        }

        let gone = tempfile::tempdir().expect("tempdir");
        std::fs::create_dir_all(gone.path().join("crates/openlore-review-app/src")).expect("mkdir");
        let missing = scan_review_app_rules(gone.path()).expect("scan");
        assert!(
            missing
                .iter()
                .any(|f| f.contains("repo_page.rs") && f.contains("missing")),
            "a listed handler that is gone must be a finding: {missing:?}"
        );
    }

    /// The handlers the rule names exist and are clean as shipped, so the
    /// rule is enforced over real code rather than only over fixtures.
    #[test]
    fn every_listed_public_page_handler_is_clean_as_shipped() {
        let app = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .expect("the workspace root")
            .join("crates/openlore-review-app/src");
        for (handler, forbidden) in PUBLIC_PAGE_HANDLERS {
            let source = std::fs::read_to_string(app.join(handler))
                .unwrap_or_else(|e| panic!("{handler} must exist: {e}"));
            assert!(
                classify_private_state_names(&source, forbidden).is_empty(),
                "{handler}: {:?}",
                classify_private_state_names(&source, forbidden)
            );
        }
    }

    #[test]
    fn a_forbidden_log_field_is_a_finding() {
        for field in FORBIDDEN_LOG_FIELDS {
            for shape in [
                format!("tracing::info!({field} = 1, \"x\");"),
                format!("warn!(probe = 1, ?{field}, \"x\");"),
                format!("error!(%{field}, \"x\");"),
            ] {
                assert_eq!(classify_log_fields(&shape).len(), 1, "{shape}");
            }
        }
        assert!(classify_log_fields("info!(probe = \"github\", \"app.ready\");").is_empty());
        assert!(classify_log_fields("let token = 1;").is_empty());
    }
}
