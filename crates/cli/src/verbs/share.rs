//! `openlore share [--text "..."] [--profile-url "..."] [--yes]` — opt-in
//! Bluesky share post from the CLI (ADR-008 §4).
//!
//! Composes an `app.bsky.feed.post` record with a `app.bsky.richtext.facet#link`
//! facet for the user's OpenLore profile URL, enforces the 300-character Bluesky
//! limit, shows a preview, and posts only after explicit confirmation (or `--yes`).

use std::io::Write;

use anyhow::Result;
use serde_json::{json, Value};

use crate::io::prompt_line;
use crate::verbs::claim_publish::build_tokio_runtime;
use crate::wiring::Wiring;

pub const POST_COLLECTION: &str = "app.bsky.feed.post";
pub const MAX_POST_CHARS: usize = 300;
const LINK_FEATURE: &str = "app.bsky.richtext.facet#link";

#[derive(Debug, Clone)]
pub struct ShareArgs {
    pub text: Option<String>,
    pub profile_url: Option<String>,
    pub yes: bool,
}

#[derive(Debug, Clone)]
pub struct ShareOutcome {
    pub exit_code: i32,
    pub stdout: String,
}

/// Pure composition of a Bluesky `app.bsky.feed.post` JSON payload.
pub fn compose_share_post(
    raw_text: &str,
    profile_url: &str,
    created_at: &str,
) -> Result<Value, String> {
    let text = raw_text.trim();
    if text.is_empty() {
        return Err("Share post text cannot be empty.".to_string());
    }
    let char_count = text.chars().count();
    if char_count > MAX_POST_CHARS {
        return Err(format!(
            "Bluesky posts can be at most {MAX_POST_CHARS} characters; this one has {char_count}."
        ));
    }
    let mut facets = Vec::new();
    if !profile_url.is_empty() {
        if let Some(start) = text.find(profile_url) {
            let end = start + profile_url.len();
            facets.push(json!({
                "index": { "byteStart": start, "byteEnd": end },
                "features": [{ "$type": LINK_FEATURE, "uri": profile_url }]
            }));
        }
    }
    let mut record = json!({
        "$type": POST_COLLECTION,
        "text": text,
        "createdAt": created_at,
    });
    if !facets.is_empty() {
        if let Some(map) = record.as_object_mut() {
            map.insert("facets".to_string(), Value::Array(facets));
        }
    }
    Ok(record)
}

pub fn run(wiring: &Wiring, args: &ShareArgs) -> Result<ShareOutcome> {
    let rt = build_tokio_runtime();
    let published = rt
        .block_on(wiring.pds.list_records("org.openlore.claim"))
        .unwrap_or_default();
    let handle_or_did = wiring.identity.author_did().0.clone();
    let profile_url = args
        .profile_url
        .clone()
        .unwrap_or_else(|| format!("https://openlore.space/@{handle_or_did}"));
    let default_text = format!(
        "Published {} philosophy claim(s) on OpenLore: {profile_url}",
        published.len()
    );
    let text = args.text.as_deref().unwrap_or(&default_text);
    let created_at = wiring.clock.now_utc().to_rfc3339();
    let record = match compose_share_post(text, &profile_url, &created_at) {
        Ok(rec) => rec,
        Err(reason) => {
            return Ok(ShareOutcome {
                exit_code: 2,
                stdout: format!("Cannot compose share post: {reason}\n"),
            });
        }
    };

    let mut preview = format!(
        "Bluesky share preview ({}/{} chars):\n{}\n",
        text.trim().chars().count(),
        MAX_POST_CHARS,
        text.trim()
    );
    if !args.yes {
        let mut stderr = std::io::stderr();
        let _ = writeln!(stderr, "{preview}");
        let mut stdin = std::io::stdin().lock();
        let answer =
            prompt_line(&mut stderr, &mut stdin, "Post to Bluesky? [y/N] ")?.unwrap_or_default();
        if !matches!(answer.trim().to_ascii_lowercase().as_str(), "y" | "yes") {
            return Ok(ShareOutcome {
                exit_code: 0,
                stdout: "Cancelled. Nothing was posted to Bluesky.\n".to_string(),
            });
        }
    }

    let rkey = format!("olshare{}", wiring.clock.now_utc().timestamp_millis());
    match rt.block_on(wiring.pds.create_record(POST_COLLECTION, &rkey, record)) {
        Ok(_) => {
            preview.push_str(&format!(
                "Posted to Bluesky: at://{}/{POST_COLLECTION}/{rkey}\n",
                wiring.identity.author_did().0
            ));
            Ok(ShareOutcome {
                exit_code: 0,
                stdout: preview,
            })
        }
        Err(err) => Ok(ShareOutcome {
            exit_code: 1,
            stdout: format!("Failed to post to Bluesky ({err}); nothing was posted.\n"),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn composes_bluesky_post_with_link_facet() {
        let url = "https://openlore.space/@priya.bsky.social";
        let text = format!("Check out my OpenLore claims: {url}");
        let rec = compose_share_post(&text, url, "2026-12-09T12:00:00Z").expect("valid post");
        assert_eq!(rec["$type"], POST_COLLECTION);
        let facets = rec["facets"].as_array().expect("facets present");
        assert_eq!(facets.len(), 1);
        assert_eq!(facets[0]["features"][0]["uri"], url);
    }

    #[test]
    fn refuses_empty_and_overlong_share_posts() {
        assert!(compose_share_post("   ", "", "2026-12-09T12:00:00Z").is_err());
        let too_long = "a".repeat(MAX_POST_CHARS + 1);
        assert!(compose_share_post(&too_long, "", "2026-12-09T12:00:00Z").is_err());
    }
}
