//! The public repo page (ADR-014): what one public GitHub repo is, and what
//! OpenLore inferred from its public signals. No claim, no author, no
//! confidence appears in the inferred section — an inference is not a claim
//! (D7), and the page's own words say so.

use maud::{html, Markup};

use super::*;
use crate::repo_page::{
    Contributors, Inferred, InferredPhilosophy, RepoCard, RepoClaims, RepoPageState, ScanRefusal,
};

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

/// The people section's heading and label (ADR-014 D9).
pub const PEOPLE_HEADING: &str = "People";

/// What the people section says instead of attaching a philosophy to one of
/// them: an inference is nobody's belief (ADR-014 §7).
pub const PEOPLE_NOTICE: &str =
    "Who GitHub says writes the code, and who published a claim about it. \
     The two lists are not matched to each other.";

/// The contributors sub-heading inside the people section.
pub const CONTRIBUTORS_HEADING: &str = "Contributors";

/// The claim-authors sub-heading inside the people section.
pub const CLAIM_AUTHORS_HEADING: &str = "Claim authors";

/// GitHub listed them, and after the bots nobody is left.
pub const NO_CONTRIBUTORS_NOTICE: &str = "No contributors to show";

/// GitHub's own answer that it will not list them (ADR-014 D6).
pub const CONTRIBUTORS_NOT_LISTED_NOTICE: &str = "GitHub does not list contributors for this repo";

/// The contributor read did not come back. Never "none" (ADR-014 D6).
pub const CONTRIBUTORS_UNAVAILABLE_NOTICE: &str = "Contributors are unavailable right now";

/// The published claims section's heading and label (ADR-014 D9).
pub const PUBLISHED_CLAIMS_HEADING: &str = "Published claims";

/// The index answered, and nobody has published a claim about the repo.
pub const NO_PUBLISHED_CLAIMS_NOTICE: &str = "No published claims about this repo";

