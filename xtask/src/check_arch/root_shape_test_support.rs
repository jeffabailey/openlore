//! Shared fixtures for the multi-root dep-graph tests: a hand-built
//! `Workspace` and the compliant three-root shape.
//!
//! Synthetic-violation tests: each review-app rule fires on a hand-built
//! violation and stays silent on the compliant shape.

use super::*;

pub(crate) fn ws(rows: &[(&str, &[&str])]) -> Workspace {
    Workspace {
        members: rows.iter().map(|(n, _)| (*n).to_string()).collect(),
        deps: rows
            .iter()
            .map(|(n, ds)| {
                (
                    (*n).to_string(),
                    ds.iter().map(|d| (*d).to_string()).collect(),
                )
            })
            .collect(),
    }
}

pub(crate) fn compliant() -> Vec<(&'static str, &'static [&'static str])> {
    vec![
        (
            "openlore-review-app",
            &[
                "review-domain",
                "adapter-atproto-oauth",
                "adapter-review-store",
            ],
        ),
        ("review-domain", &["maud"]),
        ("adapter-atproto-oauth", &["ports"]),
        ("adapter-review-store", &["ports"]),
        ("cli", &["adapter-duckdb"]),
        ("openlore-indexer", &["adapter-index-store"]),
    ]
}
