//! Pure take-once pending plan store and authority gate for `openlore-mcp`
//! (ADR-010). Enforces every safety invariant from
//! `docs/architecture/models/parity_and_mcp_authority.qnt`.

use std::collections::BTreeMap;

use claim_domain::{
    claim_record_json, normalize_reason, Cid, ClaimReference, Confidence, Did, ReferenceType,
    SelfAttestedClaim, UnsignedClaim,
};
use serde_json::Value;
use sha2::{Digest, Sha256};

/// Default plan TTL (10 minutes, matching ADR-010).
pub const PLAN_TTL_SECS: i64 = 600;
pub const MAX_REASON_CHARS: usize = 1000;

/// Session authority for an MCP connection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AuthContext {
    Unauthenticated,
    GithubOnly { owner_did: String },
    Atproto { owner_did: String },
}

impl AuthContext {
    pub fn owner_did(&self) -> Option<&str> {
        match self {
            Self::Unauthenticated => None,
            Self::GithubOnly { owner_did } | Self::Atproto { owner_did } => Some(owner_did),
        }
    }

    pub fn is_atproto(&self) -> bool {
        matches!(self, Self::Atproto { .. })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum McpPlanKind {
    Publish,
    Counter,
    Retract,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PendingMcpPlan {
    pub plan_id: String,
    pub digest: String,
    pub owner_did: String,
    pub kind: McpPlanKind,
    pub rkey: String,
    pub subject: String,
    pub record_json: Value,
    pub expires_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanRefusal {
    pub code: &'static str,
    pub what_failed: String,
    pub why: String,
    pub how_to_fix: String,
}

/// Compute hex SHA-256 digest of a canonical record JSON string.
pub fn digest_of(record_json: &Value) -> String {
    let bytes = record_json.to_string();
    let hash = Sha256::digest(bytes.as_bytes());
    hash.iter().map(|b| format!("{b:02x}")).collect()
}

/// Inputs for composing a counter-claim plan via MCP.
pub struct CounterPlanRequest<'a> {
    pub owner_did: &'a str,
    pub target_cid: &'a str,
    pub target_author_did: &'a str,
    pub target_subject: &'a str,
    pub target_predicate: &'a str,
    pub target_object: &'a str,
    pub raw_reason: &'a str,
    pub composed_at: &'a str,
    pub now_secs: i64,
}

/// Build a pure counter-claim `PendingMcpPlan` (no PDS write).
pub fn build_counter_plan(req: &CounterPlanRequest<'_>) -> Result<PendingMcpPlan, PlanRefusal> {
    let CounterPlanRequest {
        owner_did,
        target_cid,
        target_author_did,
        target_subject,
        target_predicate,
        target_object,
        raw_reason,
        composed_at,
        now_secs,
    } = *req;
    if target_author_did == owner_did {
        return Err(PlanRefusal {
            code: "self_counter_forbidden",
            what_failed: "Cannot counter your own claim".to_string(),
            why: "Counter-claims are only for disputing another author's claim (ADR-013)."
                .to_string(),
            how_to_fix: "Use preview_retract_claim to retract your own claim instead.".to_string(),
        });
    }
    let normalized = normalize_reason(raw_reason);
    let trimmed = normalized.trim();
    if trimmed.is_empty() || trimmed.chars().count() > MAX_REASON_CHARS {
        return Err(PlanRefusal {
            code: "invalid_reason",
            what_failed: "Counter-claim reason is invalid".to_string(),
            why: "A counter-claim requires a non-empty reason of 1 to 1000 characters (ADR-015)."
                .to_string(),
            how_to_fix: "Provide a concise reason explaining why you disagree.".to_string(),
        });
    }
    let unsigned = UnsignedClaim {
        subject: target_subject.to_string(),
        predicate: target_predicate.to_string(),
        object: target_object.to_string(),
        evidence: Vec::new(),
        confidence: Confidence::from_basis_points(10_000),
        author_did: Did(owner_did.to_string()),
        composed_at: composed_at.to_string(),
        references: vec![ClaimReference {
            ref_type: ReferenceType::Counters,
            cid: Cid(target_cid.to_string()),
        }],
        reason: Some(trimmed.to_string()),
    };
    let claim = SelfAttestedClaim::new(unsigned).map_err(|e| PlanRefusal {
        code: "invalid_claim",
        what_failed: "Could not canonicalize counter-claim".to_string(),
        why: e.to_string(),
        how_to_fix: "Verify target_cid, subject, predicate, and object are valid.".to_string(),
    })?;
    let rkey = claim.cid().0.clone();
    let record_json = claim_record_json(claim.unsigned());
    let digest = digest_of(&record_json);
    Ok(PendingMcpPlan {
        plan_id: rkey.clone(),
        digest,
        owner_did: owner_did.to_string(),
        kind: McpPlanKind::Counter,
        rkey,
        subject: target_subject.to_string(),
        record_json,
        expires_at: now_secs + PLAN_TTL_SECS,
    })
}

/// Build a pure manual claim `PendingMcpPlan` (caller must enforce `SigningPermit`
/// for `github:` subjects before calling).
pub fn build_publish_plan(
    owner_did: &str,
    subject: &str,
    object: &str,
    confidence_bp: i64,
    evidence: Vec<String>,
    composed_at: &str,
    now_secs: i64,
) -> Result<PendingMcpPlan, PlanRefusal> {
    if !(0..=10_000).contains(&confidence_bp) {
        return Err(PlanRefusal {
            code: "invalid_confidence",
            what_failed: "Confidence out of range".to_string(),
            why: "Confidence must be between 0.00 and 1.00 (0..=10000 basis points).".to_string(),
            how_to_fix: "Pass a confidence between 0.0 and 1.0.".to_string(),
        });
    }
    let unsigned = UnsignedClaim {
        subject: subject.to_string(),
        predicate: "embodiesPhilosophy".to_string(),
        object: object.to_string(),
        evidence,
        confidence: Confidence::from_basis_points(confidence_bp),
        author_did: Did(owner_did.to_string()),
        composed_at: composed_at.to_string(),
        references: Vec::new(),
        reason: None,
    };
    let claim = SelfAttestedClaim::new(unsigned).map_err(|e| PlanRefusal {
        code: "invalid_claim",
        what_failed: "Could not canonicalize claim".to_string(),
        why: e.to_string(),
        how_to_fix: "Check subject URI and philosophy object ID.".to_string(),
    })?;
    let rkey = claim.cid().0.clone();
    let record_json = claim_record_json(claim.unsigned());
    let digest = digest_of(&record_json);
    Ok(PendingMcpPlan {
        plan_id: rkey.clone(),
        digest,
        owner_did: owner_did.to_string(),
        kind: McpPlanKind::Publish,
        rkey,
        subject: subject.to_string(),
        record_json,
        expires_at: now_secs + PLAN_TTL_SECS,
    })
}

/// Build a pure additive `Retracts` plan for an owner's own claim.
pub fn build_retract_plan(
    owner_did: &str,
    claim_cid: &str,
    subject: &str,
    object: &str,
    composed_at: &str,
    now_secs: i64,
) -> Result<PendingMcpPlan, PlanRefusal> {
    let unsigned = UnsignedClaim {
        subject: subject.to_string(),
        predicate: "embodiesPhilosophy".to_string(),
        object: object.to_string(),
        evidence: Vec::new(),
        confidence: Confidence::from_basis_points(10_000),
        author_did: Did(owner_did.to_string()),
        composed_at: composed_at.to_string(),
        references: vec![ClaimReference {
            ref_type: ReferenceType::Retracts,
            cid: Cid(claim_cid.to_string()),
        }],
        reason: None,
    };
    let claim = SelfAttestedClaim::new(unsigned).map_err(|e| PlanRefusal {
        code: "invalid_retraction",
        what_failed: "Could not canonicalize retraction".to_string(),
        why: e.to_string(),
        how_to_fix: "Verify claim_cid, subject, and object.".to_string(),
    })?;
    let rkey = claim.cid().0.clone();
    let record_json = claim_record_json(claim.unsigned());
    let digest = digest_of(&record_json);
    Ok(PendingMcpPlan {
        plan_id: rkey.clone(),
        digest,
        owner_did: owner_did.to_string(),
        kind: McpPlanKind::Retract,
        rkey,
        subject: subject.to_string(),
        record_json,
        expires_at: now_secs + PLAN_TTL_SECS,
    })
}

/// Owner-scoped take-once plan store enforcing `noWriteWithoutAtprotoAuthority`
/// and `noWriteWithoutTakeOncePlan`.
#[derive(Default)]
pub struct PendingPlanStore {
    plans: BTreeMap<String, PendingMcpPlan>,
}

impl PendingPlanStore {
    pub fn put(&mut self, plan: PendingMcpPlan) {
        self.plans.insert(plan.plan_id.clone(), plan);
    }

    /// Take a plan ONCE, verifying Atproto authority, owner match, expiry, and
    /// expected digest. Never leaks or consumes another owner's plan.
    pub fn take_for_confirm(
        &mut self,
        auth: &AuthContext,
        plan_id: &str,
        expected_digest: &str,
        now_secs: i64,
    ) -> Result<PendingMcpPlan, PlanRefusal> {
        let owner_did = match auth {
            AuthContext::Atproto { owner_did } => owner_did.as_str(),
            AuthContext::GithubOnly { .. } => {
                return Err(PlanRefusal {
                    code: "step_up_required",
                    what_failed: "ATProto session authority required".to_string(),
                    why: "A GitHub-only session cannot write records to an ATProto PDS (ADR-003, ADR-010)."
                        .to_string(),
                    how_to_fix: "Re-authenticate with your ATProto/Bluesky account before calling confirm_plan."
                        .to_string(),
                });
            }
            AuthContext::Unauthenticated => {
                return Err(PlanRefusal {
                    code: "unauthenticated",
                    what_failed: "Authentication required".to_string(),
                    why: "Publishing, countering, or retracting requires an authenticated ATProto DID."
                        .to_string(),
                    how_to_fix: "Configure an authenticated ATProto session before calling confirm_plan."
                        .to_string(),
                });
            }
        };
        let Some(existing) = self.plans.get(plan_id) else {
            return Err(PlanRefusal {
                code: "plan_not_found",
                what_failed: "Plan not found or already consumed".to_string(),
                why: "Every MCP write requires a fresh preview plan_id consumed at most once (ADR-010)."
                    .to_string(),
                how_to_fix: "Call preview_claim, preview_counter_claim, or preview_retract_claim first."
                    .to_string(),
            });
        };
        if existing.owner_did != owner_did {
            return Err(PlanRefusal {
                code: "plan_not_found",
                what_failed: "Plan not found for this authenticated DID".to_string(),
                why: "Plans are strictly scoped to the DID that previewed them.".to_string(),
                how_to_fix: "Preview a new plan under your own authenticated session.".to_string(),
            });
        }
        if now_secs > existing.expires_at {
            self.plans.remove(plan_id);
            return Err(PlanRefusal {
                code: "plan_expired",
                what_failed: "Preview plan expired".to_string(),
                why: "Preview plans expire after 10 minutes.".to_string(),
                how_to_fix: "Run the preview tool again to generate a fresh plan_id and digest."
                    .to_string(),
            });
        }
        if existing.digest != expected_digest {
            return Err(PlanRefusal {
                code: "digest_mismatch",
                what_failed: "Plan digest mismatch".to_string(),
                why: "expected_digest must match the exact previewed record digest.".to_string(),
                how_to_fix: "Pass the exact digest returned by the preview tool.".to_string(),
            });
        }
        Ok(self.plans.remove(plan_id).expect("checked present"))
    }
}
