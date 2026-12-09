//! Publish plans (Plan-value pattern, US-BRA-004 / AC-004.4): building a
//! plan is PURE and writes nothing; the preview shows exactly the plan's
//! record, and confirming executes exactly that record, once.
//!
//! The record is a SELF-ATTESTED `org.openlore.claim` (ADR-071): no
//! `signature`, `author` = the owner's bare DID, confidence in integer basis
//! points (ADR-070), and its record key is the claim's canonical CID
//! (claim-domain's one canonicalizer) — the SPIKE-1 wire shape.

use ports::claim_domain::authority::{ClaimShape, SigningPermit};
use ports::claim_domain::identity_link::is_reserved_predicate;
use ports::claim_domain::{
    decode_claim_record, normalize_reason, Cid, ClaimError, ClaimRecord, ClaimReference,
    Confidence, Did, ReferenceType, SelfAttestedClaim, UnsignedClaim,
};
use review_ports::{PlanKind, StoredPublishPlan, SuggestionKey};
use serde_json::Value;

use crate::edits::ClaimEdit;

/// The ATProto collection and the self-attested record JSON live in
/// claim-domain (Q-RM-1); re-exported here so existing paths keep resolving.
pub use ports::claim_domain::{claim_record_json, CLAIM_COLLECTION};

/// What the owner is about to publish: a suggestion's key, evidence and
/// confidence (basis points, 0..=10000).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClaimDraft {
    pub key: SuggestionKey,
    pub evidence: Vec<String>,
    pub confidence_bp: u16,
}

/// The exact record a confirm will create in the owner's own repo.
#[derive(Debug, Clone, PartialEq)]
pub struct PublishPlan {
    owner_did: String,
    key: SuggestionKey,
    claim: SelfAttestedClaim,
}

/// Why a plan cannot be built or restored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlanError {
    /// The claim cannot be canonicalized (no CID, so no record key).
    NotCanonical(String),
    /// A stored plan no longer is the self-attested record of its owner
    /// under its own key (tampered or corrupted): it is never executed.
    NotTheOwnersRecord,
    /// The record's predicate is reserved for identity links: a link is
    /// never built or restored as a claim publish (F-02, ADR-084 §4).
    ReservedPredicate,
    /// The permit is for another subject: a plan is built only for the repo
    /// its permit was minted for (ADR-089 §3).
    NotPermitted,
    /// A counter-claim cannot target the author's own claim (ADR-013, ADR-008).
    SelfCounter,
    /// A counter-claim requires a non-empty reason of at most 1000 Unicode
    /// scalar values after NFC normalization (ADR-015, ADR-008).
    InvalidReason,
}

impl From<ClaimError> for PlanError {
    fn from(err: ClaimError) -> Self {
        Self::NotCanonical(err.to_string())
    }
}

impl PublishPlan {
    pub fn owner_did(&self) -> &str {
        &self.owner_did
    }

    pub fn key(&self) -> &SuggestionKey {
        &self.key
    }

    pub fn claim(&self) -> &UnsignedClaim {
        self.claim.unsigned()
    }

    /// The record key: the claim's canonical CID.
    pub fn rkey(&self) -> &str {
        &self.claim.cid().0
    }

    /// The exact record JSON to be written (lexicon keys only).
    pub fn record(&self) -> Value {
        claim_record_json(self.claim.unsigned())
    }

    /// Where the record will live: `at://<did>/org.openlore.claim/<cid>`.
    pub fn at_uri(&self) -> String {
        at_uri(&self.owner_did, self.rkey())
    }

    /// The plan as kept between preview and confirm.
    pub fn stored(&self) -> StoredPublishPlan {
        StoredPublishPlan {
            plan_id: self.rkey().to_string(),
            kind: PlanKind::Publish,
            key: self.key.clone(),
            record_json: self.record().to_string(),
        }
    }
}

/// Build the publish plan for `draft`, authored by the `permit`'s signer,
/// composed at `composed_at` (RFC 3339 UTC). Only a permit minted for the
/// draft's subject builds one (ADR-089 §3). Pure: nothing is written.
pub fn publish_plan(
    permit: &SigningPermit,
    draft: &ClaimDraft,
    composed_at: &str,
) -> Result<PublishPlan, PlanError> {
    let unedited = ClaimEdit {
        object: draft.key.object.clone(),
        confidence_bp: draft.confidence_bp,
    };
    publish_edited_plan(permit, draft, &unedited, composed_at)
}

