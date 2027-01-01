//! The SSM call behind the operator's DID list (D-STZ-16).
//!
//! The text comes back exactly as saved. Whitespace, separators and bad DIDs are
//! the ADR-081 loader's to read, so nothing here looks inside it. The list is a
//! Standard String with no KMS key, so the call asks for no decryption.
//!
//! `GetParameter` is not a stream, so its operation timeout bounds the whole call
//! (DESIGN § Timeouts). The start-up probe is the same read under the same bound:
//! the table gives SSM one row.

use aws_sdk_ssm::error::DisplayErrorContext;
use aws_sdk_ssm::Client;
use ports::{
    GithubTokenError, ProbeOutcome, ProbeRefusalReason, ProbeRefused, RepoDidListError, SecretToken,
};
use serde_json::json;

use crate::client_settings::client_settings;
use crate::{shared_config, SsmLocation, StoreCall};

fn unavailable(detail: String) -> RepoDidListError {
    RepoDidListError::Unavailable { detail }
}

/// The list as the store holds it. An answer with no value is not a list.
fn saved_text(value: Option<&str>) -> Result<String, RepoDidListError> {
    value
        .map(str::to_string)
        .ok_or_else(|| unavailable("the parameter store gave no value".to_string()))
}

/// Having the list is what the probe proves. Whether it is a good list is the
/// loader's question, so any text at all passes.
fn list_probe_outcome(parameter: &str, read: Result<String, RepoDidListError>) -> ProbeOutcome {
    match read {
        Ok(_) => ProbeOutcome::Ok,
        Err(failed) => ProbeRefused {
            reason: ProbeRefusalReason::IndexerConfigInvalid,
            detail: failed.to_string(),
            structured: json!({ "parameter": parameter }),
        }
        .into(),
    }
}

/// The shared client (see `shared_config`), at the configured endpoint.
async fn client_at(location: &SsmLocation) -> Client {
    let shared = shared_config(&location.region).await;
    let config = aws_sdk_ssm::config::Builder::from(&shared);
    let config = match &location.endpoint_url {
        Some(endpoint) => config.endpoint_url(endpoint),
        None => config,
    };
    Client::from_conf(config.build())
}

/// The one parameter that holds the list.
pub(crate) struct DidListParameter {
    client: Client,
    parameter: String,
}

impl DidListParameter {
    pub(crate) async fn connect(location: SsmLocation) -> Self {
        Self {
            client: client_at(&location).await,
            parameter: location.parameter,
        }
    }

    pub(crate) async fn read(&self) -> Result<String, RepoDidListError> {
        let answer = self
            .client
            .get_parameter()
            .name(&self.parameter)
            .customize()
            .config_override(client_settings(StoreCall::GetParameter).ssm_config())
            .send()
            .await
            .map_err(|failed| unavailable(DisplayErrorContext(failed).to_string()))?;
        saved_text(answer.parameter().and_then(|held| held.value()))
    }

    pub(crate) async fn probe(&self) -> ProbeOutcome {
        list_probe_outcome(&self.parameter, self.read().await)
    }
}

/// The public-repo gate's token (ADR-016 D9, settled 2026-12-31). A
/// SecureString, so the read asks for decryption; the DID list beside it is a
/// plain String and asks for none.
///
/// The token NEVER appears in a returned error: every failure of this read is
/// reported with the parameter's name and the store's reason only, and the
/// value itself leaves here inside a [`SecretToken`], which redacts its own
/// `Debug`.
pub(crate) struct GithubTokenParameter {
    client: Client,
    parameter: String,
}

/// A parameter that holds no value, or a blank one, is no token (ADR-016 D9:
/// "no token configured" is *GitHub does not answer*).
fn token_of(value: Option<&str>) -> Result<SecretToken, GithubTokenError> {
    value
        .and_then(SecretToken::of)
        .ok_or_else(|| GithubTokenError::Unavailable {
            detail: "the parameter store holds no token there".to_string(),
        })
}

impl GithubTokenParameter {
    pub(crate) async fn connect(location: SsmLocation) -> Self {
        Self {
            client: client_at(&location).await,
            parameter: location.parameter,
        }
    }

