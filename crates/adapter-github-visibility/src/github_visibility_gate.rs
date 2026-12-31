//! The EFFECT shell of the public-repo gate (ADR-016 D1, D9).

use async_trait::async_trait;
use ports::{
    classify_github_status, GithubError, PublicRepoGatePort, PublicRepos, RepoName,
    PUBLIC_REPOS_PER_REQUEST,
};

use crate::public_repos_answer::read_public_repos;
use crate::public_repos_query::{public_repos_query, public_repos_variables};
use crate::secret_token::SecretToken;

/// The bound on one gate request, whole: the 10 s every other GitHub read of
/// this workspace uses (`adapter-github::client::REQUEST_TIMEOUT`).
const REQUEST_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);

/// Asks GitHub the ONE question of ADR-016 D1, over `POST {base}/graphql`.
///
/// It holds a base address and a token and nothing else: no store, no
/// identity, no authority reading. `Debug` carries no token
/// ([`SecretToken`]).
#[derive(Debug)]
pub struct GithubVisibilityGate {
    api_base: String,
    token: Option<SecretToken>,
    client: reqwest::Client,
}

impl GithubVisibilityGate {
    /// The gate as configured. `api_base` is the GitHub API root (no
    /// trailing slash), `token` the gate's own fine-grained token; `None`
    /// is "GitHub does not answer" (ADR-016 D9, settled 2026-12-31), which
    /// this gate reports as [`GithubError::TokenRejected`] without sending
    /// a request.
    ///
    /// `Err` only when the HTTP client cannot be built.
    pub fn connect(api_base: &str, token: Option<SecretToken>) -> Result<Self, GithubError> {
        let client = reqwest::Client::builder()
            .connect_timeout(REQUEST_TIMEOUT)
            // A GitHub that accepts and stalls holds the pass for no longer
            // than this: connect, send and every byte of the answer.
            .timeout(REQUEST_TIMEOUT)
            .user_agent("openlore-adapter-github-visibility")
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|e| GithubError::Network(format!("could not build HTTP client: {e}")))?;
        Ok(Self {
            api_base: api_base.trim_end_matches('/').to_string(),
            token,
            client,
        })
    }

    /// The ONE gate read (ADR-016 D1): `POST {base}/graphql` asking, for
    /// each name, whether GitHub serves a public repo under exactly it.
    ///
    /// Every name travels as a GraphQL VARIABLE. A failure here is an ERROR
    /// and never an empty answer: an empty map means "GitHub answered, and
    /// none of these is public", which a caller would show pages by, and
    /// delete rows by. Without a token GraphQL answers 401, so no token is
    /// `TokenRejected` — the gate then confirms nothing and every name stays
    /// hidden.
    async fn public_repos_answer(&self, names: &[RepoName]) -> Result<PublicRepos, GithubError> {
        let Some(token) = &self.token else {
            return Err(GithubError::TokenRejected);
        };
        let request = public_repos_query(names);
        let response = self
            .client
            .post(format!("{}/graphql", self.api_base))
            .header(reqwest::header::AUTHORIZATION, token.authorization_header())
            .json(&serde_json::json!({
                "query": request.query,
                "variables": public_repos_variables(names),
            }))
            .send()
            .await
            .map_err(|e| GithubError::Network(format!("public repo gate: {e}")))?;
        // The token never reaches a log: only the answer is read, and the
        // target a refusal names is a COUNT, never a repo name (ADR-016 D8).
        let status = response.status();
        if !status.is_success() {
            let target = format!("{} repo names", names.len());
            let body = response
                .json::<serde_json::Value>()
                .await
                .unwrap_or_else(|_| serde_json::json!({}));
            return Err(classify_github_status(status.as_u16(), &body, &target));
        }
        let body = response.json::<serde_json::Value>().await.map_err(|e| {
            GithubError::ApiShape(format!("public repo gate body was not JSON: {e}"))
        })?;
        read_public_repos(&body, &request)
            .map_err(|why| GithubError::ApiShape(format!("public repo gate: {why}")))
    }
}

#[async_trait]
impl PublicRepoGatePort for GithubVisibilityGate {
    /// ADR-016 D1, D9 §9: asks about at most
    /// [`PUBLIC_REPOS_PER_REQUEST`] names per request, each batch carrying
    /// the control repo, and joins the answers; one failed request fails the
    /// WHOLE answer, so a later batch's silence can never read as "the
    /// earlier names are all that is public", and a sweep deletes nothing on
    /// that evidence.
    async fn public_repos(&self, names: &[RepoName]) -> Result<PublicRepos, GithubError> {
        let mut joined = PublicRepos::default();
        for batch in names.chunks(PUBLIC_REPOS_PER_REQUEST) {
            joined = joined.joined(self.public_repos_answer(batch).await?);
        }
        Ok(joined)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A gate with no token asks nothing and confirms nothing: no request is
    /// sent, so a dead address is enough to prove it never went out.
    #[tokio::test]
    async fn a_gate_with_no_token_confirms_nothing_without_asking() {
        let gate = GithubVisibilityGate::connect("http://127.0.0.1:1", None).expect("a gate");

        let answer = gate
            .public_repos(&[RepoName::parse_path("orchardlabs/beacon").expect("a name")])
            .await;

        assert!(
            matches!(answer, Err(GithubError::TokenRejected)),
            "no token is GitHub not answering: {answer:?}"
        );
    }

    /// No name at all asks nothing: an empty sweep is an empty answer, not a
    /// request with only the control repo in it.
    #[tokio::test]
    async fn no_names_asks_no_request() {
        let gate = GithubVisibilityGate::connect("http://127.0.0.1:1", None).expect("a gate");

        let answer = gate.public_repos(&[]).await.expect("an empty answer");

        assert_eq!(answer, PublicRepos::default());
    }

    /// The token stays out of `Debug`, whatever holds the gate.
    #[test]
    fn the_gate_debug_carries_no_token() {
        let gate = GithubVisibilityGate::connect(
            "https://api.github.com",
            SecretToken::of("github_pat_not_a_real_token_000000"),
        )
        .expect("a gate");

        let rendered = format!("{gate:?}");

        assert!(
            !rendered.contains("github_pat"),
            "the gate's Debug carries the token: {rendered}"
        );
    }
}
