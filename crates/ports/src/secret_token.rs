//! The gate's token, which no log, answer or error may carry (ADR-016 D9,
//! settled 2026-12-31).

use std::fmt;

/// A GitHub token, kept out of every rendering of the value that holds it.
///
/// `Debug` is written by hand and prints no part of the token, so a
/// `{:?}` of the gate, of a wiring that holds it, or of an error that
/// captured one cannot leak it. The only way to the text is
/// [`SecretToken::authorization_header`], which hands it to the HTTP
/// client and to nothing else.
#[derive(Clone, PartialEq, Eq)]
pub struct SecretToken(String);

impl SecretToken {
    /// The token as configured. An empty or blank text is no token at all
    /// (`None`): a blank setting is "GitHub does not answer" (ADR-016 D9),
    /// never a request with an empty `Authorization` header.
    #[must_use]
    pub fn of(text: &str) -> Option<Self> {
        let trimmed = text.trim();
        (!trimmed.is_empty()).then(|| Self(trimmed.to_string()))
    }

    /// The `Authorization` header value GitHub expects, exactly as
    /// `adapter-github` sends it.
    #[must_use]
    pub fn authorization_header(&self) -> String {
        format!("token {}", self.0)
    }
}

impl fmt::Debug for SecretToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SecretToken(<redacted>)")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ADR-016 D9: the token reaches no log line and no answer. `Debug` is
    /// how a value leaks by accident, so it carries nothing of the token.
    #[test]
    fn debug_output_carries_no_part_of_the_token() {
        let token = SecretToken::of("github_pat_not_a_real_token_000000").expect("a token");

        let rendered = format!("{token:?}");

        assert!(
            !rendered.contains("github_pat"),
            "the Debug output carries the token: {rendered}"
        );
        assert_eq!(
            token.authorization_header(),
            "token github_pat_not_a_real_token_000000",
            "the header is the one adapter-github sends"
        );
    }

    /// A blank setting is no token, so the gate confirms nothing instead of
    /// asking GitHub with an empty header.
    #[test]
    fn a_blank_setting_is_no_token() {
        assert_eq!(SecretToken::of("   "), None);
        assert_eq!(SecretToken::of(""), None);
        assert!(SecretToken::of(" abc ").is_some(), "spaces are trimmed");
    }
}
