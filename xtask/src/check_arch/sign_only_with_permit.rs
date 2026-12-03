// -----------------------------------------------------------------------------
// Sign sites (owner-only-signing step 02-05, ADR-086 §4, rulings F1/F2)
// -----------------------------------------------------------------------------
//
// * `sign_only_with_permit`: an `IdentityPort` sign is called only inside
//   `sign_permitted`, which signs a draft only under a `SigningPermit` for its
//   subject; philosophy records (not claims) are allowlisted. The crates that
//   implement the signing primitive itself are out of scope.
//   Step 02-11: the single publish path `publish_signed_claim` takes a
//   `&SigningPermit`, so every caller publishes under a permit.
//   U-OOS-D30: so does the instance push path `push_one` (`publish push`).

use super::*;

/// The one module whose `sign_permitted` may sign.
const SIGN_PERMITTED_SOURCE: &str = "crates/cli/src/verbs/sign_permitted.rs";

/// The gate that signs under a permit.
const SIGN_PERMITTED: &str = "sign_permitted";

/// The modules that write a signed claim off this machine, and the function
/// in each that does: it takes a `&SigningPermit` — the single PDS publish
/// path (ADR-003, owner-only-signing step 02-11) and the instance push path
/// (`publish push`, U-OOS-D30).
const PUBLISH_PATHS: &[(&str, &str)] = &[
    (
        "crates/cli/src/verbs/claim_publish.rs",
        "publish_signed_claim",
    ),
    ("crates/cli/src/verbs/publish.rs", "push_one"),
];

/// Sources that sign without a permit: philosophy records are not claims.
const SIGN_ALLOWLIST: &[&str] = &["crates/cli/src/verbs/philosophy_add.rs"];

/// Crates that implement signing itself (the primitive, the identity adapter,
/// OAuth proof keys, the identity test double), not sign sites.
const SIGN_IMPLEMENTING_CRATES: &[&str] = &[
    "crates/claim-domain/",
    "crates/adapter-atproto-did/",
    "crates/adapter-atproto-oauth/",
    "crates/test-support/",
];

/// Production sign calls (`x.sign(cid)`, `IdentityPort::sign(x, cid)`)
/// outside the gate. `gate_honoured`: the source is the gate's module, so a
/// `fn sign_permitted` there may sign.
struct SignCallCollector {
    gate_honoured: bool,
    inside_gate: bool,
    ungated_calls: Vec<String>,
}

impl SignCallCollector {
    fn record(&mut self, call: &str) {
        if !self.inside_gate {
            self.ungated_calls.push(call.to_string());
        }
    }
}

impl<'ast> Visit<'ast> for SignCallCollector {
    fn visit_item_mod(&mut self, item: &'ast syn::ItemMod) {
        if !is_test_only(&item.attrs) {
            syn::visit::visit_item_mod(self, item);
        }
    }

    fn visit_item_fn(&mut self, item: &'ast syn::ItemFn) {
        if is_test_only(&item.attrs) {
            return;
        }
        let outer = self.inside_gate;
        self.inside_gate = self.gate_honoured && item.sig.ident == SIGN_PERMITTED;
        syn::visit::visit_item_fn(self, item);
        self.inside_gate = outer;
    }

    fn visit_expr_method_call(&mut self, call: &'ast syn::ExprMethodCall) {
        if call.method == "sign" && call.args.len() == 1 {
            self.record("`.sign(..)`");
        }
        syn::visit::visit_expr_method_call(self, call);
    }

    fn visit_expr_call(&mut self, call: &'ast syn::ExprCall) {
        if let syn::Expr::Path(callee) = call.func.as_ref() {
            let segments: Vec<String> = callee
                .path
                .segments
                .iter()
                .map(|segment| segment.ident.to_string())
                .collect();
            if segments.ends_with(&["IdentityPort".to_string(), "sign".to_string()]) {
                self.record("`IdentityPort::sign(..)`");
            }
        }
        syn::visit::visit_expr_call(self, call);
    }
}

/// Pure rule for one source at `rel_path`: every production sign outside
/// `sign_permitted` in its module, as findings.
pub fn classify_sign_only_with_permit(rel_path: &str, source: &str) -> Vec<String> {
    if SIGN_ALLOWLIST.contains(&rel_path)
        || SIGN_IMPLEMENTING_CRATES
            .iter()
            .any(|allowed| rel_path.starts_with(allowed))
    {
        return Vec::new();
    }
    let Ok(file) = syn::parse_file(source) else {
        return vec![format!("sign_only_with_permit: {rel_path}: unparsable")];
    };
    let mut collector = SignCallCollector {
        gate_honoured: rel_path == SIGN_PERMITTED_SOURCE,
        inside_gate: false,
        ungated_calls: Vec::new(),
    };
    collector.visit_file(&file);
    let mut findings: Vec<String> = collector
        .ungated_calls
        .into_iter()
        .map(|call| {
            format!(
                "sign_only_with_permit: {rel_path}: {call} outside `{SIGN_PERMITTED}` — every \
                 OpenLore sign goes through `{SIGN_PERMITTED}` in {SIGN_PERMITTED_SOURCE}, \
                 under a permit minted in claim_domain::authority (ADR-086 §4)"
            )
        })
        .collect();
    for (_, publish_fn) in PUBLISH_PATHS
        .iter()
        .filter(|(source, _)| *source == rel_path)
    {
        if !publishes_only_with_a_permit(&file, publish_fn) {
            findings.push(format!(
                "sign_only_with_permit: {rel_path}: `fn {publish_fn}` missing or without a \
                 `&{SIGNING_PERMIT}` parameter — every caller publishes under a permit minted \
                 in claim_domain::authority (ADR-086 §4)"
            ));
        }
    }
    findings
}

/// The publish path `fn <publish_fn>` exists at the top level and takes a
/// `&SigningPermit`.
fn publishes_only_with_a_permit(file: &syn::File, publish_fn: &str) -> bool {
    file.items.iter().any(|item| match item {
        syn::Item::Fn(function) if function.sig.ident == publish_fn => {
            function.sig.inputs.iter().any(|input| match input {
                syn::FnArg::Typed(typed) => is_ref_to_signing_permit(&typed.ty),
                syn::FnArg::Receiver(_) => false,
            })
        }
        _ => false,
    })
}

/// `&SigningPermit` (under any path).
fn is_ref_to_signing_permit(ty: &syn::Type) -> bool {
    let syn::Type::Reference(reference) = ty else {
        return false;
    };
    let syn::Type::Path(path) = reference.elem.as_ref() else {
        return false;
    };
    path.path
        .segments
        .last()
        .is_some_and(|segment| segment.ident == SIGNING_PERMIT)
}

/// Effect shell for `sign_only_with_permit`; the gate's module must exist,
/// so the rule cannot pass vacuously.
pub fn scan_sign_only_with_permit(workspace_root: &Path) -> anyhow::Result<Vec<String>> {
    let mut findings = Vec::new();
    for path in crate_sources(workspace_root) {
        findings.extend(classify_sign_only_with_permit(
            &workspace_relative(workspace_root, &path),
            &std::fs::read_to_string(&path)?,
        ));
    }
    let publish_sources = PUBLISH_PATHS.iter().map(|(source, _)| *source);
    for required in std::iter::once(SIGN_PERMITTED_SOURCE).chain(publish_sources) {
        if !workspace_root.join(required).is_file() {
            findings.push(format!(
                "sign_only_with_permit: {required} missing — the rule would pass vacuously"
            ));
        }
    }
    Ok(findings)
}
