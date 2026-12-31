//! `GET /@{handle|did}`: the public profile (US-BRA-007). Resolves the
//! identity, reads the owner's claims live from their own PDS (no cache),
//! computes the record origin here at the root (ADR-071 §4), and renders
//! the pure projection. The handler is given only the identity and repo
//! listing ports: it holds no review-store port, so private state
//! (pending, declined, edited drafts) is structurally out of its reach.

use std::collections::BTreeMap;

use hyper::StatusCode;
use ports::claim_domain::authority::{requirement, ClaimShape, Requirement};
use ports::claim_domain::identity_link::{check_link_with_social, CheckVerdict};
use ports::claim_domain::{Did, RecordOrigin};
use ports::{
    GithubAccountProfile, GithubPort, IdentityLookupError, IdentityLookupPort, PublicRepoGatePort,
    RepoListingPort, ResolvedIdentity,
};
use review_domain::public_repo::PublicRepoAnswer;
use review_domain::public_repo::ShowsOnAPage;
use review_domain::views::{
    self, claim_repos_of, profile_subject, published_claims, ClaimAuthority, GithubProfileCard,
    ProfileContent, ProfileSubject, ProfileView, PublishedClaim, VerifiedGithubCard,
};

use crate::http::Reply;
use crate::proof_sources::{observation_of, read_with_ports};
use crate::public_repo_gate::PublicRepoGate;

/// The only ports the profile reads through (all public read-only; no review-store).
#[derive(Clone, Copy)]
pub(crate) struct ProfilePorts<'a> {
    pub(crate) identity: &'a dyn IdentityLookupPort,
    pub(crate) repos: &'a dyn RepoListingPort,
    pub(crate) github: &'a dyn GithubPort,
    /// The ONE GitHub question a page may ask before printing a repo's name
    /// (ADR-016 D1), as its own port.
    pub(crate) repo_gate: &'a dyn PublicRepoGatePort,
    /// The public-repo gate (ADR-016 D1): no claim, no "Repos owned" row
    /// and no authority lookup names a repo without it.
    pub(crate) gate: &'a PublicRepoGate,
}

/// Signed-in viewer context passed to the public profile so it can render the
/// top/left nav chrome without touching `review-store` (ADR-011, I-BRA-5).
#[derive(Clone, Copy)]
pub(crate) struct ProfileViewer<'a> {
    pub(crate) did: &'a str,
    pub(crate) handle: &'a str,
    pub(crate) csrf_token: &'a str,
}

/// The profile named by `path` (`/@<segment>`), as seen by `viewer`.
pub(crate) async fn profile(
    ports: ProfilePorts<'_>,
    path: &str,
    viewer: Option<ProfileViewer<'_>>,
) -> Reply {
    let segment = path.strip_prefix("/@").unwrap_or_default();
    let Some(subject) = profile_subject(segment) else {
        return not_found();
    };
    let resolved = match &subject {
        ProfileSubject::Handle(handle) => ports.identity.resolve_identity(handle).await,
        ProfileSubject::Did(did) => ports.identity.resolve_did(did).await,
    };
    match resolved {
        Ok(identity) => {
            let content = read_published(ports.repos, &identity).await;
            // ADR-016 D3: the gate answers once for every repo this page
            // could name, before anything of a claim is rendered or looked
            // up. An answer that does not carry a name hides it.
            let answer = gate_answer(ports, &content).await;
            let (authorities, github_card) = match &content {
                ProfileContent::Claims(claims) => {
                    let (authorities, verified_profile, any_indeterminate) =
                        inspect_claim_authorities(ports, &identity.did, claims, &answer).await;
                    let card = build_github_card(ports, verified_profile, any_indeterminate).await;
                    (authorities, card)
                }
                _ => (BTreeMap::new(), GithubProfileCard::NotLinked),
            };
            let status = match content {
                ProfileContent::Claims(_) => StatusCode::OK,
                _ => StatusCode::SERVICE_UNAVAILABLE,
            };
            let viewer_is_owner = viewer.is_some_and(|v| v.did == identity.did.as_str());
            let nav = match viewer {
                Some(v) => views::NavChrome::SignedIn {
                    handle: v.handle,
                    csrf_token: v.csrf_token,
                    current: viewer_is_owner.then_some(views::NavSection::Profile),
                },
                None => views::NavChrome::Public { current: None },
            };
            page(
                status,
                &identity.verified_handle,
                &identity.did,
                viewer_is_owner,
                &content,
                &authorities,
                &github_card,
                &answer,
                nav,
            )
        }
        Err(IdentityLookupError::NotFound) => not_found(),
        Err(IdentityLookupError::Unavailable { .. }) => {
            let empty = BTreeMap::new();
            let card = GithubProfileCard::NotLinked;
            let nav = match viewer {
                Some(v) => views::NavChrome::SignedIn {
                    handle: v.handle,
                    csrf_token: v.csrf_token,
                    current: None,
                },
                None => views::NavChrome::Public { current: None },
            };
            page(
                StatusCode::SERVICE_UNAVAILABLE,
                segment,
                "",
                false,
                &ProfileContent::DirectoryUnreachable,
                &empty,
                &card,
                // Nothing was read, so nothing was asked: no name shows.
                &PublicRepoAnswer::nothing(),
                nav,
            )
        }
    }
}

/// The owner's published claims, read live from the PDS their DID document
/// names. The origin is computed by comparing where the listing was read
/// from with that freshly resolved PDS; it is never assumed.
pub(crate) async fn read_published(
    repos: &dyn RepoListingPort,
    identity: &ResolvedIdentity,
) -> ProfileContent {
    match repos
        .list_repo_claims(&identity.pds_endpoint, &identity.did)
        .await
    {
        Ok(listing) => {
            let origin = RecordOrigin::of(&listing.fetched_from, &identity.pds_endpoint);
            ProfileContent::Claims(published_claims(&identity.did, &listing.records, origin))
        }
        Err(_) => ProfileContent::PdsUnreachable,
    }
}

