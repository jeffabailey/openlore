//! `openlore-mcp` — the SIXTH composition root (ADR-010).
//!
//! Exposes OpenLore discovery (Slice M1) and two-step preview->confirm claim
//! management (Slice M2) over MCP JSON-RPC 2.0.
//!
//! Enforces every OpenLore invariant:
//! - Read-only network search via `IndexQueryPort` (`adapter-index-query`, ADR-009),
//!   preserving per-author attribution (I-AV-2) and degrading softly on outage.
//! - Live PDS profile reads via `IdentityLookupPort` + `RepoListingPort`.
//! - Three-state authority inspection (`owner-verified` / `unverified-by-owner` /
//!   `indeterminate`) via `GithubPort` + `claim_domain`.
//! - Mandatory two-step `preview_*` -> `confirm_plan(plan_id, expected_digest)`
//!   for all PDS writes, requiring `AuthContext::Atproto` and fresh owner-only
//!   `SigningPermit` for `github:` subjects.

#![forbid(unsafe_code)]

pub mod plans;

use std::sync::{Arc, Mutex};

use chrono::Utc;
use claim_domain::authority::{requirement, ClaimShape, Requirement};
use claim_domain::identity_link::{
    bio_proves, check_link_with_social, handles_to_resolve, resolution_of, CheckVerdict,
    GithubObservation, HandleResolution, SocialRead,
};
use claim_domain::{Did, CLAIM_COLLECTION};
use lexicon::philosophy;
use ports::{
    GithubPort, IdentityLookupError, IdentityLookupPort, IndexQueryPort, RepoListingPort,
    SearchDimension,
};
use serde_json::{json, Value};

use crate::plans::{
    build_counter_plan, build_publish_plan, build_retract_plan, AuthContext, CounterPlanRequest,
    McpPlanKind, PendingPlanStore, PlanRefusal,
};

/// Minimal write port for MCP confirmed PDS record creation (create-only,
/// additive, never overwrites or deletes).
#[async_trait::async_trait]
pub trait McpPdsWritePort: Send + Sync {
    async fn create_claim_record(
        &self,
        owner_did: &str,
        rkey: &str,
        record: &Value,
    ) -> Result<String, String>;
}

/// Ports wired into the MCP server.
pub struct McpPorts {
    pub index_query: Option<Arc<dyn IndexQueryPort>>,
    pub identity: Arc<dyn IdentityLookupPort>,
    pub repos: Arc<dyn RepoListingPort>,
    pub github: Arc<dyn GithubPort>,
    pub pds_write: Option<Arc<dyn McpPdsWritePort>>,
}

/// Stateful MCP JSON-RPC 2.0 server holding one session's `AuthContext` and
/// take-once `PendingPlanStore`.
pub struct McpServer {
    ports: McpPorts,
    auth: AuthContext,
    plans: Mutex<PendingPlanStore>,
}

impl McpServer {
    pub fn new(ports: McpPorts, auth: AuthContext) -> Self {
        Self {
            ports,
            auth,
            plans: Mutex::new(PendingPlanStore::default()),
        }
    }

