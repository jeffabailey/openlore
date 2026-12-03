// -----------------------------------------------------------------------------
// Viewer capability-boundary rule — `viewer_holds_no_signing_surface`
// (I-VIEW-3 / ADR-028/030)
// -----------------------------------------------------------------------------
//
// The slice-06 `adapter-http-viewer` is the read-only `openlore ui` viewer's
// HTTP shell. It holds a `Box<dyn StoreReadPort>` (no write/sign method) and
// NOTHING that can sign or publish: the signing key never enters the viewer
// process (I-VIEW-3). Encoded as the ABSENCE of the signing-identity + PDS-write
// surfaces from the adapter's transitive dep graph. Additionally, `cli` is the
// ONLY crate that may link the viewer adapter (the viewer capability invariant);
// no pure core / other adapter / the indexer root may reach it.

use super::*;

/// The viewer HTTP-shell adapter crate name.
const VIEWER_ADAPTER: &str = "adapter-http-viewer";

/// Dep classes the read-only viewer adapter MUST NOT reach (I-VIEW-3 / I-NS-1):
/// the signing identity adapter + any PDS-write surface, AND the indexer-side
/// SERVER / store / ingest crates (slice-08; ADR-036/037). The viewer reads a
/// read-only store, queries a READ-ONLY network index, and renders HTML — it
/// cannot sign, publish, resolve peers, NOR host/build the index. `adapter-duckdb`
/// is intentionally NOT here: the viewer's read-only `StoreReadPort` is implemented
/// in `adapter-duckdb`, but the viewer ADAPTER crate links only `ports` +
/// `viewer-domain` + the pure `appview-domain`/`scraper-domain` cores (the cli
/// wires the concrete `DuckDbStoreReadAdapter`), so `adapter-http-viewer` never
/// reaches `adapter-duckdb` directly. `adapter-index-query` (the read-only index
/// CLIENT) is ALSO intentionally NOT here — the viewer MAY hold the read-only
/// `IndexQueryPort` for the `/search` route (the cli wires the concrete
/// `HttpIndexQueryAdapter` and passes it in as `Arc<dyn IndexQueryPort>`), so the
/// viewer adapter links only the trait (via `ports`), never the client adapter
/// directly. What it must NOT reach is the indexer's SERVER/store/ingest surface
/// (`adapter-xrpc-query-server`, `adapter-index-store`, `adapter-atproto-ingest`) —
/// the viewer is a query CLIENT, never the indexer itself (I-NS-1 / disjoint roots).
const VIEWER_FORBIDDEN_DEPS: &[&str] = &[
    "adapter-atproto-did",
    "adapter-atproto-pds",
    "adapter-xrpc-query-server",
    "adapter-index-store",
    "adapter-atproto-ingest",
];

