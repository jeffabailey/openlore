//! Public "About" page (`GET /about`): succinct, user-friendly overview of what
//! OpenLore is, what it does, and why it is useful. Pure, offline, CSP-clean,
//! aligned with Canzan DESIGN.md.

use maud::html;

use super::*;

/// Path for the public About page.
pub const ABOUT_PATH: &str = "/about";

/// Label for the About page in top navigation and headings.
pub const ABOUT_LABEL: &str = "About";

/// Public About page (`GET /about`) with public chrome.
pub fn about_page() -> String {
    about_page_with_nav(NavChrome::Public {
        current: Some(NavSection::About),
    })
}

/// About page with explicit navigation chrome.
pub fn about_page_with_nav(nav: NavChrome<'_>) -> String {
    let signed_in = matches!(nav, NavChrome::SignedIn { .. });
    page_with_nav(
        ABOUT_LABEL,
        nav,
        html! {
            h1 { "About OpenLore" }
            p {
                "OpenLore helps developers document and share the engineering philosophies behind "
                "their public GitHub repositories — published directly to their own Bluesky / ATProto "
                "account."
            }

            article {
                h2 { "What OpenLore is" }
                p {
                    "An open, user-owned record of how software is built. Instead of burying "
                    "engineering values in scattered READMEs or locking them inside a central "
                    "platform, OpenLore represents them as portable, evidence-backed claims in your "
                    "own ATProto repository."
                }
            }

            article {
                h2 { "What it does" }
                ul {
                    li {
                        strong { "Suggests claims from public repos: " }
                        "Scans the public GitHub repositories you choose and surfaces evidence-backed "
                        "philosophy suggestions (such as memory safety, dependency pinning, or "
                        "test-driven development)."
                    }
                    li {
                        strong { "Keeps you in control: " }
                        "Review, edit, approve, retract, or counter claims. Nothing is ever published "
                        "or posted to Bluesky without your explicit confirmation."
                    }
                    li {
                        strong { "Builds a public profile: " }
                        "Shows your verified repositories and distinct philosophies at your public "
                        "/@handle page, readable by anyone."
                    }
                    li {
                        strong { "Works everywhere: " }
                        "Use the web interface, the openlore CLI, or connect an AI assistant through "
                        "the openlore-mcp server."
                    }
                }
            }

            article {
                h2 { "Why it's useful" }
                ul {
                    li {
                        strong { "You own your data: " }
                        "Claims live in your personal ATProto PDS, not a proprietary database."
                    }
                    li {
                        strong { "Verifiable and transparent: " }
                        "Every claim cites public evidence and clearly separates owner-verified "
                        "repositories from third-party observations."
                    }
                    li {
                        strong { "Easy to explore: " }
                        "Discover projects and contributors who share your engineering practices "
                        "across the open network."
                    }
                }
            }

            p {
                a href=(PHILOSOPHIES_PATH) { "Browse philosophies" }
                " · "
                a href=(SEARCH_PATH) { "Search claims" }
                " · "
                a href=(MCP_GUIDE_PATH) { (MCP_GUIDE_LABEL) }
                @if signed_in {
                    " · "
                    a href="/review" { (BACK_TO_QUEUE) }
                } @else {
                    " · "
                    a href="/" { "Sign in" }
                }
            }
        },
    )
}
