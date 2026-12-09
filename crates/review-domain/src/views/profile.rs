//! The public profile (US-BRA-007): published claims only, read live.

use std::collections::BTreeMap;

use maud::{html, Markup};

use super::*;
use crate::published::PublishedClaim;

/// The provenance label every profile claim carries (I-BRA-5).
pub const SELF_ATTESTED_LABEL: &str = "self-attested";

/// Three-state public authority status for a `github:` claim (ADR-008 §2, GDP-8).
/// Never collapses `Indeterminate` into `OwnerVerified` or `UnverifiedByOwner`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClaimAuthority {
    OwnerVerified,
    UnverifiedByOwner,
    Indeterminate,
    NotApplicable,
}

impl ClaimAuthority {
    pub fn label(self) -> Option<&'static str> {
        match self {
            Self::OwnerVerified => Some("owner-verified"),
            Self::UnverifiedByOwner => Some("unverified-by-owner"),
            Self::Indeterminate => Some("indeterminate — GitHub unreachable"),
            Self::NotApplicable => None,
        }
    }
}

/// Next-step link offered to a repo owner viewing an unverified third-party claim (ADR-008 §2).
pub const CONNECT_GITHUB_FOR_AUTHORITY_LABEL: &str =
    "Connect GitHub to publish owner-verified claims";

/// The owner's way from an empty profile to their queue.
pub const REVIEW_SUGGESTIONS_LABEL: &str = "Review suggestions →";

/// An unreachable PDS, stated plainly; nothing stale is shown instead.
pub const PDS_UNREACHABLE_NOTICE: &str =
    "We can't reach this person's PDS right now, so no claims are shown. Try again shortly.";

/// The identity directory could not be reached.
pub const DIRECTORY_UNREACHABLE_NOTICE: &str =
    "We can't look this person up right now. Try again shortly.";

/// What a profile can show.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProfileContent {
    Claims(Vec<PublishedClaim>),
    PdsUnreachable,
    DirectoryUnreachable,
}

/// A profile page: whose it is, whether its owner is looking, and what it shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProfileView<'a> {
    pub handle: &'a str,
    pub owner_did: &'a str,
    pub viewer_is_owner: bool,
    pub content: &'a ProfileContent,
    pub authorities: &'a BTreeMap<String, ClaimAuthority>,
}

fn profile_card(
    claim: &PublishedClaim,
    owner_did: &str,
    viewer_is_owner: bool,
    authority: ClaimAuthority,
) -> Markup {
    html! {
        article {
            h2 { (claim_headline(&claim.subject, &claim.object)) }
            p {
                (SELF_ATTESTED_LABEL) " · Confidence " (confidence_with_bucket(claim.confidence_bp))
                @if let Some(auth_label) = authority.label() {
                    " · " (auth_label)
                }
            }
            @if viewer_is_owner {
                p { a href=(format!("/retract?claim={}", claim.rkey)) { (RETRACT_LABEL) } }
            } @else if !owner_did.is_empty() {
                p {
                    a href=(format!("{COUNTER_PATH}?target={}&author={owner_did}", claim.rkey)) {
                        (COUNTER_CLAIM_LABEL)
                    }
                }
                @if authority == ClaimAuthority::UnverifiedByOwner {
                    p {
                        a href="/github" { (CONNECT_GITHUB_FOR_AUTHORITY_LABEL) }
                    }
                }
            }
        }
    }
}

/// The public profile (US-BRA-007): only what the PDS holds as published.
pub fn profile_page(view: &ProfileView<'_>) -> String {
    page(
        &format!("@{}", view.handle),
        html! {
            h1 { "@" (view.handle) }
            @match view.content {
                ProfileContent::PdsUnreachable => p role="alert" { (PDS_UNREACHABLE_NOTICE) },
                ProfileContent::DirectoryUnreachable => p role="alert" { (DIRECTORY_UNREACHABLE_NOTICE) },
                ProfileContent::Claims(claims) if claims.is_empty() => {
                    p { (view.handle) " hasn't published any claims yet." }
                    @if view.viewer_is_owner {
                        p { a href="/review" { (REVIEW_SUGGESTIONS_LABEL) } }
                    }
                },
                ProfileContent::Claims(claims) => {
                    @for claim in claims {
                        (profile_card(
                            claim,
                            view.owner_did,
                            view.viewer_is_owner,
                            view.authorities
                                .get(&claim.subject)
                                .copied()
                                .unwrap_or(ClaimAuthority::NotApplicable),
                        ))
                    }
                    @if view.viewer_is_owner {
                        p { a href="/share" { (SHARE_LABEL) } }
                    }
                },
            }
        },
    )
}

/// A profile URL that names nobody (PR-4): plainly not found.
pub fn profile_not_found_page() -> String {
    page(
        "Profile not found",
        html! {
            h1 { "Profile not found" }
            p { "No Bluesky account answers to that handle or DID." }
            p { a href="/" { (APP_NAME) } }
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        /// Universe: profile contents and viewers. Every shown claim is
        /// labelled self-attested, never unverified; the owner's call to
        /// action appears only to the owner of an empty profile.
        #[test]
        fn every_shown_claim_is_self_attested_and_only_an_empty_owner_profile_offers_review(
            confidences in proptest::collection::vec(0u16..=10_000, 0..4),
            viewer_is_owner in any::<bool>(),
        ) {
            let claims: Vec<PublishedClaim> = confidences
                .iter()
                .enumerate()
                .map(|(i, bp)| PublishedClaim {
                    subject: format!("github:priyaraman/repo{i}"),
                    object: "org.openlore.philosophy.test-driven".to_string(),
                    confidence_bp: *bp,
                    rkey: format!("bafy{i}"),
                })
                .collect();
            let content = ProfileContent::Claims(claims.clone());
            let empty = BTreeMap::new();
            let html = profile_page(&ProfileView { handle: "priyaraman.bsky.social", owner_did: "did:plc:priya", viewer_is_owner, content: &content, authorities: &empty });
            prop_assert_eq!(html.matches("<article>").count(), claims.len());
            prop_assert_eq!(html.matches(SELF_ATTESTED_LABEL).count(), claims.len());
            prop_assert!(!html.contains("unverified"));
            prop_assert_eq!(html.contains(REVIEW_SUGGESTIONS_LABEL), viewer_is_owner && claims.is_empty());
        }
    }

    /// An unreachable PDS is stated and shows no claims.
    // bypass: a closed two-variant outcome; one example per arm is the universe.
    #[test]
    fn an_unreachable_pds_or_directory_is_stated_with_no_claims() {
        for (content, notice) in [
            (ProfileContent::PdsUnreachable, PDS_UNREACHABLE_NOTICE),
            (
                ProfileContent::DirectoryUnreachable,
                DIRECTORY_UNREACHABLE_NOTICE,
            ),
        ] {
            let empty = BTreeMap::new();
            let html = profile_page(&ProfileView {
                handle: "priyaraman.bsky.social",
                owner_did: "did:plc:priya",
                viewer_is_owner: false,
                content: &content,
                authorities: &empty,
            });
            assert!(html.contains(notice));
            assert!(!html.contains("<article>"));
        }
    }
}
