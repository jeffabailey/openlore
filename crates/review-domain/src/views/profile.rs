//! The public profile (US-BRA-007): published claims only, read live.

use std::collections::{BTreeMap, BTreeSet};

use maud::{html, Markup};

use super::*;
use crate::public_repo::{subject_names, ClaimRepos, PublicRepoAnswer, SubjectNames};
use crate::published::PublishedClaim;
use ports::{GithubAccountProfile, PublicOrg, SocialAccount};

/// ADR-016 D3: what a profile says instead of the claims it left out. It
/// names no repo and gives no count, so nobody can read a private name —
/// or how many there are — off the page.
pub const PROFILE_HIDDEN_NOTICE: &str =
    "Some claims are hidden because their repos are not public or could not be checked";

/// ADR-016 D3: how a claim about a repo that is not public reads to its own
/// author. It names nothing; the retract link beside it still works.
pub const UNNAMED_REPO_CLAIM: &str = "A repo that is not public";

/// Every repo the profile's rendering of `claim` names (ADR-016 D2): the
/// card prints the subject and the object, and either can carry an address.
pub fn claim_repos_of(claim: &PublishedClaim) -> ClaimRepos {
    ClaimRepos::of(&claim.subject, &[claim.object.as_str()])
}

/// One row of a profile's claims, once the gate has answered (ADR-016 D3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProfileClaimRow<'a> {
    /// GitHub just said every repo this claim names is public: it reads as
    /// it is.
    Named(&'a PublishedClaim),
    /// A claim about a repo the gate did not confirm, shown to its own
    /// author alone: no name, no philosophy, only the way to take it back.
    Unnamed(&'a PublishedClaim),
}

/// Which claims a profile renders, and whether it left any out
/// (ADR-016 D3). PURE.
///
/// A claim whose every repo GitHub just called public reads as it is. Any
/// other claim is hidden — the repo's own owner included (I-PUB-1). The
/// author still gets an [`ProfileClaimRow::Unnamed`] row, so a claim about
/// a repo nobody may name can still be retracted.
pub fn profile_claim_rows<'a>(
    claims: &'a [PublishedClaim],
    answer: &PublicRepoAnswer,
    viewer_is_owner: bool,
) -> (Vec<ProfileClaimRow<'a>>, bool) {
    let mut rows = Vec::new();
    let mut hidden = false;
    for claim in claims {
        if claim_repos_of(claim).shows(answer) {
            rows.push(ProfileClaimRow::Named(claim));
        } else if viewer_is_owner {
            rows.push(ProfileClaimRow::Unnamed(claim));
        } else {
            hidden = true;
        }
    }
    (rows, hidden)
}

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

/// Three-state live public GitHub card on `GET /@{handle}` (ADR-093).
/// Never collapses `Unavailable` into `NotLinked` or `Verified`, and never
/// renders unverified GitHub data.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum GithubProfileCard {
    Verified(Box<VerifiedGithubCard>),
    #[default]
    NotLinked,
    Unavailable,
}

/// One sanitized social link for rendering in [`VerifiedGithubCard`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SanitizedSocialLink {
    pub provider: String,
    pub url: String,
}

/// Public GitHub profile fields rendered live for an owner-verified account (ADR-093).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifiedGithubCard {
    pub login: String,
    pub html_url: String,
    pub avatar_url: Option<String>,
    pub name: Option<String>,
    pub bio: Option<String>,
    pub company: Option<String>,
    pub location: Option<String>,
    pub blog: Option<String>,
    pub social_links: Vec<SanitizedSocialLink>,
    pub orgs: Vec<PublicOrg>,
    pub extras_degraded: bool,
}

/// Admit only `http://` or `https://` URLs with a non-empty host (Quint INV-5). PURE.
pub fn safe_http_url(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    let rest = trimmed
        .strip_prefix("https://")
        .or_else(|| trimmed.strip_prefix("http://"))?;
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    if host.is_empty() || trimmed.chars().any(char::is_control) {
        return None;
    }
    Some(trimmed.to_string())
}

