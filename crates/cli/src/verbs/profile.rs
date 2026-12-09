//! `openlore profile <handle-or-did>` — live read-only PDS profile viewer
//! (ADR-008 §5). Resolves the handle or DID via `IdentityLookupPort`, reads
//! published `org.openlore.claim` records live from the author's PDS without
//! mutating local peer tables, and renders each claim cleanly.

use anyhow::Result;
use claim_domain::Did;
use ports::IdentityLookupError;
use url::Url;

use crate::verbs::claim_publish::build_tokio_runtime;
use crate::wiring::Wiring;

#[derive(Debug, Clone)]
pub struct ProfileArgs {
    pub target: String,
}

#[derive(Debug, Clone)]
pub struct ProfileOutcome {
    pub exit_code: i32,
    pub stdout: String,
}

/// Format live profile claims into a deterministic CLI report.
pub fn format_profile_lines(
    handle: &str,
    did: &str,
    records: &[(String, String, String, f64)],
) -> String {
    let mut out = format!("Profile: @{handle} ({did})\n");
    if records.is_empty() {
        out.push_str("No published claims found on PDS.\n");
        return out;
    }
    for (cid, subject, object, confidence) in records {
        out.push_str(&format!(
            "- {subject} embodies {object} (confidence: {confidence:.2}, cid: {cid})\n"
        ));
    }
    out
}

pub fn run(wiring: &Wiring, args: &ProfileArgs) -> Result<ProfileOutcome> {
    let target = args.target.trim().trim_start_matches('@');
    if target.is_empty() {
        return Ok(ProfileOutcome {
            exit_code: 2,
            stdout: "Usage: openlore profile <handle-or-did>\n".to_string(),
        });
    }
    let rt = build_tokio_runtime();
    let resolved = rt.block_on(async {
        if target.starts_with("did:") {
            wiring.identity_lookup.resolve_did(target).await
        } else {
            wiring.identity_lookup.resolve_identity(target).await
        }
    });
    let identity = match resolved {
        Ok(id) => id,
        Err(IdentityLookupError::NotFound) => {
            return Ok(ProfileOutcome {
                exit_code: 1,
                stdout: format!("Profile not found: {target}\n"),
            });
        }
        Err(IdentityLookupError::Unavailable { detail }) => {
            return Ok(ProfileOutcome {
                exit_code: 1,
                stdout: format!("Identity directory unreachable ({detail}); no claims shown.\n"),
            });
        }
    };
    let Ok(pds_url) = Url::parse(&identity.pds_endpoint) else {
        return Ok(ProfileOutcome {
            exit_code: 1,
            stdout: format!(
                "Invalid PDS endpoint for {}: {}\n",
                identity.did, identity.pds_endpoint
            ),
        });
    };
    let page = match rt.block_on(wiring.pds.list_peer_records(
        &Did(identity.did.clone()),
        &pds_url,
        None,
    )) {
        Ok(page) => page,
        Err(err) => {
            return Ok(ProfileOutcome {
                exit_code: 1,
                stdout: format!(
                    "PDS unreachable for @{} ({err}); no claims shown.\n",
                    identity.verified_handle
                ),
            });
        }
    };
    let mut rows = Vec::new();
    for rec in page.records {
        let c = rec.record.unsigned();
        rows.push((
            rec.record.cid().0.clone(),
            c.subject.clone(),
            c.object.clone(),
            c.confidence.basis_points() as f64 / 10_000.0,
        ));
    }
    Ok(ProfileOutcome {
        exit_code: 0,
        stdout: format_profile_lines(&identity.verified_handle, &identity.did, &rows),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_empty_and_non_empty_profiles() {
        let empty = format_profile_lines("priya.bsky.social", "did:plc:priya", &[]);
        assert!(empty.contains("@priya.bsky.social"));
        assert!(empty.contains("No published claims"));

        let filled = format_profile_lines(
            "priya.bsky.social",
            "did:plc:priya",
            &[(
                "bafy123".to_string(),
                "github:priya/tidepool".to_string(),
                "org.openlore.philosophy.test-driven".to_string(),
                0.85,
            )],
        );
        assert!(filled.contains("github:priya/tidepool"));
        assert!(filled.contains("0.85"));
        assert!(filled.contains("bafy123"));
    }
}
