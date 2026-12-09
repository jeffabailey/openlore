//! `openlore-mcp` stdio JSON-RPC 2.0 entry point (ADR-010).

#![forbid(unsafe_code)]

use std::sync::Arc;

use adapter_atproto_did::IdentityLookup;
use adapter_atproto_ingest::AtProtoIngestAdapter;
use adapter_github::GithubAdapter;
use adapter_index_query::HttpIndexQueryAdapter;
use openlore_mcp::plans::AuthContext;
use openlore_mcp::{McpPorts, McpServer};
use ports::net_policy::TransportPolicy;
use ports::IndexQueryPort;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let indexer_url = std::env::var("OPENLORE_INDEXER_URL")
        .ok()
        .filter(|s| !s.trim().is_empty());
    let github_base = std::env::var("OPENLORE_GITHUB_API_BASE")
        .unwrap_or_else(|_| "https://api.github.com".to_string());
    let github_token = std::env::var("GITHUB_TOKEN").unwrap_or_default();
    let plc_url =
        std::env::var("OPENLORE_PLC_URL").unwrap_or_else(|_| "https://plc.directory".to_string());
    let handle_resolver = std::env::var("OPENLORE_HANDLE_RESOLVER_URL")
        .unwrap_or_else(|_| "https://bsky.social".to_string());

    let auth = match std::env::var("OPENLORE_MCP_AUTH_DID")
        .ok()
        .filter(|s| !s.trim().is_empty())
    {
        Some(owner_did) => AuthContext::Atproto { owner_did },
        None => AuthContext::Unauthenticated,
    };

    let ports = McpPorts {
        index_query: indexer_url
            .map(|url| Arc::new(HttpIndexQueryAdapter::for_url(url)) as Arc<dyn IndexQueryPort>),
        identity: Arc::new(IdentityLookup::guarded_for_sign_in(
            &handle_resolver,
            &plc_url,
            TransportPolicy::HttpsPublicOnly,
        )),
        repos: Arc::new(AtProtoIngestAdapter::guarded_for_page_loads(
            "",
            TransportPolicy::HttpsPublicOnly,
        )),
        github: Arc::new(GithubAdapter::with_token(&github_base, &github_token)),
        pds_write: None,
    };

    let server = McpServer::new(ports, auth);
    let stdin = tokio::io::stdin();
    let mut stdout = tokio::io::stdout();
    let mut lines = BufReader::new(stdin).lines();

    while let Some(line) = lines.next_line().await? {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let response = match serde_json::from_str::<serde_json::Value>(trimmed) {
            Ok(req) => server.handle_request(&req).await,
            Err(err) => serde_json::json!({
                "jsonrpc": "2.0",
                "id": null,
                "error": { "code": -32700, "message": format!("Parse error: {err}") }
            }),
        };
        let mut out = serde_json::to_string(&response)?;
        out.push('\n');
        stdout.write_all(out.as_bytes()).await?;
        stdout.flush().await?;
    }
    Ok(())
}
