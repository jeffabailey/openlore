//! One attributed claim the network index serves, as a page renders it
//! (ADR-009, ADR-014 D7). PURE: the index's raw transport row in, the row
//! `/search` and the public repo page both show out.
//!
//! Both pages state the same two derived facts about a claim — its
//! confidence as basis points, and whether it counters another claim — so
//! ONE pure function owns them. A second mapping beside this one would be
//! two answers to the same question, free to drift apart.

use ports::claim_domain::ReferenceType;
use ports::NetworkResultRowRaw;

use crate::lifecycle::BASIS_POINTS;

/// One attributed claim row a page renders. `author_did` is non-`Option`
/// and carries no default: a row that lost its author cannot be built
/// (I-AV-2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NetworkClaimRow {
    pub cid: String,
    pub author_did: String,
    pub subject: String,
    pub object: String,
    /// The claim's confidence in basis points, never above
    /// [`BASIS_POINTS`].
    pub confidence_bp: u16,
    /// This claim names another with a `Counters` reference (ADR-060). A
    /// counter never withdraws what it answers; it is shown beside it.
    pub is_counter: bool,
}

/// Project one raw index row into the row a page renders. PURE.
pub fn network_claim_row(raw: &NetworkResultRowRaw) -> NetworkClaimRow {
    NetworkClaimRow {
        cid: raw.cid.0.clone(),
        author_did: raw.author_did.0.clone(),
        subject: raw.subject.clone(),
        object: raw.object.clone(),
        confidence_bp: confidence_basis_points(raw.confidence),
        is_counter: raw
            .references
            .iter()
            .any(|reference| reference.ref_type == ReferenceType::Counters),
    }
}

/// A confidence in basis points. The index serves an `f64` it did not
/// promise to bound, so anything outside `0.0..=1.0` — and anything that is
/// not a number — is brought inside `0..=BASIS_POINTS` here, where every
/// reader of a confidence can rely on it.
fn confidence_basis_points(confidence: f64) -> u16 {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let basis_points = (confidence.clamp(0.0, 1.0) * f64::from(BASIS_POINTS)).round() as u16;
    basis_points
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    use ports::claim_domain::{Cid, ClaimReference, Did, KeyId};
    use ports::PeerClaimProvenance;

    fn raw(confidence: f64, references: Vec<ClaimReference>) -> NetworkResultRowRaw {
        NetworkResultRowRaw {
            author_did: Did("did:plc:dmitri".to_string()),
            cid: Cid("bafyreidmitriclaim".to_string()),
            subject: "github:priyaraman/tidepool".to_string(),
            predicate: "embodiesPhilosophy".to_string(),
            object: "org.openlore.philosophy.reproducible-builds".to_string(),
            confidence,
            composed_at: "2026-10-04T15:02:11Z".parse().expect("an instant"),
            verified_against: KeyId("did:plc:dmitri".to_string()),
            evidence: Vec::new(),
            references,
            provenance: PeerClaimProvenance::AppSigned,
        }
    }

    fn reference(ref_type: ReferenceType) -> ClaimReference {
        ClaimReference {
            ref_type,
            cid: Cid("bafyreiother".to_string()),
        }
    }

    /// Every attributed field reaches the row unchanged: the row is the
    /// index's own answer, never a merged or defaulted one (I-AV-2).
    #[test]
    fn every_attributed_field_of_the_index_row_reaches_the_rendered_row() {
        let row = network_claim_row(&raw(0.85, Vec::new()));
        assert_eq!(
            row,
            NetworkClaimRow {
                cid: "bafyreidmitriclaim".to_string(),
                author_did: "did:plc:dmitri".to_string(),
                subject: "github:priyaraman/tidepool".to_string(),
                object: "org.openlore.philosophy.reproducible-builds".to_string(),
                confidence_bp: 8_500,
                is_counter: false,
            }
        );
    }

    /// ADR-060: only a `Counters` reference makes a row a counter-claim.
    /// Universe: every reference type, plus no reference at all.
    // bypass: a closed reference-type set; one row per variant IS the universe.
    #[test]
    fn only_a_counters_reference_marks_a_row_as_a_counter_claim() {
        assert!(!network_claim_row(&raw(0.5, Vec::new())).is_counter);
        for (ref_type, counters) in [
            (ReferenceType::Counters, true),
            (ReferenceType::Retracts, false),
            (ReferenceType::Supersedes, false),
            (ReferenceType::Corrects, false),
        ] {
            assert_eq!(
                network_claim_row(&raw(0.5, vec![reference(ref_type)])).is_counter,
                counters,
                "{ref_type:?}"
            );
        }
    }

    proptest! {
        /// Universe: every confidence the index could serve, inside its
        /// promised range or outside it. The rendered row always carries a
        /// confidence inside `0..=BASIS_POINTS`, and inside the promised
        /// range it is that confidence to the nearest basis point.
        #[test]
        fn a_confidence_is_rendered_inside_its_range_whatever_the_index_served(
            confidence in -5.0f64..5.0,
        ) {
            let row = network_claim_row(&raw(confidence, Vec::new()));
            prop_assert!(row.confidence_bp <= BASIS_POINTS);
            if (0.0..=1.0).contains(&confidence) {
                let off_by = f64::from(row.confidence_bp) - confidence * f64::from(BASIS_POINTS);
                prop_assert!(off_by.abs() <= 0.5, "{} for {confidence}", row.confidence_bp);
            } else if confidence < 0.0 {
                prop_assert_eq!(row.confidence_bp, 0);
            } else {
                prop_assert_eq!(row.confidence_bp, BASIS_POINTS);
            }
        }
    }
}