/// The index did not answer. Never "nobody has claimed anything" (D6).
pub const CLAIMS_UNAVAILABLE_NOTICE: &str = "Published claims are unavailable right now";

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
                    p class="github-profile-provenance" { "From GitHub (live · public data)" }
                    p { a href=(card.html_url) { "View on GitHub" } }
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
                ul class="chip-list" aria-label="Topics" {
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
/// When the scan read only part of the repo's files, the section says so:
/// a reader who sees fewer philosophies than they expect is owed the reason
/// (ADR-015 D3).
fn inferred_section(inferred: &Inferred, scan_notice: Option<&'static str>) -> Markup {
    html! {
        section aria-label=(INFERRED_HEADING) {
            h2 { (INFERRED_HEADING) }
            p { (NOBODY_CLAIMED_NOTICE) }
            @if let Some(notice) = scan_notice {
                p role="status" { (notice) }
            }
            @match inferred {
                Inferred::Unavailable => p role="status" { (SCAN_UNAVAILABLE_NOTICE) },
                Inferred::Scanned(philosophies) if philosophies.is_empty() => {
                    p { (NONE_INFERRED_NOTICE) }
                },
                Inferred::Scanned(philosophies) => {
                    div class="profile-summary" {
                        @for philosophy in philosophies {
                            (inferred_row(philosophy))
                        }
                    }
                },
            }
        }
    }
}

/// The contributors GitHub answered with, each linking to their own GitHub
/// page. A contributor carries their login and their commits and NOTHING
/// else: no philosophy is ever attached to a person (ADR-014 §7).
fn contributors_card(contributors: &Contributors) -> Markup {
    html! {
        div class="summary-card" {
            h3 { (CONTRIBUTORS_HEADING) }
            @match contributors {
                Contributors::Unavailable => p role="status" { (CONTRIBUTORS_UNAVAILABLE_NOTICE) },
                Contributors::NotListedByGithub => p { (CONTRIBUTORS_NOT_LISTED_NOTICE) },
                Contributors::Listed(people) if people.is_empty() => {
                    p { (NO_CONTRIBUTORS_NOTICE) }
                },
                Contributors::Listed(people) => {
                    ul {
                        @for person in people {
                            li {
                                a href=(format!("https://github.com/{}", person.login)) { (person.login) }
                                " · " (person.contributions) @if person.contributions == 1 { " commit" } @else { " commits" }
                            }
                        }
                    }
                },
            }
        }
    }
}

/// The people who published a claim about the repo, each linking to their
/// own OpenLore page. No GitHub login is guessed from a DID, and no DID
/// from a login (ADR-014 §1).
fn claim_authors_card(authors: &[&str]) -> Markup {
    html! {
        div class="summary-card" {
            h3 { (CLAIM_AUTHORS_HEADING) }
            ul {
                @for did in authors {
                    li { a href=(format!("/@{did}")) { (did) } }
                }
            }
        }
    }
}

/// The people section: ONE section, with no section inside it (ADR-014 D9).
/// The claim authors show only when there are any; the published claims
/// section below already says why there are none.
fn people_section(contributors: &Contributors, claims: &RepoClaims) -> Markup {
    let authors = claims.authors();
    html! {
        section aria-label=(PEOPLE_HEADING) {
            h2 { (PEOPLE_HEADING) }
            p { (PEOPLE_NOTICE) }
            div class="profile-summary" {
                (contributors_card(contributors))
                @if !authors.is_empty() {
                    (claim_authors_card(&authors))
                }
            }
        }
    }
}

/// One published claim: its author, its confidence, and whether it answers
/// another claim. Unlike an inference, a claim has all three (ADR-014 D7).
fn claim_article(claim: &NetworkClaimRow) -> Markup {
    html! {
        article {
            h3 { (philosophy_slug(&claim.object)) }
            p {
                "Author: "
                a href=(format!("/@{}", claim.author_did)) { (claim.author_did) }
                " · Confidence " (confidence_with_bucket(claim.confidence_bp))
                @if claim.is_counter { " · counter-claim" }
            }
        }
    }
}

/// The published claims section: ONE section, with no section inside it
/// (ADR-014 D9). It needs no GitHub answer, so it shows even when the rest
/// of the page could not be read.
fn claims_section(claims: &RepoClaims) -> Markup {
    html! {
        section aria-label=(PUBLISHED_CLAIMS_HEADING) {
            h2 { (PUBLISHED_CLAIMS_HEADING) }
            @match claims {
                RepoClaims::Unavailable => p role="status" { (CLAIMS_UNAVAILABLE_NOTICE) },
                RepoClaims::Listed(rows) if rows.is_empty() => {
                    p { (NO_PUBLISHED_CLAIMS_NOTICE) }
                },
                RepoClaims::Listed(rows) => {
                    @for claim in rows {
                        (claim_article(claim))
                    }
                },
            }
        }
    }
}

/// What one visitor's view of the page holds (ADR-014 D6).
pub struct RepoPageView<'a> {
    /// The repo the visitor asked for, as GitHub spells it — `None` when
    /// the public-repo gate did not confirm that name. A page NEVER prints
    /// a name the gate did not confirm, its title and its links included
    /// (ADR-016 D3, I-PUB-1).
    pub requested: Option<&'a str>,
    /// What GitHub gave, or why it gave nothing.
    pub state: &'a RepoPageState,
    /// The claims, read live on EVERY view: they are never cached, so a
    /// page served from the cache still shows a claim published a moment
    /// ago (ADR-014 D7).
    pub claims: &'a RepoClaims,
}

/// ADR-016 D3: the heading of a page whose repo the gate did not confirm.
/// It names no repo, so a private name cannot reach a title or a preview.
pub const REPO_UNNAMED_HEADING: &str = "Repository";

