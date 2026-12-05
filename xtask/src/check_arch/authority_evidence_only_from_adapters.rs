use super::*;

/// Crates allowed to build authority evidence (one allowlist with
/// owner-only-signing, ADR-086/089).
const AUTHORITY_EVIDENCE_CRATES: &[&str] = &[
    "crates/adapter-github/",
    "crates/adapter-duckdb/",
    "crates/test-support/",
];

/// The evidence types `may_sign` and `may_sign_from_checks` decide from,
/// person and repo tiers, and the repo-tier evidence the reader classifier
/// and the repo gate decide from (`LatestRepoObservation`, its
/// `RepoFinding` and `AuthorityFileSeen`, and `ServedRepoObservation`;
/// U-OOS-D9).
const AUTHORITY_EVIDENCE_TYPES: &[&str] = &[
    "RepoFacts",
    // github-and-atproto-sign-in: the owner tier decides from the recorded
    // GitHub connection too (ADR-002 §1), so building one is building
    // evidence — see EVIDENCE_TYPE_HOMES for where it may be built.
    "OauthProof",
    "GithubAccountProfile",
    // github-proof-social-accounts: the second source the owner tier decides
    // from is evidence too (ADR-ADR-002, the ADR-089 §6 rule extended).
    "SocialAccount",
    "LinkedAccountEvidence",
    "LatestLinkCheck",
    "FoundRepo",
    "RepoObservation",
    "LatestRepoObservation",
    "RepoFinding",
    "AuthorityFileSeen",
    "ServedRepoObservation",
];

/// Evidence whose ONE producer is not in [`AUTHORITY_EVIDENCE_CRATES`]: the
/// type, and the single crate that may build it. A recorded GitHub
/// connection is read from the review store's own row (ADR-002 §1, D9), so
/// that adapter is its home — and that is the only thing it may build, as
/// it is not on the general allowlist.
const EVIDENCE_TYPE_HOMES: &[(&str, &str)] = &[("OauthProof", "crates/adapter-review-store/")];

/// Whether `rel_path` is the home of the evidence `built` names. `built` is
/// the rendered construction (`` `OauthProof::of(..)` ``), so the type is
/// matched inside it rather than as a bare segment.
fn built_at_home(rel_path: &str, built: &str) -> bool {
    EVIDENCE_TYPE_HOMES
        .iter()
        .any(|(ty, home)| rel_path.starts_with(home) && built.contains(ty))
}

/// The evidence a path builds: `Type` or `Type::Variant` when either names
/// an evidence type (`Variant` only when the variant itself is capitalised,
/// so an associated function is not mistaken for a variant).
fn evidence_built_by(path: &syn::Path) -> Option<String> {
    let segments: Vec<String> = path
        .segments
        .iter()
        .map(|segment| segment.ident.to_string())
        .collect();
    let is_evidence = |name: &String| AUTHORITY_EVIDENCE_TYPES.contains(&name.as_str());
    match segments.as_slice() {
        [.., last] if is_evidence(last) => Some(last.clone()),
        [.., ty, variant]
            if is_evidence(ty) && variant.starts_with(|c: char| c.is_ascii_uppercase()) =>
        {
            Some(format!("{ty}::{variant}"))
        }
        _ => None,
    }
}

#[derive(Default)]
struct EvidenceCollector {
    built: Vec<String>,
    /// Inside a pattern: a path there matches evidence, it builds none.
    in_pattern: bool,
}

impl<'ast> Visit<'ast> for EvidenceCollector {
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

    fn visit_pat(&mut self, pat: &'ast syn::Pat) {
        let outer = self.in_pattern;
        self.in_pattern = true;
        syn::visit::visit_pat(self, pat);
        self.in_pattern = outer;
    }

    fn visit_expr_struct(&mut self, built: &'ast syn::ExprStruct) {
        if let Some(name) = evidence_built_by(&built.path) {
            self.built.push(format!("`{name} {{ .. }}`"));
        }
        syn::visit::visit_expr_struct(self, built);
    }

    /// A unit variant of an evidence type (`RepoFinding::NotFound`).
    fn visit_expr_path(&mut self, path: &'ast syn::ExprPath) {
        if !self.in_pattern {
            if let Some(name) = evidence_built_by(&path.path) {
                self.built.push(format!("`{name}`"));
            }
        }
        syn::visit::visit_expr_path(self, path);
    }

    fn visit_expr_call(&mut self, call: &'ast syn::ExprCall) {
        if let syn::Expr::Path(callee) = call.func.as_ref() {
            let segments: Vec<String> = callee
                .path
                .segments
                .iter()
                .map(|segment| segment.ident.to_string())
                .collect();
            let builds = segments
                .iter()
                .rev()
                .take(2)
                .any(|segment| AUTHORITY_EVIDENCE_TYPES.contains(&segment.as_str()));
            if builds {
                self.built.push(format!("`{}(..)`", segments.join("::")));
            }
            // The callee was judged as a whole: only its arguments remain.
            for argument in &call.args {
                self.visit_expr(argument);
            }
            return;
        }
        syn::visit::visit_expr_call(self, call);
    }
}

/// Pure rule for one source at `rel_path`: outside the adapters and test
/// support, every production construction of authority evidence.
pub fn classify_authority_evidence(rel_path: &str, source: &str) -> Vec<String> {
    if AUTHORITY_EVIDENCE_CRATES
        .iter()
        .any(|allowed| rel_path.starts_with(allowed))
    {
        return Vec::new();
    }
    let Ok(file) = syn::parse_file(source) else {
        return vec![format!(
            "authority_evidence_only_from_adapters: {rel_path}: unparsable"
        )];
    };
    let mut collector = EvidenceCollector::default();
    collector.visit_file(&file);
    collector
        .built
        .into_iter()
        .filter(|built| !built_at_home(rel_path, built))
        .map(|built| {
            format!(
                "authority_evidence_only_from_adapters: {rel_path}: builds {built} — only \
                 adapter-github, adapter-duckdb and test support build what `may_sign` decides \
                 from; a stored status is never proof (ADR-089 §6)"
            )
        })
        .collect()
}

/// Effect shell for `authority_evidence_only_from_adapters`.
pub fn scan_authority_evidence_only_from_adapters(
    workspace_root: &Path,
) -> anyhow::Result<Vec<String>> {
    let mut findings = Vec::new();
    for path in crate_sources(workspace_root) {
        findings.extend(classify_authority_evidence(
            &workspace_relative(workspace_root, &path),
            &std::fs::read_to_string(&path)?,
        ));
    }
    Ok(findings)
}