/// Build the publish plan for the owner's `edit` of `draft` (US-BRA-005):
/// the record carries exactly the edited philosophy and confidence, so its
/// CID — the record key — is the edited claim's (ADR-071); the plan still
/// names the suggestion it publishes. Pure: nothing is written.
pub fn publish_edited_plan(
    permit: &SigningPermit,
    draft: &ClaimDraft,
    edit: &ClaimEdit,
    composed_at: &str,
) -> Result<PublishPlan, PlanError> {
    refuse_other_subject(permit, &draft.key.subject)?;
    refuse_reserved_predicate(&draft.key.predicate)?;
    let owner_did = permit.signer();
    let unsigned = UnsignedClaim {
        subject: draft.key.subject.clone(),
        predicate: draft.key.predicate.clone(),
        object: edit.object.clone(),
        evidence: draft.evidence.clone(),
        confidence: Confidence::from_basis_points(i64::from(edit.confidence_bp)),
        author_did: Did(owner_did.to_string()),
        composed_at: composed_at.to_string(),
        references: Vec::new(),
        reason: None,
    };
    let claim = SelfAttestedClaim::new(unsigned)?;
    refuse_uncovered_claim(permit, &claim)?;
    Ok(PublishPlan {
        owner_did: owner_did.to_string(),
        key: draft.key.clone(),
        claim,
    })
}

/// A plan is built only for a claim its permit covers (U-OOS-D31): a permit
/// bound to another claim, or an exempt one, builds no publish of an
/// assertion.
fn refuse_uncovered_claim(
    permit: &SigningPermit,
    claim: &SelfAttestedClaim,
) -> Result<(), PlanError> {
    let unsigned = claim.unsigned();
    let reference_types: Vec<_> = unsigned.references.iter().map(|r| r.ref_type).collect();
    let shape = ClaimShape {
        subject: &unsigned.subject,
        predicate: &unsigned.predicate,
        reference_types: &reference_types,
    };
    permit
        .covers(&unsigned.author_did.0, shape, &claim.cid().0)
        .map_err(|_| PlanError::NotPermitted)
}

/// A plan is built only for the subject its permit was minted for.
fn refuse_other_subject(permit: &SigningPermit, subject: &str) -> Result<(), PlanError> {
    if permit.subject() == subject {
        Ok(())
    } else {
        Err(PlanError::NotPermitted)
    }
}

/// A claim publish never carries a predicate reserved for identity links:
/// a link is published only as a [`crate::link_plan::LinkPlan`] (F-02).
fn refuse_reserved_predicate(predicate: &str) -> Result<(), PlanError> {
    if is_reserved_predicate(predicate) {
        Err(PlanError::ReservedPredicate)
    } else {
        Ok(())
    }
}

/// Restore a stored plan for the `permit`'s signer, admitting it only if its
/// record still is a self-attested claim authored by the signer whose
/// recomputed CID is its plan id, is about the permit's subject and is not an
/// identity link.
pub fn restore_plan(
    permit: &SigningPermit,
    stored: &StoredPublishPlan,
) -> Result<PublishPlan, PlanError> {
    let owner_did = permit.signer();
    let claim = owners_stored_claim(owner_did, stored, PlanKind::Publish)?;
    refuse_other_subject(permit, &stored.key.subject)?;
    refuse_other_subject(permit, &claim.unsigned().subject)?;
    refuse_reserved_predicate(&claim.unsigned().predicate)?;
    // A publish creates a fresh claim: a record that references another
    // (a retraction above all) is never published through this confirm.
    if !claim.unsigned().references.is_empty() {
        return Err(PlanError::NotTheOwnersRecord);
    }
    refuse_uncovered_claim(permit, &claim)?;
    Ok(PublishPlan {
        owner_did: owner_did.to_string(),
        key: stored.key.clone(),
        claim,
    })
}

/// The stored plan's record, admitted only if the plan is of `kind` and its
/// record is a self-attested claim authored by `owner_did` whose recomputed
/// CID is the plan id.
fn owners_stored_claim(
    owner_did: &str,
    stored: &StoredPublishPlan,
    kind: PlanKind,
) -> Result<SelfAttestedClaim, PlanError> {
    let record: Value =
        serde_json::from_str(&stored.record_json).map_err(|_| PlanError::NotTheOwnersRecord)?;
    match decode_claim_record(&record, "") {
        Ok(ClaimRecord::SelfAttested(claim))
            if stored.kind == kind
                && claim.cid().0 == stored.plan_id
                && claim.unsigned().author_did.0 == owner_did =>
        {
            Ok(claim)
        }
        _ => Err(PlanError::NotTheOwnersRecord),
    }
}

/// The retraction a confirm will create (US-BRA-011, ADR-008: retracting
/// ADDS a record, it never deletes or updates one): the retracted claim's
/// own fields (none for a link, U-39), re-composed by its author, with
/// exactly one `retracts` reference to the retracted claim's CID.
/// Self-attested, keyed by its CID.
#[derive(Debug, Clone, PartialEq)]
pub struct RetractPlan {
    owner_did: String,
    retraction: SelfAttestedClaim,
}

impl RetractPlan {
    pub fn owner_did(&self) -> &str {
        &self.owner_did
    }

    /// The CID (record key) of the claim being retracted.
    pub fn retracted_cid(&self) -> &str {
        retracted_cid_of(self.retraction.unsigned()).unwrap_or_default()
    }

    pub fn claim(&self) -> &UnsignedClaim {
        self.retraction.unsigned()
    }

    /// The retraction's record key: its own canonical CID.
    pub fn rkey(&self) -> &str {
        &self.retraction.cid().0
    }

    /// The exact retraction record JSON to be written.
    pub fn record(&self) -> Value {
        claim_record_json(self.retraction.unsigned())
    }

