//! `openlore-labeler` CLI entrypoint (fifth composition root, ADR-001).

#![forbid(unsafe_code)]

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use adapter_index_store::IndexStoreAdapter;
use anyhow::Context;
use clap::Parser;
use openlore_labeler::http::LabelerServer;
use openlore_labeler::{load_signing_key_from_env, LabelerConfig, DEFAULT_SIGNING_KEY_ENV};
use ports::LabelClaimReadPort;

/// OpenLore Bluesky Philosophy Labeler HTTP service.
#[derive(Debug, Parser)]
#[command(
    name = "openlore-labeler",
    about = "Serve OpenLore Bluesky philosophy labels"
)]
struct Args {
    /// TCP socket address to bind (e.g. 127.0.0.1:8088).
    #[arg(long, default_value = "127.0.0.1:8088")]
    listen: SocketAddr,

    /// Path to the existing index.duckdb file (opened strictly read-only).
    #[arg(long)]
    index_db: PathBuf,

    /// Bare labeler DID (e.g. did:web:labeler.openlore.org).
    #[arg(long)]
    did: String,

    /// Public HTTPS service endpoint advertised under #atproto_label.
    #[arg(long)]
    service_endpoint: String,

    /// Environment variable holding the 32-byte P-256 signing key (hex or base64).
    #[arg(long, default_value = DEFAULT_SIGNING_KEY_ENV)]
    signing_key_env: String,
}

fn main() -> anyhow::Result<()> {
    let args = Args::parse();

    // Fail closed on invalid config or missing/malformed signing key BEFORE binding TCP (B3 / Y3).
    let config = LabelerConfig::new(args.did, args.service_endpoint)
        .context("invalid labeler configuration")?;
    let signing_key = load_signing_key_from_env(&args.signing_key_env)
        .context("failed to load #atproto_label P-256 signing key")?;
    let reads: Arc<dyn LabelClaimReadPort> = Arc::new(
        IndexStoreAdapter::open_read_only(&args.index_db)
            .with_context(|| format!("open {} strictly read-only", args.index_db.display()))?,
    );

    let labeler_did = config.did().0.clone();
    let server = LabelerServer::bind(args.listen, config, signing_key, reads)
        .context("bind openlore-labeler HTTP listener")?;
    let bound = server.local_addr();
    tracing::info!(%bound, did = %labeler_did, "openlore-labeler listening");

    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .context("build tokio runtime")?;
    rt.block_on(server.serve())
        .context("openlore-labeler serve loop failed")
}
