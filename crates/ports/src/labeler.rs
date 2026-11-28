//! `labeler` — strictly read-only claims snapshot port for `openlore-labeler` (D4).
//!
//! Exposes NO write, migration, or purge methods so `openlore-labeler` is
//! structurally incapable of mutating `index.duckdb`.

use crate::{IndexStoreError, IndexedClaim};

/// Strictly read-only atomic snapshot of indexed claims (with attached
/// `references`, `provenance`, `verified_against`, and `composed_at`)
/// consumed by `openlore-labeler` to materialize signed ATProto labels.
pub trait LabelClaimReadPort: Send + Sync {
    /// Read a point-in-time atomic snapshot of all `indexed_claims` joined
    /// with `indexed_claim_references` under a single store lock.
    fn read_claims_snapshot(&self) -> Result<Vec<IndexedClaim>, IndexStoreError>;
}
