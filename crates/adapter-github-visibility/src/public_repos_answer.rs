//! Reading one public-repo gate answer (ADR-016 D1, D8). PURE and total.
//!
//! Moved here unchanged from `adapter-github::client`; `adapter-github`
//! re-exports [`read_public_repos`], so the web app reads answers with this
//! very code (ADR-016 D9: one authority for the gate, no copy).

use crate::public_repos_query::PublicReposQuery;

/// Read one public-repo gate answer (ADR-016 D1). PURE + total.
///
/// A name is `public` ONLY when its alias carries, together: a positive
/// `databaseId`, a `nameWithOwner` that is the name asked for (letter case
/// aside — a renamed repo does not answer for its old name), `visibility`
/// exactly `PUBLIC`, and `isPrivate` exactly `false`.
///
/// A name is a definite "not public" when GitHub says `NOT_FOUND` for it,
/// or serves the repo as not public or under another name. Any other error
/// for the alias (`FORBIDDEN`, a timeout), a bare null and an absent field
/// are no answer: the repo stays hidden, and nothing is dropped for it.
pub fn read_public_repos(
    body: &serde_json::Value,
    asked: &PublicReposQuery,
) -> Result<ports::PublicRepos, String> {
    // A GraphQL failure comes back as 200 with no `data`, or with an error
    // that names no path (`RATE_LIMITED`, a bad token). That is NOT an
    // answer: reading it as "none of these is public" would hold a
    // five-minute negative for repos GitHub never spoke about.
    if whole_answer_failed(body) {
        return Err("the answer carries an error that names no repo".to_string());
    }
    let Some(data) = body.get("data").filter(|data| !data.is_null()) else {
        return Err("the answer carries no `data`".to_string());
    };
    let failed = aliases_with_errors(body);
    let served = |alias: &str, name: &ports::RepoName| match failed.get(alias) {
        // Of the errors GitHub gives for one repo, only `NOT_FOUND` says
        // something about the repo; every other one says nothing.
        Some(true) => Served::NotPublic,
        Some(false) => Served::Unsaid,
        None => data
            .get(alias)
            .map_or(Served::Unsaid, |repo| gate_answer(repo, name)),
    };
    // ADR-016 D8: the control repo guards the WHOLE answer. GitHub serving
    // it as anything but public under its own name means the answer is
    // evidence of nothing — a refused or scope-less token answers for every
    // repo alike, and that must never empty a store.
    let (control_alias, control_name) = &asked.control;
    if !matches!(served(control_alias, control_name), Served::Public(_)) {
        return Err("the control repo of ADR-016 D8 is not confirmed public".to_string());
    }
    let mut read = ports::PublicRepos::default();
    for (alias, name) in &asked.aliases {
        match served(alias, name) {
            Served::Unsaid => continue,
            Served::Public(repo) => {
                read.answered.insert(name.clone());
                read.public.insert(name.clone(), repo);
            }
            Served::Elsewhere(repo) => {
                read.answered.insert(name.clone());
                read.elsewhere.insert(name.clone(), repo);
            }
            Served::NotPublic => {
                read.answered.insert(name.clone());
            }
        }
    }
    Ok(read)
}

/// What GitHub said about ONE name it was asked about (ADR-016 D1 / D8).
#[derive(Debug, Clone, PartialEq, Eq)]
enum Served {
    /// A public repo under exactly the name asked for (letter case aside).
    Public(ports::PublicRepo),
    /// A public repo, but serving under ANOTHER name: a rename or a move.
    Elsewhere(ports::PublicRepo),
    /// GitHub finished saying that nothing public is there under that name.
    NotPublic,
    /// Nothing GitHub finished saying: a bare null, an absent field, an
    /// error that is not `NOT_FOUND`. Nothing may be deleted for it.
    Unsaid,
}

