//! The GraphQL question the public-repo gate asks (ADR-016 D1, D8). PURE.
//!
//! Moved here unchanged from `adapter-github::client` so that the index
//! programs can ask it without linking the rest of the GitHub adapter
//! (ADR-016 D9). `adapter-github` re-exports these names, so the web app's
//! behaviour is the same code.

/// One public-repo gate query: the text, and which alias stands for which
/// name (ADR-016 D1). PURE.
pub struct PublicReposQuery {
    pub query: String,
    /// `(alias, name)` in the order the names were asked about.
    pub aliases: Vec<(String, ports::RepoName)>,
    /// The alias the control repo travels under (ADR-016 D8). It is asked
    /// about in EVERY request, never only the first of several.
    pub control: (String, ports::RepoName),
}

/// The repo GitHub always serves publicly, asked about in every gate request
/// (ADR-016 D8). If GitHub does not call THIS repo public, the answer counts
/// for nothing: a token that can read no repo at all must not empty a store.
pub const CONTROL_REPO: (&str, &str) = ("rust-lang", "rust");

/// The control repo as a name (ADR-016 D8). Total: the constant parses.
pub(crate) fn control_repo() -> ports::RepoName {
    ports::RepoName::parse(CONTROL_REPO.0, CONTROL_REPO.1)
        .expect("the control repo of ADR-016 D8 is a repo name")
}

/// Every name ONE gate request asks about: the names wanted, then the
/// control repo (ADR-016 D8). The one owner of "the control goes last", so
/// the query text and its variables cannot disagree about which alias is
/// which name. PURE.
fn asked_with_control(names: &[ports::RepoName]) -> Vec<ports::RepoName> {
    let mut asked = names.to_vec();
    asked.push(control_repo());
    asked
}

/// Build the ONE GraphQL question the gate asks: for each name, is GitHub
/// serving a public repo under exactly that name (ADR-016 D1)? PURE.
///
/// Every owner and name travels as a VARIABLE, never as query text, so a
/// repo whose name carries a quote or a brace cannot rewrite the question.
pub fn public_repos_query(names: &[ports::RepoName]) -> PublicReposQuery {
    let asked = asked_with_control(names);
    let mut declarations = String::new();
    let mut fields = String::new();
    let mut aliases = Vec::with_capacity(asked.len());
    for (index, name) in asked.iter().enumerate() {
        let alias = format!("r{index}");
        if index > 0 {
            declarations.push_str(", ");
        }
        declarations.push_str(&format!("$o{index}: String!, $n{index}: String!"));
        fields.push_str(&format!(
            "    {alias}: repository(owner: $o{index}, name: $n{index}) \
{{ databaseId nameWithOwner visibility isPrivate }}\n"
        ));
        aliases.push((alias, name.clone()));
    }
    let control = aliases.pop().expect("the control repo is always asked");
    PublicReposQuery {
        query: format!("query PublicRepos({declarations}) {{\n{fields}}}\n"),
        aliases,
        control,
    }
}

/// The variables one public-repo gate query travels with. PURE.
pub fn public_repos_variables(names: &[ports::RepoName]) -> serde_json::Value {
    let mut variables = serde_json::Map::new();
    for (index, name) in asked_with_control(names).iter().enumerate() {
        variables.insert(format!("o{index}"), serde_json::json!(name.owner()));
        variables.insert(format!("n{index}"), serde_json::json!(name.name()));
    }
    serde_json::Value::Object(variables)
}