    pub fn at_uri(&self) -> String {
        at_uri(&self.owner_did, self.rkey())
    }

    /// The suggestion the retracted claim was published from.
    pub fn key(&self) -> SuggestionKey {
        triple_of(self.claim())
    }

    /// The plan as kept between preview and confirm.
    pub fn stored(&self) -> StoredPublishPlan {
        StoredPublishPlan {
            plan_id: self.rkey().to_string(),
            kind: PlanKind::Retract,
            key: self.key(),
            record_json: self.record().to_string(),
        }
    }
}

/// The only reference a retraction carries: `retracts` → the claim's CID.
fn retracted_cid_of(claim: &UnsignedClaim) -> Option<&str> {
    match claim.references.as_slice() {
        [ClaimReference {
            ref_type: ReferenceType::Retracts,
            cid,
        }] => Some(cid.0.as_str()),
        _ => None,
    }
}

/// Build the retraction of the owner's own published claim `original`
/// (record key `original_cid`), composed at `composed_at`. Pure: nothing is
/// written. Someone else's claim is never retracted.
pub fn retract_plan(
    owner_did: &str,
    original_cid: &str,
    original: &UnsignedClaim,
    composed_at: &str,
) -> Result<RetractPlan, PlanError> {
    if original.author_did.0 != owner_did {
        return Err(PlanError::NotTheOwnersRecord);
    }
    let retraction = UnsignedClaim {
        composed_at: composed_at.to_string(),
        references: vec![ClaimReference {
            ref_type: ReferenceType::Retracts,
            cid: Cid(original_cid.to_string()),
        }],
        reason: None,
        ..retracted_fields(original)
    };
    Ok(RetractPlan {
        owner_did: owner_did.to_string(),
        retraction: SelfAttestedClaim::new(retraction)?,
    })
}

/// The fields a retraction of `original` repeats. A link's retraction is
/// reference-only (U-39, ADR-008): empty subject, predicate and object and
/// no evidence, so it never restates the link. Any other claim's
/// retraction repeats the original's fields.
fn retracted_fields(original: &UnsignedClaim) -> UnsignedClaim {
    if is_reserved_predicate(&original.predicate) {
        UnsignedClaim {
            subject: String::new(),
            predicate: String::new(),
            object: String::new(),
            evidence: Vec::new(),
            ..original.clone()
        }
    } else {
        original.clone()
    }
}

/// A record's own triple: the key a plan for it is stored under (F-03).
pub(crate) fn triple_of(claim: &UnsignedClaim) -> SuggestionKey {
    SuggestionKey {
        subject: claim.subject.clone(),
        predicate: claim.predicate.clone(),
        object: claim.object.clone(),
    }
}

/// Restore a stored retraction for `owner_did`: only a retract plan whose
/// record is still the owner's self-attested retraction under its own key.
pub fn restore_retract_plan(
    owner_did: &str,
    stored: &StoredPublishPlan,
) -> Result<RetractPlan, PlanError> {
    let retraction = owners_stored_claim(owner_did, stored, PlanKind::Retract)?;
    match retracted_cid_of(retraction.unsigned()) {
        Some(_) => Ok(RetractPlan {
            owner_did: owner_did.to_string(),
            retraction,
        }),
        None => Err(PlanError::NotTheOwnersRecord),
    }
}

/// The inclusive upper bound on a counter-claim reason, in Unicode scalar
/// values (ADR-015, ADR-008).
pub const MAX_COUNTER_REASON_CHARS: usize = 1000;

/// The exact counter-claim record a confirm will create in the owner's own
/// repo (ADR-008 §1). Additive: never overwrites the target claim.
#[derive(Debug, Clone, PartialEq)]
pub struct CounterPlan {
    owner_did: String,
    counter: SelfAttestedClaim,
}

impl CounterPlan {
    pub fn owner_did(&self) -> &str {
        &self.owner_did
    }

    /// The CID (record key) of the claim being countered.
    pub fn target_cid(&self) -> &str {
        countered_cid_of(self.counter.unsigned()).unwrap_or_default()
    }

    pub fn claim(&self) -> &UnsignedClaim {
        self.counter.unsigned()
    }

    /// The counter-claim's normalized reason.
    pub fn reason(&self) -> &str {
        self.counter
            .unsigned()
            .reason
            .as_deref()
            .unwrap_or_default()
    }

    /// The counter-claim's record key: its own canonical CID.
    pub fn rkey(&self) -> &str {
        &self.counter.cid().0
    }

    /// The exact counter-claim record JSON to be written.
    pub fn record(&self) -> Value {
        claim_record_json(self.counter.unsigned())
    }

    pub fn at_uri(&self) -> String {
        at_uri(&self.owner_did, self.rkey())
    }

    pub fn key(&self) -> SuggestionKey {
        triple_of(self.claim())
    }

    /// The plan as kept between preview and confirm.
    pub fn stored(&self) -> StoredPublishPlan {
        StoredPublishPlan {
            plan_id: self.rkey().to_string(),
            kind: PlanKind::Counter,
            key: self.key(),
            record_json: self.record().to_string(),
        }
    }
}

