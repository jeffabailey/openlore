//! One attributed claim the network index serves, as a page renders it
//! (ADR-009, ADR-014 D7). PURE: the index's raw transport row in, the row
//! `/search` and the public repo page both show out.
//!
//! Both pages state the same two derived facts about a claim — its
//! confidence as basis points, and whether it counters another claim — so
//! ONE pure function owns them. A second mapping beside this one would be
//! two answers to the same question, free to drift apart.

use ports::claim_domain::ReferenceType;
use ports::lexicon::philosophy;
use ports::NetworkResultRowRaw;

use crate::lifecycle::BASIS_POINTS;

/// The value the philosophy dimension of `/search` is searched for, given what
/// a person typed (ADR-015 D6). PURE + total.
///
/// Claims are stored under one object id, so `memory-safety` must reach the
/// same rows as `org.openlore.philosophy.memory-safety`:
///
/// - a value already in the philosophy namespace is searched AS TYPED, so a
///   claim published under an alias id (`…philosophy.mem-safety`) stays
///   findable under the id it was stored with;
/// - any other value goes through the seeded vocabulary — name or alias, any
///   letter case — and a match searches that philosophy's canonical object id;
/// - no match is searched as typed, so a word no philosophy knows is not
///   silently turned into one that it does.
///
/// The person still reads back what they typed: the chosen value is what the
/// index is asked for, never what the box shows.
pub fn searched_philosophy(typed: &str) -> String {
    let namespace = format!("{}.", philosophy::NSID);
    if typed.starts_with(&namespace) {
        return typed.to_string();
    }
    philosophy::resolve(typed)
        .map(|seed| philosophy::object_id(&seed.name))
        .unwrap_or_else(|| typed.to_string())
}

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

    /// ADR-015 D6: a name, an alias, and either in any letter case, all
    /// reach the one object id the claims are stored under; a value already
    /// in the philosophy namespace, and a word no philosophy knows, are
    /// searched exactly as typed.
    #[test]
    fn a_typed_philosophy_resolves_to_the_object_id_its_claims_are_stored_under() {
        for typed in [
            "memory-safety",
            "mem-safety",
            "MEM-SAFETY",
            "Memory-Safety",
            "memory-safe",
        ] {
            assert_eq!(
                searched_philosophy(typed),
                "org.openlore.philosophy.memory-safety",
                "{typed}"
            );
        }
        for as_typed in [
            "org.openlore.philosophy.memory-safety",
            // A claim stored under an alias id stays findable under it.
            "org.openlore.philosophy.mem-safety",
            // Nothing in the namespace is invented for an unknown segment.
            "org.openlore.philosophy.zero-trust-mesh",
            "zero-trust-mesh",
            "",
        ] {
            assert_eq!(searched_philosophy(as_typed), as_typed);
        }
    }

    proptest! {
        /// Universe: every seeded philosophy, by name and by each of its
        /// aliases, in an arbitrary letter case. Each resolves to that
        /// philosophy's own canonical object id — never another's.
        #[test]
        fn every_seeded_name_and_alias_resolves_to_its_own_object_id(
            index in 0usize..64,
            alias_index in 0usize..8,
            upper in any::<bool>(),
        ) {
            let seeds = philosophy::seeds();
            let seed = &seeds[index % seeds.len()];
            let mut keys = vec![seed.name.clone()];
            keys.extend(seed.aliases.iter().cloned());
            let typed = keys[alias_index % keys.len()].clone();
            let typed = if upper { typed.to_uppercase() } else { typed };
            prop_assert_eq!(
                searched_philosophy(&typed),
                philosophy::object_id(&seed.name),
                "{} must reach its own philosophy", typed
            );
        }

        /// Universe: any text at all. The searched value is either the text
        /// itself or a seeded philosophy's object id — a search never
        /// invents a value that names no philosophy.
        #[test]
        fn a_searched_value_is_the_typed_text_or_a_seeded_object_id(
            typed in "[ -~]{0,40}",
        ) {
            let searched = searched_philosophy(&typed);
            prop_assert!(
                searched == typed || philosophy::find(&searched).is_some(),
                "{searched:?} is neither the typed text nor a seeded philosophy"
            );
        }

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