    /// Handle one JSON-RPC 2.0 request object and return its JSON-RPC 2.0 response.
    pub async fn handle_request(&self, req: &Value) -> Value {
        let id = req.get("id").cloned().unwrap_or(Value::Null);
        let method = req.get("method").and_then(|v| v.as_str()).unwrap_or("");
        match method {
            "initialize" => json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": {
                    "protocolVersion": "2024-11-05",
                    "capabilities": { "tools": {} },
                    "serverInfo": { "name": "openlore-mcp", "version": env!("CARGO_PKG_VERSION") }
                }
            }),
            "tools/list" => json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": { "tools": tool_definitions() }
            }),
            "tools/call" => {
                let params = req.get("params").cloned().unwrap_or(Value::Null);
                let name = params.get("name").and_then(|v| v.as_str()).unwrap_or("");
                let args = params
                    .get("arguments")
                    .cloned()
                    .unwrap_or_else(|| json!({}));
                let result = self.call_tool(name, &args).await;
                json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "result": result
                })
            }
            _ => json!({
                "jsonrpc": "2.0",
                "id": id,
                "error": { "code": -32601, "message": format!("Method not found: {method}") }
            }),
        }
    }

    async fn call_tool(&self, name: &str, args: &Value) -> Value {
        match name {
            "list_philosophies" => tool_ok(self.tool_list_philosophies()),
            "show_philosophy" => self.tool_show_philosophy(args),
            "search_claims" => self.tool_search_claims(args).await,
            "get_profile" => self.tool_get_profile(args).await,
            "verify_authority" => self.tool_verify_authority(args).await,
            "preview_claim" => self.tool_preview_claim(args).await,
            "preview_counter_claim" => self.tool_preview_counter_claim(args),
            "preview_retract_claim" => self.tool_preview_retract_claim(args),
            "confirm_plan" => self.tool_confirm_plan(args).await,
            _ => tool_err(PlanRefusal {
                code: "unknown_tool",
                what_failed: format!("Unknown tool: {name}"),
                why: "The requested tool is not registered on openlore-mcp.".to_string(),
                how_to_fix: "Call tools/list to inspect supported tools.".to_string(),
            }),
        }
    }

    fn tool_list_philosophies(&self) -> Value {
        let items: Vec<Value> = philosophy::seeds()
            .iter()
            .map(|s| {
                json!({
                    "name": s.name,
                    "object": philosophy::object_id(&s.name),
                    "description": s.description,
                })
            })
            .collect();
        json!({ "philosophies": items })
    }

    fn tool_show_philosophy(&self, args: &Value) -> Value {
        let key = str_arg(args, "key");
        match philosophy::find(key) {
            Some(seed) => tool_ok(json!({
                "name": seed.name,
                "object": philosophy::object_id(&seed.name),
                "description": seed.description,
                "aliases": seed.aliases,
                "seeAlso": seed.see_also,
            })),
            None => tool_err(PlanRefusal {
                code: "philosophy_not_found",
                what_failed: format!("Philosophy not found: {key}"),
                why: "No embedded philosophy seed matches that name or object ID.".to_string(),
                how_to_fix: "Call list_philosophies to see available philosophy IDs.".to_string(),
            }),
        }
    }

    async fn tool_search_claims(&self, args: &Value) -> Value {
        let Some(client) = &self.ports.index_query else {
            return tool_err(PlanRefusal {
                code: "indexer_unconfigured",
                what_failed: "Network search is unavailable".to_string(),
                why: "OPENLORE_INDEXER_URL is not configured on this MCP server.".to_string(),
                how_to_fix: "Set OPENLORE_INDEXER_URL or use get_profile for live PDS reads."
                    .to_string(),
            });
        };
        let dim = match str_arg(args, "dimension") {
            "subject" => SearchDimension::Subject,
            "contributor" => SearchDimension::Contributor,
            _ => SearchDimension::Object,
        };
        let value = str_arg(args, "value");
        match client.search(dim, value, None).await {
            Ok(raw) => {
                let results: Vec<Value> = raw
                    .results
                    .into_iter()
                    .map(|r| {
                        json!({
                            "author_did": r.author_did.0,
                            "cid": r.cid.0,
                            "subject": r.subject,
                            "predicate": r.predicate,
                            "object": r.object,
                            "confidence": r.confidence,
                        })
                    })
                    .collect();
                tool_ok(json!({
                    "results": results,
                    "distinct_author_count": raw.distinct_author_count,
                }))
            }
            Err(_) => tool_err(PlanRefusal {
                code: "indexer_unreachable",
                what_failed: "Network indexer unreachable".to_string(),
                why: "The configured HTTP XRPC indexer did not answer within timeout.".to_string(),
                how_to_fix: "Retry shortly or use get_profile for direct live PDS reads."
                    .to_string(),
            }),
        }
    }

    async fn tool_get_profile(&self, args: &Value) -> Value {
        let target = str_arg(args, "handle_or_did")
            .trim()
            .trim_start_matches('@');
        let resolved = if target.starts_with("did:") {
            self.ports.identity.resolve_did(target).await
        } else {
            self.ports.identity.resolve_identity(target).await
        };
        let identity = match resolved {
            Ok(id) => id,
            Err(_) => {
                return tool_err(PlanRefusal {
                    code: "profile_not_found",
                    what_failed: format!("Could not resolve {target}"),
                    why: "Handle or DID was not found or directory is unreachable.".to_string(),
                    how_to_fix: "Verify the handle or DID and try again.".to_string(),
                });
            }
        };
        match self
            .ports
            .repos
            .list_repo_claims(&identity.pds_endpoint, &identity.did)
            .await
        {
            Ok(listing) => tool_ok(json!({
                "handle": identity.verified_handle,
                "did": identity.did,
                "pds_endpoint": identity.pds_endpoint,
                "record_count": listing.records.len(),
            })),
            Err(_) => tool_err(PlanRefusal {
                code: "pds_unreachable",
                what_failed: "PDS unreachable".to_string(),
                why: format!("Could not read claims from {}.", identity.pds_endpoint),
                how_to_fix: "Retry shortly.".to_string(),
            }),
        }
    }

    async fn tool_verify_authority(&self, args: &Value) -> Value {
        let subject = str_arg(args, "subject");
        let author_did = str_arg(args, "author_did");
        let status = self.check_authority_status(subject, author_did).await;
        tool_ok(json!({
            "subject": subject,
            "author_did": author_did,
            "status": status,
        }))
    }

    async fn check_authority_status(&self, subject: &str, author_did: &str) -> &'static str {
        let shape = ClaimShape {
            subject,
            predicate: "embodiesPhilosophy",
            reference_types: &[],
        };
        let Requirement::Repo { owner, name } = requirement(shape) else {
            return "not-applicable";
        };
        let facts = match self.ports.github.read_repo(&owner, &name).await {
            Ok(facts) => facts,
            Err(e) if e.is_gone() => return "unverified-by-owner",
            Err(_) => return "indeterminate",
        };
        let profile = match self.ports.github.read_account(&facts.owner_login).await {
            Ok(profile) => profile,
            Err(e) if e.is_gone() => return "unverified-by-owner",
            Err(_) => return "indeterminate",
        };
        let obs = GithubObservation {
            login: profile.login.clone(),
            user_id: profile.id,
            bio: profile.bio.clone(),
        };
        let (social, resolutions) = if bio_proves(&obs, author_did) {
            (SocialRead::NotNeeded, Vec::new())
        } else {
            match self.ports.github.read_social_accounts(&obs.login).await {
                Ok(accounts) => {
                    let mut res = Vec::new();
                    for h in handles_to_resolve(&obs, &accounts, author_did) {
                        let ans = match self.ports.identity.resolve_identity(&h).await {
                            Ok(id) => HandleResolution::Did(id.did),
                            Err(IdentityLookupError::NotFound) => HandleResolution::NoAccount,
                            Err(IdentityLookupError::Unavailable { detail }) => {
                                HandleResolution::Unavailable(detail)
                            }
                        };
                        res.push((h, ans));
                    }
                    (SocialRead::Accounts(accounts), res)
                }
                Err(err) => (SocialRead::Unreadable(err), Vec::new()),
            }
        };
        match check_link_with_social(&Did(author_did.to_string()), &obs, social, |h| {
            resolution_of(&resolutions, h)
        }) {
            Ok(check) if check.verdict() == CheckVerdict::Verified => "owner-verified",
            Ok(_) => "unverified-by-owner",
            Err(_) => "indeterminate",
        }
    }

    async fn tool_preview_claim(&self, args: &Value) -> Value {
        let Some(owner_did) = self.auth.owner_did() else {
            return tool_err(unauthenticated_refusal());
        };
        let subject = str_arg(args, "subject").trim();
        let object = str_arg(args, "object").trim();
        let confidence = args
            .get("confidence")
            .and_then(|v| v.as_f64())
            .unwrap_or(-1.0);
        let confidence_bp = (confidence * 10_000.0).round() as i64;
        let evidence: Vec<String> = args
            .get("evidence")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|v| v.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();

        // Owner-only signing gate for github: subjects (noGithubPublishWithoutPermit).
        let shape = ClaimShape {
            subject,
            predicate: "embodiesPhilosophy",
            reference_types: &[],
        };
        if matches!(
            requirement(shape),
            Requirement::Repo { .. } | Requirement::Person(_)
        ) && self.check_authority_status(subject, owner_did).await != "owner-verified"
        {
            return tool_err(PlanRefusal {
                code: "not_repo_owner",
                what_failed: format!("Cannot publish claim for {subject}"),
                why: "Owner-only signing requires GitHub ownership proof for github: subjects (ADR-086, ADR-010)."
                    .to_string(),
                how_to_fix: "Link your GitHub account to your ATProto DID, or use preview_counter_claim to dispute an existing claim."
                    .to_string(),
            });
        }

        let now = Utc::now();
        match build_publish_plan(
            owner_did,
            subject,
            object,
            confidence_bp,
            evidence,
            &now.to_rfc3339(),
            now.timestamp(),
        ) {
            Ok(plan) => {
                let out = json!({
                    "plan_id": plan.plan_id,
                    "digest": plan.digest,
                    "framing": "Recorded as your view, not as truth. Nothing has been published yet.",
                    "record": plan.record_json,
                });
                self.plans.lock().expect("plans lock").put(plan);
                tool_ok(out)
            }
            Err(refusal) => tool_err(refusal),
        }
    }

    fn tool_preview_counter_claim(&self, args: &Value) -> Value {
        let Some(owner_did) = self.auth.owner_did() else {
            return tool_err(unauthenticated_refusal());
        };
        let now = Utc::now();
        match build_counter_plan(&CounterPlanRequest {
            owner_did,
            target_cid: str_arg(args, "target_cid"),
            target_author_did: str_arg(args, "target_author_did"),
            target_subject: str_arg(args, "subject"),
            target_predicate: args
                .get("predicate")
                .and_then(|v| v.as_str())
                .unwrap_or("embodiesPhilosophy"),
            target_object: str_arg(args, "object"),
            raw_reason: str_arg(args, "reason"),
            composed_at: &now.to_rfc3339(),
            now_secs: now.timestamp(),
        }) {
            Ok(plan) => {
                let out = json!({
                    "plan_id": plan.plan_id,
                    "digest": plan.digest,
                    "framing": "Counter-claim recorded as your disagreement, not as truth. Never overwrites the original. Nothing has been published yet.",
                    "record": plan.record_json,
                });
                self.plans.lock().expect("plans lock").put(plan);
                tool_ok(out)
            }
            Err(refusal) => tool_err(refusal),
        }
    }

    fn tool_preview_retract_claim(&self, args: &Value) -> Value {
        let Some(owner_did) = self.auth.owner_did() else {
            return tool_err(unauthenticated_refusal());
        };
        let now = Utc::now();
        match build_retract_plan(
            owner_did,
            str_arg(args, "claim_cid"),
            str_arg(args, "subject"),
            str_arg(args, "object"),
            &now.to_rfc3339(),
            now.timestamp(),
        ) {
            Ok(plan) => {
                let out = json!({
                    "plan_id": plan.plan_id,
                    "digest": plan.digest,
                    "framing": "Additive retraction record. Nothing has been published yet.",
                    "record": plan.record_json,
                });
                self.plans.lock().expect("plans lock").put(plan);
                tool_ok(out)
            }
            Err(refusal) => tool_err(refusal),
        }
    }

    async fn tool_confirm_plan(&self, args: &Value) -> Value {
        let plan_id = str_arg(args, "plan_id");
        let expected_digest = str_arg(args, "expected_digest");
        let now = Utc::now().timestamp();
        let plan = match self.plans.lock().expect("plans lock").take_for_confirm(
            &self.auth,
            plan_id,
            expected_digest,
            now,
        ) {
            Ok(plan) => plan,
            Err(refusal) => return tool_err(refusal),
        };
        // Confirm-time owner-only re-check for github: publish plans.
        if plan.kind == McpPlanKind::Publish {
            let shape = ClaimShape {
                subject: &plan.subject,
                predicate: "embodiesPhilosophy",
                reference_types: &[],
            };
            if matches!(
                requirement(shape),
                Requirement::Repo { .. } | Requirement::Person(_)
            ) && self
                .check_authority_status(&plan.subject, &plan.owner_did)
                .await
                != "owner-verified"
            {
                return tool_err(PlanRefusal {
                    code: "not_repo_owner",
                    what_failed: "Ownership check failed at confirm time".to_string(),
                    why: "GitHub ownership proof is no longer verified for this subject."
                        .to_string(),
                    how_to_fix: "Restore your GitHub proof and preview again.".to_string(),
                });
            }
        }
        let Some(writer) = &self.ports.pds_write else {
            return tool_err(PlanRefusal {
                code: "pds_write_unconfigured",
                what_failed: "PDS writer is not configured".to_string(),
                why: "This MCP server was started in read-only mode.".to_string(),
                how_to_fix: "Start openlore-mcp with an authenticated PDS write session."
                    .to_string(),
            });
        };
        match writer
            .create_claim_record(&plan.owner_did, &plan.rkey, &plan.record_json)
            .await
        {
            Ok(uri) => tool_ok(json!({
                "published": true,
                "at_uri": uri,
                "collection": CLAIM_COLLECTION,
                "rkey": plan.rkey,
            })),
            Err(err) => tool_err(PlanRefusal {
                code: "pds_write_failed",
                what_failed: "PDS write failed".to_string(),
                why: err,
                how_to_fix: "Check PDS reachability and preview again.".to_string(),
            }),
        }
    }
}