/// What one served repo says about `name`. PURE + total.
fn gate_answer(repo: &serde_json::Value, name: &ports::RepoName) -> Served {
    let read = || -> Option<Served> {
        let repo_id = positive_id_of(repo, "databaseId")?;
        let full_name = text(repo, "nameWithOwner")?;
        let visibility = repo.get("visibility")?.as_str()?;
        let private = repo.get("isPrivate")?.as_bool()?;
        if visibility != "PUBLIC" || private {
            return Some(Served::NotPublic);
        }
        let repo = ports::PublicRepo { repo_id, full_name };
        Some(if name.is_named_by(&repo.full_name) {
            Served::Public(repo)
        } else {
            Served::Elsewhere(repo)
        })
    };
    read().unwrap_or(Served::Unsaid)
}

/// A non-empty text field of a served repo.
fn text(body: &serde_json::Value, field: &str) -> Option<String> {
    body.get(field)?
        .as_str()
        .filter(|text| !text.is_empty())
        .map(str::to_string)
}

/// A numeric id GitHub gives a real repo: never zero.
fn positive_id_of(body: &serde_json::Value, field: &str) -> Option<u64> {
    body.get(field)?.as_u64().filter(|id| *id > 0)
}

/// Whether the answer failed as a whole: an error that names no path
/// belongs to the request, not to one repo.
fn whole_answer_failed(body: &serde_json::Value) -> bool {
    body.get("errors")
        .and_then(serde_json::Value::as_array)
        .is_some_and(|errors| {
            errors.iter().any(|error| {
                !error
                    .get("path")
                    .and_then(serde_json::Value::as_array)
                    .is_some_and(|path| !path.is_empty())
            })
        })
}

