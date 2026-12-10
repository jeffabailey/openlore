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
    GithubPort, IdentityLookupError, IdentityLookupPort, RepoListingPort, ResolvedIdentity,
};
use review_domain::views::{
    self, profile_subject, published_claims, ClaimAuthority, ProfileContent, ProfileSubject,
    ProfileView, PublishedClaim,
};

use crate::http::Reply;
use crate::proof_sources::{observation_of, read_with_ports};

/// The only ports the profile reads through (all public read-only; no review-store).
#[derive(Clone, Copy)]
pub(crate) struct ProfilePorts<'a> {
    pub(crate) identity: &'a dyn IdentityLookupPort,
    pub(crate) repos: &'a dyn RepoListingPort,
    pub(crate) github: &'a dyn GithubPort,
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
            let authorities = match &content {
                ProfileContent::Claims(claims) => {
                    inspect_claim_authorities(ports, &identity.did, claims).await
                }
                _ => BTreeMap::new(),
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
                nav,
            )
        }
        Err(IdentityLookupError::NotFound) => not_found(),
        Err(IdentityLookupError::Unavailable { .. }) => {
            let empty = BTreeMap::new();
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
async fn inspect_claim_authorities(
    ports: ProfilePorts<'_>,
    author_did: &str,
    claims: &[PublishedClaim],
) -> BTreeMap<String, ClaimAuthority> {
    let mut results = BTreeMap::new();
    for claim in claims {
        if results.contains_key(&claim.subject) {
            continue;
        }
        let shape = ClaimShape {
            subject: &claim.subject,
            predicate: "embodiesPhilosophy",
            reference_types: &[],
        };
        let authority = match requirement(shape) {
            Requirement::Repo { owner, name } => {
                check_repo_authority(ports, author_did, &owner, &name).await
            }
            _ => ClaimAuthority::NotApplicable,
        };
        results.insert(claim.subject.clone(), authority);
    }
    results
}

async fn check_repo_authority(
    ports: ProfilePorts<'_>,
    author_did: &str,
    owner: &str,
    name: &str,
) -> ClaimAuthority {
    let facts = match ports.github.read_repo(owner, name).await {
        Ok(facts) => facts,
        Err(err) if err.is_gone() => return ClaimAuthority::UnverifiedByOwner,
        Err(_) => return ClaimAuthority::Indeterminate,
    };
    let profile = match ports.github.read_account(&facts.owner_login).await {
        Ok(profile) => profile,
        Err(err) if err.is_gone() => return ClaimAuthority::UnverifiedByOwner,
        Err(_) => return ClaimAuthority::Indeterminate,
    };
    let observation = observation_of(&profile);
    let (social, resolve) = read_with_ports(ports.github, ports.identity, author_did, &observation)
        .await
        .into_decider();
    match check_link_with_social(&Did(author_did.to_string()), &observation, social, resolve) {
        Ok(check) if check.verdict() == CheckVerdict::Verified => ClaimAuthority::OwnerVerified,
        Ok(_) => ClaimAuthority::UnverifiedByOwner,
        Err(_) => ClaimAuthority::Indeterminate,
    }
}

fn page(
    status: StatusCode,
    handle: &str,
    owner_did: &str,
    viewer_is_owner: bool,
    content: &ProfileContent,
    authorities: &BTreeMap<String, ClaimAuthority>,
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
            },
            nav,
        ),
    )
}

fn not_found() -> Reply {
    Reply::page(StatusCode::NOT_FOUND, views::profile_not_found_page())
}
