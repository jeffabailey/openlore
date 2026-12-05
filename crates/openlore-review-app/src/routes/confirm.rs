//! The confirm half of every Plan-value flow (publish, retract, share;
//! ADR-074): a signed-in, anti-forgery-checked POST names a previewed plan,
//! which is taken from the owner's own store exactly once, of exactly the
//! confirmed kind. What the plan becomes is each route's business.

use review_domain::plans::{plan_freshness, PlanFreshness};
use review_ports::{PlanKind, StoredPublishPlan, TakenPublishPlan};

use crate::http::{App, PageRequest, Reply};
use crate::limiter::unix_now_secs;
use review_domain::session::{pds_write_witness, PdsWriteWitness};

use crate::routes::review::not_found;
use crate::routes::signin::{csrf_token_of, field, signed_in_post, step_up};

/// A plan of the signed-in owner, taken once for this confirm, with the
/// evidence that this session may write to that owner's repo. The witness
/// IS where the owner DID comes from, so a confirm cannot hold a plan of
/// one DID and the authority of another.
pub(crate) struct ConfirmedPlan {
    pub(crate) witness: PdsWriteWitness,
    /// The plan id the form named (the key a Retry puts it back under).
    pub(crate) plan_id: String,
    pub(crate) stored: StoredPublishPlan,
    /// The preview's deadline; a put-back keeps it unchanged.
    pub(crate) expires_at: i64,
    /// The anti-forgery token a Retry form re-submits.
    pub(crate) csrf_token: String,
}

impl ConfirmedPlan {
    /// Whose plan it is: the DID the witness speaks for.
    pub(crate) fn owner_did(&self) -> &str {
        self.witness.owner_did()
    }

    /// Did the confirm arrive after the preview's deadline?
    pub(crate) fn expired(&self) -> bool {
        plan_freshness(self.expires_at, unix_now_secs()) == PlanFreshness::Expired
    }
}

/// Take the `kind` plan the confirm form names, or the reply that refuses
/// the confirm: no session, a forged token, or no such plan of the owner's
/// (already taken, expired and swept, someone else's, another kind).
pub(crate) fn take_confirmed_plan(
    app: &App,
    request: &PageRequest,
    kind: PlanKind,
) -> Result<ConfirmedPlan, Reply> {
    let (_, session) = signed_in_post(app, request)?;
    // Only a session she opened at her own provider writes to her repo
    // (L1). The route table already answered a GitHub session with the
    // step-up page, so this is the same answer by the same owner, and no
    // plan is taken on the way to it.
    let witness = pds_write_witness(&session).map_err(|_| step_up(&session))?;
    let plan_id = field(&request.form, "plan").ok_or_else(not_found)?;
    take_owned_plan(app, witness, plan_id, kind, csrf_token_of(request)).ok_or_else(not_found)
}

/// Take the owner's `kind` plan `plan_id` exactly once, if it is there.
pub(crate) fn take_owned_plan(
    app: &App,
    witness: PdsWriteWitness,
    plan_id: String,
    kind: PlanKind,
    csrf_token: String,
) -> Option<ConfirmedPlan> {
    let TakenPublishPlan { plan, expires_at } = app
        .plans
        .take_publish_plan(witness.owner_did(), &plan_id, kind)
        .ok()
        .flatten()?;
    Some(ConfirmedPlan {
        witness,
        plan_id,
        stored: plan,
        expires_at,
        csrf_token,
    })
}