/// The aliases GitHub reported an error for, read from each error's `path`,
/// and whether every error of that alias says `NOT_FOUND`: the one error
/// that is an answer about the repo.
fn aliases_with_errors(body: &serde_json::Value) -> std::collections::BTreeMap<&str, bool> {
    let mut failed = std::collections::BTreeMap::new();
    let errors = body.get("errors").and_then(serde_json::Value::as_array);
    for error in errors.into_iter().flatten() {
        let not_found = error.get("type").and_then(serde_json::Value::as_str) == Some("NOT_FOUND");
        let path = error.get("path").and_then(serde_json::Value::as_array);
        for alias in path
            .into_iter()
            .flatten()
            .filter_map(serde_json::Value::as_str)
        {
            *failed.entry(alias).or_insert(true) &= not_found;
        }
    }
    failed
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::public_repos_query::{public_repos_query, public_repos_variables, CONTROL_REPO};

    // Moved from `adapter-github::client` with the gate itself (ADR-016 D9):
    // the same assertions, now beside the code they judge.

    /// One gate question about `full`, control repo and all.
    fn asked(full: &str) -> PublicReposQuery {
        public_repos_query(&[ports::RepoName::parse_path(full).expect("a repo name")])
    }

    /// What GitHub serves for the control repo of ADR-016 D8, public.
    fn control_public() -> serde_json::Value {
        serde_json::json!({
            "databaseId": 724_712, "nameWithOwner": "rust-lang/rust",
            "visibility": "PUBLIC", "isPrivate": false})
    }

    /// `data` with `r0`..`rN` as given, and `asked`'s control repo served
    /// public. Every body of these tests carries it: without it nothing is
    /// an answer at all.
    fn body_for(
        asked: &PublicReposQuery,
        repos: &[(&str, serde_json::Value)],
    ) -> serde_json::Value {
        let mut data = serde_json::Map::new();
        for (alias, repo) in repos {
            data.insert((*alias).to_string(), repo.clone());
        }
        data.insert(asked.control.0.clone(), control_public());
        serde_json::json!({ "data": data })
    }

    /// The same, with `errors` beside the data.
    fn body_with_errors(
        asked: &PublicReposQuery,
        repos: &[(&str, serde_json::Value)],
        errors: Vec<serde_json::Value>,
    ) -> serde_json::Value {
        let mut body = body_for(asked, repos);
        body.as_object_mut()
            .expect("an object")
            .insert("errors".to_string(), serde_json::Value::Array(errors));
        body
    }

    /// ADR-016 D1: a repo counts only with every field right, under the
    /// very name that was asked for.
    // bypass: a closed set of BODY SHAPES; one case per shape IS the universe.
    #[test]
    fn only_a_complete_public_answer_under_the_asked_name_counts() {
        let aliases = asked("priyaraman/tidepool");
        let public = body_for(
            &aliases,
            &[(
                "r0",
                serde_json::json!({"databaseId": 42, "nameWithOwner": "PriyaRaman/TidePool",
                                   "visibility": "PUBLIC", "isPrivate": false}),
            )],
        );
        let answer = read_public_repos(&public, &aliases).expect("an answer");
        assert_eq!(
            answer.public.len(),
            1,
            "letter case aside, this is the repo asked for"
        );
        assert_eq!(
            answer.public.values().next().unwrap().full_name,
            "PriyaRaman/TidePool"
        );
        assert_eq!(answer.answered.len(), 1);

        for (why, repo) in [
            (
                "private",
                serde_json::json!({"databaseId": 42, "nameWithOwner": "priyaraman/tidepool", "visibility": "PUBLIC", "isPrivate": true}),
            ),
            (
                "internal",
                serde_json::json!({"databaseId": 42, "nameWithOwner": "priyaraman/tidepool", "visibility": "INTERNAL", "isPrivate": false}),
            ),
            (
                "no visibility",
                serde_json::json!({"databaseId": 42, "nameWithOwner": "priyaraman/tidepool", "isPrivate": false}),
            ),
            (
                "no isPrivate",
                serde_json::json!({"databaseId": 42, "nameWithOwner": "priyaraman/tidepool", "visibility": "PUBLIC"}),
            ),
            (
                "no databaseId",
                serde_json::json!({"nameWithOwner": "priyaraman/tidepool", "visibility": "PUBLIC", "isPrivate": false}),
            ),
            (
                "another name",
                serde_json::json!({"databaseId": 42, "nameWithOwner": "priyaraman/tidepool-2", "visibility": "PUBLIC", "isPrivate": false}),
            ),
            ("null", serde_json::Value::Null),
        ] {
            let body = body_for(&aliases, &[("r0", repo)]);
            let answer = read_public_repos(&body, &aliases).expect("an answer");
            assert!(answer.public.is_empty(), "{why} must not count as public");
            // ADR-016 D8: only what GitHub finished saying is evidence.
            let definite = ["private", "internal", "another name"].contains(&why);
            assert_eq!(!answer.answered.is_empty(), definite, "{why}");
            // ADR-016 D8: a public repo under ANOTHER name is the third
            // fact a sweep needs, and is public under no name it was asked.
            assert_eq!(
                answer.elsewhere.len(),
                usize::from(why == "another name"),
                "{why}"
            );
        }
    }

    /// The review of 2026-12-30: a 200 that carries no answer is NOT an
    /// answer. Reading it as "not public" would hold a negative for five
    /// minutes about repos GitHub never spoke of.
    #[test]
    fn a_body_that_carries_no_answer_is_an_error() {
        let aliases = asked("priyaraman/tidepool");
        let control_alias = aliases.control.0.clone();
        for body in [
            serde_json::json!({}),
            serde_json::json!({"data": serde_json::Value::Null}),
            serde_json::json!({"errors": [{"type": "RATE_LIMITED", "message": "quota spent"}]}),
            body_with_errors(
                &aliases,
                &[("r0", serde_json::Value::Null)],
                vec![serde_json::json!({"message": "no path here"})],
            ),
            // ADR-016 D8: the control repo not confirmed public is no answer
            // about anything, however complete the rest of the body is.
            serde_json::json!({"data": {"r0": {
                "databaseId": 7, "nameWithOwner": "priyaraman/tidepool",
                "visibility": "PUBLIC", "isPrivate": false}}}),
            serde_json::json!({"data": {
                &control_alias: {"databaseId": 724_712, "nameWithOwner": "rust-lang/rust",
                                 "visibility": "PRIVATE", "isPrivate": true}}}),
        ] {
            assert!(
                read_public_repos(&body, &aliases).is_err(),
                "{body} is no answer"
            );
        }
        // An error that names ONE repo still leaves the others readable.
        let two = public_repos_query(&[
            ports::RepoName::parse_path("priyaraman/tidepool").unwrap(),
            ports::RepoName::parse_path("acme/secret").unwrap(),
        ]);
        let body = body_with_errors(
            &two,
            &[
                (
                    "r0",
                    serde_json::json!({"databaseId": 7, "nameWithOwner": "priyaraman/tidepool",
                                       "visibility": "PUBLIC", "isPrivate": false}),
                ),
                ("r1", serde_json::Value::Null),
            ],
            vec![serde_json::json!({"message": "something went wrong", "path": ["r1"]})],
        );
        let answer = read_public_repos(&body, &two).expect("a partial answer");
        assert_eq!(answer.public.len(), 1);
        assert_eq!(answer.answered.len(), 1, "an error is no answer about r1");
    }

    /// Every name is asked about under its own variables: GitHub refuses the
    /// whole question over one comma.
    #[test]
    fn the_gate_question_declares_each_name_once() {
        let names = ["acme/one", "acme/two", "acme/three"]
            .map(|path| ports::RepoName::parse_path(path).expect("a name"));
        let asked = public_repos_query(&names);
        assert!(
            asked.query.starts_with(
                "query PublicRepos($o0: String!, $n0: String!, $o1: String!, $n1: String!, \
                 $o2: String!, $n2: String!, $o3: String!, $n3: String!) {"
            ),
            "{}",
            asked.query
        );
        assert_eq!(asked.aliases.len(), 3, "the control is not an asked name");
        assert_eq!(asked.control.0, "r3", "and it goes last, in every request");
        assert_eq!(asked.control.1.full_name(), "rust-lang/rust");
    }

    /// Zero is no repo's id, so an answer that carries it says nothing.
    #[test]
    fn a_repo_id_of_zero_is_no_answer() {
        let aliases = asked("acme/secret");
        let body = body_for(
            &aliases,
            &[(
                "r0",
                serde_json::json!({"databaseId": 0, "nameWithOwner": "acme/secret",
                                   "visibility": "PUBLIC", "isPrivate": false}),
            )],
        );
        let answer = read_public_repos(&body, &aliases).expect("an answer");
        assert_eq!(answer, ports::PublicRepos::default());
    }

    /// ADR-016 D8: of the errors GitHub gives for one repo, only `NOT_FOUND`
    /// says something about the repo; the rest say nothing.
    #[test]
    fn only_not_found_is_an_answer_about_one_repo() {
        let aliases = asked("acme/secret");
        for (kinds, answered) in [
            (vec!["NOT_FOUND"], 1),
            (vec!["FORBIDDEN"], 0),
            (vec!["INTERNAL"], 0),
            (vec!["NOT_FOUND", "FORBIDDEN"], 0),
        ] {
            let errors: Vec<_> = kinds
                .iter()
                .map(|kind| serde_json::json!({"type": kind, "path": ["r0"]}))
                .collect();
            let body = body_with_errors(&aliases, &[("r0", serde_json::Value::Null)], errors);
            let answer = read_public_repos(&body, &aliases).expect("an answer");
            assert!(answer.public.is_empty(), "{kinds:?}");
            assert_eq!(answer.answered.len(), answered, "{kinds:?}");
        }
    }

    /// ADR-016 D1: every name travels as a variable, never as query text.
    #[test]
    fn no_repo_name_reaches_the_query_text() {
        let names = vec![
            ports::RepoName::parse("priyaraman", "tidepool").unwrap(),
            ports::RepoName::parse("acme", "secret").unwrap(),
        ];
        let query = public_repos_query(&names);
        assert!(!query.query.contains("tidepool"), "{}", query.query);
        assert!(!query.query.contains("secret"), "{}", query.query);
        let variables = public_repos_variables(&names);
        assert_eq!(variables["o1"], "acme");
        assert_eq!(variables["n1"], "secret");
        // ADR-016 D8: the control repo is in EVERY request's variables, as
        // the alias the query declares for it.
        assert_eq!(variables["o2"], CONTROL_REPO.0);
        assert_eq!(variables["n2"], CONTROL_REPO.1);
    }
}
