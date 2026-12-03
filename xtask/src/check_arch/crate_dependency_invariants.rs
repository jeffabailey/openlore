use super::*;

/// Banned I/O crates the pure core (claim-domain / lexicon / ports)
/// MUST NOT pull in transitively. `atrium-*` is matched by prefix.
const BANNED_IO_CRATES: &[&str] = &["tokio", "reqwest", "duckdb", "keyring"];

const BANNED_IO_PREFIXES: &[&str] = &["atrium-"];

/// Pure-core allowlist (WD-35 / ADR-015): dependencies explicitly
/// adjudicated as PURE — no I/O, no async runtime — and therefore
/// permitted inside `claim-domain` / `lexicon`. The ban list above is a
/// deny-list, so a non-I/O crate is permitted by default; this constant
/// is the EXPLICIT record of that adjudication so a reviewer sees WD-35
/// was honored and a future tightening of the rule (deny-by-default)
/// keeps these names allowed. `is_banned` skips any allowlisted name
/// even if a future prefix/name rule would otherwise match it. It does
/// NOT loosen the rule for I/O crates — only these audited pure crates.
///
/// - `unicode-normalization`: NFC normalization of `--reason` text
///   (`claim-domain::normalize_reason`); Servo's pure NFC crate.
/// - `serde-saphyr`: pure YAML parse of the embedded `signal_predicate_mapping`
///   SSOT snapshot in `scraper-domain` (WD-65 / Q-DELIVER-1). Safe Rust over a
///   pure-Rust parser (replaced `serde_yaml_ng`, 2026-10-13); no I/O, no async
///   runtime.
/// - `maud` / `maud_macros`: pure compile-time HTML template macro used by the
///   slice-06 `viewer-domain` read-only viewer core (ADR-029). The macro expands
///   to string building at compile time — no I/O, no async runtime.
const PURE_CORE_ALLOWED_CRATES: &[&str] = &[
    "unicode-normalization",
    "serde-saphyr",
    "maud",
    "maud_macros",
];

/// `ports` is async-shaped (PdsPort) so `async-trait` is the one allowed
/// async dep; the runtime itself (tokio) and HTTP/DB I/O crates remain
/// banned. Per component-boundaries.md §`crates/ports`.
const PORTS_BANNED_IO_CRATES: &[&str] = &["tokio", "reqwest", "duckdb", "keyring"];

const PORTS_BANNED_IO_PREFIXES: &[&str] = &["atrium-"];

/// True if `dep` matches any banned name or banned prefix. Pure-core
/// allowlisted crates (WD-35) are exempt: an explicitly-adjudicated pure
/// dep is never reported as banned, even if a future rule would match it.
fn is_banned(dep: &str, names: &[&str], prefixes: &[&str]) -> Option<String> {
    if PURE_CORE_ALLOWED_CRATES.contains(&dep) {
        return None;
    }
    if names.contains(&dep) {
        return Some(dep.to_string());
    }
    for p in prefixes {
        if dep.starts_with(p) {
            return Some(dep.to_string());
        }
    }
    None
}

/// True if the package name is an `adapter-*` workspace crate (by name
/// convention, matches component-boundaries.md §Crate layout).
fn is_adapter_crate(name: &str) -> bool {
    name.starts_with("adapter-")
}

/// Pure check: invariant 1+2 — pure-core crates have NO transitive I/O.
pub(crate) fn check_pure_core_no_io(
    workspace: &Workspace,
    package: &str,
    rule: &'static str,
) -> Vec<Violation> {
    if !workspace.members.contains(package) {
        // Crate not in workspace; nothing to check (skip silently rather
        // than fail — keeps the check robust to incremental workspace
        // changes).
        return Vec::new();
    }
    let transitive = workspace.transitive_deps(package);
    transitive
        .iter()
        .filter_map(|d| is_banned(d, BANNED_IO_CRATES, BANNED_IO_PREFIXES))
        .map(|forbidden| Violation {
            package: package.to_string(),
            forbidden,
            rule,
        })
        .collect()
}