/// The only reference a counter-claim carries: `counters` → target claim CID.
fn countered_cid_of(claim: &UnsignedClaim) -> Option<&str> {
    match claim.references.as_slice() {
        [ClaimReference {
            ref_type: ReferenceType::Counters,
            cid,
        }] => Some(cid.0.as_str()),
        _ => None,
    }
}

/// Validate and NFC-normalize a counter-claim reason (1..=1000 Unicode scalar
/// values, not blank).
fn validated_reason(raw: &str) -> Result<String, PlanError> {
    let normalized = normalize_reason(raw);
    let trimmed = normalized.trim();
    if trimmed.is_empty() || trimmed.chars().count() > MAX_COUNTER_REASON_CHARS {
        return Err(PlanError::InvalidReason);
    }
    Ok(trimmed.to_string())
}

/// Build a counter-claim plan by `owner_did` against `target` (record key
/// `target_cid`) with `reason`, composed at `composed_at` (RFC 3339 UTC).
/// Pure: nothing is written. Forbids self-countering and blank/over-length
/// reasons (ADR-013, ADR-015, ADR-008 §1).
pub fn counter_plan(
    owner_did: &str,
    target_cid: &str,
    target: &UnsignedClaim,
    reason: &str,
    composed_at: &str,
) -> Result<CounterPlan, PlanError> {
    if target.author_did.0 == owner_did {
        return Err(PlanError::SelfCounter);
    }
    let normalized_reason = validated_reason(reason)?;
    let unsigned = UnsignedClaim {
        subject: target.subject.clone(),
        predicate: target.predicate.clone(),
        object: target.object.clone(),
        evidence: Vec::new(),
        confidence: Confidence::from_basis_points(10_000),
        author_did: Did(owner_did.to_string()),
        composed_at: composed_at.to_string(),
        references: vec![ClaimReference {
            ref_type: ReferenceType::Counters,
            cid: Cid(target_cid.to_string()),
        }],
        reason: Some(normalized_reason),
    };
    Ok(CounterPlan {
        owner_did: owner_did.to_string(),
        counter: SelfAttestedClaim::new(unsigned)?,
    })
}

/// Restore a stored counter-claim plan for `owner_did`: only a `Counter` plan
/// whose record is still the owner's self-attested counter-claim carrying a
/// valid reason and `Counters` reference under its own key.
pub fn restore_counter_plan(
    owner_did: &str,
    stored: &StoredPublishPlan,
) -> Result<CounterPlan, PlanError> {
    let counter = owners_stored_claim(owner_did, stored, PlanKind::Counter)?;
    let valid_ref = countered_cid_of(counter.unsigned()).is_some();
    let valid_reason = counter
        .unsigned()
        .reason
        .as_deref()
        .is_some_and(|r| validated_reason(r).is_ok());
    if valid_ref && valid_reason {
        Ok(CounterPlan {
            owner_did: owner_did.to_string(),
            counter,
        })
    } else {
        Err(PlanError::NotTheOwnersRecord)
    }
}

/// `at://<did>/org.openlore.claim/<rkey>`.
pub fn at_uri(owner_did: &str, rkey: &str) -> String {
    format!("at://{owner_did}/{CLAIM_COLLECTION}/{rkey}")
}

/// Does a record read back from the repo hash to `rkey`? (DWD-5: the
/// PDS-returned CID is never trusted; the record is recomputed.)
pub fn read_back_matches(record: &Value, rkey: &str) -> bool {
    matches!(
        decode_claim_record(record, ""),
        Ok(ClaimRecord::SelfAttested(claim)) if claim.cid().0 == rkey
    )
}

/// RFC 3339 UTC (`YYYY-MM-DDTHH:MM:SSZ`) of a Unix time (civil calendar).
pub fn rfc3339_utc(unix_secs: i64) -> String {
    let days = unix_secs.div_euclid(86_400);
    let of_day = unix_secs.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        of_day / 3600,
        (of_day % 3600) / 60,
        of_day % 60
    )
}

/// Days since 1970-01-01 → (year, month, day) (H. Hinnant's algorithm).
fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let day_of_era = z.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let mp = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

/// How long a preview stays confirmable (ADR-074: `expires_at` = +30 min).
pub const PLAN_TTL_SECS: i64 = 30 * 60;

/// When a plan previewed at `previewed_at` (Unix seconds) stops being
/// confirmable.
pub fn plan_expires_at(previewed_at: i64) -> i64 {
    previewed_at.saturating_add(PLAN_TTL_SECS)
}

/// Whether a taken plan may still be executed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlanFreshness {
    /// Confirmed in time: execute it.
    Fresh,
    /// Confirmed too late: refuse it, write nothing.
    Expired,
}

/// A plan is fresh strictly before its `expires_at`; from then on it is
/// expired and is never published.
pub fn plan_freshness(expires_at: i64, now: i64) -> PlanFreshness {
    if now < expires_at {
        PlanFreshness::Fresh
    } else {
        PlanFreshness::Expired
    }
}

