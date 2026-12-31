//! Public network search view (`GET /search`, ADR-009): queries the
//! configured indexer over read-only HTTP XRPC, preserves per-author
//! attribution (I-AV-2), and degrades softly when the indexer is unset or
//! unreachable.

use maud::html;

use super::*;

pub const SEARCH_PATH: &str = "/search";

pub const SEARCH_UNAVAILABLE_NOTICE: &str =
    "Network search is temporarily unavailable; live /@handle profiles still work.";

/// ADR-016 D3: what the page says instead of the rows the public-repo gate
/// left out. It names no repo and counts none: a number per repo would say
/// how many claims a private repo carries.
pub const SEARCH_HIDDEN_NOTICE: &str =
    "Some results are hidden because their repos are not public or could not be checked.";

/// An answer with no rows, when nothing was hidden and somebody or something
/// was there to look for.
pub const NO_MATCHES: &str = "No matching claims found.";

/// What the empty box offers, in the forms a person really types
/// (ADR-009 S2 to S5).
pub const SEARCH_HELP: &str = "Type a philosophy, a repository as owner/repo \
or as any GitHub address, a person as a DID, a handle, a Bluesky profile \
address or a GitHub login, or one claim as its at:// address.";

/// The directory did not answer, so nothing could be checked (S7). Never
/// "no matching claims": an unchecked search is not an empty one.
pub const SEARCH_DIRECTORY_UNAVAILABLE: &str =
    "The Bluesky directory could not be reached, so this search was not checked. Try again shortly.";

/// GitHub did not answer the profile read (S7).
pub const SEARCH_GITHUB_UNAVAILABLE: &str =
    "GitHub could not be reached, so this search was not checked. Try again shortly.";

/// What ONE GitHub profile says (ADR-009 S4). GitHub's side alone is
/// evidence that the profile SAYS so, never that the person agreed to it,
/// so the sentence names whose profile said it.
pub fn profile_links_to(login: &str, subject: &str) -> String {
    format!("The GitHub profile {login} links to {subject}.")
}

/// The one plain sentence a nobody gets (S7): each case reads differently
/// with the typed text taken out, because each is a different answer.
pub fn nothing_said(nothing: &SearchNothing) -> String {
    match nothing {
        SearchNothing::NobodyHasTheHandle(handle) => {
            format!("No account holds the handle {handle}.")
        }
        SearchNothing::GithubKnowsNoAccount(login) => {
            format!("GitHub serves no account named {login}.")
        }
        SearchNothing::ProfileNamesNobody(login) => format!(
            "The GitHub profile {login} names no DID and links to no Bluesky profile, so it \
             leads to nobody here."
        ),
    }
}

/// What a person can search by: the `dim` value, its name in the menu, and
/// an example the empty box shows. The page is served with the example of the
/// chosen dimension, and [`SEARCH_SCRIPT`] shows another one's when the menu
/// changes.
const DIMENSIONS: [(&str, &str, &str); 3] = [
    (
        "object",
        "Philosophy (object)",
        "org.openlore.philosophy.test-driven",
    ),
    ("subject", "Repository / Subject", "github:owner/repo"),
    (
        "contributor",
        "Contributor (DID)",
        "did:plc:ewvi7nxzyoun6zhxrhs64oiz",
    ),
];

/// The example for a dimension. An unknown one shows the first, as the menu
/// does.
fn example_of(dimension: &str) -> &'static str {
    DIMENSIONS
        .iter()
        .find(|(value, _, _)| *value == dimension)
        .unwrap_or(&DIMENSIONS[0])
        .2
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchStatus<'a> {
    Idle,
    Unavailable(&'a str),
    /// What ONE search answered, as the pure
    /// [`findings`](crate::search_query::findings) decided it: the rows, the
    /// ways on, the profile evidence and the nobody case TOGETHER, so the
    /// page cannot be told two things that contradict each other.
    Answered(&'a SearchFindings),
}

pub struct SearchPageView<'a> {
    /// The dimension the menu shows as chosen: the one that was SEARCHED
    /// (S6), which for an answered search is the findings' own.
    pub dimension: &'a str,
    /// What the box reads back. A repo name the public-repo gate did not
    /// confirm never reaches it, so no page of this app carries one
    /// (ADR-016 I-PUB-1).
    pub query_value: &'a str,
    pub viewer_did: Option<&'a str>,
    pub status: SearchStatus<'a>,
}