    pub(crate) async fn read(&self) -> Result<SecretToken, GithubTokenError> {
        let answer = self
            .client
            .get_parameter()
            .name(&self.parameter)
            .with_decryption(true)
            .customize()
            .config_override(client_settings(StoreCall::GetParameter).ssm_config())
            .send()
            .await
            .map_err(|failed| GithubTokenError::Unavailable {
                // The SDK error carries the request, never the value.
                detail: format!("{}: {}", self.parameter, DisplayErrorContext(failed)),
            })?;
        token_of(answer.parameter().and_then(|held| held.value()))
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    fn any_failure() -> impl Strategy<Value = RepoDidListError> {
        "[ -~]{0,20}".prop_flat_map(|detail| {
            prop_oneof![
                Just(RepoDidListError::Unavailable {
                    detail: detail.clone()
                }),
                Just(RepoDidListError::ProbeRefused { detail }),
            ]
        })
    }

    proptest! {
        // ADR-016 D9: the token reaches no log line, no error and no answer.
        // The failure of this read IS logged, so whatever the parameter held
        // may not come back inside it.
        #[test]
        fn the_failure_of_a_token_read_carries_no_part_of_the_value(
            value in "[ \t]{0,3}",
            secret in "github_pat_[a-zA-Z0-9]{8}",
        ) {
            let blank = token_of(Some(&value)).expect_err("a blank parameter is no token");
            let held = token_of(Some(&format!("{value}{secret}"))).expect("a token");

            let rendered = format!("{blank}|{blank:?}|{held:?}");

            prop_assert!(!rendered.contains(&secret), "{}", rendered);
            prop_assert!(!rendered.contains("github_pat"), "{}", rendered);
        }

        // RIO-4, KPI-IXD-4: the loader sees what the operator saved, whitespace
        // and separators included.
        #[test]
        fn the_list_comes_back_exactly_as_saved(
            text in "[ \t\r\n]{0,3}[ -~\t\r\n]{0,40}[ \t\r\n]{0,3}",
        ) {
            prop_assert_eq!(saved_text(Some(&text)), Ok(text));
        }

        // The loader judges the list, so the probe passes whatever it holds.
        #[test]
        fn any_list_that_can_be_read_passes_the_probe(text in "[ -~\n]{0,40}") {
            let outcome = list_probe_outcome("/p", Ok(text));

            prop_assert!(matches!(outcome, ProbeOutcome::Ok), "{:?}", outcome);
        }

        // RIO-5: a list that cannot be read refuses, and the refusal says which.
        #[test]
        fn a_list_that_cannot_be_read_refuses_and_names_the_parameter(
            parameter in "/[a-z/-]{1,20}",
            failed in any_failure(),
        ) {
            let outcome = list_probe_outcome(&parameter, Err(failed.clone()));

            let ProbeOutcome::Refused { reason, detail, structured } = outcome else {
                panic!("a failed read is a refusal")
            };
            prop_assert_eq!(reason, ProbeRefusalReason::IndexerConfigInvalid);
            prop_assert_eq!(detail, failed.to_string());
            prop_assert_eq!(structured, json!({ "parameter": parameter }));
        }
    }

    // bypass: the three shapes a token parameter's value can have; the gate's
    // own `SecretToken::of` owns trimming.
    #[test]
    fn a_parameter_with_no_token_in_it_is_not_a_token() {
        assert!(matches!(
            token_of(None),
            Err(GithubTokenError::Unavailable { .. })
        ));
        assert!(matches!(
            token_of(Some("   ")),
            Err(GithubTokenError::Unavailable { .. })
        ));
        assert!(token_of(Some("github_pat_0")).is_ok());
    }

    // bypass: the one absence a value can have.
    #[test]
    fn an_answer_with_no_value_is_not_a_list() {
        assert!(matches!(
            saved_text(None),
            Err(RepoDidListError::Unavailable { .. })
        ));
    }

    // bypass: a fixed fact of one built client, read back from the SDK config: no
    // default HTTPS client exists here, and a call with no override cannot retry.
    #[tokio::test]
    async fn the_shared_client_has_an_http_client_and_one_attempt() {
        let client = client_at(&SsmLocation {
            region: "us-east-1".to_string(),
            endpoint_url: None,
            parameter: "/p".to_string(),
        })
        .await;

        let config = client.config();
        assert!(config.http_client().is_some());
        assert_eq!(config.retry_config().expect("retry").max_attempts(), 1);
    }
}