/// Inspect public GitHub ownership authority for each distinct `github:`
/// subject on `claims` (ADR-008 §2, GDP-8). Memoized per subject per request;
/// degrades to `Indeterminate` on GitHub outage without failing the profile.
/// Also returns the first owner-verified `GithubAccountProfile` (reused for
/// the live GitHub card with zero duplicate `/users/{login}` calls, ADR-093).
/// What the gate says about every repo this profile could name
/// (ADR-016 D1). One request for the whole page.
async fn gate_answer(ports: ProfilePorts<'_>, content: &ProfileContent) -> PublicRepoAnswer {
    let ProfileContent::Claims(claims) = content else {
        return PublicRepoAnswer::nothing();
    };
    let repos: Vec<_> = claims.iter().map(claim_repos_of).collect();
    ports.gate.for_claims(ports.repo_gate, &repos).await
}

async fn inspect_claim_authorities(
    ports: ProfilePorts<'_>,
    author_did: &str,
    claims: &[PublishedClaim],
    answer: &PublicRepoAnswer,
) -> (
    BTreeMap<String, ClaimAuthority>,
    Option<GithubAccountProfile>,
    bool,
) {
    let mut results = BTreeMap::new();
    let mut verified_profile = None;
    let mut any_indeterminate = false;
    for claim in claims {
        if results.contains_key(&claim.subject) {
            continue;
        }
        // ADR-016 D3: a claim the page will not show is not looked up
        // either. Its authority could only label a row that never appears.
        if !claim_repos_of(claim).shows(answer) {
            continue;
        }
        let shape = ClaimShape {
            subject: &claim.subject,
            predicate: "embodiesPhilosophy",
            reference_types: &[],
        };
        let (authority, profile) = match requirement(shape) {
            Requirement::Repo { owner, name } => {
                check_repo_authority(ports, author_did, &owner, &name).await
            }
            _ => (ClaimAuthority::NotApplicable, None),
        };
        if authority == ClaimAuthority::Indeterminate {
            any_indeterminate = true;
        }
        if verified_profile.is_none() {
            verified_profile = profile;
        }
        results.insert(claim.subject.clone(), authority);
    }
    (results, verified_profile, any_indeterminate)
}

async fn check_repo_authority(
    ports: ProfilePorts<'_>,
    author_did: &str,
    owner: &str,
    name: &str,
) -> (ClaimAuthority, Option<GithubAccountProfile>) {
    let facts = match ports.github.read_repo(owner, name).await {
        Ok(facts) => facts,
        Err(err) if err.is_gone() => return (ClaimAuthority::UnverifiedByOwner, None),
        Err(_) => return (ClaimAuthority::Indeterminate, None),
    };
    let profile = match ports.github.read_account(&facts.owner_login).await {
        Ok(profile) => profile,
        Err(err) if err.is_gone() => return (ClaimAuthority::UnverifiedByOwner, None),
        Err(_) => return (ClaimAuthority::Indeterminate, None),
    };
    let observation = observation_of(&profile);
    let (social, resolve) = read_with_ports(ports.github, ports.identity, author_did, &observation)
        .await
        .into_decider();
    match check_link_with_social(&Did(author_did.to_string()), &observation, social, resolve) {
        Ok(check) if check.verdict() == CheckVerdict::Verified => {
            (ClaimAuthority::OwnerVerified, Some(profile))
        }
        Ok(_) => (ClaimAuthority::UnverifiedByOwner, None),
        Err(_) => (ClaimAuthority::Indeterminate, None),
    }
}

/// Build the live public GitHub card strictly from an already-verified
/// [`GithubAccountProfile`] (ADR-093). At most 2 extra public reads
/// (`social_accounts` and `orgs`), both non-fatal.
async fn build_github_card(
    ports: ProfilePorts<'_>,
    verified_profile: Option<GithubAccountProfile>,
    any_indeterminate: bool,
) -> GithubProfileCard {
    let Some(profile) = verified_profile else {
        return if any_indeterminate {
            GithubProfileCard::Unavailable
        } else {
            GithubProfileCard::NotLinked
        };
    };
    let (social_accounts, social_failed) =
        match ports.github.read_social_accounts(&profile.login).await {
            Ok(accounts) => (accounts, false),
            Err(_) => (Vec::new(), true),
        };
    let (orgs, orgs_failed) = match ports.github.read_person_orgs(&profile.login).await {
        Ok(orgs) => (orgs, false),
        Err(_) => (Vec::new(), true),
    };
    GithubProfileCard::Verified(Box::new(VerifiedGithubCard::from_verified(
        &profile,
        &social_accounts,
        &orgs,
        social_failed || orgs_failed,
    )))
}

#[allow(clippy::too_many_arguments)]
fn page(
    status: StatusCode,
    handle: &str,
    owner_did: &str,
    viewer_is_owner: bool,
    content: &ProfileContent,
    authorities: &BTreeMap<String, ClaimAuthority>,
    github_card: &GithubProfileCard,
    gate: &PublicRepoAnswer,
    nav: views::NavChrome<'_>,
) -> Reply {
    Reply::page(
        status,
        views::profile_page_with_nav(
            &ProfileView {
                handle,
                owner_did,
                viewer_is_owner,
                content,
                authorities,
                github_card,
                gate,
            },
            nav,
        ),
    )
}

fn not_found() -> Reply {
    Reply::page(StatusCode::NOT_FOUND, views::profile_not_found_page())
}