fn str_arg<'a>(args: &'a Value, key: &str) -> &'a str {
    args.get(key).and_then(|v| v.as_str()).unwrap_or("")
}

fn unauthenticated_refusal() -> PlanRefusal {
    PlanRefusal {
        code: "unauthenticated",
        what_failed: "Authentication required".to_string(),
        why: "Previewing a claim write requires an authenticated session.".to_string(),
        how_to_fix: "Authenticate with your ATProto account before previewing.".to_string(),
    }
}

fn tool_ok(payload: Value) -> Value {
    json!({
        "isError": false,
        "content": [{ "type": "text", "text": payload.to_string() }],
        "structuredContent": payload,
    })
}

fn tool_err(refusal: PlanRefusal) -> Value {
    let payload = json!({
        "code": refusal.code,
        "what_failed": refusal.what_failed,
        "why": refusal.why,
        "how_to_fix": refusal.how_to_fix,
    });
    json!({
        "isError": true,
        "content": [{ "type": "text", "text": payload.to_string() }],
        "structuredContent": payload,
    })
}

fn tool_definitions() -> Value {
    json!([
        { "name": "list_philosophies", "description": "List embedded OpenLore philosophy seeds.", "inputSchema": { "type": "object", "properties": {} } },
        { "name": "show_philosophy", "description": "Show one philosophy seed by name or object ID.", "inputSchema": { "type": "object", "required": ["key"], "properties": { "key": { "type": "string" } } } },
        { "name": "search_claims", "description": "Search indexed OpenLore claims over read-only HTTP XRPC.", "inputSchema": { "type": "object", "required": ["dimension", "value"], "properties": { "dimension": { "type": "string", "enum": ["object", "subject", "contributor"] }, "value": { "type": "string" } } } },
        { "name": "get_profile", "description": "Read a live public ATProto PDS profile.", "inputSchema": { "type": "object", "required": ["handle_or_did"], "properties": { "handle_or_did": { "type": "string" } } } },
        { "name": "verify_authority", "description": "Check whether author_did is the verified GitHub owner of subject.", "inputSchema": { "type": "object", "required": ["subject", "author_did"], "properties": { "subject": { "type": "string" }, "author_did": { "type": "string" } } } },
        { "name": "preview_claim", "description": "Step 1: preview a claim and receive a take-once plan_id and digest (writes nothing).", "inputSchema": { "type": "object", "required": ["subject", "object", "confidence"], "properties": { "subject": { "type": "string" }, "object": { "type": "string" }, "confidence": { "type": "number" }, "evidence": { "type": "array", "items": { "type": "string" } } } } },
        { "name": "preview_counter_claim", "description": "Step 1: preview a coexisting counter-claim with mandatory reason (writes nothing).", "inputSchema": { "type": "object", "required": ["target_cid", "target_author_did", "subject", "object", "reason"], "properties": { "target_cid": { "type": "string" }, "target_author_did": { "type": "string" }, "subject": { "type": "string" }, "object": { "type": "string" }, "reason": { "type": "string" } } } },
        { "name": "preview_retract_claim", "description": "Step 1: preview an additive retraction for your own claim (writes nothing).", "inputSchema": { "type": "object", "required": ["claim_cid", "subject", "object"], "properties": { "claim_cid": { "type": "string" }, "subject": { "type": "string" }, "object": { "type": "string" } } } },
        { "name": "confirm_plan", "description": "Step 2: execute a previously previewed take-once plan on your ATProto PDS.", "inputSchema": { "type": "object", "required": ["plan_id", "expected_digest"], "properties": { "plan_id": { "type": "string" }, "expected_digest": { "type": "string" } } } }
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use adapter_atproto_did::IdentityLookup;
    use adapter_atproto_ingest::AtProtoIngestAdapter;
    use adapter_github::GithubAdapter;
    use ports::net_policy::TransportPolicy;

    struct MemoryPdsWriter(Mutex<Vec<(String, String, Value)>>);

    #[async_trait::async_trait]
    impl McpPdsWritePort for MemoryPdsWriter {
        async fn create_claim_record(
            &self,
            owner_did: &str,
            rkey: &str,
            record: &Value,
        ) -> Result<String, String> {
            self.0.lock().expect("writer lock").push((
                owner_did.to_string(),
                rkey.to_string(),
                record.clone(),
            ));
            Ok(format!("at://{owner_did}/{CLAIM_COLLECTION}/{rkey}"))
        }
    }

    fn test_server(auth: AuthContext) -> (McpServer, Arc<MemoryPdsWriter>) {
        let writer = Arc::new(MemoryPdsWriter(Mutex::new(Vec::new())));
        let ports = McpPorts {
            index_query: None,
            identity: Arc::new(IdentityLookup::guarded_for_sign_in(
                "http://127.0.0.1:1",
                "http://127.0.0.1:1",
                TransportPolicy::HttpsOrLoopbackHttp,
            )),
            repos: Arc::new(AtProtoIngestAdapter::guarded_for_page_loads(
                "",
                TransportPolicy::HttpsOrLoopbackHttp,
            )),
            github: Arc::new(GithubAdapter::with_token("http://127.0.0.1:1", "")),
            pds_write: Some(writer.clone()),
        };
        (McpServer::new(ports, auth), writer)
    }

    #[tokio::test]
    async fn m1_initialize_tools_list_and_philosophy_discovery() {
        let (srv, _) = test_server(AuthContext::Unauthenticated);
        let init = srv
            .handle_request(&json!({"jsonrpc":"2.0","id":1,"method":"initialize"}))
            .await;
        assert_eq!(init["result"]["serverInfo"]["name"], "openlore-mcp");

        let list = srv
            .handle_request(&json!({"jsonrpc":"2.0","id":2,"method":"tools/list"}))
            .await;
        assert_eq!(list["result"]["tools"].as_array().unwrap().len(), 9);

        let phils = srv
            .handle_request(&json!({
                "jsonrpc":"2.0","id":3,"method":"tools/call",
                "params":{"name":"list_philosophies","arguments":{}}
            }))
            .await;
        assert_eq!(phils["result"]["isError"], false);
        assert!(!phils["result"]["structuredContent"]["philosophies"]
            .as_array()
            .unwrap()
            .is_empty());
    }

    #[tokio::test]
    async fn m2_two_step_preview_confirm_and_replay_protection() {
        let (srv, writer) = test_server(AuthContext::Atproto {
            owner_did: "did:plc:priya".to_string(),
        });
        let preview = srv
            .handle_request(&json!({
                "jsonrpc":"2.0","id":1,"method":"tools/call",
                "params":{
                    "name":"preview_claim",
                    "arguments":{
                        "subject":"https://www.rust-lang.org/",
                        "object":"org.openlore.philosophy.memory-safety",
                        "confidence":0.9
                    }
                }
            }))
            .await;
        assert_eq!(preview["result"]["isError"], false);
        assert!(
            writer.0.lock().unwrap().is_empty(),
            "preview writes nothing"
        );

        let plan_id = preview["result"]["structuredContent"]["plan_id"]
            .as_str()
            .unwrap()
            .to_string();
        let digest = preview["result"]["structuredContent"]["digest"]
            .as_str()
            .unwrap()
            .to_string();

        // Wrong digest refused without consuming.
        let bad_digest = srv
            .handle_request(&json!({
                "jsonrpc":"2.0","id":2,"method":"tools/call",
                "params":{"name":"confirm_plan","arguments":{"plan_id":plan_id,"expected_digest":"wrong"}}
            }))
            .await;
        assert_eq!(bad_digest["result"]["isError"], true);
        assert_eq!(
            bad_digest["result"]["structuredContent"]["code"],
            "digest_mismatch"
        );
        assert!(writer.0.lock().unwrap().is_empty());

        // Correct digest succeeds once.
        let ok = srv
            .handle_request(&json!({
                "jsonrpc":"2.0","id":3,"method":"tools/call",
                "params":{"name":"confirm_plan","arguments":{"plan_id":plan_id,"expected_digest":digest}}
            }))
            .await;
        assert_eq!(ok["result"]["isError"], false);
        assert_eq!(writer.0.lock().unwrap().len(), 1);

        // Replay is refused (take-once).
        let replay = srv
            .handle_request(&json!({
                "jsonrpc":"2.0","id":4,"method":"tools/call",
                "params":{"name":"confirm_plan","arguments":{"plan_id":plan_id,"expected_digest":digest}}
            }))
            .await;
        assert_eq!(replay["result"]["isError"], true);
        assert_eq!(
            replay["result"]["structuredContent"]["code"],
            "plan_not_found"
        );
        assert_eq!(writer.0.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn m2_github_only_session_refused_with_step_up_and_self_counter_forbidden() {
        let (srv, writer) = test_server(AuthContext::GithubOnly {
            owner_did: "did:plc:sam".to_string(),
        });
        // Self-counter forbidden even in preview.
        let self_counter = srv
            .handle_request(&json!({
                "jsonrpc":"2.0","id":1,"method":"tools/call",
                "params":{
                    "name":"preview_counter_claim",
                    "arguments":{
                        "target_cid":"bafy1",
                        "target_author_did":"did:plc:sam",
                        "subject":"https://example.org",
                        "object":"org.openlore.philosophy.test-driven",
                        "reason":"Testing self counter"
                    }
                }
            }))
            .await;
        assert_eq!(
            self_counter["result"]["structuredContent"]["code"],
            "self_counter_forbidden"
        );

        // Valid counter preview succeeds, but confirm_plan hits step_up_required.
        let preview = srv
            .handle_request(&json!({
                "jsonrpc":"2.0","id":2,"method":"tools/call",
                "params":{
                    "name":"preview_counter_claim",
                    "arguments":{
                        "target_cid":"bafy1",
                        "target_author_did":"did:plc:priya",
                        "subject":"https://example.org",
                        "object":"org.openlore.philosophy.test-driven",
                        "reason":"Disputed claim"
                    }
                }
            }))
            .await;
        assert_eq!(preview["result"]["isError"], false);
        let plan_id = preview["result"]["structuredContent"]["plan_id"]
            .as_str()
            .unwrap();
        let digest = preview["result"]["structuredContent"]["digest"]
            .as_str()
            .unwrap();

        let confirm = srv
            .handle_request(&json!({
                "jsonrpc":"2.0","id":3,"method":"tools/call",
                "params":{"name":"confirm_plan","arguments":{"plan_id":plan_id,"expected_digest":digest}}
            }))
            .await;
        assert_eq!(confirm["result"]["isError"], true);
        assert_eq!(
            confirm["result"]["structuredContent"]["code"],
            "step_up_required"
        );
        assert!(writer.0.lock().unwrap().is_empty());
    }
}
