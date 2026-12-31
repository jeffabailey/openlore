// -----------------------------------------------------------------------------
// Indexer capability-boundary rule — `indexer_holds_no_signing_or_local_store`
// (I-AV-5 / ADR-023) + the I-3 extension to BOTH composition roots
// -----------------------------------------------------------------------------
//
// The `openlore-indexer` binary is the SECOND composition root and is
// signing-INCAPABLE + holds NO local store (ADR-023). Encoded as the ABSENCE of
// two dep classes in the indexer's transitive dep graph: the user's local-store
// adapter (`adapter-duckdb`, the `StoragePort` impl) and any PDS-write surface
// (`adapter-atproto-pds`, which carries `create_record`/`put_record`). The
// indexer MAY depend on `adapter-atproto-did` (the verify-only
// `IdentityResolvePort` resolve path — resolve/verify-only, no signing).
//
// The rule also extends I-3 to the second composition-root axis: the `cli` crate
// must link NO HTTP server (`adapter-xrpc-query-server`) and none of the
// indexer-side store/ingest crates — the two roots wire disjoint adapter sets,
// neither wires the other's.

use super::*;

/// Dep classes the signing-incapable, store-less indexer MUST NOT reach (I-AV-5
/// / ADR-023): the user's local store (`StoragePort` impl) + any PDS-write
/// surface. `adapter-atproto-did` is intentionally NOT here — the indexer wires
/// it ONLY for the verify-only `IdentityResolvePort` (resolve/verify-only).
/// `adapter-github` too (C-OOS-8, UC-7): the indexer never judges authority
/// and never reads a repo's contents — each reader labels index rows from its
/// own checks. ONE exception, settled in ADR-016 D9 (2026-12-31): the index
/// may ask GitHub whether a named repo is public, and no more. That one
/// question lives in `adapter-github-visibility`, which the index roots DO
/// link; `adapter-github`, which carries the rest of GitHub, stays forbidden,
/// and [`GATE_FORBIDDEN_DEPS`] keeps the gate crate itself that small.
const INDEXER_FORBIDDEN_DEPS: &[&str] = &[
    "adapter-duckdb",
    "adapter-atproto-pds",
    "adapter-atproto-oauth",
    "adapter-github",
    "labeler-domain",
    "openlore-labeler",
];

/// Indexer-side adapters the `cli` composition root MUST NOT link (I-3 second
/// axis): the HTTP query server + the indexer's store/ingest crates + the Lambda
/// root and its adapter (ADR-090). The CLI links the index-query CLIENT
/// (`adapter-index-query`) instead — that is permitted (NOT on this list).
/// The public-repo gate crate: the ONE GitHub question an index may ask
/// (ADR-016 D9). It is reachable from the index roots, so what IT reaches is
/// what they reach. These are the capabilities it must not carry: the rest of
/// GitHub, the signing identity, the user's local store, any PDS-write
/// surface, and the index store itself.
const GATE_CRATE: &str = "adapter-github-visibility";

/// What the public-repo gate crate MUST NOT reach (ADR-016 D9, C-OOS-8 as
/// amended): it asks one question and holds nothing else.
const GATE_FORBIDDEN_DEPS: &[&str] = &[
    "adapter-github",
    "adapter-duckdb",
    "adapter-atproto-pds",
    "adapter-atproto-oauth",
    "adapter-index-store",
    "adapter-review-store",
];

const CLI_FORBIDDEN_INDEXER_DEPS: &[&str] = &[
    "adapter-xrpc-query-server",
    "adapter-index-store",
    "adapter-atproto-ingest",
    INDEXER_LAMBDA_ADAPTER,
    INDEXER_LAMBDA_ROOT,
];

