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
    /// The attributed rows the index served, projected by the pure
    /// [`network_claim_row`](crate::network_claim::network_claim_row) the
    /// public repo page shares (non-`Option` `author_did`, I-AV-2).
    Results(&'a [NetworkClaimRow]),
}

pub struct SearchPageView<'a> {
    pub dimension: &'a str,
    /// What the box reads back. A repo name the public-repo gate did not
    /// confirm never reaches it, so no page of this app carries one
    /// (ADR-016 I-PUB-1).
    pub query_value: &'a str,
    pub viewer_did: Option<&'a str>,
    pub status: SearchStatus<'a>,
    /// The gate left at least one row out (ADR-016 D3).
    pub hidden: bool,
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
                    p { "Enter a philosophy ID, repository (github:owner/repo), or contributor DID." }
                }
                SearchStatus::Unavailable(msg) => {
                    p role="alert" { (msg) }
                }
                SearchStatus::Results(rows) if rows.is_empty() => {
                    @if view.hidden {
                        p role="note" { (SEARCH_HIDDEN_NOTICE) }
                    } @else {
                        p { "No matching claims found." }
                    }
                }
                SearchStatus::Results(rows) => {
                    @for row in rows {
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
                }
            }
            @if view.hidden {
                @match view.status {
                    SearchStatus::Results(rows) if !rows.is_empty() => {
                        p role="note" { (SEARCH_HIDDEN_NOTICE) }
                    }
                    _ => {}
                }
            }
            p { a href="/" { (APP_NAME) } }
        },
    )
}