pub fn search_page(view: &SearchPageView<'_>) -> String {
    search_page_with_nav(
        view,
        NavChrome::Public {
            current: Some(NavSection::Search),
        },
    )
}

/// Network search page with explicit navigation chrome (ADR-011).
pub fn search_page_with_nav(view: &SearchPageView<'_>, nav: NavChrome<'_>) -> String {
    page_with_nav(
        "Search claims",
        nav,
        html! {
            h1 { "Search network claims" }
            form method="get" action=(SEARCH_PATH) {
                label for="dim" { "Dimension" }
                select id="dim" name="dim" {
                    @for (dimension, label, example) in DIMENSIONS {
                        option value=(dimension) data-example=(example) selected[view.dimension == dimension] { (label) }
                    }
                }
                label for="q" { "Value" }
                input id="q" name="q" type="text" value=(view.query_value) placeholder=(example_of(view.dimension)) required;
                button type="submit" { "Search" }
            }
            script src="/assets/search.js" {}
            @match view.status {
                SearchStatus::Idle => {
                    p { (SEARCH_HELP) }
                }
                SearchStatus::Unavailable(msg) => {
                    p role="alert" { (msg) }
                }
                SearchStatus::Answered(found) => {
                    @for (login, subject) in &found.links_to {
                        p role="note" { (profile_links_to(login, subject)) }
                    }
                    @for row in &found.rows {
                        article {
                            h2 { (claim_headline_opening_page(&row.subject, &row.object)) }
                            p {
                                "Author: "
                                a href=(format!("/@{}", row.author_did)) { (row.author_did) }
                                " · Confidence " (confidence_with_bucket(row.confidence_bp))
                                @if row.is_counter { " · counter-claim" }
                            }
                            @if view.viewer_did != Some(row.author_did.as_str()) {
                                p {
                                    a href=(format!("{COUNTER_PATH}?target={}&author={}", row.cid, row.author_did)) {
                                        (COUNTER_CLAIM_LABEL)
                                    }
                                }
                            }
                        }
                    }
                    @if let Some(nothing) = &found.nothing {
                        p { (nothing_said(nothing)) }
                    }
                    @if found.rows.is_empty() && found.nothing.is_none() && !found.hidden {
                        p { (NO_MATCHES) }
                    }
                    @for way_on in &found.ways_on {
                        @match way_on {
                            SearchWayOn::Repo { path, full_name } => {
                                p {
                                    "What OpenLore reads in the repo itself: "
                                    a href=(path) { (full_name) }
                                }
                            }
                            SearchWayOn::Profile { path, subject } => {
                                p {
                                    "Their profile reads their account live: "
                                    a href=(path) { (subject) }
                                }
                            }
                        }
                    }
                    @if found.hidden {
                        p role="note" { (SEARCH_HIDDEN_NOTICE) }
                    }
                }
            }
            p { a href="/" { (APP_NAME) } }
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page_of(found: &SearchFindings) -> String {
        search_page(&SearchPageView {
            dimension: found.dimension,
            query_value: "",
            viewer_did: None,
            status: SearchStatus::Answered(found),
        })
    }

    /// ADR-009 S7: a link to the profile is the way on, not the answer.
    #[test]
    fn a_person_without_claims_is_said_to_have_none_here() {
        let profile = SearchWayOn::Profile {
            path: "/@did:plc:priya".to_string(),
            subject: "did:plc:priya".to_string(),
        };
        let found = SearchFindings {
            dimension: "contributor",
            ways_on: vec![profile],
            ..SearchFindings::default()
        };
        assert!(page_of(&found).contains(NO_MATCHES));
    }

    /// ADR-009 S7, ADR-016 D3: claims that are hidden are not "no claims".
    #[test]
    fn a_repo_whose_claims_are_hidden_is_not_said_to_have_none() {
        let way_on = SearchWayOn::Repo {
            path: "/repo/lumenforge/harborlight".to_string(),
            full_name: "lumenforge/harborlight".to_string(),
        };
        let mut found = SearchFindings {
            dimension: "subject",
            ways_on: vec![way_on],
            ..SearchFindings::default()
        };
        assert!(page_of(&found).contains(NO_MATCHES));
        found.hidden = true;
        let page = page_of(&found);
        assert!(!page.contains(NO_MATCHES), "{page}");
        assert!(page.contains(SEARCH_HIDDEN_NOTICE), "{page}");
        assert!(page.contains("/repo/lumenforge/harborlight"), "{page}");
    }
}
