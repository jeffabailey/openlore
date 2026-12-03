// -----------------------------------------------------------------------------
// `feed_handler_read_only_and_self_attested_only` (bluesky-philosophy-feed T1)
// -----------------------------------------------------------------------------

use super::*;

const FEED_HANDLER_MODULE: &str = "crates/openlore-indexer/src/feed_handler.rs";

const FEED_HANDLER_FORBIDDEN_TOKENS: &[&str] = &[
    "IndexStorePort",
    "IndexPurgePort",
    "FeedPostStorePort",
    "upsert",
    "purge",
    "IdentityPort",
    "SigningKey",
    "StoragePort",
    "PdsPort",
];

const FEED_HANDLER_REQUIRED_READ_PORT: &str = "FeedIndexReadPort";

const FEED_HANDLER_REQUIRED_WITNESS: &str = "EligibleSelfClaims";

/// Pure rule over `feed_handler.rs`: must hold `FeedIndexReadPort` and
/// `EligibleSelfClaims` and name zero write, purge, or signing capabilities.
pub fn classify_feed_handler_read_only_and_self_attested_only(source: &str) -> Vec<String> {
    let production = production_part(source);
    let missing_read_port = (!production.contains(FEED_HANDLER_REQUIRED_READ_PORT))
        .then(|| format!("does not hold `{FEED_HANDLER_REQUIRED_READ_PORT}`"));
    let missing_witness = (!production.contains(FEED_HANDLER_REQUIRED_WITNESS))
        .then(|| format!("does not enforce `{FEED_HANDLER_REQUIRED_WITNESS}`"));
    classify_forbidden_tokens(production, FEED_HANDLER_FORBIDDEN_TOKENS)
        .into_iter()
        .chain(missing_read_port)
        .chain(missing_witness)
        .collect()
}

/// Effect shell for `feed_handler_read_only_and_self_attested_only` (T1).
pub fn scan_feed_handler_read_only_and_self_attested_only(
    workspace_root: &Path,
) -> anyhow::Result<Vec<String>> {
    const RULE: &str = "feed_handler_read_only_and_self_attested_only";
    let path = workspace_root.join(FEED_HANDLER_MODULE);
    let source = std::fs::read_to_string(&path).map_err(|error| {
        anyhow::anyhow!(
            "{RULE}: {}: {error} — feed_handler.rs must exist so the rule never passes vacuously",
            path.display()
        )
    })?;
    Ok(
        classify_feed_handler_read_only_and_self_attested_only(&source)
            .into_iter()
            .map(|finding| {
                format!(
                    "{RULE}: {}: {finding} — feed_handler must stay read-only and self-attested-only",
                    path.display()
                )
            })
            .collect(),
    )
}
