//! Philosophies directory (`GET /philosophies`, ADR-012).
//!
//! Pure projection over the canonical embedded philosophy seed vocabulary
//! (`ports::lexicon::philosophy::seeds()`, ADR-059) — zero duplicated names
//! or descriptions, zero I/O, zero `review-store` access.

use maud::html;
use ports::lexicon::philosophy::{object_id, seeds};

use super::*;

/// Path for the public philosophies directory.
pub const PHILOSOPHIES_PATH: &str = "/philosophies";

/// Label for the philosophies directory in navigation and headings.
pub const PHILOSOPHIES_LABEL: &str = "Philosophies";

/// Public philosophies directory (`GET /philosophies`) with public chrome.
pub fn philosophies_page() -> String {
    philosophies_page_with_nav(NavChrome::Public {
        current: Some(NavSection::Philosophies),
    })
}

/// Philosophies directory with explicit navigation chrome (ADR-012).
pub fn philosophies_page_with_nav(nav: NavChrome<'_>) -> String {
    let mut entries = seeds();
    entries.sort_by(|a, b| a.name.cmp(&b.name));

    page_with_nav(
        PHILOSOPHIES_LABEL,
        nav,
        html! {
            h1 {
                (PHILOSOPHIES_LABEL) " "
                span class="summary-count" { "(" (entries.len()) ")" }
            }
            p {
                strong { (entries.len()) " philosophies" }
                " in the shared OpenLore vocabulary used across claims, scrapers, and MCP tools."
            }
            @for entry in &entries {
                @let id = object_id(&entry.name);
                article id=(entry.name) {
                    h2 { (entry.name) }
                    p {
                        code { (id) }
                        " · "
                        a href=(format!("{SEARCH_PATH}?dim=object&q={id}")) { "Search claims" }
                    }
                    p { (entry.description) }
                    @if !entry.aliases.is_empty() {
                        p {
                            strong { "Aliases: " }
                            (entry.aliases.join(", "))
                        }
                    }
                    @if !entry.see_also.is_empty() {
                        p {
                            strong { "See also: " }
                            @for (i, url) in entry.see_also.iter().enumerate() {
                                @if i > 0 { " · " }
                                a href=(url) { (url) }
                            }
                        }
                    }
                }
            }
        },
    )
}
