use super::*;

/// The module that defines `SigningPermit`.
const SIGNING_PERMIT_SOURCE: &str = "crates/claim-domain/src/authority.rs";

fn names_serde(attrs: &[syn::Attribute]) -> bool {
    attrs.iter().any(|attr| match &attr.meta {
        syn::Meta::List(list) => {
            let tokens = list.tokens.to_string();
            tokens.contains("Serialize")
                || tokens.contains("Deserialize")
                || attr.path().is_ident("serde")
        }
        _ => false,
    })
}

#[derive(Default)]
struct PermitSerdeCollector {
    defined: bool,
    findings: Vec<String>,
}

impl<'ast> Visit<'ast> for PermitSerdeCollector {
    fn visit_item_struct(&mut self, item: &'ast syn::ItemStruct) {
        if item.ident == SIGNING_PERMIT {
            self.defined = true;
            if names_serde(&item.attrs) {
                self.findings
                    .push(format!("`{SIGNING_PERMIT}` derives serde"));
            }
        }
        syn::visit::visit_item_struct(self, item);
    }

    fn visit_item_impl(&mut self, item: &'ast syn::ItemImpl) {
        let for_permit = match item.self_ty.as_ref() {
            syn::Type::Path(ty) => last_segment(&ty.path).as_deref() == Some(SIGNING_PERMIT),
            _ => false,
        };
        let serde_trait = item
            .trait_
            .as_ref()
            .and_then(|(_, path, _)| last_segment(path))
            .is_some_and(|name| name == "Serialize" || name == "Deserialize");
        if for_permit && serde_trait {
            self.findings
                .push(format!("`{SIGNING_PERMIT}` implements serde"));
        }
        syn::visit::visit_item_impl(self, item);
    }
}

/// Pure rule for one source: serde derived or implemented on
/// `SigningPermit`, as findings; `true` when the source defines it.
pub fn classify_signing_permit_serde(rel_path: &str, source: &str) -> (bool, Vec<String>) {
    let Ok(file) = syn::parse_file(source) else {
        return (false, Vec::new());
    };
    let mut collector = PermitSerdeCollector::default();
    collector.visit_file(&file);
    let findings = collector
        .findings
        .into_iter()
        .map(|finding| {
            format!(
                "signing_permit_not_serializable: {rel_path}: {finding} — a permit is never \
                 stored or sent; only `may_sign` mints one in the request (ADR-089 §2)"
            )
        })
        .collect();
    (collector.defined, findings)
}

/// Effect shell for `signing_permit_not_serializable`; the permit must be
/// defined in its module, so the rule cannot pass vacuously.
pub fn scan_signing_permit_not_serializable(workspace_root: &Path) -> anyhow::Result<Vec<String>> {
    let mut findings = Vec::new();
    let mut defined = false;
    for path in crate_sources(workspace_root) {
        let rel_path = workspace_relative(workspace_root, &path);
        let (defines, found) =
            classify_signing_permit_serde(&rel_path, &std::fs::read_to_string(&path)?);
        defined |= defines && rel_path == SIGNING_PERMIT_SOURCE;
        findings.extend(found);
    }
    if !defined {
        findings.push(format!(
            "signing_permit_not_serializable: {SIGNING_PERMIT_SOURCE} does not define \
             `{SIGNING_PERMIT}` — the rule would pass vacuously"
        ));
    }
    Ok(findings)
}
