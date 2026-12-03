// -----------------------------------------------------------------------------
// Publish permit rules (review-app-repos-and-accounts, ADR-089 §6)
// -----------------------------------------------------------------------------
//
// * `review_publish_plan_needs_permit`: in the review app and review-domain,
//   the three publish-plan constructors take a `&SigningPermit` first and are
//   called only with a permit; `create_claim_record` is called only from the
//   executor.
// * `authority_evidence_only_from_adapters`: `RepoFacts` and
//   `GithubAccountProfile` (the evidence `may_sign` decides from) and the
//   person-tier evidence `LinkedAccountEvidence` / `LatestLinkCheck` (what
//   `may_sign_from_checks` decides from, owner-only-signing ADR-087 §1) and
//   the repo-tier observation `FoundRepo` / `RepoObservation::Found(..)`
//   (ADR-087 §4) and the decoded repo evidence `LatestRepoObservation` /
//   `RepoFinding` / `AuthorityFileSeen` / `ServedRepoObservation` (what
//   `classify` and the repo gate decide from, U-OOS-D9) are built only by the
//   GitHub and DuckDB adapters and test support (one allowlist, ADR-086).
// * `signing_permit_not_serializable`: no serde on `SigningPermit`.

use super::*;

/// The constructors that build a `PublishPlan`.
const PUBLISH_PLAN_CONSTRUCTORS: &[&str] = &["publish_plan", "publish_edited_plan", "restore_plan"];

/// Where `review_publish_plan_needs_permit` looks.
const PUBLISH_PLAN_SCOPES: &[&str] = &[REVIEW_APP_SOURCE_DIR, "crates/review-domain/src"];

/// The one review-app source that creates claim records.
const CLAIM_WRITE_SOURCE: &str = "crates/openlore-review-app/src/executor.rs";

/// Production calls and definitions of the publish-plan constructors, and
/// `create_claim_record` calls, as findings (test-only items skipped).
#[derive(Default)]
struct PublishPlanCollector {
    findings: Vec<String>,
}

impl PublishPlanCollector {
    fn check_definition(&mut self, signature: &syn::Signature) {
        let name = signature.ident.to_string();
        if !PUBLISH_PLAN_CONSTRUCTORS.contains(&name.as_str()) {
            return;
        }
        let takes_permit = match signature.inputs.first() {
            Some(syn::FnArg::Typed(first)) => idents_of_type(&first.ty)
                .iter()
                .any(|ident| ident == SIGNING_PERMIT),
            _ => false,
        };
        if !takes_permit {
            self.findings.push(format!(
                "`fn {name}` does not take a `&{SIGNING_PERMIT}` first"
            ));
        }
    }
}

impl<'ast> Visit<'ast> for PublishPlanCollector {
    fn visit_item_mod(&mut self, item: &'ast syn::ItemMod) {
        if !is_test_only(&item.attrs) {
            syn::visit::visit_item_mod(self, item);
        }
    }

    fn visit_item_fn(&mut self, item: &'ast syn::ItemFn) {
        if !is_test_only(&item.attrs) {
            self.check_definition(&item.sig);
            syn::visit::visit_item_fn(self, item);
        }
    }

    fn visit_expr_call(&mut self, call: &'ast syn::ExprCall) {
        if let syn::Expr::Path(callee) = call.func.as_ref() {
            let name = last_segment(&callee.path).unwrap_or_default();
            if PUBLISH_PLAN_CONSTRUCTORS.contains(&name.as_str()) {
                let with_permit = call.args.first().is_some_and(|first| {
                    idents_of_expr(first)
                        .iter()
                        .any(|ident| ident.to_ascii_lowercase().contains("permit"))
                });
                if !with_permit {
                    self.findings.push(format!(
                        "`{name}` called without a `{SIGNING_PERMIT}` argument"
                    ));
                }
            }
        }
        syn::visit::visit_expr_call(self, call);
    }

    fn visit_expr_method_call(&mut self, call: &'ast syn::ExprMethodCall) {
        if call.method == "create_claim_record" {
            self.findings
                .push("`create_claim_record` called".to_string());
        }
        syn::visit::visit_expr_method_call(self, call);
    }
}

/// Pure rule for one source at `rel_path`: every production publish-plan
/// constructor defined or called without a permit, and every
/// `create_claim_record` call outside the executor, as findings.
pub fn classify_publish_plan_needs_permit(rel_path: &str, source: &str) -> Vec<String> {
    let file = match syn::parse_file(source) {
        Ok(file) => file,
        Err(error) => {
            return vec![format!(
                "review_publish_plan_needs_permit: {rel_path}: unparsable ({error})"
            )]
        }
    };
    let mut collector = PublishPlanCollector::default();
    collector.visit_file(&file);
    collector
        .findings
        .into_iter()
        .filter(|finding| {
            rel_path != CLAIM_WRITE_SOURCE || !finding.contains("create_claim_record")
        })
        .map(|finding| {
            format!(
                "review_publish_plan_needs_permit: {rel_path}: {finding} — a publish plan is \
                 built only from a permit minted by `may_sign` in the request, and only \
                 {CLAIM_WRITE_SOURCE} writes a claim (ADR-089 §3, BR-RRA-1)"
            )
        })
        .collect()
}

/// Effect shell for `review_publish_plan_needs_permit`; the plan module and
/// the executor must exist, so the rule cannot pass vacuously.
pub fn scan_review_publish_plan_needs_permit(workspace_root: &Path) -> anyhow::Result<Vec<String>> {
    let mut findings = Vec::new();
    for scope in PUBLISH_PLAN_SCOPES {
        for path in rust_sources_under(&workspace_root.join(scope)) {
            findings.extend(classify_publish_plan_needs_permit(
                &workspace_relative(workspace_root, &path),
                &std::fs::read_to_string(&path)?,
            ));
        }
    }
    for required in ["crates/review-domain/src/plans.rs", CLAIM_WRITE_SOURCE] {
        if !workspace_root.join(required).is_file() {
            findings.push(format!(
                "review_publish_plan_needs_permit: {required} missing — the rule would pass vacuously"
            ));
        }
    }
    Ok(findings)
}
