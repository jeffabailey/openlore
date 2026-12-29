//! The public repo page (ADR-014): what one public GitHub repo is, and what
//! OpenLore inferred from its public signals. No claim, no author, no
//! confidence appears in the inferred section — an inference is not a claim
//! (D7), and the page's own words say so.

use maud::{html, Markup};

use super::*;
use crate::repo_page::{Inferred, InferredPhilosophy, RepoCard, RepoPageState, ScanRefusal};

/// The inferred section's heading, and the label assistive technology and
/// the tests find it by (ADR-014 D9).
pub const INFERRED_HEADING: &str = "Inferred from public signals";

/// The details section's label (ADR-014 D9).
pub const REPO_DETAILS_LABEL: &str = "Repository details";

/// What the inferred section says instead of an author and a confidence.
pub const NOBODY_CLAIMED_NOTICE: &str =
    "Nobody has claimed these. OpenLore inferred them from public GitHub data.";

/// A finished scan that matched no philosophy.
pub const NONE_INFERRED_NOTICE: &str = "No philosophies inferred from public signals";

/// A scan that did not finish. Never "none inferred" (ADR-014 D6).
pub const SCAN_UNAVAILABLE_NOTICE: &str = "Scan unavailable right now";

/// A repo GitHub serves to nobody: missing and private are one answer.
pub const REPO_NOT_FOUND_HEADING: &str = "Repo not found";

/// Why that is all the page says about it.
pub const REPO_NOT_FOUND_NOTICE: &str =
    "GitHub serves no public repo at that address, so there is nothing to show.";

/// The hour's public scans are spent, or GitHub's budget is at the floor.
pub const BUSY_NOTICE: &str = "Busy, try again later";

/// GitHub did not answer. Never "not found", never "none" (ADR-014 D6).
pub const GITHUB_SILENT_NOTICE: &str = "GitHub is not answering right now";

/// What each refusal says, and the next step it offers.
fn refusal_notice(refusal: ScanRefusal) -> &'static str {
    match refusal {
        ScanRefusal::Busy => BUSY_NOTICE,
        ScanRefusal::GithubUnreachable => GITHUB_SILENT_NOTICE,
    }
}

fn details_section(card: &RepoCard) -> Markup {
    html! {
        section class="github-profile-card" aria-label=(REPO_DETAILS_LABEL) {
            div class="github-profile-header" {
                @if let Some(avatar) = &card.owner_avatar_url {
                    img src=(avatar) alt=(format!("@{} avatar", card.owner_login)) width="48" height="48";
                }
                div {
                    h2 { a href=(card.html_url) { (card.full_name) } }
                    p class="github-profile-provenance" { "From GitHub (live · public data)" }
                }
            }
            @if let Some(description) = &card.description {
                p class="github-profile-bio" { (description) }
            }
            ul class="github-profile-meta" {
                @if let Some(website) = &card.homepage {
                    li { "Website: " a href=(website) { (website) } }
                }
                @if let Some(language) = &card.language {
                    li { "Language: " (language) }
                }
                @if let Some(license) = &card.license {
                    li { "License: " (license) }
                }
                li { (card.stars) " stars" }
                li { (card.forks) " forks" }
                @if let Some(pushed) = &card.last_push_date {
                    li { "Last push: " (pushed) }
                }
            }
            @if !card.topics.is_empty() {
                ul class="chip-list" {
                    @for topic in &card.topics {
                        li { (topic) }
                    }
                }
            }
        }
    }
}

fn inferred_row(philosophy: &InferredPhilosophy) -> Markup {
    html! {
        div class="summary-card" {
            h3 { (philosophy.slug) }
            ul {
                @for signal in &philosophy.signals {
                    li {
                        (signal.value)
                        @if let Some(evidence) = &signal.evidence_url {
                            " · " a href=(evidence) { (evidence) }
                        }
                    }
                }
            }
        }
    }
}

/// The inferred section: ONE section, with no section inside it (ADR-014 D9).
fn inferred_section(inferred: &Inferred) -> Markup {
    html! {
        section class="profile-summary" aria-label=(INFERRED_HEADING) {
            h2 { (INFERRED_HEADING) }
            p { (NOBODY_CLAIMED_NOTICE) }
            @match inferred {
                Inferred::Unavailable => p role="status" { (SCAN_UNAVAILABLE_NOTICE) },
                Inferred::Scanned(philosophies) if philosophies.is_empty() => {
                    p { (NONE_INFERRED_NOTICE) }
                },
                Inferred::Scanned(philosophies) => {
                    @for philosophy in philosophies {
                        (inferred_row(philosophy))
                    }
                },
            }
        }
    }
}

