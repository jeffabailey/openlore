use super::*;

// -----------------------------------------------------------------------------
// Builders for canonical fixture claims
// -----------------------------------------------------------------------------
//
// One free function per "well-known fixture claim" used across multiple
// scenarios. Functional paradigm: each returns a fresh value (no shared
// mutable state); tests compose by passing them through.

/// The canonical Jeff-on-Rust claim from US-001 Example 1 and the
/// journey YAML.
///
/// Shape mirrors the three-claims fixture's first entry (same
/// subject/predicate/object/evidence/confidence) so the
/// `subject=github:rust-lang/rust` canonical CID is reproducible
/// across single-claim and multi-claim scenarios. Author DID matches
/// `FakeIdentity::jeff()` so subprocess signing cross-verifies.
pub fn fixture_jeff_rust_memory_safety() -> UnsignedClaimFixture {
    UnsignedClaimFixture {
        subject: "github:rust-lang/rust".to_string(),
        predicate: "embodiesPhilosophy".to_string(),
        object: "org.openlore.philosophy.memory-safety".to_string(),
        evidence: vec!["https://www.rust-lang.org/".to_string()],
        confidence: 0.86,
        author_did: "did:plc:test-jeff#org.openlore.application".to_string(),
        composed_at: "2026-05-25T12:00:00Z".to_string(),
        references: Vec::new(),
    }
}

/// The Maria-on-Mastodon claim from US-001 Example 2 (confidence
/// boundary, 0.55, displayed as 'weighted').
pub fn fixture_maria_mastodon_federation_first() -> UnsignedClaimFixture {
    todo!("DELIVER: build the UnsignedClaimFixture matching US-001 Example 2")
}

/// Three claims about different subjects, used by FR-1 for the
/// federation round-trip.
///
/// Each fixture uses a distinct subject / predicate / object triple so
/// FR-1 cannot accidentally pass via aliasing (e.g. all three CIDs
/// collapsing onto one record because the canonicalised content is the
/// same).  The compose-time fields mirror data-models.md's on-disk
/// example shape verbatim (string subject, string predicate, string
/// object, one HTTPS evidence URL, finite-f64 confidence in [0,1]).
pub fn fixture_three_claims_different_predicates() -> Vec<UnsignedClaimFixture> {
    let author_did = "did:plc:test-jeff#org.openlore.application".to_string();
    let composed_at = "2026-05-25T12:00:00Z".to_string();

    vec![
        UnsignedClaimFixture {
            subject: "github:rust-lang/rust".to_string(),
            predicate: "embodiesPhilosophy".to_string(),
            object: "org.openlore.philosophy.memory-safety".to_string(),
            evidence: vec!["https://www.rust-lang.org/".to_string()],
            confidence: 0.86,
            author_did: author_did.clone(),
            composed_at: composed_at.clone(),
            references: Vec::new(),
        },
        UnsignedClaimFixture {
            subject: "github:torvalds/linux".to_string(),
            predicate: "embodiesPhilosophy".to_string(),
            object: "org.openlore.philosophy.unix-philosophy".to_string(),
            evidence: vec!["https://www.kernel.org/".to_string()],
            confidence: 0.92,
            author_did: author_did.clone(),
            composed_at: composed_at.clone(),
            references: Vec::new(),
        },
        UnsignedClaimFixture {
            subject: "github:mastodon/mastodon".to_string(),
            predicate: "embodiesPhilosophy".to_string(),
            object: "org.openlore.philosophy.federation-first".to_string(),
            evidence: vec!["https://joinmastodon.org/".to_string()],
            confidence: 0.78,
            author_did,
            composed_at,
            references: Vec::new(),
        },
    ]
}

/// Pure-language data-only shape DELIVER turns into a clap-parseable
/// flag set OR a direct in-process invocation, depending on which test
/// uses it. The acceptance tests serialize this to CLI flags; the
/// lexicon-conformance tests pass it through the pure core directly.
#[derive(Debug, Clone)]
pub struct UnsignedClaimFixture {
    pub subject: String,
    pub predicate: String,
    pub object: String,
    pub evidence: Vec<String>,
    pub confidence: f64,
    pub author_did: String, // e.g. "did:plc:test-jeff#org.openlore.application"
    pub composed_at: String, // RFC3339 UTC; DELIVER pins this to a known value for determinism
    pub references: Vec<ReferenceFixture>,
}

/// One typed reference (ADR-008 §Lexicon-level design).
#[derive(Debug, Clone)]
pub struct ReferenceFixture {
    pub ref_type: String, // "retracts" | "corrects" | "counters" | "supersedes"
    pub cid: String,
}