/// The public repo page (ADR-014 D6): the repo's details, what was inferred
/// from its public signals, its people and the claims published about it —
/// or, when GitHub could not be asked, the claims alone.
pub fn repo_page_with_nav(view: &RepoPageView<'_>, nav: NavChrome<'_>) -> String {
    let title = match view.state {
        RepoPageState::Found(card) => card.full_name.clone(),
        RepoPageState::Unavailable(_) => view
            .requested
            .map_or_else(|| REPO_UNNAMED_HEADING.to_string(), str::to_string),
    };
    let requested = view.requested;
    page_with_nav(
        &title,
        nav,
        html! {
            h1 { (title) }
            @match view.state {
                RepoPageState::Found(card) => {
                    (details_section(card))
                    (inferred_section(&card.inferred, card.scan_notice))
                    (people_section(&card.contributors, view.claims))
                    (claims_section(view.claims))
                },
                RepoPageState::Unavailable(refusal) => {
                    p role="alert" { (refusal_notice(*refusal)) }
                    @if let Some(requested) = requested {
                        p { a href=(format!("https://github.com/{requested}")) { "See the repo on GitHub" } }
                    }
                    (claims_section(view.claims))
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
    use crate::repo_page::InferredSignal;
    use proptest::prelude::*;

    fn card(inferred: Inferred) -> RepoCard {
        card_of(inferred, Contributors::Listed(Vec::new()))
    }

    fn card_of(inferred: Inferred, contributors: Contributors) -> RepoCard {
        RepoCard {
            scan_notice: None,
            contributors,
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

    fn page_of(state: &RepoPageState, claims: &RepoClaims) -> String {
        repo_page_with_nav(
            &RepoPageView {
                requested: Some("priyaraman/tidepool"),
                state,
                claims,
            },
            NavChrome::Public { current: None },
        )
    }

    fn found(inferred: Inferred) -> String {
        page_of(
            &RepoPageState::Found(Box::new(card(inferred))),
            &RepoClaims::Listed(Vec::new()),
        )
    }

    fn claim(
        author_did: &str,
        object: &str,
        confidence_bp: u16,
        is_counter: bool,
    ) -> NetworkClaimRow {
        NetworkClaimRow {
            cid: format!("bafy{author_did}{object}"),
            author_did: author_did.to_string(),
            subject: "github:priyaraman/tidepool".to_string(),
            object: format!("org.openlore.philosophy.{object}"),
            confidence_bp,
            is_counter,
        }
    }

    fn ranked(login: &str, contributions: u64) -> ports::RankedContributor {
        ports::RankedContributor {
            login: login.to_string(),
            github_user_id: 5_310_002,
            rank: 1,
            contributions,
        }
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
        let html = page_of(
            &RepoPageState::Found(Box::new(card_of(
                Inferred::Scanned(vec![philosophy("memory-safety")]),
                Contributors::Listed(vec![ranked("dvolkov", 40)]),
            ))),
            &RepoClaims::Listed(vec![claim(
                "did:plc:dmitri",
                "reproducible-builds",
                8_500,
                false,
            )]),
        );
        for label in [
            REPO_DETAILS_LABEL,
            INFERRED_HEADING,
            PEOPLE_HEADING,
            PUBLISHED_CLAIMS_HEADING,
        ] {
            let marker = format!("aria-label=\"{label}\"");
            assert_eq!(html.matches(&marker).count(), 1, "{label} in {html}");
            let from = &html[html.find(&marker).expect("the section")..];
            let inner = &from[..from.find("</section>").expect("its end")];
            assert!(!inner.contains("<section"), "{label}: {inner}");
        }
    }

    /// ADR-014 D9: each answer about the contributors has its own words, and
    /// never any of the others'. A failed read is never "none", and GitHub's
    /// own refusal to list them is never a failure.
    // bypass: a closed three-way outcome; one page per arm IS the universe.
    #[test]
    fn each_contributor_outcome_says_only_its_own_words() {
        for (contributors, notice) in [
            (Contributors::Unavailable, CONTRIBUTORS_UNAVAILABLE_NOTICE),
            (
                Contributors::NotListedByGithub,
                CONTRIBUTORS_NOT_LISTED_NOTICE,
            ),
            (Contributors::Listed(Vec::new()), NO_CONTRIBUTORS_NOTICE),
        ] {
            let html = page_of(
                &RepoPageState::Found(Box::new(card_of(
                    Inferred::Scanned(Vec::new()),
                    contributors.clone(),
                ))),
                &RepoClaims::Listed(Vec::new()),
            );
            assert!(html.contains(notice), "{contributors:?}: {html}");
            for wrong in [
                CONTRIBUTORS_UNAVAILABLE_NOTICE,
                CONTRIBUTORS_NOT_LISTED_NOTICE,
                NO_CONTRIBUTORS_NOTICE,
            ]
            .into_iter()
            .filter(|other| *other != notice)
            {
                assert!(!html.contains(wrong), "{contributors:?}: {wrong:?}");
            }
        }
        let listed = page_of(
            &RepoPageState::Found(Box::new(card_of(
                Inferred::Scanned(Vec::new()),
                Contributors::Listed(vec![ranked("dvolkov", 40)]),
            ))),
            &RepoClaims::Listed(Vec::new()),
        );
        assert!(listed.contains("https://github.com/dvolkov"), "{listed}");
        assert!(listed.contains("40 commits"), "{listed}");
    }

    /// ADR-014 D7: a published claim names its author, its confidence and,
    /// where it applies, that it answers another claim; an index that said
    /// nothing is never shown as nobody having claimed anything.
    #[test]
    fn a_published_claim_names_its_author_and_a_silent_index_names_itself() {
        let claims = RepoClaims::Listed(vec![
            claim("did:plc:dmitri", "reproducible-builds", 8_500, false),
            claim("did:plc:aisha", "reproducible-builds", 3_000, true),
        ]);
        let html = page_of(
            &RepoPageState::Found(Box::new(card(Inferred::Scanned(Vec::new())))),
            &claims,
        );
        assert_eq!(html.matches("<article>").count(), 2, "{html}");
        for shown in [
            "/@did:plc:dmitri",
            "/@did:plc:aisha",
            "0.85",
            "0.30",
            "counter-claim",
        ] {
            assert!(html.contains(shown), "{shown:?} in {html}");
        }
        // Both authors are named once among the people, in sorted order.
        let people = &html[html
            .find(&format!("aria-label=\"{PEOPLE_HEADING}\""))
            .expect("the people section")..];
        let people = &people[..people.find("</section>").expect("its end")];
        assert!(
            people.find("did:plc:aisha") < people.find("did:plc:dmitri"),
            "{people}"
        );
        let silent = page_of(
            &RepoPageState::Found(Box::new(card(Inferred::Scanned(Vec::new())))),
            &RepoClaims::Unavailable,
        );
        assert!(silent.contains(CLAIMS_UNAVAILABLE_NOTICE), "{silent}");
        assert!(!silent.contains(NO_PUBLISHED_CLAIMS_NOTICE), "{silent}");
        let empty = page_of(
            &RepoPageState::Found(Box::new(card(Inferred::Scanned(Vec::new())))),
            &RepoClaims::Listed(Vec::new()),
        );
        assert!(empty.contains(NO_PUBLISHED_CLAIMS_NOTICE), "{empty}");
        assert!(!empty.contains(CLAIMS_UNAVAILABLE_NOTICE), "{empty}");
        // Nobody published a claim, so nobody is named as a claim author.
        assert!(!empty.contains(CLAIM_AUTHORS_HEADING), "{empty}");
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
            let html = page_of(
                &RepoPageState::Unavailable(refusal),
                &RepoClaims::Listed(vec![claim(
                    "did:plc:dmitri",
                    "reproducible-builds",
                    8_500,
                    false,
                )]),
            );
            assert!(html.contains(notice), "{html}");
            assert!(html.contains(r#"role="alert""#), "{html}");
            for wrong in [other, REPO_NOT_FOUND_HEADING, NONE_INFERRED_NOTICE] {
                assert!(!html.contains(wrong), "{wrong:?} in {html}");
            }
            // ADR-014 D6: the claims need no GitHub answer, so they show —
            // and nothing that does need one is even labelled.
            assert!(html.contains("reproducible-builds"), "{html}");
            assert!(html.contains("/@did:plc:dmitri"), "{html}");
            assert_eq!(
                html.matches(&format!("aria-label=\"{PUBLISHED_CLAIMS_HEADING}\""))
                    .count(),
                1,
                "{html}"
            );
            for absent in [REPO_DETAILS_LABEL, INFERRED_HEADING, PEOPLE_HEADING] {
                assert!(
                    !html.contains(&format!("aria-label=\"{absent}\"")),
                    "{absent:?} needs GitHub: {html}"
                );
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
            let claims = RepoClaims::Listed(Vec::new());
            let state = RepoPageState::Found(Box::new(shown.clone()));
            let html = page_of(&state, &claims);
            prop_assert!(!html.contains("<script>"), "{}", html);
            prop_assert!(!html.contains("<b>"), "{}", html);
            // The same card, rendered later from the cache, is the same page.
            let again = repo_page_with_nav(
                &RepoPageView {
                    requested: Some("PriyaRaman/TidePool"),
                    state: &RepoPageState::Found(Box::new(shown)),
                    claims: &claims,
                },
                NavChrome::Public { current: None },
            );
            prop_assert_eq!(html, again);
        }
    }
}
