//! `proof_sources` — the ONE owner, in this crate, of "read the owner's
//! second public proof source and resolve the plan it names, in THIS
//! request" (ADR-ADR-002).
//!
//! Three composition points need it — the publish gate's per-request memo
//! (`routes::review`), the GitHub link route (`routes::github_link`) and the
//! scan's re-verification gate (`scan`) — and they must spend the same
//! requests in the same order, so the order lives here and nowhere else:
//!
//! 1. the bio decides first, free, from the body the caller already read, so
//!    a bio that proves the link reads NOTHING more (L5);
//! 2. otherwise exactly one `GET /users/{login}/social_accounts`;
//! 3. then exactly the handles the pure plan names — at most
//!    `BLUESKY_LINK_LIMIT`, deduped, none at all when a DID-form link
//!    already proves it (L6) — through the app's wired lookup.
//!
//! Nothing here decides: every answer, outage included, is carried to the
//! pure core as data, and the "a planned handle nobody answered is an
//! outage" rule is the core's own `resolution_of`, not a copy of it.

use ports::claim_domain::identity_link::{
    bio_proves, handles_to_resolve, resolution_of, GithubObservation, HandleResolution,
    SocialAccount, SocialRead,
};
use ports::{
    GithubAccountProfile, GithubError, GithubPort, IdentityLookupError, IdentityLookupPort,
};

use crate::http::App;

/// One strict account profile as the proof observation reads it: the login
/// GitHub served, its stable number and its public bio. The one place that
/// turns a read profile into the pure core's observation.
pub(crate) fn observation_of(profile: &GithubAccountProfile) -> GithubObservation {
    GithubObservation {
        login: profile.login.clone(),
        user_id: profile.id,
        bio: profile.bio.clone(),
    }
}

/// The owner's second source as one request read it.
/// The signing gate's two answers: the entries read and the resolution pairs.
pub(crate) type GateInput = (Vec<SocialAccount>, Vec<(String, HandleResolution)>);

pub(crate) struct ProofSources {
    social: SocialRead<GithubError>,
    resolutions: Vec<(String, HandleResolution)>,
}

impl ProofSources {
    /// The second source and a resolver over the answers THIS request
    /// collected, ready for the pure decider. The resolver answers from the
    /// core's own rule, so an unanswered planned handle is an outage here
    /// exactly as it is at the publish gate.
    pub(crate) fn into_decider(
        self,
    ) -> (
        SocialRead<GithubError>,
        impl FnMut(&str) -> HandleResolution,
    ) {
        let resolutions = self.resolutions;
        (self.social, move |handle: &str| {
            resolution_of(&resolutions, handle)
        })
    }

    /// The same two answers as the values the signing gate takes
    /// (`OwnerProofRead::Proof`): the entries read and the resolution pairs.
    /// `None` when a source could not be read at all — the gate is then
    /// `Unfinished` and nothing is decided either way (fail closed).
    pub(crate) fn into_gate_input(self) -> Option<GateInput> {
        match self.social {
            SocialRead::NotNeeded => Some((Vec::new(), Vec::new())),
            SocialRead::Accounts(accounts) => Some((accounts, self.resolutions)),
            SocialRead::Unreadable(_) => None,
        }
    }

    /// The entries this request read, BORROWED, so one read serves several
    /// decisions of the same request (the per-request memo of ADR-089 §4):
    /// an empty slice when the bio already proved it and the second source
    /// was never asked for, and `None` when a source could not be read at
    /// all — a caller then proves nothing and disproves nothing.
    pub(crate) fn accounts(&self) -> Option<&[SocialAccount]> {
        match &self.social {
            SocialRead::NotNeeded => Some(&[]),
            SocialRead::Accounts(accounts) => Some(accounts),
            SocialRead::Unreadable(_) => None,
        }
    }

    /// A resolver over the answers this request collected, borrowed beside
    /// [`Self::accounts`]. It answers from the core's own rule, so an
    /// unanswered planned handle is an outage here as everywhere.
    pub(crate) fn resolver(&self) -> impl FnMut(&str) -> HandleResolution + '_ {
        move |handle: &str| resolution_of(&self.resolutions, handle)
    }
}

/// Read the owner's second source for `observation` in this request, in the
/// order above.
pub(crate) async fn read_in_request(
    app: &App,
    owner_did: &str,
    observation: &GithubObservation,
) -> ProofSources {
    read_with_ports(
        app.github.as_ref(),
        app.identity.as_ref(),
        owner_did,
        observation,
    )
    .await
}

/// Same read-only proof-source resolution using explicit ports (so read-only
/// surfaces like `/@handle` never hold `&App` or any review-store handle).
pub(crate) async fn read_with_ports(
    github: &dyn GithubPort,
    identity: &dyn IdentityLookupPort,
    owner_did: &str,
    observation: &GithubObservation,
) -> ProofSources {
    if bio_proves(observation, owner_did) {
        return ProofSources {
            social: SocialRead::NotNeeded,
            resolutions: Vec::new(),
        };
    }
    let accounts = match github.read_social_accounts(&observation.login).await {
        Ok(accounts) => accounts,
        Err(failure) => {
            return ProofSources {
                social: SocialRead::Unreadable(failure),
                resolutions: Vec::new(),
            }
        }
    };
    let mut resolutions = Vec::new();
    for handle in handles_to_resolve(observation, &accounts, owner_did) {
        let answer = match identity.resolve_identity(&handle).await {
            Ok(identity) => HandleResolution::Did(identity.did),
            Err(IdentityLookupError::NotFound) => HandleResolution::NoAccount,
            Err(IdentityLookupError::Unavailable { detail }) => {
                HandleResolution::Unavailable(detail)
            }
        };
        resolutions.push((handle, answer));
    }
    ProofSources {
        social: SocialRead::Accounts(accounts),
        resolutions,
    }
}