impl VerifiedGithubCard {
    /// Construct a card strictly from an already-verified [`GithubAccountProfile`],
    /// sanitizing every external URL through [`safe_http_url`]. PURE.
    pub fn from_verified(
        profile: &GithubAccountProfile,
        social_accounts: &[SocialAccount],
        orgs: &[PublicOrg],
        extras_degraded: bool,
    ) -> Self {
        let html_url = format!("https://github.com/{}", profile.login);
        let avatar_url = profile.avatar_url.as_deref().and_then(safe_http_url);
        let blog = profile.blog.as_deref().and_then(safe_http_url);
        let social_links = social_accounts
            .iter()
            .filter_map(|s| {
                let url = safe_http_url(&s.url)?;
                Some(SanitizedSocialLink {
                    provider: s.provider.clone(),
                    url,
                })
            })
            .collect();
        let orgs = orgs
            .iter()
            .take(30)
            .filter_map(|o| {
                let url = safe_http_url(&o.html_url)?;
                Some(PublicOrg {
                    login: o.login.clone(),
                    html_url: url,
                    avatar_url: o.avatar_url.as_deref().and_then(safe_http_url),
                })
            })
            .collect();
        Self {
            login: profile.login.clone(),
            html_url,
            avatar_url,
            name: profile.name.clone(),
            bio: profile.bio.clone(),
            company: profile.company.clone(),
            location: profile.location.clone(),
            blog,
            social_links,
            orgs,
            extras_degraded,
        }
    }
}

/// Neutral notice shown when GitHub is unreachable on `GET /@{handle}` (ADR-093).
pub const GITHUB_PROFILE_UNAVAILABLE_NOTICE: &str =
    "GitHub profile details are currently unavailable.";

/// A profile page: whose it is, whether its owner is looking, and what it shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProfileView<'a> {
    pub handle: &'a str,
    pub owner_did: &'a str,
    pub viewer_is_owner: bool,
    pub content: &'a ProfileContent,
    pub authorities: &'a BTreeMap<String, ClaimAuthority>,
    pub github_card: &'a GithubProfileCard,
    /// What GitHub said, at most 5 minutes ago, about every repo this
    /// profile would name (ADR-016 D1). An empty answer hides every claim
    /// that names a repo, which is what an outage must do.
    pub gate: &'a PublicRepoAnswer,
}

/// One rendered row of a profile's claims (ADR-016 D3).
fn profile_row(
    row: &ProfileClaimRow<'_>,
    owner_did: &str,
    viewer_is_owner: bool,
    authorities: &BTreeMap<String, ClaimAuthority>,
) -> Markup {
    match row {
        ProfileClaimRow::Named(claim) => profile_card(
            claim,
            owner_did,
            viewer_is_owner,
            authorities
                .get(&claim.subject)
                .copied()
                .unwrap_or(ClaimAuthority::NotApplicable),
        ),
        ProfileClaimRow::Unnamed(claim) => unnamed_claim_card(claim),
    }
}

/// The author's own claim about a repo the gate did not confirm
/// (ADR-016 D3): nothing of the claim is printed — not the repo, not the
/// philosophy, which could itself carry an address — and the only thing
/// offered is the way to take the claim back. The link carries the record
/// key, which names no repo.
fn unnamed_claim_card(claim: &PublishedClaim) -> Markup {
    html! {
        article {
            h2 { (UNNAMED_REPO_CLAIM) }
            p { a href=(format!("/retract?claim={}", claim.rkey)) { (RETRACT_LABEL) } }
        }
    }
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

/// Pure public profile summary derived strictly from live PDS claims and
/// public `ClaimAuthority` (ADR-011, preserving I-BRA-5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfileSummary<'a> {
    /// Distinct repos from published claims whose authority is
    /// `OwnerVerified` AND which GitHub just called public, as GitHub
    /// spells them, sorted deterministically (ADR-016 D3).
    pub owned_repos: Vec<String>,
    /// Distinct philosophy slugs across all published claims on the profile,
    /// sorted deterministically.
    pub philosophies: Vec<&'a str>,
}

