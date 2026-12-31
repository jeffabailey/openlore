//! `RepoName` — one GitHub repository named the way every reader of this
//! workspace compares it (ADR-016 D1/D2).
//!
//! GitHub treats `PriyaRaman/TidePool` and `priyaraman/tidepool` as ONE
//! repo. A gate that keyed its answer by the text a claim happened to carry
//! would ask GitHub twice about one repo and, worse, could hold a "public"
//! answer under one spelling and a "not known" answer under another. So the
//! name is canonical by construction: `RepoName` holds the owner and the
//! repo folded to lower case, and its `Ord`/`Eq` are therefore GitHub's own
//! letter-case-insensitive comparison. A page that wants the display form
//! asks GitHub for `nameWithOwner`.
//!
//! The naming rules themselves stay where they already live: this module
//! reuses `authority`'s login and repo-name predicates rather than restating
//! them, so a subject the authority gate reads as a repo and a name the gate
//! asks GitHub about can never drift apart.

use std::fmt;

use crate::authority::{is_github_login, is_github_repo_name};

/// One GitHub repository, as `owner/name`, folded to lower case.
///
/// The fields are private and the only construction path is
/// [`RepoName::parse`], so a value of this type always names something
/// GitHub could serve: no empty segment, no slash inside a segment, no
/// 300-character owner (ADR-016 D1).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RepoName {
    owner: String,
    name: String,
}

impl RepoName {
    /// The repo `owner/name` names, when both parts are shapes GitHub
    /// accepts; `None` otherwise. Letter case is folded away.
    pub fn parse(owner: &str, name: &str) -> Option<Self> {
        (is_github_login(owner) && is_github_repo_name(name)).then(|| Self {
            owner: owner.to_ascii_lowercase(),
            name: name.to_ascii_lowercase(),
        })
    }

    /// The repo a `owner/name` path names; `None` for any other shape
    /// (no slash, two slashes, an empty part).
    pub fn parse_path(path: &str) -> Option<Self> {
        match path.split('/').collect::<Vec<_>>().as_slice() {
            [owner, name] => Self::parse(owner, name),
            _ => None,
        }
    }

    pub fn owner(&self) -> &str {
        &self.owner
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    /// `owner/name`, lower case — what the gate asks GitHub about.
    pub fn full_name(&self) -> String {
        format!("{}/{}", self.owner, self.name)
    }

    /// Whether `full_name` names this repo, ignoring letter case. GitHub's
    /// own `nameWithOwner` is checked against the name that was asked for,
    /// so a renamed repo does not answer for its old name (ADR-016 D8).
    pub fn is_named_by(&self, full_name: &str) -> bool {
        full_name.eq_ignore_ascii_case(&self.full_name())
    }
}

impl fmt::Display for RepoName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.owner, self.name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn letter_case_names_one_repo() {
        let asked = RepoName::parse("PriyaRaman", "TidePool").expect("a repo");
        assert_eq!(asked, RepoName::parse("priyaraman", "tidepool").unwrap());
        assert_eq!(asked.full_name(), "priyaraman/tidepool");
        assert!(asked.is_named_by("PriyaRaman/TidePool"));
        assert!(!asked.is_named_by("priyaraman/tidepool-2"));
    }

    #[test]
    fn a_shape_github_cannot_serve_is_not_a_repo_name() {
        for (owner, name) in [
            ("", "tidepool"),
            ("priyaraman", ""),
            ("-priyaraman", "tidepool"),
            ("priya raman", "tidepool"),
            ("priyaraman", "."),
            ("priyaraman", ".."),
            ("priyaraman", "tide/pool"),
        ] {
            assert!(
                RepoName::parse(owner, name).is_none(),
                "{owner}/{name} must not name a repo"
            );
        }
    }

    #[test]
    fn only_one_slash_names_a_repo() {
        assert!(RepoName::parse_path("priyaraman/tidepool").is_some());
        assert!(RepoName::parse_path("priyaraman").is_none());
        assert!(RepoName::parse_path("priyaraman/tidepool/docs").is_none());
        assert!(RepoName::parse_path("").is_none());
    }

    proptest! {
        /// Whatever letter case a name arrives in, it names the same repo
        /// and reads back in lower case: the gate cannot hold two answers
        /// for one GitHub repo (ADR-016 D1).
        #[test]
        fn parsing_folds_letter_case_away(
            owner in "[A-Za-z][A-Za-z0-9-]{0,18}[A-Za-z0-9]",
            name in "[A-Za-z][A-Za-z0-9._-]{0,30}",
        ) {
            let parsed = RepoName::parse(&owner, &name).expect("a repo");
            prop_assert_eq!(parsed.owner(), owner.to_ascii_lowercase());
            prop_assert_eq!(parsed.name(), name.to_ascii_lowercase());
            prop_assert_eq!(
                &parsed,
                &RepoName::parse(&owner.to_ascii_uppercase(), &name.to_ascii_uppercase())
                    .expect("a repo")
            );
            let as_written = format!("{owner}/{name}");
            prop_assert!(parsed.is_named_by(&as_written));
        }
    }
}
