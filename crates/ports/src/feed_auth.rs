//! `feed_auth` — Bluesky AppView service-auth JWT verification port (D7).

use async_trait::async_trait;
use claim_domain::Did;

/// Failure modes for verifying a Bluesky AppView service-auth Bearer JWT.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum FeedAuthError {
    /// Token is malformed, has wrong audience/lxm, or fails signature verification.
    #[error("invalid service-auth JWT")]
    Invalid,
    /// Token signature/shape is well-formed or parseable but `exp` has elapsed.
    #[error("expired service-auth JWT")]
    Expired,
}

/// Verifies an ATProto service-auth JWT (`ES256` or `ES256K`) presented by the
/// Bluesky AppView on `app.bsky.feed.getFeedSkeleton`, returning the viewer's
/// verified `iss` DID.
#[async_trait]
pub trait FeedAuthPort: Send + Sync {
    async fn verify_service_jwt(
        &self,
        token: &str,
        expected_aud: &str,
        expected_lxm: &str,
    ) -> Result<Did, FeedAuthError>;
}
