use super::*;

/// The module that defines the write witness (ADR-003 §1).
const WITNESS_SOURCE: &str = "crates/review-domain/src/session.rs";

/// The evidence a write to a person's own repo takes.
const WITNESS: &str = "PdsWriteWitness";

/// The module that holds every write to a person's own repo.
const EXECUTOR_SOURCE: &str = "crates/openlore-review-app/src/executor.rs";

/// The four writes; each one must ask for the witness.
const PDS_WRITES: [&str; 4] = [
    "execute_publish",
    "execute_retract",
    "execute_link",
    "execute_share",
];

fn names_serde_or_default(attrs: &[syn::Attribute]) -> Vec<&'static str> {
    let mut named = Vec::new();
    for attr in attrs {
        if let syn::Meta::List(list) = &attr.meta {
            let tokens = list.tokens.to_string();
            if tokens.contains("Serialize") || tokens.contains("Deserialize") {
                named.push("serde");
            }
            if tokens.contains("Default") {
                named.push("Default");
            }
        }
        if attr.path().is_ident("serde") {
            named.push("serde");
        }
    }
    named
}

#[derive(Default)]
struct WitnessCollector {
    /// This file defines the witness type.
    defines: bool,
    /// This file builds a witness value (`PdsWriteWitness { .. }`).
    builds: bool,
    findings: Vec<String>,
}

impl<'ast> Visit<'ast> for WitnessCollector {
    fn visit_item_struct(&mut self, item: &'ast syn::ItemStruct) {
        if item.ident == WITNESS {
            self.defines = true;
            for named in names_serde_or_default(&item.attrs) {
                self.findings.push(format!("`{WITNESS}` derives {named}"));
            }
            if item
                .fields
                .iter()
                .any(|field| matches!(field.vis, syn::Visibility::Public(_)))
            {
                self.findings.push(format!(
                    "`{WITNESS}` has a public field, so any caller can build one"
                ));
            }
        }
        syn::visit::visit_item_struct(self, item);
    }

    fn visit_item_impl(&mut self, item: &'ast syn::ItemImpl) {
        let for_witness = match item.self_ty.as_ref() {
            syn::Type::Path(ty) => last_segment(&ty.path).as_deref() == Some(WITNESS),
            _ => false,
        };
        let trait_name = item
            .trait_
            .as_ref()
            .and_then(|(_, path, _)| last_segment(path));
        if for_witness {
            if let Some(name) = trait_name {
                if name == "Serialize" || name == "Deserialize" || name == "Default" {
                    self.findings.push(format!("`{WITNESS}` implements {name}"));
                }
            }
        }
        syn::visit::visit_item_impl(self, item);
    }

    fn visit_expr_struct(&mut self, item: &'ast syn::ExprStruct) {
        if last_segment(&item.path).as_deref() == Some(WITNESS) {
            self.builds = true;
        }
        syn::visit::visit_expr_struct(self, item);
    }
}

/// The names of the functions in this source that take a `&PdsWriteWitness`
/// parameter.
#[derive(Default)]
struct WriteSignatureCollector {
    takes_witness: Vec<String>,
    declared: Vec<String>,
}

fn is_witness_reference(ty: &syn::Type) -> bool {
    match ty {
        syn::Type::Reference(reference) => is_witness_reference(&reference.elem),
        syn::Type::Path(path) => last_segment(&path.path).as_deref() == Some(WITNESS),
        _ => false,
    }
}

impl<'ast> Visit<'ast> for WriteSignatureCollector {
    fn visit_item_fn(&mut self, item: &'ast syn::ItemFn) {
        let name = item.sig.ident.to_string();
        if PDS_WRITES.contains(&name.as_str()) {
            self.declared.push(name.clone());
            let takes = item.sig.inputs.iter().any(|input| match input {
                syn::FnArg::Typed(typed) => is_witness_reference(&typed.ty),
                syn::FnArg::Receiver(_) => false,
            });
            if takes {
                self.takes_witness.push(name);
            }
        }
        syn::visit::visit_item_fn(self, item);
    }
}

