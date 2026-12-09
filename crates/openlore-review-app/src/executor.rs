//! Executing a publish plan (US-BRA-004), a retraction (US-BRA-011) or a
//! confirmed share post (US-BRA-008): the bounded change — ONE create,
//! claim collection, the owner's own repo — then the read-back that proves
//! it landed as planned. The PDS-returned CID is never trusted: the record
//! read back is recomputed with claim-domain's canonicalizer (DWD-5).

use review_domain::failed_write::{may_have_stored, FailedWrite};
use review_domain::link_plan::LinkPlan;
use review_domain::plans::{read_back_matches, CounterPlan, PublishPlan, RetractPlan};
use review_domain::session::PdsWriteWitness;
use review_domain::share::SharePost;
use review_ports::{CreatedRecord, RepoWriteError, UserRepoReadPort, UserRepoWritePort};

/// Why a publish did not complete.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum PublishFailure {
    /// The PDS did not take the record (nothing was written).
    NotWritten(RepoWriteError),
    /// The record was created but what reads back is not the plan's record.
    ReadBackMismatch,
}

impl PublishFailure {
    /// A failure only a fresh sign-in can cure (a retry would not help).
    pub(crate) fn needs_sign_in(&self) -> bool {
        matches!(
            self,
            Self::NotWritten(RepoWriteError::SessionExpired | RepoWriteError::NoSession)
        )
    }

    /// What the app knows the repo holds after this failure (U-45): a
    /// read-back mismatch is explained by its reason.
    pub(crate) fn failed_write(&self) -> FailedWrite {
        match self {
            Self::NotWritten(error) => FailedWrite::of(error),
            Self::ReadBackMismatch => FailedWrite::Definite,
        }
    }

    /// What the owner is told (AC-004.6). Only a definite failure says
    /// nothing was published (U-45).
    pub(crate) fn message(&self) -> &'static str {
        match self {
            Self::NotWritten(error) if may_have_stored(error) => unconfirmed_reason(error),
            Self::NotWritten(
                RepoWriteError::Unreachable { .. } | RepoWriteError::AnswerLost { .. },
            ) => "We couldn't reach your PDS. Nothing was published.",
            Self::NotWritten(RepoWriteError::SessionExpired | RepoWriteError::NoSession) => {
                "Your Bluesky session has expired. Sign in again; nothing was published."
            }
            Self::NotWritten(RepoWriteError::Refused { .. }) => {
                "Your PDS refused the record. Nothing was published."
            }
            Self::ReadBackMismatch => {
                "Your PDS did not return the record exactly as previewed, so it is not counted \
                 as published."
            }
        }
    }

    /// What the owner is told when a retraction did not land (AC-011.4).
    pub(crate) fn retract_message(&self) -> &'static str {
        match self {
            Self::NotWritten(error) if may_have_stored(error) => unconfirmed_reason(error),
            Self::NotWritten(
                RepoWriteError::Unreachable { .. } | RepoWriteError::AnswerLost { .. },
            ) => "We couldn't reach your PDS. Nothing was retracted.",
            Self::NotWritten(RepoWriteError::SessionExpired | RepoWriteError::NoSession) => {
                "Your Bluesky session has expired. Sign in again; nothing was retracted."
            }
            Self::NotWritten(RepoWriteError::Refused { .. }) => {
                "Your PDS refused the retraction. Nothing was retracted."
            }
            Self::ReadBackMismatch => {
                "Your PDS did not return the retraction exactly as previewed, so it is not \
                 counted as retracted."
            }
        }
    }
}

/// Why a write the PDS may have stored is unconfirmed (U-45): never
/// "nothing was published".
fn unconfirmed_reason(error: &RepoWriteError) -> &'static str {
    match error {
        RepoWriteError::AnswerLost { .. } => "Your PDS did not answer.",
        _ => "Your PDS answered with a server error.",
    }
}

/// Create the plan's record in the repo the witness names and read it back.
/// Returns the record's `at://` address.
///
/// The repo written to is the witness's own DID — the only DID a session
/// with ATProto authority may write to (L1) — and the plan came out of that
/// same DID's store, so there is no second DID this can reach.
pub(crate) async fn execute_publish(
    write: &dyn UserRepoWritePort,
    read: &dyn UserRepoReadPort,
    witness: &PdsWriteWitness,
    plan: &PublishPlan,
) -> Result<String, PublishFailure> {
    create_and_read_back(
        write,
        read,
        witness.owner_did(),
        plan.rkey(),
        &plan.record(),
    )
    .await
}

/// Create the retraction in the owner's own repo (a create, never a delete
/// or update — I-BRA-8) and read it back. Returns its `at://` address.
pub(crate) async fn execute_retract(
    write: &dyn UserRepoWritePort,
    read: &dyn UserRepoReadPort,
    witness: &PdsWriteWitness,
    plan: &RetractPlan,
) -> Result<String, PublishFailure> {
    create_and_read_back(
        write,
        read,
        witness.owner_did(),
        plan.rkey(),
        &plan.record(),
    )
    .await
}

/// Create the owner's confirmed counter-claim in their own repo (create-only,
/// keyed by its CID; ADR-008 §1) and read it back. Returns its `at://` address.
pub(crate) async fn execute_counter(
    write: &dyn UserRepoWritePort,
    read: &dyn UserRepoReadPort,
    witness: &PdsWriteWitness,
    plan: &CounterPlan,
) -> Result<String, PublishFailure> {
    create_and_read_back(
        write,
        read,
        witness.owner_did(),
        plan.rkey(),
        &plan.record(),
    )
    .await
}

/// Create the owner's confirmed identity link in their own repo (create
/// only, keyed by its CID) and read it back. Returns its `at://` address.
pub(crate) async fn execute_link(
    write: &dyn UserRepoWritePort,
    read: &dyn UserRepoReadPort,
    witness: &PdsWriteWitness,
    plan: &LinkPlan,
) -> Result<String, PublishFailure> {
    create_and_read_back(
        write,
        read,
        witness.owner_did(),
        plan.rkey(),
        &plan.record(),
    )
    .await
}

/// One self-attested claim record created under `rkey`, then read back and
/// recomputed: it counts only if it hashes to its key.
async fn create_and_read_back(
    write: &dyn UserRepoWritePort,
    read: &dyn UserRepoReadPort,
    owner_did: &str,
    rkey: &str,
    record: &serde_json::Value,
) -> Result<String, PublishFailure> {
    let created = write
        .create_claim_record(owner_did, rkey, record)
        .await
        .map_err(PublishFailure::NotWritten)?;
    let read_back = read
        .read_claim_record(owner_did, rkey)
        .await
        .map_err(|_| PublishFailure::ReadBackMismatch)?;
    if read_back_matches(&read_back, rkey) {
        Ok(created.uri)
    } else {
        Err(PublishFailure::ReadBackMismatch)
    }
}

/// Create the owner's confirmed share post (US-BRA-008) in their own repo,
/// exactly as composed, created at `created_at`. Returns its `at://` address.
pub(crate) async fn execute_share(
    write: &dyn UserRepoWritePort,
    witness: &PdsWriteWitness,
    post: &SharePost,
    created_at: &str,
) -> Result<CreatedRecord, PublishFailure> {
    write
        .create_post_record(witness.owner_did(), &post.record(created_at))
        .await
        .map_err(PublishFailure::NotWritten)
}
