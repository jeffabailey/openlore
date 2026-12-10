//! UI documentation for connecting and using `openlore-mcp` (ADR-010):
//! inspecting claims made by you, claims about you or repos you own, and
//! updating claims through the two-step preview -> confirm workflow.

use maud::{html, Markup};

use super::*;

pub const MCP_GUIDE_PATH: &str = "/mcp";
pub const MCP_GUIDE_LABEL: &str = "Use with MCP";

/// Reusable MCP quick-reference section embedded on `/settings` and `/mcp`.
pub fn mcp_usage_section(owner_did: Option<&str>, handle: Option<&str>) -> Markup {
    let did_placeholder = owner_did.unwrap_or("did:plc:your-atproto-did");
    let handle_placeholder = handle.unwrap_or("you.bsky.social");
    let config_snippet = format!(
        r#"{{
  "mcpServers": {{
    "openlore": {{
      "command": "openlore-mcp",
      "env": {{
        "OPENLORE_INDEXER_URL": "https://openlore.space",
        "OPENLORE_MCP_AUTH_DID": "{did_placeholder}"
      }}
    }}
  }}
}}"#
    );
    html! {
        section aria-labelledby="mcp-heading" {
            h2 id="mcp-heading" { "Use OpenLore with an AI assistant (MCP)" }
            p {
                "Run " code { "openlore-mcp" } " as a stdio MCP server to inspect claims made by \
                 you, inspect claims made about you or GitHub repos you own, and safely update \
                 your claims with two-step confirmation."
            }
            h3 { "1. Configure your MCP client" }
            pre { code { (config_snippet) } }
            h3 { "2. Look at claims made by you" }
            ul {
                li {
                    code { "get_profile" } " with " code { "handle_or_did: \"" (handle_placeholder) "\"" }
                    " — reads your live published claims directly from your ATProto PDS."
                }
                li {
                    code { "search_claims" } " with " code { "dimension: \"contributor\"" }
                    " and " code { "value: \"" (did_placeholder) "\"" }
                    " — searches your indexed claims across the network."
                }
            }
            h3 { "3. Look at claims made about you or GitHub repos you own" }
            ul {
                li {
                    code { "search_claims" } " with " code { "dimension: \"subject\"" }
                    " and " code { "value: \"github:owner/repo\"" }
                    " — finds all attributed claims targeting your repository or subject URI."
                }
                li {
                    code { "verify_authority" } " with " code { "subject: \"github:owner/repo\"" }
                    " and " code { "author_did" }
                    " — checks whether the claim author is the verified GitHub owner "
                    "(" code { "owner-verified" } ", " code { "unverified-by-owner" } ", or "
                    code { "indeterminate" } ")."
                }
                li {
                    code { "list_philosophies" } " / " code { "show_philosophy" }
                    " — browses the shared OpenLore philosophy vocabulary."
                }
            }
            h3 { "4. Update, counter, or retract claims (two-step preview -> confirm)" }
            p {
                "Every write is two-step. Step 1 returns a take-once " code { "plan_id" }
                ", a SHA-256 " code { "digest" } ", and the exact record without writing anything. \
                 Step 2 calls " code { "confirm_plan(plan_id, expected_digest)" }
                " with your ATProto session authority."
            }
            ul {
                li {
                    strong { "Publish a claim: " }
                    code { "preview_claim(subject, object, confidence)" } " -> "
                    code { "confirm_plan(plan_id, expected_digest)" }
                    " (requires verified GitHub ownership for " code { "github:" } " repos)."
                }
                li {
                    strong { "Counter a claim about you or your repo: " }
                    code { "preview_counter_claim(target_cid, target_author_did, subject, object, reason)" }
                    " -> " code { "confirm_plan(plan_id, expected_digest)" }
                    " (adds a coexisting counter-claim; never overwrites the original)."
                }
                li {
                    strong { "Retract one of your own claims: " }
                    code { "preview_retract_claim(claim_cid, subject, object)" }
                    " -> " code { "confirm_plan(plan_id, expected_digest)" }
                    " (adds an additive retraction record)."
                }
            }
        }
    }
}

/// Public guide page (`GET /mcp`).
pub fn mcp_guide_page(owner_did: Option<&str>, handle: Option<&str>) -> String {
    mcp_guide_page_with_nav(
        owner_did,
        handle,
        NavChrome::Public {
            current: Some(NavSection::Mcp),
        },
    )
}

/// MCP guide page with explicit navigation chrome (ADR-011).
pub fn mcp_guide_page_with_nav(
    owner_did: Option<&str>,
    handle: Option<&str>,
    nav: NavChrome<'_>,
) -> String {
    page_with_nav(
        "Use with MCP",
        nav,
        html! {
            h1 { "OpenLore MCP Server Guide" }
            (mcp_usage_section(owner_did, handle))
            p {
                a href="/" { (APP_NAME) }
                " · "
                a href=(SEARCH_PATH) { "Search network claims" }
                @if owner_did.is_some() {
                    " · "
                    a href="/review" { (BACK_TO_QUEUE) }
                }
            }
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mcp_guide_documents_own_claims_repo_claims_and_two_step_updates() {
        let html = mcp_guide_page(Some("did:plc:priya"), Some("priyaraman.bsky.social"));
        assert!(html.contains("openlore-mcp"));
        assert!(html.contains("did:plc:priya"));
        assert!(html.contains("get_profile"));
        assert!(html.contains("search_claims"));
        assert!(html.contains("verify_authority"));
        assert!(html.contains("preview_claim"));
        assert!(html.contains("preview_counter_claim"));
        assert!(html.contains("preview_retract_claim"));
        assert!(html.contains("confirm_plan"));
    }
}