impl<'a> ProfileSummary<'a> {
    pub fn from_claims(
        claims: &'a [PublishedClaim],
        authorities: &BTreeMap<String, ClaimAuthority>,
        answer: &PublicRepoAnswer,
    ) -> Self {
        let mut owned_repos = BTreeSet::new();
        let mut philosophies = BTreeSet::new();
        for claim in claims {
            // A philosophy slug is the app's own vocabulary and names no
            // repo, so it is summarised whatever the gate said.
            philosophies.insert(philosophy_slug(&claim.object));
            if authorities.get(&claim.subject).copied() != Some(ClaimAuthority::OwnerVerified) {
                continue;
            }
            // ADR-016 D3: "Repos owned" is a list of names, so the gate
            // decides it too — for the owner as for anybody else. The name
            // printed is GitHub's own spelling.
            let SubjectNames::Repos(names) = subject_names(&claim.subject) else {
                continue;
            };
            for name in names {
                if let Some(shown) = answer.shown(&name) {
                    owned_repos.insert(shown.full_name().to_string());
                }
            }
        }
        Self {
            owned_repos: owned_repos.into_iter().collect(),
            philosophies: philosophies.into_iter().collect(),
        }
    }
}

fn profile_summary_section(summary: &ProfileSummary<'_>) -> Markup {
    html! {
        section class="profile-summary" aria-label="Profile summary" {
            div class="summary-card" {
                h2 {
                    "Repos owned "
                    span class="summary-count" { "(" (summary.owned_repos.len()) ")" }
                }
                @if summary.owned_repos.is_empty() {
                    p { "No verified GitHub repos yet." }
                } @else {
                    ul {
                        @for repo in &summary.owned_repos {
                            li {
                                a href=(claim_repo_href(&format!("github:{repo}"))) { (repo) }
                            }
                        }
                    }
                }
            }
            div class="summary-card" {
                h2 {
                    "Philosophies surfaced "
                    span class="summary-count" { "(" (summary.philosophies.len()) ")" }
                }
                ul class="chip-list" {
                    @for slug in &summary.philosophies {
                        li { (slug) }
                    }
                }
            }
        }
    }
}

fn github_profile_card_section(card: &GithubProfileCard) -> Markup {
    match card {
        GithubProfileCard::NotLinked => html! {},
        GithubProfileCard::Unavailable => html! {
            p class="github-profile-unavailable" role="status" {
                (GITHUB_PROFILE_UNAVAILABLE_NOTICE)
            }
        },
        GithubProfileCard::Verified(c) => html! {
            section class="github-profile-card" aria-label="Verified GitHub profile" {
                div class="github-profile-header" {
                    @if let Some(avatar) = &c.avatar_url {
                        img src=(avatar) alt=(format!("@{} avatar", c.login)) width="48" height="48";
                    }
                    div {
                        h2 {
                            @if let Some(name) = &c.name {
                                (name) " "
                            }
                            a href=(c.html_url) { "@" (c.login) }
                        }
                        p class="github-profile-provenance" { "From GitHub (live · owner-verified)" }
                    }
                }
                @if let Some(bio) = &c.bio {
                    p class="github-profile-bio" { (bio) }
                }
                ul class="github-profile-meta" {
                    @if let Some(company) = &c.company {
                        li { "Company: " (company) }
                    }
                    @if let Some(location) = &c.location {
                        li { "Location: " (location) }
                    }
                    @if let Some(blog) = &c.blog {
                        li { "Website: " a href=(blog) { (blog) } }
                    }
                }
                @if !c.social_links.is_empty() {
                    ul class="github-profile-social" {
                        @for link in &c.social_links {
                            li {
                                (link.provider) ": " a href=(link.url) { (link.url) }
                            }
                        }
                    }
                }
                @if !c.orgs.is_empty() {
                    ul class="github-profile-orgs" {
                        @for org in &c.orgs {
                            li {
                                a href=(org.html_url) { (org.login) }
                            }
                        }
                    }
                }
            }
        },
    }
}

/// The public profile (US-BRA-007): only what the PDS holds as published.
pub fn profile_page(view: &ProfileView<'_>) -> String {
    profile_page_with_nav(view, NavChrome::Public { current: None })
}