/// What one source says about the witness: whether it defines it, whether
/// it builds one, which of the four writes it declares, which of those take
/// the witness, and the findings of this source alone.
pub struct WitnessReading {
    pub defines: bool,
    pub builds: bool,
    pub declared_writes: Vec<String>,
    pub writes_taking_witness: Vec<String>,
    pub findings: Vec<String>,
}

/// Pure rule for one source (PURE: text in, reading out).
pub fn classify_pds_write_witness(rel_path: &str, source: &str) -> WitnessReading {
    let Ok(file) = syn::parse_file(source) else {
        return WitnessReading {
            defines: false,
            builds: false,
            declared_writes: Vec::new(),
            writes_taking_witness: Vec::new(),
            findings: Vec::new(),
        };
    };
    let mut witness = WitnessCollector::default();
    witness.visit_file(&file);
    let mut writes = WriteSignatureCollector::default();
    writes.visit_file(&file);
    let mut findings: Vec<String> = witness
        .findings
        .into_iter()
        .map(|finding| render(rel_path, &finding))
        .collect();
    if witness.builds && rel_path != WITNESS_SOURCE {
        findings.push(render(
            rel_path,
            &format!(
                "builds a `{WITNESS}` outside {WITNESS_SOURCE} — only the session's own \
                 module mints one, from a session that holds ATProto authority"
            ),
        ));
    }
    for write in &writes.declared {
        if !writes.takes_witness.contains(write) {
            findings.push(render(
                rel_path,
                &format!("`{write}` takes no `&{WITNESS}`"),
            ));
        }
    }
    WitnessReading {
        defines: witness.defines,
        builds: witness.builds,
        declared_writes: writes.declared,
        writes_taking_witness: writes.takes_witness,
        findings,
    }
}

fn render(rel_path: &str, finding: &str) -> String {
    format!(
        "pds_write_needs_write_witness: {rel_path}: {finding} — a write to a person's own \
         repo is reachable only with the witness their ATProto session yielded, and nothing \
         else mints, stores or defaults one (ADR-003 §1, L1)"
    )
}

/// Effect shell for `pds_write_needs_write_witness`. The witness must be
/// defined and built in its own module and all four writes must be
/// declared, so the rule cannot pass vacuously.
pub fn scan_pds_write_needs_write_witness(workspace_root: &Path) -> anyhow::Result<Vec<String>> {
    let mut findings = Vec::new();
    let mut defined = false;
    let mut minted = false;
    let mut declared: Vec<String> = Vec::new();
    for path in crate_sources(workspace_root) {
        let rel_path = workspace_relative(workspace_root, &path);
        let reading = classify_pds_write_witness(&rel_path, &std::fs::read_to_string(&path)?);
        if rel_path == WITNESS_SOURCE {
            defined |= reading.defines;
            minted |= reading.builds;
        }
        if rel_path == EXECUTOR_SOURCE {
            declared.extend(reading.declared_writes.iter().cloned());
        }
        findings.extend(reading.findings);
    }
    if !defined {
        findings.push(format!(
            "pds_write_needs_write_witness: {WITNESS_SOURCE} does not define `{WITNESS}` — \
             the rule would pass vacuously"
        ));
    }
    if !minted {
        findings.push(format!(
            "pds_write_needs_write_witness: {WITNESS_SOURCE} mints no `{WITNESS}` — a witness \
             nothing can build is no authority to write"
        ));
    }
    for write in PDS_WRITES {
        if !declared.contains(&write.to_string()) {
            findings.push(format!(
                "pds_write_needs_write_witness: {EXECUTOR_SOURCE} declares no `{write}` — the \
                 rule would pass vacuously for that write"
            ));
        }
    }
    Ok(findings)
}