/// A permit minted the production way, through `may_sign`, over facts
/// where `did`'s listed account owns `subject`'s repo and its bio holds `did`.
#[cfg(test)]
pub(crate) fn test_permit(did: &str, subject: &str) -> SigningPermit {
    use ports::claim_domain::authority::{may_sign, OauthProof, OwnerProofRead, RepoRead};
    use ports::{RepoFacts, RepoOwnerKind};
    let owner_account = 4_210_001;
    let facts = RepoFacts {
        repo_id: 1,
        full_name: subject.trim_start_matches("github:").to_string(),
        owner_id: owner_account,
        owner_login: "owner".to_string(),
        owner_kind: RepoOwnerKind::User,
        fork: false,
        archived: false,
    };
    may_sign(
        did,
        subject,
        &[owner_account],
        RepoRead::Found(&facts),
        OwnerProofRead::Proof {
            bio: Some(did),
            social_accounts: &[],
            resolutions: &[],
            oauth: OauthProof::Absent,
        },
    )
    .expect("a listed user owner whose bio holds the DID")
}

#[cfg(test)]
mod tests {
    //! Universe: owner DIDs × suggestion keys × evidence × basis points ×
    //! composition times. State-delta: building a plan touches nothing but
    //! its own value; restoring a stored plan yields the same plan.
    use super::*;
    use proptest::prelude::*;
    use serde_json::json;

    fn arb_draft() -> impl Strategy<Value = (String, ClaimDraft)> {
        (
            "[a-z2-7]{24}".prop_map(|s| format!("did:plc:{s}")),
            "[a-z]{1,8}/[a-z]{1,8}",
            "[a-z-]{3,20}",
            prop::collection::vec("https://github\\.com/[a-z]{1,8}/[a-z]{1,8}", 1..4),
            0u16..=10_000,
        )
            .prop_map(|(did, repo, slug, evidence, bp)| {
                (
                    did,
                    ClaimDraft {
                        key: SuggestionKey {
                            subject: format!("github:{repo}"),
                            predicate: "embodiesPhilosophy".into(),
                            object: format!("org.openlore.philosophy.{slug}"),
                        },
                        evidence,
                        confidence_bp: bp,
                    },
                )
            })
    }

    proptest! {
        #[test]
        fn a_stored_plan_restores_to_the_same_plan_and_reads_back_under_its_key(
            (did, draft) in arb_draft(), secs in 0i64..4_102_444_800
        ) {
            let plan = publish_plan(&test_permit(&did, &draft.key.subject), &draft, &rfc3339_utc(secs)).expect("plan");
            prop_assert_eq!(&restore_plan(&test_permit(&did, &plan.stored().key.subject), &plan.stored()), &Ok(plan.clone()));
            prop_assert!(read_back_matches(&plan.record(), plan.rkey()));
            prop_assert_eq!(&plan.record()["author"], &json!(did));
            prop_assert_eq!(&plan.record()["confidence"], &json!(draft.confidence_bp));
        }

        /// A permit minted for another repo builds, edits and restores no
        /// plan (ADR-089 §3): the plan's subject is the permit's.
        #[test]
        fn a_permit_for_another_subject_builds_no_plan(
            (did, draft) in arb_draft(), (_, other) in arb_draft()
        ) {
            prop_assume!(draft.key.subject != other.key.subject);
            let elsewhere = test_permit(&did, &other.key.subject);
            let edit = ClaimEdit { object: draft.key.object.clone(), confidence_bp: draft.confidence_bp };
            prop_assert_eq!(publish_plan(&elsewhere, &draft, "2026-10-04T15:02:11Z"), Err(PlanError::NotPermitted));
            prop_assert_eq!(publish_edited_plan(&elsewhere, &draft, &edit, "2026-10-04T15:02:11Z"), Err(PlanError::NotPermitted));
            let stored = publish_plan(&test_permit(&did, &draft.key.subject), &draft, "2026-10-04T15:02:11Z").expect("plan").stored();
            prop_assert_eq!(restore_plan(&elsewhere, &stored), Err(PlanError::NotPermitted));
        }

        /// U-OOS-D31: a permit for the plan's subject that does not cover
        /// its claim — a re-publish permit bound to another claim, or an
        /// exempt permit minted for a withdrawal — builds, edits and
        /// restores no plan.
        #[test]
        fn a_permit_that_does_not_cover_the_claim_builds_no_plan(
            (did, draft) in arb_draft()
        ) {
            use ports::claim_domain::authority::{exempt_permit, republish_permit, ClaimShape};
            use ports::claim_domain::ReferenceType;
            let subject = draft.key.subject.as_str();
            let stored = publish_plan(&test_permit(&did, subject), &draft, "2026-10-04T15:02:11Z").expect("plan").stored();
            let other_claim = republish_permit(&did, subject, "bafyanotherclaim", Some(Default::default()))
                .expect("a published claim re-publishes");
            let withdrawal = exempt_permit(&did, ClaimShape {
                subject,
                predicate: &draft.key.predicate,
                reference_types: &[ReferenceType::Retracts],
            })
            .expect("a withdrawal is exempt");
            let edit = ClaimEdit { object: draft.key.object.clone(), confidence_bp: draft.confidence_bp };
            for permit in [&other_claim, &withdrawal] {
                prop_assert_eq!(publish_plan(permit, &draft, "2026-10-04T15:02:11Z"), Err(PlanError::NotPermitted));
                prop_assert_eq!(publish_edited_plan(permit, &draft, &edit, "2026-10-04T15:02:11Z"), Err(PlanError::NotPermitted));
                prop_assert_eq!(restore_plan(permit, &stored), Err(PlanError::NotPermitted));
            }
        }

        /// A stored plan is never executed for someone else, nor after its
        /// record was altered.
        #[test]
        fn a_stored_plan_is_refused_for_another_owner_or_when_altered(
            (did, draft) in arb_draft(), (other, _) in arb_draft()
        ) {
            prop_assume!(did != other);
            let stored = publish_plan(&test_permit(&did, &draft.key.subject), &draft, "2026-10-04T15:02:11Z").expect("plan").stored();
            prop_assert_eq!(restore_plan(&test_permit(&other, &stored.key.subject), &stored), Err(PlanError::NotTheOwnersRecord));
            let altered = StoredPublishPlan {
                record_json: stored.record_json.replace("embodiesPhilosophy", "rejectsPhilosophy"),
                ..stored.clone()
            };
            prop_assert_eq!(restore_plan(&test_permit(&did, &altered.key.subject), &altered), Err(PlanError::NotTheOwnersRecord));
        }

        #[test]
        fn rfc3339_round_trips_through_the_civil_calendar(secs in 0i64..4_102_444_800) {
            let text = rfc3339_utc(secs);
            prop_assert_eq!(text.len(), 20);
            let (date, time) = text.trim_end_matches('Z').split_once('T').expect("T");
            let parts: Vec<i64> = date.split('-').chain(time.split(':')).map(|p| p.parse().expect("digits")).collect();
            let (y, m, d) = (parts[0], parts[1], parts[2]);
            // Days-from-civil (inverse), checked against the input.
            let y2 = if m <= 2 { y - 1 } else { y };
            let era = y2.div_euclid(400);
            let yoe = y2 - era * 400;
            let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
            let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
            let days = era * 146_097 + doe - 719_468;
            prop_assert_eq!(days * 86_400 + parts[3] * 3600 + parts[4] * 60 + parts[5], secs);
        }
    }