/// Pure check: invariant 3 — `ports` and `review-ports` MAY depend on
/// async-trait but NOT on tokio runtime or any other I/O crate.
pub(crate) fn check_ports_async_trait_only(workspace: &Workspace) -> Vec<Violation> {
    let mut violations = Vec::new();
    for pkg in ["ports", "review-ports"] {
        if !workspace.members.contains(pkg) {
            continue;
        }
        let transitive = workspace.transitive_deps(pkg);
        violations.extend(
            transitive
                .iter()
                .filter_map(|d| is_banned(d, PORTS_BANNED_IO_CRATES, PORTS_BANNED_IO_PREFIXES))
                .map(|forbidden| Violation {
                    package: pkg.to_string(),
                    forbidden,
                    rule: "ports MAY depend on async-trait but NOT on a tokio runtime or any other I/O crate",
                }),
        );
    }
    violations
}

/// Pure check: invariant 4 — no `adapter-*` depends on another `adapter-*`.
pub(crate) fn check_no_adapter_depends_on_adapter(workspace: &Workspace) -> Vec<Violation> {
    let mut violations = Vec::new();
    for member in workspace.members.iter().filter(|m| is_adapter_crate(m)) {
        let transitive = workspace.transitive_deps(member);
        for dep in transitive {
            if is_adapter_crate(&dep) && dep != *member {
                violations.push(Violation {
                    package: member.clone(),
                    forbidden: dep,
                    rule: "no adapter-* may depend on another adapter-*",
                });
            }
        }
    }
    violations
}