/// Pure dep-graph check (I-VIEW-3 + the viewer capability invariant): the
/// `adapter-http-viewer` crate's transitive dep graph excludes the signing
/// identity + PDS-write surfaces, AND only the `cli` composition root links the
/// viewer adapter. Returns one [`Violation`] per offending edge; empty vec =
/// compliant. A missing viewer adapter crate is silently skipped (robust to
/// incremental workspace changes).
pub fn check_viewer_capability_boundary(workspace: &Workspace) -> Vec<Violation> {
    let mut violations = Vec::new();

    if workspace.members.contains(VIEWER_ADAPTER) {
        let transitive = workspace.transitive_deps(VIEWER_ADAPTER);
        for forbidden in VIEWER_FORBIDDEN_DEPS {
            if transitive.contains(*forbidden) {
                violations.push(Violation {
                    package: VIEWER_ADAPTER.to_string(),
                    forbidden: (*forbidden).to_string(),
                    rule: "adapter-http-viewer MUST NOT depend on the signing identity / \
                           PDS-write surface NOR the indexer SERVER/store/ingest crates — \
                           the viewer holds no signing key and is a read-only query CLIENT, \
                           never the indexer (I-VIEW-3 / I-NS-1)",
                });
            }
        }
    }

    // Only `cli` may link the viewer adapter (the viewer capability invariant).
    // Every other member (pure cores, other adapters, the indexer root, but NOT
    // the exempt tooling) that reaches `adapter-http-viewer` is a violation.
    for member in &workspace.members {
        if member == COMPOSITION_ROOT
            || member == VIEWER_ADAPTER
            || ADAPTER_DEPENDENT_EXEMPT_MEMBERS.contains(&member.as_str())
        {
            continue;
        }
        if workspace.transitive_deps(member).contains(VIEWER_ADAPTER) {
            violations.push(Violation {
                package: member.clone(),
                forbidden: VIEWER_ADAPTER.to_string(),
                rule: "only `cli` may link `adapter-http-viewer` (the viewer capability \
                       invariant — the viewer is the single read-only surface)",
            });
        }
    }

    violations
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::check_arch::test_support::*;

    #[test]
    fn viewer_adapter_depending_on_signing_identity_is_violation() {
        // I-VIEW-3: the viewer holds no signing key — `adapter-http-viewer` must
        // not reach the signing identity adapter.
        let w = ws(&[
            ("adapter-http-viewer", &["adapter-atproto-did"]),
            ("adapter-atproto-did", &[]),
        ]);
        let v = check_viewer_capability_boundary(&w);
        assert!(
            v.iter().any(|x| {
                x.package == "adapter-http-viewer" && x.forbidden == "adapter-atproto-did"
            }),
            "expected adapter-http-viewer→adapter-atproto-did (I-VIEW-3) violation, got: {v:?}"
        );
    }

    #[test]
    fn viewer_adapter_depending_on_pds_write_surface_is_violation() {
        // I-VIEW-3 (the pds-exclusion axis, AC #3): `adapter-atproto-pds` carries
        // the PDS-write surface (`create_record`/`put_record`). The read-only
        // viewer adapter must NOT reach it — pinning this independently of the
        // signing-identity (`adapter-atproto-did`) axis so weakening EITHER entry
        // of `VIEWER_FORBIDDEN_DEPS` is caught.
        let w = ws(&[
            ("adapter-http-viewer", &["adapter-atproto-pds"]),
            ("adapter-atproto-pds", &[]),
        ]);
        let v = check_viewer_capability_boundary(&w);
        assert!(
            v.iter().any(|x| {
                x.package == "adapter-http-viewer" && x.forbidden == "adapter-atproto-pds"
            }),
            "expected adapter-http-viewer→adapter-atproto-pds (I-VIEW-3 PDS-write) violation, got: {v:?}"
        );
    }

    #[test]
    fn viewer_adapter_transitively_reaching_signing_surface_is_violation() {
        // The viewer capability boundary is TRANSITIVE: even if the viewer adapter
        // reaches a signing/PDS surface via an intermediate crate, it still holds
        // the forbidden capability (mirrors the indexer's transitive guard).
        let w = ws(&[
            ("adapter-http-viewer", &["some-helper"]),
            ("some-helper", &["adapter-atproto-pds"]),
            ("adapter-atproto-pds", &[]),
        ]);
        let v = check_viewer_capability_boundary(&w);
        assert!(
            v.iter().any(|x| {
                x.package == "adapter-http-viewer" && x.forbidden == "adapter-atproto-pds"
            }),
            "a TRANSITIVE adapter-http-viewer→adapter-atproto-pds path MUST be a violation, got: {v:?}"
        );
    }

    #[test]
    fn only_cli_may_link_the_viewer_adapter() {
        // The viewer capability invariant: cli links it (OK); a pure core or the
        // indexer root linking it is a violation.
        let ok = ws(&[
            ("cli", &["adapter-http-viewer"]),
            ("adapter-http-viewer", &["ports", "viewer-domain"]),
            ("viewer-domain", &["maud", "ports"]),
            ("ports", &["claim-domain"]),
        ]);
        assert!(
            check_viewer_capability_boundary(&ok).is_empty(),
            "cli linking the viewer adapter must be allowed, got: {:?}",
            check_viewer_capability_boundary(&ok)
        );

        let bad = ws(&[
            ("openlore-indexer", &["adapter-http-viewer"]),
            ("adapter-http-viewer", &[]),
        ]);
        let v = check_viewer_capability_boundary(&bad);
        assert!(
            v.iter().any(|x| {
                x.package == "openlore-indexer" && x.forbidden == "adapter-http-viewer"
            }),
            "expected openlore-indexer→adapter-http-viewer (only-cli) violation, got: {v:?}"
        );
    }

    #[test]
    fn viewer_adapter_may_hold_the_read_only_index_query_client() {
        // slice-08 delta (b) / I-NS-1: the viewer adapter MAY reach the read-only
        // index-query CLIENT (`adapter-index-query`) — it holds the read-only
        // `IndexQueryPort` for the `/search` route. That is NOT a capability breach
        // (the cli wires the concrete adapter and passes `Arc<dyn IndexQueryPort>`;
        // in practice the viewer adapter links only the trait via `ports`, but even
        // a direct client edge is permitted — the client is read-only, holds no
        // signing key). The pure `appview-domain` search-core edge is also allowed.
        let ok = ws(&[
            ("cli", &["adapter-http-viewer", "adapter-index-query"]),
            (
                "adapter-http-viewer",
                &["ports", "viewer-domain", "appview-domain"],
            ),
            ("adapter-index-query", &["ports", "reqwest"]),
            ("viewer-domain", &["maud", "ports", "appview-domain"]),
            ("appview-domain", &["claim-domain"]),
            ("ports", &["claim-domain"]),
        ]);
        assert!(
            check_viewer_capability_boundary(&ok).is_empty(),
            "the viewer adapter holding the read-only IndexQueryPort client must be allowed \
             (I-NS-1), got: {:?}",
            check_viewer_capability_boundary(&ok)
        );
    }

    #[test]
    fn viewer_adapter_reaching_the_indexer_server_store_or_ingest_is_a_violation() {
        // slice-08 delta (b) / I-NS-1: the viewer is a read-only query CLIENT, NEVER
        // the indexer. Reaching the indexer's HTTP SERVER / store / ingest surface is
        // a capability breach (the viewer would then host/build the index). Pin each
        // of the three indexer-side crates independently so weakening any single
        // entry of VIEWER_FORBIDDEN_DEPS is caught.
        for forbidden in [
            "adapter-xrpc-query-server",
            "adapter-index-store",
            "adapter-atproto-ingest",
        ] {
            let w = ws(&[("adapter-http-viewer", &[forbidden]), (forbidden, &[])]);
            let v = check_viewer_capability_boundary(&w);
            assert!(
                v.iter()
                    .any(|x| x.package == "adapter-http-viewer" && x.forbidden == forbidden),
                "expected adapter-http-viewer→{forbidden} (I-NS-1 indexer-server breach) \
                 violation, got: {v:?}"
            );
        }
    }
}
