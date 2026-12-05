use super::*;

/// The module that routes the pages and says what each one needs.
const ROUTES_SOURCE: &str = "crates/openlore-review-app/src/routes/signin.rs";

/// The closed set of pages.
const ROUTE_ENUM: &str = "PageRoute";

/// The one function that says what each page needs of the request.
const NEEDS_FN: &str = "needs_of";

#[derive(Default)]
struct RouteNeedsCollector {
    /// Every `PageRoute` variant the enum declares.
    variants: Vec<String>,
    /// Whether the needs function is declared here.
    declares_needs: bool,
    /// The variants its match names.
    named: Vec<String>,
    /// Whether its match holds a catch-all arm.
    wildcard: bool,
}

/// The variant names one match pattern names (`PageRoute::X`, `X`, or
/// several of them joined by `|`), and whether it is a catch-all.
fn named_by(pattern: &syn::Pat, named: &mut Vec<String>, wildcard: &mut bool) {
    match pattern {
        syn::Pat::Path(path) => {
            if let Some(name) = last_segment(&path.path) {
                named.push(name);
            }
        }
        syn::Pat::TupleStruct(tuple) => {
            if let Some(name) = last_segment(&tuple.path) {
                named.push(name);
            }
        }
        syn::Pat::Struct(item) => {
            if let Some(name) = last_segment(&item.path) {
                named.push(name);
            }
        }
        syn::Pat::Or(or) => {
            for case in &or.cases {
                named_by(case, named, wildcard);
            }
        }
        syn::Pat::Ident(ident) => {
            // A binding pattern catches every remaining variant, exactly as
            // `_` does.
            if ident.subpat.is_none() {
                *wildcard = true;
            }
        }
        syn::Pat::Wild(_) => *wildcard = true,
        _ => {}
    }
}

impl<'ast> Visit<'ast> for RouteNeedsCollector {
    fn visit_item_enum(&mut self, item: &'ast syn::ItemEnum) {
        if item.ident == ROUTE_ENUM {
            self.variants.extend(
                item.variants
                    .iter()
                    .map(|variant| variant.ident.to_string()),
            );
        }
        syn::visit::visit_item_enum(self, item);
    }

    fn visit_item_fn(&mut self, item: &'ast syn::ItemFn) {
        if item.sig.ident == NEEDS_FN {
            self.declares_needs = true;
            let mut named = Vec::new();
            let mut wildcard = false;
            let mut matches = MatchArms {
                named: &mut named,
                wildcard: &mut wildcard,
            };
            matches.visit_item_fn(item);
            self.named.extend(named);
            self.wildcard |= wildcard;
        }
        syn::visit::visit_item_fn(self, item);
    }
}

/// Every arm pattern of every match inside one function.
struct MatchArms<'a> {
    named: &'a mut Vec<String>,
    wildcard: &'a mut bool,
}

impl<'ast> Visit<'ast> for MatchArms<'_> {
    fn visit_expr_match(&mut self, item: &'ast syn::ExprMatch) {
        for arm in &item.arms {
            named_by(&arm.pat, self.named, self.wildcard);
        }
        syn::visit::visit_expr_match(self, item);
    }
}

/// What one source says: whether it declares the route enum and the needs
/// function, and the findings of this source alone.
pub struct AuthorityReading {
    pub declares_routes: bool,
    pub declares_needs: bool,
    pub findings: Vec<String>,
}

/// Pure rule for one source (PURE: text in, reading out). Every variant of
/// the closed route set must be named by the needs match, and that match
/// must hold no catch-all arm — so a new route cannot be served until
/// somebody says what it needs.
pub fn classify_page_route_authority(rel_path: &str, source: &str) -> AuthorityReading {
    let Ok(file) = syn::parse_file(source) else {
        return AuthorityReading {
            declares_routes: false,
            declares_needs: false,
            findings: Vec::new(),
        };
    };
    let mut collector = RouteNeedsCollector::default();
    collector.visit_file(&file);
    let mut findings = Vec::new();
    if collector.declares_needs {
        if collector.wildcard {
            findings.push(render(
                rel_path,
                &format!(
                    "`{NEEDS_FN}` holds a catch-all arm, so a new route would inherit another \
                     route's needs"
                ),
            ));
        }
        for variant in &collector.variants {
            if !collector.named.contains(variant) {
                findings.push(render(
                    rel_path,
                    &format!("`{NEEDS_FN}` does not name `{ROUTE_ENUM}::{variant}`"),
                ));
            }
        }
    }
    AuthorityReading {
        declares_routes: !collector.variants.is_empty(),
        declares_needs: collector.declares_needs,
        findings,
    }
}

fn render(rel_path: &str, finding: &str) -> String {
    format!(
        "every_page_route_declares_its_authority: {rel_path}: {finding} — every page states, \
         in one place, where its request may come from and what session it needs (ADR-003 §1, \
         L2)"
    )
}

/// Effect shell for `every_page_route_declares_its_authority`. The route
/// set and the needs function must both be declared in the routing module,
/// so the rule cannot pass vacuously.
pub fn scan_every_page_route_declares_its_authority(
    workspace_root: &Path,
) -> anyhow::Result<Vec<String>> {
    let mut findings = Vec::new();
    let mut declares_routes = false;
    let mut declares_needs = false;
    for path in crate_sources(workspace_root) {
        let rel_path = workspace_relative(workspace_root, &path);
        let reading = classify_page_route_authority(&rel_path, &std::fs::read_to_string(&path)?);
        if rel_path == ROUTES_SOURCE {
            declares_routes |= reading.declares_routes;
            declares_needs |= reading.declares_needs;
        }
        findings.extend(reading.findings);
    }
    if !declares_routes || !declares_needs {
        findings.push(format!(
            "every_page_route_declares_its_authority: {ROUTES_SOURCE} does not declare both \
             `{ROUTE_ENUM}` and `{NEEDS_FN}` — the rule would pass vacuously"
        ));
    }
    Ok(findings)
}