/// The public repo page (ADR-014 D6): the repo's details and what was
/// inferred from its public signals, or why neither could be read now.
/// `requested` is the `owner/name` the visitor asked for, shown when no
/// details came back.
pub fn repo_page_with_nav(requested: &str, state: &RepoPageState, nav: NavChrome<'_>) -> String {
    let title = match state {
        RepoPageState::Found(card) => card.full_name.clone(),
        RepoPageState::Unavailable(_) => requested.to_string(),
    };
    page_with_nav(
        &title,
        nav,
        html! {
            h1 { (title) }
            @match state {
                RepoPageState::Found(card) => {
                    (details_section(card))
                    (inferred_section(&card.inferred))
                },
                RepoPageState::Unavailable(refusal) => {
                    p role="alert" { (refusal_notice(*refusal)) }
                    p { a href=(format!("https://github.com/{requested}")) { "See the repo on GitHub" } }
                },
            }
        },
    )
}

/// An address that names no public repo (ADR-014 D6): missing and private
/// are told apart nowhere, and nothing of the repo is shown.
pub fn repo_not_found_page_with_nav(nav: NavChrome<'_>) -> String {
    page_with_nav(
        REPO_NOT_FOUND_HEADING,
        nav,
        html! {
            h1 { (REPO_NOT_FOUND_HEADING) }
            p { (REPO_NOT_FOUND_NOTICE) }
            p { a href="/" { (APP_NAME) } }
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::repo_page::{InferredSignal, PUBLIC_SCAN_LIFETIME_SECS};
    use proptest::prelude::*;

    fn card(inferred: Inferred) -> RepoCard {
        RepoCard {
            full_name: "priyaraman/tidepool".to_string(),
            owner_login: "priyaraman".to_string(),
            description: Some("Tide models <b>for</b> everyone".to_string()),
            homepage: Some("https://tidepool.example/docs".to_string()),
            language: Some("Rust".to_string()),
            topics: vec!["oceanography".to_string()],
            license: Some("MIT".to_string()),
            stars: 120,
            forks: 17,
            last_push_date: Some("2026-09-01".to_string()),
            owner_avatar_url: Some("https://avatars.githubusercontent.com/u/4210001".to_string()),
            html_url: "https://github.com/priyaraman/tidepool".to_string(),
            inferred,
        }
    }

    fn found(inferred: Inferred) -> String {
        repo_page_with_nav(
            "priyaraman/tidepool",
            &RepoPageState::Found(Box::new(card(inferred))),
            NavChrome::Public { current: None },
        )
    }

    fn philosophy(slug: &str) -> InferredPhilosophy {
        InferredPhilosophy {
            slug: slug.to_string(),
            signals: vec![InferredSignal {
                value: "Cargo.lock committed".to_string(),
                evidence_url: Some(
                    "https://github.com/priyaraman/tidepool/blob/main/Cargo.lock".to_string(),
                ),
            }],
        }
    }

    /// ADR-014 D7: an inference shows its evidence and nothing that would
    /// make it look like somebody's claim.
    #[test]
    fn an_inference_shows_its_evidence_and_claims_no_author() {
        let html = found(Inferred::Scanned(vec![philosophy("dependency-pinning")]));
        assert!(html.contains(NOBODY_CLAIMED_NOTICE), "{html}");
        assert!(html.contains("dependency-pinning"), "{html}");
        assert!(
            html.contains("https://github.com/priyaraman/tidepool/blob/main/Cargo.lock"),
            "{html}"
        );
        for forbidden in [
            "0.25",
            "confidence",
            "Confidence",
            "did:",
            SELF_ATTESTED_LABEL,
        ] {
            assert!(!html.contains(forbidden), "{forbidden:?} in {html}");
        }
    }

    /// ADR-014 D9: exactly one section carries each promised label, and the
    /// inferred one holds no section of its own.
    #[test]
    fn each_promised_section_appears_exactly_once_and_holds_no_section() {
        let html = found(Inferred::Scanned(vec![philosophy("memory-safety")]));
        for label in [REPO_DETAILS_LABEL, INFERRED_HEADING] {
            assert_eq!(
                html.matches(&format!("aria-label=\"{label}\"")).count(),
                1,
                "{label} in {html}"
            );
        }
        let inferred_start = html
            .find(&format!("aria-label=\"{INFERRED_HEADING}\""))
            .expect("the inferred section");
        let inferred = &html[inferred_start..];
        let inner = &inferred[..inferred.find("</section>").expect("its end")];
        assert!(!inner.contains("<section"), "{inner}");
        assert!(inner.contains("memory-safety"), "{inner}");
    }

    /// ADR-014 D6: a scan that did not finish says so, and never that
    /// nothing was inferred; a finished scan with no match says the
    /// opposite. Both still show the repo's details.
    // bypass: a closed two-way outcome; one page per arm is the universe.
    #[test]
    fn a_failed_scan_and_an_empty_one_are_told_apart() {
        let failed = found(Inferred::Unavailable);
        assert!(failed.contains(SCAN_UNAVAILABLE_NOTICE));
        assert!(!failed.contains(NONE_INFERRED_NOTICE));
        let empty = found(Inferred::Scanned(Vec::new()));
        assert!(empty.contains(NONE_INFERRED_NOTICE));
        assert!(!empty.contains(SCAN_UNAVAILABLE_NOTICE));
        for page in [&failed, &empty] {
            assert!(page.contains("priyaraman/tidepool"));
            assert!(page.contains("120 stars") && page.contains("17 forks"));
            assert!(!page.contains(REPO_NOT_FOUND_HEADING));
        }
    }

    /// ADR-014 D6: each refusal says its own cause, marked as an alert, and
    /// never any of the others' words.
    // bypass: a closed two-variant refusal; one page per arm is the universe.
    #[test]
    fn each_refusal_names_only_its_own_cause() {
        for (refusal, notice, other) in [
            (ScanRefusal::Busy, BUSY_NOTICE, GITHUB_SILENT_NOTICE),
            (
                ScanRefusal::GithubUnreachable,
                GITHUB_SILENT_NOTICE,
                BUSY_NOTICE,
            ),
        ] {
            let html = repo_page_with_nav(
                "priyaraman/tidepool",
                &RepoPageState::Unavailable(refusal),
                NavChrome::Public { current: None },
            );
            assert!(html.contains(notice), "{html}");
            assert!(html.contains(r#"role="alert""#), "{html}");
            for wrong in [other, REPO_NOT_FOUND_HEADING, NONE_INFERRED_NOTICE] {
                assert!(!html.contains(wrong), "{wrong:?} in {html}");
            }
        }
    }

    /// A page that was not found shows nothing of any repo.
    #[test]
    fn a_not_found_page_shows_nothing_of_the_repo() {
        let html = repo_not_found_page_with_nav(NavChrome::Public { current: None });
        assert!(html.contains(REPO_NOT_FOUND_HEADING));
        for leaked in ["tidepool", "dependency-pinning", INFERRED_HEADING] {
            assert!(!html.contains(leaked), "{leaked:?} in {html}");
        }
    }

    proptest! {
        /// ADR-014 D8. Universe: every description and topic text. GitHub
        /// text is escaped, never rendered as markup, and the cached page
        /// renders exactly as the fresh one did.
        #[test]
        fn github_text_is_escaped_and_rendering_is_a_function_of_the_card(
            description in "[ -~]{0,60}",
            topic in "[ -~]{0,20}",
        ) {
            let shown = RepoCard {
                description: Some(format!("<script>{description}</script>")),
                topics: vec![format!("<b>{topic}</b>")],
                ..card(Inferred::Scanned(vec![philosophy("test-driven")]))
            };
            let state = RepoPageState::Found(Box::new(shown.clone()));
            let html = repo_page_with_nav("priyaraman/tidepool", &state, NavChrome::Public { current: None });
            prop_assert!(!html.contains("<script>"), "{}", html);
            prop_assert!(!html.contains("<b>"), "{}", html);
            // The same card, rendered later from the cache, is the same page.
            let again = repo_page_with_nav("PriyaRaman/TidePool", &RepoPageState::Found(Box::new(shown)), NavChrome::Public { current: None });
            prop_assert_eq!(html, again);
            prop_assert!(PUBLIC_SCAN_LIFETIME_SECS > 0);
        }
    }
}