    proptest! {
        /// Universe: the record's lexicon keys. An edited plan differs from
        /// the unedited one in exactly `object` and `confidence` (set to the
        /// edit); every other key is unchanged, its key is its recomputed
        /// CID, and it still names the suggestion it publishes.
        #[test]
        fn an_edited_plan_record_is_exactly_the_edit(
            (did, draft) in arb_draft(),
            slug in "[a-z-]{3,20}",
            bp in 0u16..=10_000,
        ) {
            let edit = ClaimEdit { object: format!("org.openlore.philosophy.{slug}"), confidence_bp: bp };
            let composed_at = "2026-10-04T15:02:11Z";
            let before = publish_plan(&test_permit(&did, &draft.key.subject), &draft, composed_at).expect("plan").record();
            let plan = publish_edited_plan(&test_permit(&did, &draft.key.subject), &draft, &edit, composed_at).expect("edited plan");
            let after = plan.record();
            for (field, value) in after.as_object().expect("object") {
                match field.as_str() {
                    "object" => prop_assert_eq!(value, &json!(edit.object)),
                    "confidence" => prop_assert_eq!(value, &json!(edit.confidence_bp)),
                    _ => prop_assert_eq!(value, &before[field]),
                }
            }
            prop_assert_eq!(after.as_object().map(|o| o.len()), before.as_object().map(|o| o.len()));
            prop_assert!(read_back_matches(&after, plan.rkey()));
            prop_assert_eq!(plan.key(), &draft.key);
            prop_assert_eq!(&restore_plan(&test_permit(&did, &plan.stored().key.subject), &plan.stored()), &Ok(plan.clone()));
        }
    }