/// Pure dep-graph check (I-AV-5 + I-3 extension): the `openlore-indexer` crate's
/// transitive dep graph excludes the signing/local-store deps, AND the `cli`
/// crate links no indexer-side server/store/ingest crate. Returns one
/// [`Violation`] per offending edge; empty vec = compliant. A missing root crate
/// is silently skipped (robust to incremental workspace changes — the rule only
/// fires when the root is actually present).
pub fn check_indexer_capability_boundary(workspace: &Workspace) -> Vec<Violation> {
    let mut violations = Vec::new();

    if workspace.members.contains(INDEXER_ROOT) {
        let transitive = workspace.transitive_deps(INDEXER_ROOT);
        for forbidden in INDEXER_FORBIDDEN_DEPS {
            if transitive.contains(*forbidden) {
                violations.push(Violation {
                    package: INDEXER_ROOT.to_string(),
                    forbidden: (*forbidden).to_string(),
                    rule: "openlore-indexer MUST NOT depend on the signing identity / \
                           local store / PDS-write surface / GitHub (I-AV-5 / ADR-023 / \
                           C-OOS-8)",
                });
            }
        }
    }

    if workspace.members.contains(INDEXER_LAMBDA_ROOT) {
        let transitive = workspace.transitive_deps(INDEXER_LAMBDA_ROOT);
        for forbidden in INDEXER_FORBIDDEN_DEPS {
            if transitive.contains(*forbidden) {
                violations.push(Violation {
                    package: INDEXER_LAMBDA_ROOT.to_string(),
                    forbidden: (*forbidden).to_string(),
                    rule: "indexer_lambda_holds_no_signing_or_local_store: \
                           openlore-indexer-lambda MUST NOT depend on the signing identity / \
                           local store / PDS-write surface / GitHub (ADR-090 / D-STZ-50)",
                });
            }
        }
    }

    // ADR-016 D9: the gate crate is the exception to C-OOS-8, so it carries
    // the ONE question and nothing else. `claim-domain` is NOT forbidden: it
    // is pure and owns `RepoName`, the type the question is asked in.
    if workspace.members.contains(GATE_CRATE) {
        let transitive = workspace.transitive_deps(GATE_CRATE);
        for forbidden in GATE_FORBIDDEN_DEPS {
            if transitive.contains(*forbidden) {
                violations.push(Violation {
                    package: GATE_CRATE.to_string(),
                    forbidden: (*forbidden).to_string(),
                    rule: "adapter-github-visibility asks ONE question — is this repo                            public — and MUST NOT reach the rest of GitHub, the signing                            identity, a store or a PDS-write surface (ADR-016 D9, C-OOS-8)",
                });
            }
        }
    }

    if workspace.members.contains(COMPOSITION_ROOT) {
        let transitive = workspace.transitive_deps(COMPOSITION_ROOT);
        for forbidden in CLI_FORBIDDEN_INDEXER_DEPS {
            if transitive.contains(*forbidden) {
                violations.push(Violation {
                    package: COMPOSITION_ROOT.to_string(),
                    forbidden: (*forbidden).to_string(),
                    rule: "cli MUST NOT link the indexer's HTTP server / store / ingest \
                           crates or the Lambda root and its adapter (I-3: disjoint \
                           composition roots)",
                });
            }
        }
    }

    violations
}

#[cfg(test)]
mod review_app_rule_tests {
    use super::*;
    use crate::check_arch::root_shape_test_support::*;

    /// `indexer_lambda_holds_no_signing_or_local_store`, graph half (XS-5's
    /// forbidden set): a transitive edge is enough.
    #[test]
    fn the_lambda_root_reaching_a_cli_capability_is_a_violation() {
        for forbidden in INDEXER_FORBIDDEN_DEPS {
            let v = check_indexer_capability_boundary(&ws(&[
                (INDEXER_LAMBDA_ROOT, &["shared"]),
                ("shared", std::slice::from_ref(forbidden)),
            ]));
            assert!(
                v.iter()
                    .any(|x| x.package == INDEXER_LAMBDA_ROOT && x.forbidden == *forbidden),
                "{forbidden}: {v:?}"
            );
        }
    }

    /// ADR-016 D9: the gate crate is allowed to the index roots BECAUSE it
    /// carries one question only. A transitive edge from it to any wider
    /// capability is a violation, and the rule is part of `check_workspace`.
    #[test]
    fn the_gate_crate_reaching_a_wider_capability_is_a_violation() {
        for forbidden in GATE_FORBIDDEN_DEPS {
            let v = check_workspace(&ws(&[
                (GATE_CRATE, &["shared"]),
                ("shared", std::slice::from_ref(forbidden)),
            ]));
            assert!(
                v.iter()
                    .any(|x| x.package == GATE_CRATE && x.forbidden == *forbidden),
                "{forbidden}: {v:?}"
            );
        }
    }

    /// The I-3 second axis: a transitive edge is enough, and the rule is part of
    /// `check_workspace`.
    #[test]
    fn the_cli_reaching_the_lambda_root_or_its_adapter_is_a_violation() {
        for forbidden in [INDEXER_LAMBDA_ROOT, INDEXER_LAMBDA_ADAPTER] {
            let v = check_workspace(&ws(&[
                (COMPOSITION_ROOT, &["shared"]),
                ("shared", std::slice::from_ref(&forbidden)),
            ]));
            assert!(
                v.iter()
                    .any(|x| x.package == COMPOSITION_ROOT && x.forbidden == forbidden),
                "{forbidden}: {v:?}"
            );
        }
    }
}