/// The public profile with explicit navigation chrome (ADR-011).
pub fn profile_page_with_nav(view: &ProfileView<'_>, nav: NavChrome<'_>) -> String {
    page_with_nav(
        &format!("@{}", view.handle),
        nav,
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
                    (github_profile_card_section(view.github_card))
                    (profile_summary_section(&ProfileSummary::from_claims(claims, view.authorities, view.gate)))
                    @let (rows, hidden) = profile_claim_rows(claims, view.gate, view.viewer_is_owner);
                    @for row in &rows {
                        (profile_row(row, view.owner_did, view.viewer_is_owner, view.authorities))
                    }
                    @if hidden {
                        p role="status" { (PROFILE_HIDDEN_NOTICE) }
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

    /// The gate's answer when GitHub calls every repo these claims name
    /// public — what the pages of this module used to assume (ADR-016 D1).
    fn gate_confirming(claims: &[PublishedClaim]) -> PublicRepoAnswer {
        let public = claims
            .iter()
            .flat_map(|claim| claim_repos_of(claim).names().cloned().collect::<Vec<_>>())
            .map(|name| {
                let full_name = name.full_name();
                (
                    name,
                    ports::PublicRepo {
                        repo_id: 1,
                        full_name,
                    },
                )
            })
            .collect();
        PublicRepoAnswer::of(public)
    }

    /// ADR-016 D3: a claim about a repo the gate did not confirm is hidden
    /// from everybody — and its author still sees a nameless row with the
    /// retract link, so the claim can be taken back.
    #[test]
    fn a_claim_about_an_unconfirmed_repo_is_hidden_and_only_its_author_can_retract_it() {
        let claims = vec![PublishedClaim {
            subject: "github:priyaraman/moonlight".to_string(),
            object: "org.openlore.philosophy.test-driven".to_string(),
            confidence_bp: 8_000,
            rkey: "r1".to_string(),
        }];
        let content = ProfileContent::Claims(claims.clone());
        let authorities = BTreeMap::new();
        let card = GithubProfileCard::NotLinked;
        let silent = PublicRepoAnswer::nothing();

        let (rows, hidden) = profile_claim_rows(&claims, &silent, false);
        assert!(rows.is_empty(), "{rows:?}");
        assert!(hidden, "the page must say something is hidden");
        let (rows, hidden) = profile_claim_rows(&claims, &silent, true);
        assert_eq!(rows, vec![ProfileClaimRow::Unnamed(&claims[0])]);
        assert!(!hidden, "the owner sees a row, so no notice is needed");
        assert_eq!(
            profile_claim_rows(&claims, &gate_confirming(&claims), false).0,
            vec![ProfileClaimRow::Named(&claims[0])]
        );

        for viewer_is_owner in [false, true] {
            let html = profile_page(&ProfileView {
                handle: "priyaraman.bsky.social",
                owner_did: "did:plc:priya",
                viewer_is_owner,
                content: &content,
                authorities: &authorities,
                github_card: &card,
                gate: &silent,
            });
            assert!(!html.contains("moonlight"), "{html}");
            // ADR-016 D3 hides the claim and the "Repos owned" row, not the
            // philosophy summary: a slug is this app's own vocabulary and
            // names no repo. The claim's own row carries no slug either
            // way, because an object can carry an address.
            assert!(
                !html.contains("org.openlore.philosophy.test-driven"),
                "{html}"
            );
            assert_eq!(
                html.contains(UNNAMED_REPO_CLAIM),
                viewer_is_owner,
                "only the author sees the nameless row:\n{html}"
            );
            assert_eq!(
                html.contains(RETRACT_LABEL),
                viewer_is_owner,
                "the author can still retract it:\n{html}"
            );
            assert_eq!(
                html.contains(PROFILE_HIDDEN_NOTICE),
                !viewer_is_owner,
                "{html}"
            );
        }
    }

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
            let card = GithubProfileCard::NotLinked;
            let gate = gate_confirming(&claims);
            let html = profile_page(&ProfileView { handle: "priyaraman.bsky.social", owner_did: "did:plc:priya", viewer_is_owner, content: &content, authorities: &empty, github_card: &card, gate: &gate });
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
            let card = GithubProfileCard::NotLinked;
            let html = profile_page(&ProfileView {
                handle: "priyaraman.bsky.social",
                owner_did: "did:plc:priya",
                viewer_is_owner: false,
                content: &content,
                authorities: &empty,
                github_card: &card,
                gate: &PublicRepoAnswer::nothing(),
            });
            assert!(html.contains(notice));
            assert!(!html.contains("<article>"));
            assert!(!html.contains("profile-summary"));
        }
    }

    /// ADR-011 (Slice N2): public profile summary lists only `OwnerVerified`
    /// GitHub repos under "Repos owned" and deduplicates distinct philosophy
    /// slugs across all published claims.
    #[test]
    fn profile_summary_lists_only_owner_verified_repos_and_deduplicates_philosophies() {
        let claims = vec![
            PublishedClaim {
                subject: "github:priyaraman/tidepool".to_string(),
                object: "org.openlore.philosophy.test-driven".to_string(),
                confidence_bp: 8000,
                rkey: "r1".to_string(),
            },
            PublishedClaim {
                subject: "github:priyaraman/tidepool".to_string(),
                object: "org.openlore.philosophy.memory-safety".to_string(),
                confidence_bp: 7000,
                rkey: "r2".to_string(),
            },
            PublishedClaim {
                subject: "github:other/unowned".to_string(),
                object: "org.openlore.philosophy.test-driven".to_string(),
                confidence_bp: 6000,
                rkey: "r3".to_string(),
            },
            PublishedClaim {
                subject: "github:priyaraman/unreachable".to_string(),
                object: "org.openlore.philosophy.dependency-pinning".to_string(),
                confidence_bp: 5000,
                rkey: "r4".to_string(),
            },
        ];
        let mut authorities = BTreeMap::new();
        authorities.insert(
            "github:priyaraman/tidepool".to_string(),
            ClaimAuthority::OwnerVerified,
        );
        authorities.insert(
            "github:other/unowned".to_string(),
            ClaimAuthority::UnverifiedByOwner,
        );
        authorities.insert(
            "github:priyaraman/unreachable".to_string(),
            ClaimAuthority::Indeterminate,
        );

        let gate = gate_confirming(&claims);
        let summary = ProfileSummary::from_claims(&claims, &authorities, &gate);
        assert_eq!(
            summary.owned_repos,
            vec!["priyaraman/tidepool".to_string()]
        );
        // ADR-016 D3: a repo GitHub did not just call public is not named
        // under "Repos owned" either, however verified its owner is.
        assert!(
            ProfileSummary::from_claims(&claims, &authorities, &PublicRepoAnswer::nothing())
                .owned_repos
                .is_empty()
        );
        assert_eq!(
            summary.philosophies,
            vec!["dependency-pinning", "memory-safety", "test-driven"]
        );

        let content = ProfileContent::Claims(claims);
        let card = GithubProfileCard::NotLinked;
        let html = profile_page(&ProfileView {
            handle: "priyaraman.bsky.social",
            owner_did: "did:plc:priya",
            viewer_is_owner: false,
            content: &content,
            authorities: &authorities,
            github_card: &card,
            gate: &gate,
        });
        assert!(html.contains(r#"class="profile-summary""#), "{html}");
        assert!(html.contains("Repos owned"), "{html}");
        assert!(html.contains("Philosophies surfaced"), "{html}");
        assert!(html.contains("dependency-pinning"), "{html}");
        assert!(html.contains("memory-safety"), "{html}");
        assert!(html.contains("test-driven"), "{html}");
    }

    proptest! {
        /// Quint INV-5 projection (ADR-093): `safe_http_url` admits ONLY
        /// `http://` or `https://` URLs with a non-empty host; `javascript:`,
        /// `data:`, `file:`, and control characters are always rejected.
        #[test]
        fn safe_http_url_rejects_non_http_schemes(
            scheme in prop_oneof![
                Just("javascript:"),
                Just("data:"),
                Just("file://"),
                Just("ftp://"),
                Just("vbscript:"),
            ],
            tail in "[a-zA-Z0-9._/():;-]{1,40}",
        ) {
            let raw = format!("{scheme}{tail}");
            prop_assert!(
                safe_http_url(&raw).is_none(),
                "non-http(s) URL must be rejected: {raw}"
            );
        }
    }
}