    proptest! {
        /// Universe: the retraction record's lexicon keys. A retraction is
        /// the original claim's record re-composed by its author, differing
        /// in exactly `composedAt` and `references` (one `retracts` → the
        /// original's CID); it is self-attested under its own CID, never the
        /// original's key, and restores to the same plan.
        #[test]
        fn a_retraction_is_the_originals_record_plus_one_retracts_reference(
            (did, draft) in arb_draft(), published_at in 0i64..2_000_000_000, later in 1i64..1_000_000,
        ) {
            let original = publish_plan(&test_permit(&did, &draft.key.subject), &draft, &rfc3339_utc(published_at)).expect("plan");
            let composed_at = rfc3339_utc(published_at + later);
            let plan = retract_plan(&did, original.rkey(), original.claim(), &composed_at).expect("retraction");
            let (before, after) = (original.record(), plan.record());
            for (field, value) in after.as_object().expect("object") {
                match field.as_str() {
                    "composedAt" => prop_assert_eq!(value, &json!(composed_at)),
                    "references" => prop_assert_eq!(value, &json!([{"type": "retracts", "cid": original.rkey()}])),
                    _ => prop_assert_eq!(value, &before[field]),
                }
            }
            prop_assert_eq!(plan.retracted_cid(), original.rkey());
            prop_assert_ne!(plan.rkey(), original.rkey());
            prop_assert!(read_back_matches(&after, plan.rkey()));
            prop_assert_eq!(&restore_retract_plan(&did, &plan.stored()), &Ok(plan.clone()));
            prop_assert_eq!(restore_retract_plan(&did, &original.stored()), Err(PlanError::NotTheOwnersRecord));
        }

        /// Universe: owners × GitHub accounts × predicate spellings, over a
        /// link record from the production encoder. U-39 (ADR-008 shape for
        /// links only): retracting a claim under the reserved predicate adds
        /// a record with empty subject, predicate and object, no evidence and
        /// only the `retracts` reference; under any other spelling the
        /// retraction is the original's record plus that reference, as for
        /// every other claim. Either way it reads back under its own CID and
        /// restores to the same plan.
        #[test]
        fn a_link_retraction_is_reference_only_and_any_other_keeps_its_fields(
            (did, _) in arb_draft(),
            login in "[a-z][a-z0-9]{0,11}",
            user_id in 1u64..=u64::from(u32::MAX),
            predicate in prop::sample::select(vec!["sameAs", "SAMEAS", "sameas", "embodiesPhilosophy"]),
        ) {
            let observation = ports::claim_domain::identity_link::GithubObservation {
                login: login.clone(),
                user_id,
                bio: Some(format!("my DID: {did}")),
            };
            let mut body = ports::claim_domain::identity_link::self_attested_link_record(
                &did, &observation, "2026-10-17T09:30:00Z",
            ).expect("the bio names the DID, so the link is proven");
            body["predicate"] = json!(predicate);
            let original = decode_claim_record(&body, "").expect("decodable");
            let (original_cid, original) = (original.cid().0.clone(), original.unsigned().clone());
            let composed_at = "2026-10-17T10:00:00Z";

            let plan = retract_plan(&did, &original_cid, &original, composed_at).expect("retraction");
            let after = plan.record();
            let reference_only = is_reserved_predicate(predicate);
            for (field, value) in after.as_object().expect("object") {
                match field.as_str() {
                    "composedAt" => prop_assert_eq!(value, &json!(composed_at)),
                    "references" => prop_assert_eq!(value, &json!([{"type": "retracts", "cid": original_cid}])),
                    "subject" | "predicate" | "object" if reference_only => prop_assert_eq!(value, &json!("")),
                    "evidence" if reference_only => prop_assert_eq!(value, &json!([])),
                    _ => prop_assert_eq!(value, &body[field]),
                }
            }
            prop_assert_eq!(plan.retracted_cid(), original_cid.as_str());
            prop_assert!(read_back_matches(&after, plan.rkey()));
            prop_assert_eq!(&restore_retract_plan(&did, &plan.stored()), &Ok(plan.clone()));
        }

        /// Universe: owners × claims. Only the claim's author can retract it.
        #[test]
        fn nobody_retracts_someone_elses_claim((did, draft) in arb_draft(), (other, _) in arb_draft()) {
            prop_assume!(did != other);
            let original = publish_plan(&test_permit(&did, &draft.key.subject), &draft, "2026-10-04T15:02:11Z").expect("plan");
            prop_assert_eq!(
                retract_plan(&other, original.rkey(), original.claim(), "2026-10-04T16:00:00Z"),
                Err(PlanError::NotTheOwnersRecord)
            );
            let stored = retract_plan(&did, original.rkey(), original.claim(), "2026-10-04T16:00:00Z")
                .expect("retraction")
                .stored();
            prop_assert_eq!(restore_retract_plan(&other, &stored), Err(PlanError::NotTheOwnersRecord));
        }

        /// Universe: (the plan a preview kept, the kind its row is labelled
        /// with, the confirm that restores it). A stored plan is admitted
        /// by exactly the confirm of its own kind and only under its true
        /// label: a share draft is never published or retracted, a publish
        /// plan never posted or taken as a retraction, and so on.
        #[test]
        fn a_stored_plan_is_restored_only_by_the_confirm_of_its_own_kind(
            (did, draft) in arb_draft(),
            label in proptest::sample::select(PlanKind::ALL.to_vec()),
            confirm in proptest::sample::select(PlanKind::ALL.to_vec()),
        ) {
            let publish = publish_plan(&test_permit(&did, &draft.key.subject), &draft, "2026-10-04T15:02:11Z").expect("plan");
            let retract = retract_plan(&did, publish.rkey(), publish.claim(), "2026-10-04T16:00:00Z")
                .expect("retraction");
            let share = crate::share::share_post_plan(
                "https://review.example/@priya.example",
                &[crate::views::PublishedClaim {
                    subject: draft.key.subject.clone(),
                    object: draft.key.object.clone(),
                    confidence_bp: draft.confidence_bp,
                    rkey: publish.rkey().to_string(),
                }],
            )
            .expect("share plan");
            let mut other_target = publish.claim().clone();
            other_target.author_did = Did("did:plc:otherauthor99999999999999".to_string());
            let counter = counter_plan(
                &did,
                publish.rkey(),
                &other_target,
                "Disputed in property test",
                "2026-10-04T17:00:00Z",
            )
            .expect("counter plan");
            for (kind, stored) in [
                (PlanKind::Publish, publish.stored()),
                (PlanKind::Retract, retract.stored()),
                (PlanKind::Share, share.stored(&did, "random-plan-id")),
                (PlanKind::Counter, counter.stored()),
            ] {
                let relabelled = StoredPublishPlan { kind: label, ..stored };
                let admitted = match confirm {
                    PlanKind::Publish => restore_plan(&test_permit(&did, &relabelled.key.subject), &relabelled).is_ok(),
                    PlanKind::Retract => restore_retract_plan(&did, &relabelled).is_ok(),
                    PlanKind::Share => crate::share::restore_share_plan(&did, &relabelled).is_ok(),
                    PlanKind::Counter => restore_counter_plan(&did, &relabelled).is_ok(),
                };
                prop_assert_eq!(admitted, kind == label && label == confirm, "{:?} labelled {:?} confirmed as {:?}", kind, label, confirm);
            }
        }
    }