/// Pure check: invariant 5 (I-3) — only a composition root (`cli` OR the
/// slice-05 `openlore-indexer`, ADR-023) depends on `adapter-*` crates. `xtask`
/// and `openlore-test-support` are exempt (first-party tooling, not shipped).
/// The two roots' adapter sets are kept DISJOINT by
/// [`check_indexer_capability_boundary`] (this rule only governs WHO may touch
/// `adapter-*`; that rule governs WHICH adapters each root may touch).
pub(crate) fn check_only_cli_depends_on_adapters(workspace: &Workspace) -> Vec<Violation> {
    let mut violations = Vec::new();
    for member in &workspace.members {
        if COMPOSITION_ROOTS.contains(&member.as_str())
            || ADAPTER_DEPENDENT_EXEMPT_MEMBERS.contains(&member.as_str())
            || is_adapter_crate(member)
        {
            continue;
        }
        let transitive = workspace.transitive_deps(member);
        for dep in transitive {
            if is_adapter_crate(&dep) {
                violations.push(Violation {
                    package: member.clone(),
                    forbidden: dep,
                    rule: "only a composition root (`cli` / `openlore-indexer` / `openlore-review-app` / `openlore-indexer-lambda`) may depend on `adapter-*` crates (I-3)",
                });
            }
        }
    }
    violations
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::check_arch::test_support::*;

    // --- Invariant 1+2: pure core has no I/O ---------------------------

    #[test]
    fn pure_core_with_no_io_passes() {
        let w = ws(&[
            ("claim-domain", &["serde", "thiserror"]),
            ("lexicon", &["serde", "thiserror"]),
        ]);
        assert!(check_workspace(&w).is_empty());
    }

    #[test]
    fn claim_domain_depending_on_tokio_is_violation() {
        let w = ws(&[("claim-domain", &["tokio"]), ("lexicon", &[])]);
        let v = check_workspace(&w);
        assert!(
            v.iter()
                .any(|x| x.package == "claim-domain" && x.forbidden == "tokio"),
            "expected claim-domain→tokio violation, got: {v:?}"
        );
    }

    #[test]
    fn claim_domain_transitively_depending_on_reqwest_is_violation() {
        // claim-domain -> some-helper -> reqwest
        let w = Workspace {
            members: ["claim-domain".to_string()].into_iter().collect(),
            deps: BTreeMap::from([
                (
                    "claim-domain".to_string(),
                    ["some-helper".to_string()].into_iter().collect(),
                ),
                (
                    "some-helper".to_string(),
                    ["reqwest".to_string()].into_iter().collect(),
                ),
            ]),
        };
        let v = check_workspace(&w);
        assert!(
            v.iter()
                .any(|x| x.package == "claim-domain" && x.forbidden == "reqwest"),
            "expected transitive claim-domain→reqwest violation, got: {v:?}"
        );
    }

    #[test]
    fn claim_domain_depending_on_unicode_normalization_is_allowed() {
        // WD-35: `unicode-normalization` is a PURE dep (NFC, no I/O).
        // The pure-core allowlist must permit it in claim-domain while
        // the I/O ban list stays in force for everything else.
        let w = ws(&[("claim-domain", &["serde", "unicode-normalization"])]);
        assert!(
            check_workspace(&w).is_empty(),
            "unicode-normalization must be an allowed pure-core dep (WD-35), got: {:?}",
            check_workspace(&w)
        );
    }

    #[test]
    fn scraper_domain_with_pure_yaml_dep_is_allowed() {
        // WD-65 / Q-DELIVER-1: scraper-domain is PURE; its only non-ports dep is
        // the pure `serde-saphyr` parser, which the pure-core allowlist permits.
        let w = ws(&[
            ("scraper-domain", &["ports", "serde", "serde-saphyr"]),
            ("ports", &["async-trait", "claim-domain"]),
            ("claim-domain", &["serde"]),
        ]);
        assert!(
            check_workspace(&w).is_empty(),
            "scraper-domain + serde-saphyr must be an allowed pure-core shape (WD-65), got: {:?}",
            check_workspace(&w)
        );
    }

    #[test]
    fn scraper_domain_depending_on_reqwest_is_violation() {
        // The pure-core ban list is in force for scraper-domain (I-2).
        let w = ws(&[("scraper-domain", &["reqwest"])]);
        let v = check_workspace(&w);
        assert!(
            v.iter()
                .any(|x| x.package == "scraper-domain" && x.forbidden == "reqwest"),
            "expected scraper-domain→reqwest violation, got: {v:?}"
        );
    }

    #[test]
    fn scoring_with_pure_deps_is_allowed() {
        // WD-71/WD-82/ADR-022: `scoring` is the slice-04 PURE closed-form
        // weight core. Its dep surface is `ports` + `claim-domain` + pure
        // `chrono`/`serde` — no I/O, no ML. The pure-core ban list must pass.
        let w = ws(&[
            ("scoring", &["ports", "claim-domain", "serde", "chrono"]),
            ("ports", &["async-trait", "claim-domain"]),
            ("claim-domain", &["serde"]),
        ]);
        assert!(
            check_workspace(&w).is_empty(),
            "scoring with pure deps must pass the pure-core allowlist (WD-82), got: {:?}",
            check_workspace(&w)
        );
    }

    #[test]
    fn scoring_depending_on_duckdb_is_violation() {
        // The pure-core ban list is in force for scoring (I-GRAPH-1): a
        // scoring crate reaching duckdb would mean the weight was computed in
        // the substrate, not the pure core.
        let w = ws(&[("scoring", &["duckdb"])]);
        let v = check_workspace(&w);
        assert!(
            v.iter()
                .any(|x| x.package == "scoring" && x.forbidden == "duckdb"),
            "expected scoring→duckdb violation, got: {v:?}"
        );
    }

    #[test]
    fn appview_domain_with_pure_deps_is_allowed() {
        // WD-103/WD-104/ADR-026: `appview-domain` is the slice-05 PURE
        // ingest-gate + anti-merging search core. Its dep surface is
        // `claim-domain` + pure `chrono`/`serde` — no I/O. The pure-core ban
        // list must pass (I-AV-1/I-AV-2).
        let w = ws(&[
            ("appview-domain", &["claim-domain", "serde", "chrono"]),
            ("claim-domain", &["serde"]),
        ]);
        assert!(
            check_workspace(&w).is_empty(),
            "appview-domain with pure deps must pass the pure-core allowlist (WD-103/WD-104), got: {:?}",
            check_workspace(&w)
        );
    }

    #[test]
    fn appview_domain_depending_on_duckdb_is_violation() {
        // The pure-core ban list is in force for appview-domain (I-AV-2): an
        // appview-domain crate reaching duckdb would mean the search/grouping
        // ran in the substrate, not the pure core.
        let w = ws(&[("appview-domain", &["duckdb"])]);
        let v = check_workspace(&w);
        assert!(
            v.iter()
                .any(|x| x.package == "appview-domain" && x.forbidden == "duckdb"),
            "expected appview-domain→duckdb violation, got: {v:?}"
        );
    }

    #[test]
    fn publish_domain_depending_on_reqwest_is_violation() {
        // ADR-062: the publish core is pure; the HTTP transport belongs to
        // `adapter-publish-http`, never to `publish-domain`.
        let w = ws(&[
            (
                "publish-domain",
                &["claim-domain", "lexicon", "ports", "reqwest"],
            ),
            ("claim-domain", &["serde"]),
        ]);
        let v = check_workspace(&w);
        assert!(
            v.iter()
                .any(|x| x.package == "publish-domain" && x.forbidden == "reqwest"),
            "expected publish-domain→reqwest violation, got: {v:?}"
        );
    }

    #[test]
    fn lexicon_depending_on_atrium_api_is_violation() {
        let w = ws(&[("lexicon", &["atrium-api"])]);
        let v = check_workspace(&w);
        assert!(v
            .iter()
            .any(|x| x.package == "lexicon" && x.forbidden == "atrium-api"));
    }

    // --- slice-06 viewer: pure-core arm + capability boundary ----------

    #[test]
    fn viewer_domain_with_maud_and_ports_is_allowed() {
        // ADR-029: `viewer-domain` is the slice-06 PURE read-only view-model +
        // HTML core. Its only deps are `maud` (allowlisted pure compile-time
        // template macro) + `ports`. The pure-core ban list must pass.
        let w = ws(&[
            ("viewer-domain", &["maud", "maud_macros", "ports"]),
            ("ports", &["async-trait", "claim-domain"]),
            ("claim-domain", &["serde"]),
        ]);
        assert!(
            check_workspace(&w).is_empty(),
            "viewer-domain + maud must be an allowed pure-core shape (ADR-029), got: {:?}",
            check_workspace(&w)
        );
    }

    #[test]
    fn viewer_domain_depending_on_hyper_is_violation_via_tokio() {
        // The pure-core ban list is in force for viewer-domain: a render core
        // reaching the hyper/tokio runtime would mean HTML was served from the
        // pure core, not the effect shell.
        let w = ws(&[("viewer-domain", &["tokio"])]);
        let v = check_workspace(&w);
        assert!(
            v.iter()
                .any(|x| x.package == "viewer-domain" && x.forbidden == "tokio"),
            "expected viewer-domain→tokio violation, got: {v:?}"
        );
    }

    // --- slice-08 network-search: pure→pure edge + read-only IndexQueryPort -----

    #[test]
    fn viewer_domain_depending_on_appview_domain_is_an_allowed_pure_to_pure_edge() {
        // slice-08 delta (a) / ADR-037: `viewer-domain` projects the pure slice-05
        // `appview-domain` `NetworkSearchResult` into the `#search-results` fragment
        // (REUSING `compose_results`). `appview-domain` is itself a pure core
        // (claim-domain + pure chrono/serde), so the edge introduces NO banned I/O —
        // the pure-core arm must still pass for `viewer-domain`.
        let w = ws(&[
            ("viewer-domain", &["maud", "ports", "appview-domain"]),
            ("appview-domain", &["claim-domain", "serde", "chrono"]),
            ("ports", &["async-trait", "claim-domain"]),
            ("claim-domain", &["serde"]),
        ]);
        assert!(
            check_workspace(&w).is_empty(),
            "viewer-domain → appview-domain must be an allowed pure→pure edge (ADR-037), got: {:?}",
            check_workspace(&w)
        );
    }

    #[test]
    fn viewer_domain_depending_on_scoring_is_an_allowed_pure_to_pure_edge() {
        // slice-09 delta / ADR-039/040/041: `viewer-domain` projects the REUSED
        // slice-04 `scoring` core's `WeightedView` (ranked `WeightedPairing`s + their
        // per-claim `Contribution` decomposition) into the `#score-results` fragment
        // (the `/score` contributor-score view). `scoring` is itself a pure
        // closed-form weight core (ports + claim-domain + pure chrono/serde — no
        // banned I/O, WD-71/WD-82/ADR-022), so the edge introduces NO I/O — the
        // pure-core arm must still pass for `viewer-domain`. Mirrors the
        // `viewer-domain → appview-domain` pure→pure edge above.
        let w = ws(&[
            (
                "viewer-domain",
                &["maud", "ports", "appview-domain", "scoring"],
            ),
            ("scoring", &["ports", "claim-domain", "serde", "chrono"]),
            ("appview-domain", &["claim-domain", "serde", "chrono"]),
            ("ports", &["async-trait", "claim-domain"]),
            ("claim-domain", &["serde"]),
        ]);
        assert!(
            check_workspace(&w).is_empty(),
            "viewer-domain → scoring must be an allowed pure→pure edge (ADR-039/040/041), got: {:?}",
            check_workspace(&w)
        );
    }

    #[test]
    fn viewer_domain_depending_on_claim_domain_is_an_allowed_pure_to_pure_edge() {
        // slice-10 delta / ADR-042/043/044/045: `viewer-domain` REUSES `claim-domain`'s
        // display-only `confidence_bucket` (the WD-10 thresholds, one SSOT) to render
        // the per-claim confidence bucket on every graph-traversal edge. `claim-domain`
        // is the pure claim core (serde + the audited pure-core allowlist — no banned
        // I/O), so the edge introduces NO I/O — the pure-core arm must still pass for
        // `viewer-domain`. Mirrors the `viewer-domain → appview-domain` / `→ scoring`
        // pure→pure edges above.
        let w = ws(&[
            (
                "viewer-domain",
                &["maud", "ports", "appview-domain", "scoring", "claim-domain"],
            ),
            ("scoring", &["ports", "claim-domain", "serde", "chrono"]),
            ("appview-domain", &["claim-domain", "serde", "chrono"]),
            ("ports", &["async-trait", "claim-domain"]),
            ("claim-domain", &["serde"]),
        ]);
        assert!(
            check_workspace(&w).is_empty(),
            "viewer-domain → claim-domain must be an allowed pure→pure edge (ADR-045), got: {:?}",
            check_workspace(&w)
        );
    }

    // --- Invariant 3: ports may have async-trait, not tokio ------------

    #[test]
    fn ports_with_async_trait_only_passes() {
        let w = ws(&[
            ("ports", &["async-trait", "serde", "claim-domain"]),
            ("claim-domain", &["serde"]),
        ]);
        assert!(check_workspace(&w).is_empty());
    }

    #[test]
    fn ports_pulling_in_tokio_is_violation() {
        let w = ws(&[("ports", &["async-trait", "tokio"])]);
        let v = check_workspace(&w);
        assert!(
            v.iter()
                .any(|x| x.package == "ports" && x.forbidden == "tokio"),
            "expected ports→tokio violation, got: {v:?}"
        );
    }

    // --- Invariant 4: no adapter-* depends on another adapter-* --------

    #[test]
    fn adapter_independent_of_other_adapters_passes() {
        let w = ws(&[
            ("adapter-duckdb", &["ports"]),
            ("adapter-system-clock", &["ports"]),
        ]);
        assert!(check_workspace(&w).is_empty());
    }

    #[test]
    fn adapter_depending_on_another_adapter_is_violation() {
        let w = ws(&[
            ("adapter-duckdb", &["adapter-system-clock"]),
            ("adapter-system-clock", &[]),
        ]);
        let v = check_workspace(&w);
        assert!(
            v.iter().any(|x| {
                x.package == "adapter-duckdb" && x.forbidden == "adapter-system-clock"
            }),
            "expected adapter-duckdb→adapter-system-clock violation, got: {v:?}"
        );
    }

    // --- Invariant 5: only cli depends on adapter-* --------------------

    #[test]
    fn cli_depending_on_adapters_is_allowed() {
        let w = ws(&[
            ("cli", &["adapter-duckdb", "adapter-system-clock"]),
            ("adapter-duckdb", &[]),
            ("adapter-system-clock", &[]),
        ]);
        assert!(check_workspace(&w).is_empty());
    }

    #[test]
    fn non_cli_non_adapter_member_depending_on_adapter_is_violation() {
        // claim-domain has no I/O ban hit, but it must not touch
        // adapter-* either (invariant 5).
        let w = ws(&[
            ("claim-domain", &["adapter-duckdb"]),
            ("adapter-duckdb", &[]),
        ]);
        let v = check_workspace(&w);
        assert!(
            v.iter()
                .any(|x| { x.package == "claim-domain" && x.forbidden == "adapter-duckdb" }),
            "expected claim-domain→adapter-duckdb (invariant 5) violation, got: {v:?}"
        );
    }

    #[test]
    fn xtask_is_exempt_from_invariant_5() {
        // xtask is workspace tooling, not shipped — invariant 5 doesn't
        // apply to it. (Today it has no adapter dep, but tomorrow's
        // codegen task might.)
        let w = ws(&[("xtask", &["adapter-duckdb"]), ("adapter-duckdb", &[])]);
        let v = check_workspace(&w);
        assert!(
            !v.iter().any(|x| x.package == "xtask"),
            "xtask must be exempt from invariant 5, got: {v:?}"
        );
    }

    #[test]
    fn test_support_is_exempt_from_invariant_5() {
        // openlore-test-support implements port traits — its only
        // adapter-shaped dep is the trait crate itself.
        let w = ws(&[
            ("openlore-test-support", &["adapter-duckdb"]),
            ("adapter-duckdb", &[]),
        ]);
        let v = check_workspace(&w);
        assert!(
            !v.iter().any(|x| x.package == "openlore-test-support"),
            "openlore-test-support must be exempt from invariant 5, got: {v:?}"
        );
    }

    // --- Healthy production-like fixture -------------------------------

    #[test]
    fn healthy_workspace_mirroring_production_shape_passes() {
        // Hand-rolled minimal mirror of the real OpenLore workspace.
        // If this fails, the rules are too strict for the actual design.
        let w = ws(&[
            ("claim-domain", &["serde", "ciborium", "cid"]),
            ("lexicon", &["serde"]),
            ("ports", &["async-trait", "claim-domain", "lexicon"]),
            ("adapter-duckdb", &["ports", "claim-domain", "duckdb"]),
            (
                "adapter-atproto-pds",
                &["ports", "tokio", "reqwest", "async-trait"],
            ),
            ("adapter-atproto-did", &["ports", "claim-domain", "keyring"]),
            ("adapter-system-clock", &["ports", "chrono"]),
            (
                "cli",
                &[
                    "ports",
                    "claim-domain",
                    "lexicon",
                    "adapter-duckdb",
                    "adapter-atproto-pds",
                    "adapter-atproto-did",
                    "adapter-system-clock",
                    "tokio",
                    "clap",
                ],
            ),
            ("xtask", &["cargo_metadata", "anyhow"]),
            ("openlore-test-support", &["ports", "claim-domain", "tokio"]),
        ]);
        let v = check_workspace(&w);
        assert!(
            v.is_empty(),
            "production-like healthy workspace should have zero violations, got: {v:?}"
        );
    }
}

#[cfg(test)]
mod review_app_rule_tests {
    use super::*;
    use crate::check_arch::root_shape_test_support::*;

    #[test]
    fn the_compliant_three_root_shape_passes_every_dep_rule() {
        assert_eq!(check_workspace(&ws(&compliant())), Vec::new());
    }

    #[test]
    fn review_domain_reaching_io_is_a_violation() {
        let mut rows = compliant();
        rows[1] = ("review-domain", &["tokio"]);
        let v = check_workspace(&ws(&rows));
        assert!(v
            .iter()
            .any(|x| x.package == "review-domain" && x.forbidden == "tokio"));
    }

    #[test]
    fn the_review_app_is_a_composition_root() {
        assert!(COMPOSITION_ROOTS.contains(&"openlore-review-app"));
        let mut rows = compliant();
        rows.push(("adapter-github", &[]));
        rows[0].1 = &["adapter-github", "adapter-review-store"];
        assert!(check_only_cli_depends_on_adapters(&ws(&rows)).is_empty());
    }
}