    proptest! {
        /// Universe: owner DIDs × GitHub accounts × kind labels × look-alike
        /// predicates. The record the production link encoder composes is
        /// never built or restored as a claim publish, whatever its label;
        /// a predicate that merely resembles the reserved one (another case,
        /// surrounding whitespace) still builds and restores as a claim.
        #[test]
        fn a_reserved_predicate_record_is_never_built_or_restored_as_a_claim_publish(
            (did, ordinary) in arb_draft(),
            login in "[a-z][a-z0-9-]{0,15}",
            user_id in 1u64..=u64::from(u32::MAX),
            label in proptest::sample::select(PlanKind::ALL.to_vec()),
            look_alike in 0usize..4,
        ) {
            use ports::claim_domain::identity_link::{link_predicate, proven_by_bio, GithubObservation, LinkDraft};
            let observation = GithubObservation { login, user_id, bio: Some(did.clone()) };
            let Ok(Some(proven)) = proven_by_bio(&Did(did.clone()), &observation) else {
                panic!("the bio names the DID");
            };
            let composed_at = "2026-10-17T09:30:00Z";
            let link = LinkDraft::new(&proven, composed_at).into_unsigned();
            let key = SuggestionKey {
                subject: link.subject.clone(),
                predicate: link.predicate.clone(),
                object: link.object.clone(),
            };
            let draft = ClaimDraft { key: key.clone(), evidence: link.evidence.clone(), confidence_bp: 10_000 };
            let edit = ClaimEdit { object: link.object.clone(), confidence_bp: 10_000 };
            prop_assert_eq!(publish_plan(&test_permit(&did, &draft.key.subject), &draft, composed_at), Err(PlanError::ReservedPredicate));
            prop_assert_eq!(publish_edited_plan(&test_permit(&did, &draft.key.subject), &draft, &edit, composed_at), Err(PlanError::ReservedPredicate));

            let record = claim_record_json(&link);
            let stored = StoredPublishPlan {
                plan_id: SelfAttestedClaim::new(link.clone()).expect("canonical").cid().0.clone(),
                kind: label,
                key,
                record_json: record.to_string(),
            };
            prop_assert!(restore_plan(&test_permit(&did, &stored.key.subject), &stored).is_err(), "labelled {:?}", label);
            prop_assert!(restore_plan(&test_permit(&did, &stored.key.subject), &StoredPublishPlan { kind: PlanKind::Publish, ..stored }).is_err(), "refused");

            let reserved = link_predicate();
            let predicate = [
                reserved.to_lowercase(),
                reserved.to_uppercase(),
                format!("{reserved} "),
                format!(" {reserved}"),
            ][look_alike].clone();
            let resembling = ClaimDraft {
                key: SuggestionKey { predicate, ..ordinary.key.clone() },
                ..ordinary
            };
            let plan = publish_plan(&test_permit(&did, &resembling.key.subject), &resembling, composed_at).expect("a look-alike is an ordinary claim");
            prop_assert_eq!(&restore_plan(&test_permit(&did, &plan.stored().key.subject), &plan.stored()), &Ok(plan.clone()));
        }
    }

    proptest! {
        /// Universe: (preview time, confirm time). Fresh exactly within the
        /// TTL after the preview; expired from the deadline on, forever.
        #[test]
        fn a_plan_is_confirmable_only_within_thirty_minutes_of_its_preview(
            previewed_at in 0i64..4_000_000_000,
            elapsed in -10i64..10_000,
        ) {
            let expires_at = plan_expires_at(previewed_at);
            let freshness = plan_freshness(expires_at, previewed_at + elapsed);
            let expected = if elapsed < PLAN_TTL_SECS { PlanFreshness::Fresh } else { PlanFreshness::Expired };
            prop_assert_eq!(freshness, expected);
            prop_assert_eq!(plan_freshness(expires_at, expires_at), PlanFreshness::Expired);
        }
    }
}
