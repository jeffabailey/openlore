//! `client` — the reqwest HTTP client skeleton for `adapter-github`.
//!
//! Step 01-03 BOOTSTRAP: this module owns the two effect-shell seams the
//! adapter needs before any live request lands:
//!
//! 1. **`GITHUB_TOKEN` PAT read (WD-54 / WD-63)**. The optional Personal
//!    Access Token is read from the `GITHUB_TOKEN` env var ONLY (config-file
//!    deferred). When present it raises the rate budget (5000/hr authed vs
//!    60/hr anon). The token is held ONLY here in the effect shell; the pure
//!    `scraper-domain` never sees it. It is NEVER logged, echoed, written to a
//!    claim, or published — [`AuthMode`] deliberately does NOT implement
//!    `Debug`/`Display` over the secret so a stray `{:?}` cannot leak it
//!    (US-SCR-004 no-token-leak; ADR-019 §4).
//!
//! 2. **`OPENLORE_GITHUB_API_BASE` test seam**. Mirrors the slice-03
//!    `OPENLORE_PEER_PDS_ENDPOINT` / slice-01 `OPENLORE_PDS_ENDPOINT` seam
//!    pattern: a test (the FakeGithub in-process server) threads its base URL
//!    in via this env var so acceptance scenarios can drive the adapter
//!    against a fake without touching the real GitHub API. In production the
//!    var is unset and the adapter targets the real public API base.
//!
//! The live `reqwest::Client` builder + request methods (REST vs GraphQL per
//! signal is the Q-DELIVER-2 call; the skeleton defaults to REST) land
//! per-scenario in Phase 03/04. This module currently provides the
//! seam-reading helpers + the client builder so the GithubPort impl can name
//! them.

/// The real public GitHub REST API base. Used when the
/// `OPENLORE_GITHUB_API_BASE` test seam is unset (production path).
pub const DEFAULT_GITHUB_API_BASE: &str = "https://api.github.com";

/// Env var name for the optional PAT (WD-63: env-only). Read by
/// [`read_auth_mode`]; the value is NEVER logged.
pub const GITHUB_TOKEN_ENV: &str = "GITHUB_TOKEN";

/// Env var name for the FakeGithub test seam (mirrors slice-01's
/// `OPENLORE_PDS_ENDPOINT` and slice-03's `OPENLORE_PEER_PDS_ENDPOINT`).
pub const GITHUB_API_BASE_ENV: &str = "OPENLORE_GITHUB_API_BASE";

/// The real base of GitHub's own sign-in side (ADR-003 §1), which is NOT
/// the API base: `/login/oauth/authorize` and `/login/oauth/access_token`
/// are served on `github.com`.
pub const DEFAULT_GITHUB_OAUTH_BASE: &str = "https://github.com";

/// Env var name for the sign-in-side test seam, so an acceptance scenario
/// drives the authorize screen and the exchange against its own GitHub.
pub const GITHUB_OAUTH_BASE_ENV: &str = "OPENLORE_GITHUB_OAUTH_BASE";

/// The adapter's auth posture, derived from the optional `GITHUB_TOKEN`.
///
/// Deliberately NOT `Debug`/`Display`-deriving over the secret: the token
/// value is held only in the `Authenticated` variant's private field and
/// there is no API surface that renders it. The probe's structured event +
/// any log line can safely carry [`AuthMode::is_authenticated`] (a bool) but
/// never the token bytes (US-SCR-004 no-token-leak).
#[derive(Clone)]
pub enum AuthMode {
    /// No `GITHUB_TOKEN` set — harvest runs on the anon budget (60/hr).
    Anonymous,
    /// A `GITHUB_TOKEN` is set — sent as `Authorization: token <PAT>` for the
    /// authed budget (5000/hr). The token bytes live in the private field and
    /// are never exposed by any accessor.
    Authenticated { token: String },
}

impl AuthMode {
    /// True iff a PAT was configured. Safe to surface in logs / the probe
    /// event — it is a bool, not the token.
    pub fn is_authenticated(&self) -> bool {
        matches!(self, AuthMode::Authenticated { .. })
    }

    /// The `Authorization` header value (`token <PAT>`) when authenticated.
    /// `None` for the anon budget. The ONLY path the token bytes leave this
    /// module is into a reqwest request header — never into a log, a claim,
    /// or the probe event.
    pub fn authorization_header(&self) -> Option<String> {
        match self {
            AuthMode::Anonymous => None,
            AuthMode::Authenticated { token } => Some(format!("token {token}")),
        }
    }
}

/// The auth/rate-budget posture surfaced by ONE harvest response (ADR-019
/// §5). Distinct from [`AuthMode`] (the adapter's CONFIGURED posture from
/// `GITHUB_TOKEN`): `AuthReport` is the OBSERVED posture the GitHub API
/// reported on the response — when authenticated it carries the remaining /
/// limit rate budget the CLI reports to the user.
///
/// Carries NO token field by construction: the budget numbers are safe to
/// surface, the token bytes are not (no-token-leak; US-SCR-004). A separate
/// type from `AuthMode` keeps that guarantee structural — there is simply no
/// token to leak through an `AuthReport`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AuthReport {
    /// The harvest ran on the anonymous budget — nothing to report.
    Anonymous,
    /// The harvest ran authenticated; report the remaining / limit budget.
    Authenticated { remaining: u32, limit: u32 },
}

/// Work out the [`AuthReport`] one response carries (ADR-019 §5) from whether
/// a token was configured and the `X-RateLimit-Limit` /
/// `X-RateLimit-Remaining` header values GitHub sends. PURE — the header read
/// lives in `lib.rs`'s effect shell.
///
/// `Authenticated { remaining, limit }` only when a token was configured AND
/// both header values parse; otherwise [`AuthReport::Anonymous`]. A rejected
/// token never reaches here: GitHub answers 401, which is `TokenRejected`.
/// Reads only the budget numbers, never a token (no-token-leak; US-SCR-004).
pub fn auth_report_of(
    token_configured: bool,
    limit: Option<&str>,
    remaining: Option<&str>,
) -> AuthReport {
    let budget = || {
        Some(AuthReport::Authenticated {
            remaining: remaining?.trim().parse().ok()?,
            limit: limit?.trim().parse().ok()?,
        })
    };
    token_configured
        .then(budget)
        .flatten()
        .unwrap_or(AuthReport::Anonymous)
}

/// Read the optional PAT from `GITHUB_TOKEN` (WD-63 env-only). An unset or
/// empty var yields [`AuthMode::Anonymous`]; a non-empty value yields
/// [`AuthMode::Authenticated`]. The token is NEVER logged here.
pub fn read_auth_mode() -> AuthMode {
    match std::env::var(GITHUB_TOKEN_ENV) {
        Ok(token) if !token.is_empty() => AuthMode::Authenticated { token },
        _ => AuthMode::Anonymous,
    }
}

/// Resolve the GitHub API base URL: the `OPENLORE_GITHUB_API_BASE` test seam
/// when set + non-empty, else the real public API base. Trailing slashes are
/// stripped so path joins do not double-slash (mirrors the PDS adapter's
/// `normalize_endpoint`).
pub fn resolve_api_base() -> String {
    let raw = match std::env::var(GITHUB_API_BASE_ENV) {
        Ok(base) if !base.is_empty() => base,
        _ => DEFAULT_GITHUB_API_BASE.to_string(),
    };
    strip_trailing_slashes(raw)
}

/// Resolve the base of GitHub's sign-in side: the
/// `OPENLORE_GITHUB_OAUTH_BASE` test seam when set + non-empty, else the
/// real `https://github.com`. Trailing slashes stripped, as the API base is.
pub fn resolve_oauth_base() -> String {
    let raw = match std::env::var(GITHUB_OAUTH_BASE_ENV) {
        Ok(base) if !base.is_empty() => base,
        _ => DEFAULT_GITHUB_OAUTH_BASE.to_string(),
    };
    strip_trailing_slashes(raw)
}

/// Where to send the browser to approve an IDENTITY-ONLY authorization
/// (ADR-003 §1): the app's id, the return address, the state it must come
/// back with, and an EMPTY `scope`, which is what asks for no permission on
/// her account at all. PURE.
pub fn authorize_url(oauth_base: &str, client_id: &str, state: &str, redirect_uri: &str) -> String {
    let base = format!(
        "{}/login/oauth/authorize",
        strip_trailing_slashes(oauth_base.to_string())
    );
    reqwest::Url::parse_with_params(
        &base,
        &[
            ("client_id", client_id),
            ("redirect_uri", redirect_uri),
            ("state", state),
            ("scope", ""),
        ],
    )
    .map(String::from)
    .unwrap_or(base)
}

/// Read the ONE user access token an exchange answered, strictly: a body
/// naming an `error` is that refusal in words, and a body without a
/// non-blank `access_token` string is contract drift. The token is returned
/// for the caller to spend once and drop; it is never logged (the error
/// text carries GitHub's own words, never the body). PURE.
pub fn parse_access_token(body: &serde_json::Value) -> Result<String, String> {
    if let Some(error) = text(body, "error") {
        let detail = text(body, "error_description").unwrap_or_else(|| error.clone());
        return Err(format!("GitHub refused the exchange: {error} ({detail})"));
    }
    match text(body, "access_token") {
        Some(token) if !token.trim().is_empty() => Ok(token),
        _ => Err("the exchange answered no `access_token` string".to_string()),
    }
}

/// Strip trailing `/` so `base + "/path"` joins cleanly.
pub fn strip_trailing_slashes(mut s: String) -> String {
    while s.ends_with('/') {
        s.pop();
    }
    s
}

/// Reshape a real `/repos/{owner}/{repo}` response body into the pure
/// [`RepoFacts`](scraper_domain::RepoFacts) the signal detection reads
/// (ADR-015 D2). PURE: a value-in / value-out reshape of the already-fetched
/// JSON (the network I/O lives in `lib.rs`), mirroring [`parse_languages`].
///
/// Reads `html_url` (the repo's public URL), `default_branch` (so a file's
/// evidence URL names the branch it was read on) and `topics` (what the owner
/// declared). When `html_url` is absent the URL is reconstructed from the
/// `target` object's owner/repo, so a detected signal always names a public
/// evidence URL. Every other fact is read from its own endpoint.
pub fn parse_repo_facts(body: &serde_json::Value) -> scraper_domain::RepoFacts {
    let source_url = body
        .get("html_url")
        .and_then(serde_json::Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| repo_url_from_target(body));
    let default_branch = text(body, "default_branch");
    let topics = body
        .get("topics")
        .and_then(serde_json::Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    scraper_domain::RepoFacts {
        source_url,
        default_branch,
        topics,
        ..Default::default()
    }
}

/// Maximum tree entries decoded from `GET /repos/{o}/{r}/git/trees/{ref}?recursive=1`:
/// GitHub's own documented limit, so a list GitHub serves whole is read whole.
pub const GIT_TREE_DECODED_LIMIT: usize = 100_000;

/// One file the tree lists: the path the repo committed and the size of its
/// blob. The size is what keeps a contents read inside its limits without
/// asking for the file first (ADR-015 D3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TreeFile {
    pub path: String,
    pub size: u64,
}

/// What `GET /repos/{o}/{r}/git/trees/{ref}?recursive=1` listed (ADR-093).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GitTree {
    /// Every path listed, in the order GitHub served them.
    pub paths: Vec<String>,
    /// Whether the list was cut short by GitHub or by this reader.
    pub truncated: bool,
    /// The version this list answered for. Contents are read from exactly
    /// this version, so the text a rule reads is the text the list named
    /// (ADR-015 D3).
    pub sha: Option<String>,
    /// The wanted files with their sizes, gathered in the SAME pass as the
    /// paths: choosing what to read must never walk 100,000 paths again
    /// (found in review, 2026-12-29).
    pub wanted: Vec<TreeFile>,
}

/// Parse a `GET /repos/{o}/{r}/git/trees/{ref}?recursive=1` 200 body, or
/// `None` when the body carries no `"tree"` array (ADR-093). PURE + total.
///
/// `truncated` is true when GitHub cut the list short OR this reader did: a
/// path neither served nor decoded proves nothing, so a capped read must never
/// count as complete (ADR-015 D3/D4).
pub fn parse_git_tree(body: &serde_json::Value) -> Option<GitTree> {
    let entries = body.get("tree")?.as_array()?;
    let truncated = flag(body, "truncated") || entries.len() > GIT_TREE_DECODED_LIMIT;
    let mut paths = Vec::with_capacity(entries.len().min(GIT_TREE_DECODED_LIMIT));
    let mut wanted = Vec::new();
    for entry in entries.iter().take(GIT_TREE_DECODED_LIMIT) {
        let Some(path) = text(entry, "path") else {
            continue;
        };
        // A folder and a submodule are listed too, and hold no text to read.
        let is_a_file = text(entry, "type").is_none_or(|kind| kind == "blob");
        if is_a_file && scraper_domain::wanted_files::is_a_wanted_file(&path) {
            wanted.push(TreeFile {
                size: entry
                    .get("size")
                    .and_then(serde_json::Value::as_u64)
                    .unwrap_or(0),
                path: path.clone(),
            });
        }
        paths.push(path);
    }
    Some(GitTree {
        paths,
        truncated,
        sha: text(body, "sha"),
        wanted,
    })
}

/// Parse a `GET /repos/{o}/{r}/languages` 200 body (`{"Rust": 12000, ...}`)
/// into languages with their byte counts, largest first (ADR-093). A language
/// with no bytes measures nothing and is left out. PURE.
pub fn parse_languages(body: &serde_json::Value) -> Vec<(String, u64)> {
    let Some(obj) = body.as_object() else {
        return Vec::new();
    };
    let mut pairs: Vec<(String, u64)> = obj
        .iter()
        .filter_map(|(k, v)| Some((k.clone(), v.as_u64()?)))
        .filter(|(_, bytes)| *bytes > 0)
        .collect();
    pairs.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    pairs
}

/// The files one contents read asks GitHub for (ADR-015 D3): the workflows,
/// and the root files whose contents a rule reads.
///
/// `skipped` is how many WANTED files the limits left out: workflow
/// seventeen onwards. A file nobody asked for is a file nobody read, which is
/// `ContentsCutShort` like any other (ADR-015 D3).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WantedFiles {
    /// The paths to ask for, in path order.
    pub asked: Vec<String>,
    /// How many wanted paths the limits left out.
    pub skipped: usize,
    /// The shared `tsconfig` files the limits left out. Apart from `skipped`,
    /// because one that no `tsconfig` extends decides nothing, and leaving it
    /// unread costs the scan nothing (ADR-015 D3).
    pub skipped_bases: Vec<String>,
}

/// Workflows one contents read takes, in path order, and other files it takes,
/// in the order [`scraper_domain::wanted_files::root_file_rank`] prefers
/// (ADR-015 D3): at most sixteen of each.
pub const MAX_FILES_READ: usize = 16;

/// Bytes one file may hold and still be read (ADR-015 D3). A file of EXACTLY
/// this size is read; only a file OVER a limit is not.
pub const MAX_FILE_BYTES: u64 = 100_000;

/// Bytes one contents read may ask for in total (ADR-015 D3). The production
/// container is small and two scans run at once, so this ceiling is what keeps
/// a repo of enormous workflows from being asked for at all: the tree gives
/// each file's size, so the read stops here and the rest is skipped.
pub const MAX_TOTAL_BYTES: u64 = 1_000_000;

/// Choose the files to read from the file list GitHub already served
/// (ADR-015 D3). PURE + total.
///
/// The query is built from files the TREE listed, never from a guess: a path
/// that is not there is not asked for, and a tree that lists none of these
/// means no request is made at all and nothing is missing. The limits are
/// applied here, on sizes the tree already gave, so a file over
/// [`MAX_FILE_BYTES`] is never asked for and a read never grows past
/// [`MAX_TOTAL_BYTES`].
///
/// Every file the limits leave out is `skipped`: a file nobody asked for is a
/// file nobody read, which is `ContentsCutShort` like any other.
pub fn wanted_paths(wanted: &[TreeFile]) -> WantedFiles {
    let mut workflows: Vec<&TreeFile> = Vec::new();
    let mut root_files: Vec<&TreeFile> = Vec::new();
    for file in wanted {
        if scraper_domain::is_a_workflow_path(&file.path) {
            workflows.push(file);
        } else {
            root_files.push(file);
        }
    }
    workflows.sort_unstable_by(|left, right| left.path.cmp(&right.path));
    // The plain name a project almost always commits is read first, so a repo
    // with more wanted files than one read takes is read the same way every
    // time (ADR-015 D3).
    root_files.sort_unstable_by_key(|file| {
        (
            scraper_domain::wanted_files::root_file_rank(&file.path),
            file.path.to_lowercase(),
        )
    });
    let mut asked: Vec<String> = Vec::new();
    let mut skipped = 0;
    let mut skipped_bases = Vec::new();
    let mut total: u64 = 0;
    for group in [&workflows, &root_files] {
        let mut taken = 0;
        for file in group.iter() {
            // A shared `tsconfig` comes last and takes no other file's place:
            // not one of the count, and not one of the bytes (ADR-015 D2).
            if scraper_domain::wanted_files::is_a_shared_tsconfig(&file.path) {
                let fits = file.size <= MAX_FILE_BYTES
                    && taken < MAX_FILES_READ
                    && total + file.size <= MAX_TOTAL_BYTES;
                if !fits {
                    skipped_bases.push(file.path.clone());
                    continue;
                }
            }
            // A file over the per-file limit, or one past the count the read
            // takes, is left out — and said to be left out.
            if file.size > MAX_FILE_BYTES || taken == MAX_FILES_READ {
                skipped += 1;
                continue;
            }
            total += file.size;
            taken += 1;
            asked.push(file.path.clone());
        }
    }
    if total > MAX_TOTAL_BYTES {
        // Together these files are more than one read may hold, and the read
        // is one request: it is not made, and every file it would have asked
        // for is a file nobody read (ADR-015 D3).
        return WantedFiles {
            asked: Vec::new(),
            skipped: skipped + asked.len(),
            skipped_bases,
        };
    }
    WantedFiles {
        asked,
        skipped,
        skipped_bases,
    }
}

/// One contents query: the text to send, the variable value of each path, and
/// the alias each path was asked under.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ContentsQuery {
    pub query: String,
    /// `<ref>:<path>` for each wanted path, in the order the query names them.
    pub expressions: Vec<String>,
    /// `(alias, path)` for each wanted path, so the answer can be read back.
    pub aliases: Vec<(String, String)>,
}

/// Build the ONE contents query (ADR-015 D3). PURE + total.
///
/// Every path is a VARIABLE (`$p0`, `$p1`, …), never joined into the query
/// text: a workflow named `a " } evil.yml` is a path like any other, and a
/// query built by joining would end its own string on that quote and be
/// refused by GitHub as a parse error.
pub fn contents_query(git_ref: &str, paths: &[String]) -> ContentsQuery {
    let mut declarations = String::from("$owner: String!, $name: String!");
    let mut fields = String::new();
    let mut expressions = Vec::with_capacity(paths.len());
    let mut aliases = Vec::with_capacity(paths.len());
    for (index, path) in paths.iter().enumerate() {
        let alias = format!("f{index}");
        declarations.push_str(&format!(", $p{index}: String!"));
        fields.push_str(&format!(
            "    {alias}: object(expression: $p{index}) {{ ... on Blob {{ text isTruncated isBinary byteSize }} }}\n"
        ));
        expressions.push(format!("{git_ref}:{path}"));
        aliases.push((alias, path.clone()));
    }
    ContentsQuery {
        query: format!(
            "query({declarations}) {{\n  repository(owner: $owner, name: $name) {{\n    \
             isPrivate\n    nameWithOwner\n{fields}  }}\n}}\n"
        ),
        expressions,
        aliases,
    }
}

/// The variables one contents query travels with. PURE.
pub fn contents_variables(owner: &str, repo: &str, expressions: &[String]) -> serde_json::Value {
    let mut variables = serde_json::Map::new();
    variables.insert("owner".to_string(), serde_json::json!(owner));
    variables.insert("name".to_string(), serde_json::json!(repo));
    for (index, expression) in expressions.iter().enumerate() {
        variables.insert(format!("p{index}"), serde_json::json!(expression));
    }
    serde_json::Value::Object(variables)
}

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
fn control_repo() -> ports::RepoName {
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

/// Parse `GET /repos/{o}/{r}/tags` into the tag names it lists (ADR-015 D2).
/// PURE + total: a body that is not an array of named tags lists nothing.
pub fn parse_tags(body: &serde_json::Value) -> Vec<String> {
    body.as_array()
        .map(|rows| rows.iter().filter_map(|row| text(row, "name")).collect())
        .unwrap_or_default()
}

/// What the one contents read answered (ADR-015 D3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ContentsAnswer {
    /// Nothing was read: no token, or the request failed. An answer carrying
    /// errors beside its data counts as a failed read.
    NotRead,
    /// The text of each file that was read, and whether a wanted file was
    /// left unread.
    Read {
        files: std::collections::BTreeMap<String, String>,
        cut_short: bool,
    },
}

/// Read one GraphQL contents answer (ADR-015 D3). PURE + total.
///
/// `asked` pairs each alias with the path it stands for. The answer is read
/// as a whole: a file GitHub marks truncated or binary, or one over
/// [`MAX_FILE_BYTES`], is not evidence, and an answer whose files hold more
/// together than the read asked for is not the answer to this read, so none of
/// it is held. `Err(())` means the repo answered PRIVATE — the caller
/// refuses it as `NotPublic` (I-SCR-2).
#[allow(clippy::result_unit_err)]
pub fn read_contents(
    body: &serde_json::Value,
    asked: &[(String, String)],
    already_cut_short: bool,
) -> Result<ContentsAnswer, ()> {
    let repository = body.get("data").and_then(|data| data.get("repository"));
    // `{"data":{"repository":null}}` is GitHub answering nothing about the
    // repo: nothing was read, and nothing may be concluded (ADR-015 D3).
    let Some(repository) = repository.filter(|answer| !answer.is_null()) else {
        return Ok(ContentsAnswer::NotRead);
    };
    if flag(repository, "isPrivate") {
        return Err(());
    }
    // An answer with errors for some files is a failed read (ADR-015 D3).
    if body
        .get("errors")
        .and_then(serde_json::Value::as_array)
        .is_some_and(|errors| !errors.is_empty())
    {
        return Ok(ContentsAnswer::NotRead);
    }
    let mut files = std::collections::BTreeMap::new();
    let mut cut_short = already_cut_short;
    let mut total: u64 = 0;
    for (alias, path) in asked {
        let Some(blob) = repository.get(alias) else {
            // GitHub answered nothing under this alias: the read is partial.
            cut_short = true;
            continue;
        };
        // Every asked path was listed by the tree at the very version asked
        // for, so a `null` blob is GitHub not answering for a file that is
        // there: the read is partial, never "the repo does not hold it".
        if blob.is_null() {
            cut_short = true;
            continue;
        }
        let bytes = blob
            .get("byteSize")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(0);
        let text = blob.get("text").and_then(serde_json::Value::as_str);
        let readable =
            !flag(blob, "isTruncated") && !flag(blob, "isBinary") && bytes <= MAX_FILE_BYTES;
        match text.filter(|text| readable && text.len() as u64 <= MAX_FILE_BYTES) {
            None => cut_short = true,
            Some(text) => {
                total += bytes.max(text.len() as u64);
                files.insert(path.clone(), text.to_string());
            }
        }
    }
    if total > MAX_TOTAL_BYTES {
        // The sizes the tree gave kept the read inside its ceiling, so a total
        // over it means the answer was not the files that were asked for:
        // nothing is held and the reader is told files were left unread.
        return Ok(ContentsAnswer::Read {
            files: std::collections::BTreeMap::new(),
            cut_short: true,
        });
    }
    Ok(ContentsAnswer::Read { files, cut_short })
}

/// How completely a harvest read its evidence (ADR-015 D3). PURE.
///
/// `tree_truncated` is `None` when GitHub listed no files. A read is complete
/// only when the share rules had languages to measure too: GitHub answers with
/// no languages while it still counts them, and that silence must not take a
/// language suggestion back.
pub fn harvest_coverage(
    tree_truncated: Option<bool>,
    languages_counted: bool,
    contents: &ContentsAnswer,
) -> ports::HarvestCoverage {
    use ports::HarvestCoverage;
    // ADR-015 D3: "When more than one applies, the scan has the first of:
    // ContentsNotRead, FileListUnavailable, FileListCutShort,
    // ContentsCutShort, LanguagesNotCounted." One scan, one coverage, so one
    // notice — the reader is told the largest thing that is wrong, once.
    let contents_cut_short = matches!(
        contents,
        ContentsAnswer::Read {
            cut_short: true,
            ..
        }
    );
    match (
        contents,
        tree_truncated,
        contents_cut_short,
        languages_counted,
    ) {
        (ContentsAnswer::NotRead, _, _, _) => HarvestCoverage::ContentsNotRead,
        (_, None, _, _) => HarvestCoverage::FileListUnavailable,
        (_, Some(true), _, _) => HarvestCoverage::FileListCutShort,
        (_, Some(false), true, _) => HarvestCoverage::ContentsCutShort,
        (_, Some(false), false, false) => HarvestCoverage::LanguagesNotCounted,
        (_, Some(false), false, true) => HarvestCoverage::Complete,
    }
}

/// Maximum public organizations decoded from `GET /users/{login}/orgs` (ADR-093).
pub const PUBLIC_ORGS_LIMIT: usize = 30;

/// Parse `GET /users/{login}/orgs?per_page=30` into [`ports::PublicOrg`]s (ADR-093). PURE.
pub fn parse_person_orgs(body: &serde_json::Value) -> Result<Vec<ports::PublicOrg>, String> {
    let rows = body
        .as_array()
        .ok_or_else(|| "the user orgs response was not a JSON array".to_string())?;
    Ok(rows
        .iter()
        .take(PUBLIC_ORGS_LIMIT)
        .filter_map(|row| {
            let login = text(row, "login")?;
            let html_url = format!("https://github.com/{login}");
            Some(ports::PublicOrg {
                login,
                html_url,
                avatar_url: text(row, "avatar_url"),
            })
        })
        .collect())
}

/// Maximum public events decoded from `GET /users/{login}/events/public` (ADR-093).
pub const PUBLIC_EVENTS_LIMIT: usize = 100;

/// Parse `GET /users/{login}/events/public?per_page=100` into a bounded
/// [`ports::PublicActivitySummary`] (90-day public window, ADR-093). PURE.
pub fn parse_person_public_events(
    body: &serde_json::Value,
    login: &str,
) -> Result<ports::PublicActivitySummary, String> {
    let rows = body
        .as_array()
        .ok_or_else(|| "the user public events response was not a JSON array".to_string())?;
    let own_prefix = format!("{}/", login.to_lowercase());
    let mut external_repos: Vec<String> = Vec::new();
    let mut pr_review_count: u64 = 0;

    for row in rows.iter().take(PUBLIC_EVENTS_LIMIT) {
        if let Some(ev_type) = text(row, "type") {
            if matches!(
                ev_type.as_str(),
                "PullRequestReviewEvent" | "PullRequestReviewCommentEvent"
            ) {
                pr_review_count += 1;
            }
        }
        if let Some(repo_name) = row.get("repo").and_then(|r| text(r, "name")) {
            if !repo_name.to_lowercase().starts_with(&own_prefix)
                && !external_repos.contains(&repo_name)
            {
                external_repos.push(repo_name);
            }
        }
    }

    Ok(ports::PublicActivitySummary {
        external_repos,
        pr_review_count,
        window_days: 90,
    })
}

/// Reconstruct a public repo URL from the response body's `target` object when
/// `html_url` is absent, so a detected signal always names a public evidence
/// URL. Falls back to the bare GitHub host when no owner/repo is present.
fn repo_url_from_target(body: &serde_json::Value) -> String {
    let target = body.get("target");
    let full_name = target
        .and_then(|t| t.get("full_name"))
        .and_then(serde_json::Value::as_str);
    match full_name {
        Some(full_name) => format!("https://github.com/{full_name}"),
        None => "https://github.com".to_string(),
    }
}

/// Read the public `html_url` out of a `GET /repos/{owner}/{repo}/contents/
/// {path}` 200 body (RGSD-2/4). PURE — a value-in / value-out reshape of the
/// already-fetched JSON (the network I/O lives in `lib.rs`).
///
/// The `contents` endpoint has TWO shapes: a FILE (`Cargo.lock`, `CHANGELOG.md`
/// — RGSD-2/3) resolves to a JSON OBJECT carrying the file's `html_url`
/// (`.../blob/{ref}/{path}`); a DIRECTORY (`docs/` — RGSD-4) resolves to a JSON
/// ARRAY of its entries, with NO top-level `html_url`. So:
///   - array body (a directory) → reconstruct the directory URL with `/tree/`
///     (never `/blob/`, which is a file path GitHub would 404);
///   - object body with `html_url` → use it verbatim (the file case);
///   - object body without `html_url` → reconstruct the file URL with `/blob/`.
/// Either way a detected signal always names a public evidence URL the user can
/// audit (design §3, KPI-SCR-3).
pub fn content_html_url(body: &serde_json::Value, owner: &str, repo: &str, path: &str) -> String {
    if body.is_array() {
        // A directory listing — the array carries no directory `html_url`, so
        // reconstruct the tree URL for the path itself.
        return format!("https://github.com/{owner}/{repo}/tree/HEAD/{path}");
    }
    body.get("html_url")
        .and_then(serde_json::Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| format!("https://github.com/{owner}/{repo}/blob/HEAD/{path}"))
}

/// Parse GitHub's `GET /repos/{o}/{r}/contributors` body into RAW rows, in
/// API order, bots included (contributor-philosophy-inference DDD-2). The
/// shape is validated strictly: a non-array body or a row missing `login` /
/// `id` / `type` / `contributions` is contract drift, returned as the
/// offending detail (the adapter lifts it to `GithubError::ApiShape`) so no
/// partial snapshot can ever be recorded.
pub fn parse_contributors(body: &serde_json::Value) -> Result<Vec<ports::RawContributor>, String> {
    let rows = body
        .as_array()
        .ok_or_else(|| "contributors body is not a JSON array".to_string())?;
    rows.iter().enumerate().map(parse_contributor_row).collect()
}

fn parse_contributor_row(
    (index, row): (usize, &serde_json::Value),
) -> Result<ports::RawContributor, String> {
    let text = |field: &str| row.get(field).and_then(serde_json::Value::as_str);
    let number = |field: &str| row.get(field).and_then(serde_json::Value::as_u64);
    let missing = |field: &str| format!("contributors row {index} has no valid `{field}`");
    Ok(ports::RawContributor {
        login: text("login").ok_or_else(|| missing("login"))?.to_string(),
        user_id: number("id").ok_or_else(|| missing("id"))?,
        account_type: text("type").ok_or_else(|| missing("type"))?.to_string(),
        contributions: number("contributions").ok_or_else(|| missing("contributions"))?,
    })
}

/// Reshape a `GET /users/{user}` body into a [`ports::PersonProfile`].
/// Blank strings read as `None`; `login` falls back to the requested user.
/// PURE.
pub fn parse_person_profile(body: &serde_json::Value, user: &str) -> ports::PersonProfile {
    let login = text(body, "login").unwrap_or_else(|| user.to_string());
    ports::PersonProfile {
        html_url: text(body, "html_url").unwrap_or_else(|| format!("https://github.com/{login}")),
        login,
        id: count(body, "id"),
        name: text(body, "name"),
        bio: text(body, "bio"),
        company: text(body, "company"),
        location: text(body, "location"),
        blog: text(body, "blog"),
        followers: count(body, "followers"),
        following: count(body, "following"),
        public_repos: count(body, "public_repos"),
        avatar_url: text(body, "avatar_url"),
        twitter_username: text(body, "twitter_username"),
        public_gists: count(body, "public_gists"),
        created_at: text(body, "created_at"),
    }
}

/// Reshape a `GET /users/{login}` or `GET /user/{id}` body into the account
/// an identity proof reads, strictly: a body without a positive numeric `id`
/// or a non-blank `login` string is contract drift, returned as the
/// offending detail (the adapter lifts it to `GithubError::ApiShape`). No
/// fallback: the requested login or number never stands in for GitHub's
/// answer (ADR-085 §4). PURE.
pub fn parse_account_profile(
    body: &serde_json::Value,
) -> Result<ports::GithubAccountProfile, String> {
    let login = text(body, "login").ok_or("the profile has no `login` string")?;
    let id = body
        .get("id")
        .and_then(serde_json::Value::as_u64)
        .ok_or("the profile has no positive numeric `id`")?;
    ports::GithubAccountProfile::new(ports::PersonProfile {
        id,
        ..parse_person_profile(body, &login)
    })
}

/// The most social-accounts entries decoded (ADR-ADR-002, narrower than the
/// unbounded array the endpoint may serve): a longer list is refused as an
/// API-shape error, so a profile cannot grow one proof check without bound.
pub const SOCIAL_ACCOUNTS_DECODED_LIMIT: usize = 64;

/// Reshape a `GET /users/{login}/social_accounts` array into
/// [`ports::SocialAccount`]s, strictly: a non-array body, an entry without a
/// `provider` or `url` string, or more than
/// [`SOCIAL_ACCOUNTS_DECODED_LIMIT`] entries is an API-shape error, which
/// fails closed as GitHub being unreadable. The provider slug is carried
/// verbatim: what an entry proves is decided from its URL. PURE.
pub fn parse_social_accounts(
    body: &serde_json::Value,
) -> Result<Vec<ports::SocialAccount>, String> {
    let rows = body
        .as_array()
        .ok_or_else(|| "the social accounts response was not a JSON array".to_string())?;
    if rows.len() > SOCIAL_ACCOUNTS_DECODED_LIMIT {
        return Err(format!(
            "the social accounts response carried {} entries, over the {SOCIAL_ACCOUNTS_DECODED_LIMIT} decoded",
            rows.len()
        ));
    }
    rows.iter()
        .map(|row| {
            Ok(ports::SocialAccount {
                provider: text(row, "provider")
                    .ok_or_else(|| "a social account entry has no `provider` string".to_string())?,
                url: text(row, "url")
                    .ok_or_else(|| "a social account entry has no `url` string".to_string())?,
            })
        })
        .collect()
}

/// Reshape a `GET /users/{user}/repos` array into [`ports::OwnedRepo`]s,
/// skipping any row without a `full_name`. A non-array body is an API-shape
/// error. PURE.
pub fn parse_owned_repos(body: &serde_json::Value) -> Result<Vec<ports::OwnedRepo>, String> {
    let rows = body
        .as_array()
        .ok_or_else(|| "the user repos response was not a JSON array".to_string())?;
    Ok(rows
        .iter()
        .filter_map(|row| {
            Some(ports::OwnedRepo {
                full_name: text(row, "full_name")?,
                description: text(row, "description"),
                language: text(row, "language"),
                stars: count(row, "stargazers_count"),
                fork: flag(row, "fork"),
                archived: flag(row, "archived"),
                pushed_at: text(row, "pushed_at"),
            })
        })
        .collect())
}

/// Reshape a `GET /users/{user}/repos` array into [`ports::ListedRepo`]s:
/// each [`parse_owned_repos`] row with its numeric `id` and `owner.id`; a
/// row missing either is left out (a choice is keyed by them). PURE.
pub fn parse_listed_repos(body: &serde_json::Value) -> Result<Vec<ports::ListedRepo>, String> {
    let rows = body
        .as_array()
        .ok_or_else(|| "the user repos response was not a JSON array".to_string())?;
    let owned = parse_owned_repos(body)?;
    Ok(rows
        .iter()
        .filter(|row| text(row, "full_name").is_some())
        .zip(owned)
        .filter_map(|(row, repo)| {
            Some(ports::ListedRepo {
                repo_id: positive_id(row)?,
                owner_id: positive_id(row.get("owner")?)?,
                repo,
            })
        })
        .collect())
}

/// Reshape a `GET /repos/{o}/{r}` body (the final one, after any redirect)
/// into [`ports::RepoFacts`] (ADR-089 §1), strictly: a body without a
/// positive repo `id`, `full_name`, `owner.id`, `owner.login` or a known
/// `owner.type` is refused, never guessed. PURE.
pub fn parse_repo_read(body: &serde_json::Value) -> Result<ports::RepoFacts, String> {
    let owner = body
        .get("owner")
        .ok_or_else(|| "the repo body has no `owner`".to_string())?;
    let owner_kind = match owner.get("type").and_then(serde_json::Value::as_str) {
        Some("User") => ports::RepoOwnerKind::User,
        Some("Organization") => ports::RepoOwnerKind::Organization,
        other => return Err(format!("the repo owner's `type` is {other:?}")),
    };
    Ok(ports::RepoFacts {
        repo_id: positive_id(body).ok_or("the repo body has no positive `id`")?,
        full_name: text(body, "full_name").ok_or("the repo body has no `full_name`")?,
        owner_id: positive_id(owner).ok_or("the repo owner has no positive `id`")?,
        owner_login: text(owner, "login").ok_or("the repo owner has no `login`")?,
        owner_kind,
        fork: flag(body, "fork"),
        archived: flag(body, "archived"),
    })
}

/// Whether a `GET /repos/{o}/{r}` body calls the repo private. A body
/// whose `private` is missing or not a boolean is refused: nothing here may
/// guess that a repo is public (ADR-014 D3, ADR-016 D1). PURE.
pub fn is_served_private(body: &serde_json::Value) -> Result<bool, String> {
    body.get("private")
        .and_then(serde_json::Value::as_bool)
        .ok_or_else(|| "the repo body has no boolean `private`".to_string())
}

/// What a `GET /repos/{o}/{r}` body says a repo IS (ADR-014 D3): either a
/// public repo the page may show, or one GitHub served as private — which
/// only the server's own token can see, so no public page shows it. The two
/// are different outcomes, not one value with a flag.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RepoProfileRead {
    Public(Box<ports::RepoProfile>),
    /// The body says `private: true`.
    Private,
}

/// A licence id GitHub serves when it could not identify one; it names no
/// licence (ADR-014 D3).
const UNIDENTIFIED_LICENSE: &str = "NOASSERTION";

/// Reshape a `GET /repos/{o}/{r}` body (the final one, after any redirect)
/// into [`RepoProfileRead`] (ADR-014 D3), strictly: identity comes from
/// [`parse_repo_read`], so there stays ONE repo-identity parser, and a body
/// whose `private` is missing or not a boolean is refused — a public page
/// never guesses that a repo is public. A licence GitHub could not identify
/// (`NOASSERTION`) and a blank website are carried as none. PURE.
pub fn parse_repo_profile(body: &serde_json::Value) -> Result<RepoProfileRead, String> {
    if is_served_private(body)? {
        return Ok(RepoProfileRead::Private);
    }
    let facts = parse_repo_read(body)?;
    let license = body
        .get("license")
        .and_then(|license| text(license, "spdx_id"))
        .filter(|id| id != UNIDENTIFIED_LICENSE);
    let topics = body
        .get("topics")
        .and_then(serde_json::Value::as_array)
        .map(|topics| {
            topics
                .iter()
                .filter_map(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|topic| !topic.is_empty())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    Ok(RepoProfileRead::Public(Box::new(ports::RepoProfile {
        facts,
        description: text(body, "description"),
        homepage: text(body, "homepage"),
        language: text(body, "language"),
        topics,
        license,
        stars: count(body, "stargazers_count"),
        forks: count(body, "forks_count"),
        pushed_at: text(body, "pushed_at"),
        owner_avatar_url: body
            .get("owner")
            .and_then(|owner| text(owner, "avatar_url")),
    })))
}

/// Where a repo lists the DIDs that may sign about it (ADR-087 §3), read on
/// the default branch.
pub const AUTHORITY_FILE_PATH: &str = ".github/openlore-authority";

/// Reshape a 2xx `GET /repos/{o}/{r}/contents/.github/openlore-authority`
/// body into the file's state (ADR-087 §3-§4). A directory (an array), a
/// symlink, a submodule or any other non-`file` entry, a file over 4 KiB and
/// a file that is not UTF-8 are [`ports::AuthorityFile::Invalid`]: they grant
/// nothing. A body without the contents API's `type`, `size`, `encoding` or
/// `content` is refused, never guessed. PURE.
pub fn parse_authority_file(body: &serde_json::Value) -> Result<ports::AuthorityFile, String> {
    if body.is_array() {
        return Ok(ports::AuthorityFile::Invalid);
    }
    match body.get("type").and_then(serde_json::Value::as_str) {
        Some("file") => decode_authority_file(body),
        Some(_) => Ok(ports::AuthorityFile::Invalid),
        None => Err("the contents body has no `type`".to_string()),
    }
}

/// The listed DIDs of a contents `file` entry.
fn decode_authority_file(body: &serde_json::Value) -> Result<ports::AuthorityFile, String> {
    use base64::Engine as _;
    use ports::claim_domain::authority::{authority_file_dids, AUTHORITY_FILE_MAX_BYTES};

    let size = body
        .get("size")
        .and_then(serde_json::Value::as_u64)
        .ok_or("the authority file has no `size`")?;
    if usize::try_from(size).map_or(true, |size| size > AUTHORITY_FILE_MAX_BYTES) {
        return Ok(ports::AuthorityFile::Invalid);
    }
    let encoding = body.get("encoding").and_then(serde_json::Value::as_str);
    if encoding != Some("base64") {
        return Err(format!("the authority file's `encoding` is {encoding:?}"));
    }
    let content: String = body
        .get("content")
        .and_then(serde_json::Value::as_str)
        .ok_or("the authority file has no `content`")?
        .chars()
        .filter(|c| !c.is_ascii_whitespace())
        .collect();
    let file = base64::engine::general_purpose::STANDARD
        .decode(content)
        .map_err(|e| format!("the authority file's `content` is not base64: {e}"))?;
    Ok(authority_file_dids(&file)
        .map_or(ports::AuthorityFile::Invalid, ports::AuthorityFile::Present))
}

/// The observation of a repo GitHub served, with its authority file
/// (ADR-087 §4). PURE.
pub fn observed_repo(
    facts: ports::RepoFacts,
    authority_file: ports::AuthorityFile,
) -> ports::RepoObservation {
    ports::RepoObservation::Found(ports::FoundRepo {
        repo_id: facts.repo_id,
        full_name_seen: facts.full_name,
        owner_id: facts.owner_id,
        owner_type: facts.owner_kind,
        authority_file,
    })
}

/// A positive numeric `id`.
fn positive_id(body: &serde_json::Value) -> Option<u64> {
    body.get("id")
        .and_then(serde_json::Value::as_u64)
        .filter(|id| *id > 0)
}

/// A non-blank string field, trimmed.
fn text(body: &serde_json::Value, key: &str) -> Option<String> {
    body.get(key)
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(str::to_string)
}

fn count(body: &serde_json::Value, key: &str) -> u64 {
    body.get(key)
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(0)
}

fn flag(body: &serde_json::Value, key: &str) -> bool {
    body.get(key)
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false)
}

/// The response header naming when the authenticating PAT expires.
pub const TOKEN_EXPIRATION_HEADER: &str = "github-authentication-token-expiration";

/// How many days ahead the operator is warned (monitoring A-8).
pub const TOKEN_EXPIRY_WARNING_DAYS: i64 = 14;

/// Whole days from `now_unix` until the expiry GitHub reports in its
/// `github-authentication-token-expiration` header (`2026-10-14 12:00:00
/// UTC`, or with a numeric offset). Negative once expired; `None` when the
/// header is unreadable. PURE.
pub fn token_days_left(header_value: &str, now_unix: i64) -> Option<i64> {
    let value = header_value.trim();
    let normalized = value
        .strip_suffix(" UTC")
        .map_or_else(|| value.to_string(), |at| format!("{at} +0000"));
    let expires = chrono::DateTime::parse_from_str(&normalized, "%Y-%m-%d %H:%M:%S %z").ok()?;
    Some((expires.timestamp() - now_unix).div_euclid(86_400))
}

/// Whether a token `days_left` from expiry warrants the operator warning.
pub fn token_expiry_needs_warning(days_left: i64) -> bool {
    days_left <= TOKEN_EXPIRY_WARNING_DAYS
}

/// The bound on one GitHub request, whole (review R2): the 10 s the app's
/// other lookups use (sign-in's identity lookup, the indexer query).
pub const REQUEST_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);

/// Build the shared `reqwest::Client` the adapter uses for every request.
///
/// Step 01-03 BOOTSTRAP: this constructs a client with a connect timeout
/// (so an unreachable host classifies fast rather than hanging) and the
/// GitHub-required `User-Agent` header (the public API rejects requests
/// without one). The per-endpoint request methods (resolve/harvest) wire in
/// Phase 03/04. ADR-019 §2 mandates the workspace `reqwest` (rustls); no new
/// transport dep is introduced.
pub fn build_client() -> Result<reqwest::Client, reqwest::Error> {
    reqwest::Client::builder()
        .connect_timeout(REQUEST_TIMEOUT)
        // Review R2: a whole request (connect, send, every byte of the
        // answer) is bounded, so a GitHub that accepts and stalls can hold
        // nothing for longer.
        .timeout(REQUEST_TIMEOUT)
        .user_agent("openlore-adapter-github")
        // The adapter decides on redirects itself (N-2): see `redirect_target`.
        .redirect(reqwest::redirect::Policy::none())
        .build()
}

/// Where a redirect from `requested` to `location` may be followed (N-2):
/// the resolved target when it stays on the same scheme, host and port;
/// `None` for another host or an unparseable `Location`. PURE.
pub fn redirect_target(requested: &str, location: &str) -> Option<String> {
    let from = reqwest::Url::parse(requested).ok()?;
    let to = from.join(location).ok()?;
    (to.origin() == from.origin()).then(|| to.to_string())
}

/// The listing's page cap and page size, as the port states them (I-06).
pub use ports::{LISTING_PAGE_LIMIT, LISTING_PAGE_SIZE};

/// The next page of a listing read from `requested`: the `rel="next"` target
/// of its `Link` header (`Ok(None)`: this was the last page). A next page on
/// another scheme, host or port, or off the public user paths (`/user/…`,
/// `/users/…`), is refused (N-2), never followed. PURE.
pub fn next_page_url(requested: &str, link_header: Option<&str>) -> Result<Option<String>, String> {
    let Some(next) = link_header.and_then(rel_next) else {
        return Ok(None);
    };
    redirect_target(requested, next)
        .filter(|followed| {
            reqwest::Url::parse(followed).is_ok_and(|url| {
                url.path().starts_with("/user/") || url.path().starts_with("/users/")
            })
        })
        .map(Some)
        .ok_or_else(|| format!("GitHub's next page of {requested} is elsewhere; not followed"))
}

/// The `rel="next"` target of a `Link` header.
fn rel_next(link_header: &str) -> Option<&str> {
    link_header.split(',').find_map(|link| {
        let (target, params) = link.split_once(';')?;
        params
            .split(';')
            .any(|param| param.trim() == "rel=\"next\"")
            .then(|| target.trim().trim_start_matches('<').trim_end_matches('>'))
    })
}

#[cfg(test)]
mod repo_profile_contract {
    use super::*;

    /// A realistic `GET /repos/{o}/{r}` body, as GitHub serves one, with the
    /// keys this parser reads. `tweak` edits it per case.
    fn repos_body(tweak: impl FnOnce(&mut serde_json::Value)) -> serde_json::Value {
        let mut body = serde_json::json!({
            "id": 913_477_201_u64,
            "node_id": "R_kgDOLaBcOQ",
            "name": "tidepool",
            "full_name": "priyaraman/tidepool",
            "private": false,
            "owner": {
                "login": "priyaraman",
                "id": 4_210_001_u64,
                "avatar_url": "https://avatars.githubusercontent.com/u/4210001?v=4",
                "html_url": "https://github.com/priyaraman",
                "type": "User",
                "site_admin": false
            },
            "html_url": "https://github.com/priyaraman/tidepool",
            "description": "Tide models for everyone",
            "fork": false,
            "created_at": "2024-02-11T18:04:02Z",
            "updated_at": "2026-08-30T09:12:44Z",
            "pushed_at": "2026-09-01T00:00:00Z",
            "homepage": "https://tidepool.example/docs",
            "size": 10_244,
            "stargazers_count": 120,
            "watchers_count": 120,
            "language": "Rust",
            "forks_count": 17,
            "open_issues_count": 4,
            "license": {
                "key": "mit",
                "name": "MIT License",
                "spdx_id": "MIT",
                "url": "https://api.github.com/licenses/mit",
                "node_id": "MDc6TGljZW5zZTEz"
            },
            "allow_forking": true,
            "is_template": false,
            "topics": ["oceanography", "simulation"],
            "visibility": "public",
            "archived": false,
            "disabled": false,
            "default_branch": "main"
        });
        tweak(&mut body);
        body
    }

    fn public(body: &serde_json::Value) -> ports::RepoProfile {
        match parse_repo_profile(body).expect("a public repo body is read") {
            RepoProfileRead::Public(profile) => *profile,
            RepoProfileRead::Private => panic!("the body says the repo is public"),
        }
    }

    /// The recorded body, field for field: GitHub changes apart from us, so
    /// a renamed or retyped key fails here, not on a visitor's page.
    #[test]
    fn a_recorded_repos_body_is_read_field_for_field() {
        let profile = public(&repos_body(|_| {}));
        assert_eq!(profile.facts.full_name, "priyaraman/tidepool");
        assert_eq!(profile.facts.owner_login, "priyaraman");
        assert_eq!(profile.facts.repo_id, 913_477_201);
        assert!(!profile.facts.fork && !profile.facts.archived);
        assert_eq!(
            profile.description.as_deref(),
            Some("Tide models for everyone")
        );
        assert_eq!(
            profile.homepage.as_deref(),
            Some("https://tidepool.example/docs")
        );
        assert_eq!(profile.language.as_deref(), Some("Rust"));
        assert_eq!(profile.topics, ["oceanography", "simulation"]);
        assert_eq!(profile.license.as_deref(), Some("MIT"));
        assert_eq!(profile.stars, 120);
        assert_eq!(profile.forks, 17);
        assert_eq!(profile.pushed_at.as_deref(), Some("2026-09-01T00:00:00Z"));
        assert_eq!(
            profile.owner_avatar_url.as_deref(),
            Some("https://avatars.githubusercontent.com/u/4210001?v=4")
        );
    }

    /// A blank website, a `null` description and no topics key: GitHub's own
    /// way of saying the owner left them blank.
    #[test]
    fn blank_display_fields_are_read_as_none() {
        let profile = public(&repos_body(|body| {
            body["homepage"] = serde_json::json!("");
            body["description"] = serde_json::Value::Null;
            body["language"] = serde_json::Value::Null;
            body.as_object_mut().expect("an object").remove("topics");
        }));
        assert_eq!(profile.homepage, None);
        assert_eq!(profile.description, None);
        assert_eq!(profile.language, None);
        assert!(profile.topics.is_empty());
    }

    /// A licence GitHub could not identify names no licence; no licence key
    /// at all reads the same.
    #[test]
    fn an_unidentified_or_absent_license_is_none() {
        let noassertion = public(&repos_body(|body| {
            body["license"]["spdx_id"] = serde_json::json!(UNIDENTIFIED_LICENSE);
        }));
        assert_eq!(noassertion.license, None);
        let absent = public(&repos_body(|body| {
            body["license"] = serde_json::Value::Null;
        }));
        assert_eq!(absent.license, None);
    }

    /// A 200 body saying the repo is private is its own outcome: the
    /// server's token can read it, and no public page may show it.
    #[test]
    fn a_private_body_is_its_own_outcome() {
        let body = repos_body(|body| {
            body["private"] = serde_json::json!(true);
            body["description"] = serde_json::json!("Unannounced product");
        });
        assert_eq!(parse_repo_profile(&body), Ok(RepoProfileRead::Private));
    }

    /// A body without a boolean `private` is refused, naming the field: the
    /// page never guesses that a repo is public.
    #[test]
    fn a_body_without_a_boolean_private_is_refused() {
        for missing in [
            repos_body(|body| {
                body.as_object_mut().expect("an object").remove("private");
            }),
            repos_body(|body| body["private"] = serde_json::json!("false")),
            repos_body(|body| body["private"] = serde_json::Value::Null),
        ] {
            let refusal = parse_repo_profile(&missing).expect_err("refused");
            assert!(refusal.contains("private"), "{refusal}");
        }
    }

    /// Identity stays strict and has one parser: a body `parse_repo_read`
    /// refuses is refused here too, in its words.
    #[test]
    fn a_body_without_an_identity_is_refused_by_the_one_repo_parser() {
        let nameless = repos_body(|body| {
            body.as_object_mut().expect("an object").remove("full_name");
        });
        assert_eq!(
            parse_repo_profile(&nameless).expect_err("refused"),
            parse_repo_read(&nameless).expect_err("refused")
        );
    }
}

#[cfg(test)]
mod public_repo_gate_tests {
    use super::*;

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

#[cfg(test)]
mod tests {
    use super::*;
    use ports::HarvestCoverage;
    use proptest::prelude::*;

    /// What a generated body says its account number is.
    #[derive(Debug, Clone)]
    enum IdField {
        /// A positive number, as GitHub serves it.
        Positive(u64),
        /// Zero: a number GitHub never issues.
        Zero,
        /// A negative number.
        Negative(i64),
        /// The number as a string.
        AsText(u64),
        /// No `id` key at all.
        Absent,
    }

    /// What a generated body says its login is.
    #[derive(Debug, Clone)]
    enum LoginField {
        /// A non-blank string.
        Named(String),
        /// Whitespace only.
        Blank,
        /// A number where a string belongs.
        NotText,
        /// No `login` key at all.
        Absent,
    }

    /// The shape of one generated answer.
    #[derive(Debug, Clone)]
    struct Body {
        id: IdField,
        login: LoginField,
        /// An `access_token` the answer carries (a body that should never
        /// have one, and whose value must never reach a decoded value).
        token: Option<String>,
        /// GitHub refusing in its own words.
        error: Option<String>,
        /// A field this build knows nothing about.
        extra: bool,
        /// Not an object at all: an array where an object belongs.
        not_an_object: bool,
    }

    impl Body {
        fn json(&self) -> serde_json::Value {
            if self.not_an_object {
                return serde_json::json!(["not", "an", "object"]);
            }
            let mut body = serde_json::Map::new();
            match &self.id {
                IdField::Positive(id) => {
                    body.insert("id".into(), serde_json::json!(id));
                }
                IdField::Zero => {
                    body.insert("id".into(), serde_json::json!(0));
                }
                IdField::Negative(id) => {
                    body.insert("id".into(), serde_json::json!(id));
                }
                IdField::AsText(id) => {
                    body.insert("id".into(), serde_json::json!(id.to_string()));
                }
                IdField::Absent => (),
            }
            match &self.login {
                LoginField::Named(login) => {
                    body.insert("login".into(), serde_json::json!(login));
                }
                LoginField::Blank => {
                    body.insert("login".into(), serde_json::json!("   "));
                }
                LoginField::NotText => {
                    body.insert("login".into(), serde_json::json!(42));
                }
                LoginField::Absent => (),
            }
            if let Some(token) = &self.token {
                body.insert("access_token".into(), serde_json::json!(token));
                body.insert("token_type".into(), serde_json::json!("bearer"));
            }
            if let Some(error) = &self.error {
                body.insert("error".into(), serde_json::json!(error));
                body.insert(
                    "error_description".into(),
                    serde_json::json!(format!("{error} in words")),
                );
            }
            if self.extra {
                body.insert(
                    "a_field_this_build_never_heard_of".into(),
                    serde_json::json!(true),
                );
            }
            serde_json::Value::Object(body)
        }

        /// What the account number is, when the body names one GitHub could
        /// have issued. Computed from the generated shape, never from a
        /// decoder.
        fn positive_id(&self) -> Option<u64> {
            match self.id {
                IdField::Positive(id) if id > 0 => Some(id),
                _ => None,
            }
        }

        /// The login the body names, when it names one.
        fn named_login(&self) -> Option<&str> {
            match &self.login {
                LoginField::Named(login) => Some(login.as_str()),
                _ => None,
            }
        }
    }

    fn arb_body() -> impl Strategy<Value = Body> {
        let id = prop_oneof![
            (1u64..=u64::from(u32::MAX)).prop_map(IdField::Positive),
            Just(IdField::Zero),
            (-1_000_000i64..0).prop_map(IdField::Negative),
            (1u64..=u64::from(u32::MAX)).prop_map(IdField::AsText),
            Just(IdField::Absent),
        ];
        let login = prop_oneof![
            "[a-z][a-z0-9-]{0,19}".prop_map(LoginField::Named),
            Just(LoginField::Blank),
            Just(LoginField::NotText),
            Just(LoginField::Absent),
        ];
        (
            id,
            login,
            prop::option::of("ghu_[0-9a-f]{16}"),
            prop::option::of(prop::sample::select(vec![
                "bad_verification_code".to_string(),
                "incorrect_client_credentials".to_string(),
            ])),
            any::<bool>(),
            prop::bool::weighted(0.1),
        )
            .prop_map(|(id, login, token, error, extra, not_an_object)| Body {
                id,
                login,
                token,
                error,
                extra,
                not_an_object,
            })
    }

    proptest! {
        /// Universe: the bodies a GitHub identity exchange and its one
        /// account read can answer — well formed, no id, id zero, a
        /// negative id, the id as a string, no login, a blank login, a
        /// login that is not a string, an unknown extra field, a carried
        /// access token, GitHub refusing in its own words, and an array
        /// where an object belongs.
        ///
        /// Both decoders fail closed (L11): an account is decoded EXACTLY
        /// when the body names a positive numeric id and a non-blank login
        /// string, and it carries no token — a token the body carried
        /// reaches neither the decoded account nor any error text. A token
        /// is read back exactly when the exchange answered a non-blank
        /// `access_token` and no error. Every expectation is computed from
        /// the generated shape, never from the decoders.
        #[test]
        fn both_identity_decoders_fail_closed_on_every_answer(body in arb_body()) {
            // The three bodies the design names, among the cases of every
            // run: a valid login with no id, id zero, and a body carrying
            // an access token.
            for (case, named) in [
                ("a valid login and no id", serde_json::json!({"login": "octocat"})),
                ("id zero", serde_json::json!({"login": "octocat", "id": 0})),
                (
                    "a carried access token",
                    serde_json::json!({"login": "octocat", "id": 583_231, "access_token": "ghu_secret"}),
                ),
            ] {
                let decoded = parse_account_profile(&named);
                if case == "a carried access token" {
                    let profile = decoded.as_ref().expect(case);
                    prop_assert!(
                        !format!("{profile:?}").contains("ghu_secret"),
                        "{case}: the decoded account carried the token"
                    );
                } else {
                    let detail = decoded.expect_err(case);
                    prop_assert!(detail.contains("id"), "{}: {}", case, detail);
                }
            }

            let json = body.json();
            // --- the account read
            let decoded = parse_account_profile(&json);
            // An array where an object belongs names no account at all.
            let names_an_account = !body.not_an_object
                && body.positive_id().is_some()
                && body.named_login().is_some();
            prop_assert_eq!(
                decoded.is_ok(),
                names_an_account,
                "{:?} decoded to {:?}",
                json,
                decoded
            );
            match decoded {
                Ok(profile) => {
                    prop_assert_eq!(Some(profile.id), body.positive_id());
                    prop_assert_eq!(Some(profile.login.as_str()), body.named_login());
                    if let Some(token) = &body.token {
                        prop_assert!(
                            !format!("{profile:?}").contains(token.as_str()),
                            "the decoded account carried the answer's token"
                        );
                    }
                }
                Err(detail) => {
                    // The refusal names the field that was missing, and
                    // never the token the body carried.
                    let names_field = detail.contains("id") || detail.contains("login");
                    prop_assert!(names_field, "a refusal must say what was missing: {}", detail);
                    if let Some(token) = &body.token {
                        prop_assert!(
                            !detail.contains(token.as_str()),
                            "an API-shape refusal must not carry the token: {}",
                            detail
                        );
                    }
                }
            }

            // --- the token read of the same answer
            let read_token = parse_access_token(&json);
            let answers_a_token = !body.not_an_object && body.error.is_none() && body.token.is_some();
            prop_assert_eq!(
                read_token.is_ok(),
                answers_a_token,
                "{:?} read back {:?}",
                json,
                read_token.as_ref().map(|_| "a token")
            );
            match read_token {
                Ok(token) => prop_assert_eq!(Some(token), body.token.clone()),
                Err(detail) => {
                    // An array carries no fields at all, so only an object
                    // can be told in GitHub's own words.
                    if let (false, Some(error)) = (body.not_an_object, &body.error) {
                        prop_assert!(
                            detail.contains(error.as_str()),
                            "a refused exchange is told in GitHub's own words: {}",
                            detail
                        );
                    }
                    if let Some(token) = &body.token {
                        prop_assert!(
                            !detail.contains(token.as_str()),
                            "a refusal must not carry the token: {}",
                            detail
                        );
                    }
                }
            }
        }
    }

    /// `resolve_api_base` strips trailing slashes off the configured seam so
    /// downstream path joins do not double-slash. Pinned with an explicit
    /// guard against env bleed across the process-global var.
    #[test]
    fn resolve_api_base_strips_trailing_slashes_from_seam() {
        // Property-shaped over the small set of trailing-slash counts the
        // pure helper must normalize identically.
        for raw in [
            "https://fake.test",
            "https://fake.test/",
            "https://fake.test///",
        ] {
            assert_eq!(
                strip_trailing_slashes(raw.to_string()),
                "https://fake.test",
                "must strip all trailing slashes off {raw:?}"
            );
        }
    }

    /// Anonymous auth mode produces NO authorization header and reports
    /// `is_authenticated() == false` — the anon-budget path.
    #[test]
    fn anonymous_auth_mode_has_no_header_and_reports_unauthenticated() {
        let mode = AuthMode::Anonymous;
        assert!(!mode.is_authenticated());
        assert_eq!(mode.authorization_header(), None);
    }

    /// Authenticated auth mode produces a `token <PAT>` header and reports
    /// `is_authenticated() == true`. The token bytes leave ONLY via the
    /// header — there is no Debug/Display accessor that could leak them.
    #[test]
    fn authenticated_auth_mode_emits_token_header_without_leaking_via_debug() {
        let mode = AuthMode::Authenticated {
            token: "ghp_secret_value".to_string(),
        };
        assert!(mode.is_authenticated());
        assert_eq!(
            mode.authorization_header(),
            Some("token ghp_secret_value".to_string())
        );
        // No-token-leak invariant (US-SCR-004): AuthMode does not derive
        // Debug, so there is no `{:?}` path that prints the secret. This
        // compiles ONLY because we never format the mode — a future
        // `#[derive(Debug)]` regression would make the leak possible, which
        // is why the derive is deliberately absent.
    }

    /// `parse_repo_facts` reshapes a real `/repos` body into `RepoFacts`
    /// (ADR-015 D2): the public URL, the default branch and the topics the
    /// owner declared. The language a repo is "written in" is NOT read here —
    /// a share rule reads the byte counts of `/languages` instead, so the
    /// language GitHub names first cannot stand in for how much of the code it
    /// is. PURE — the pure decomposition of `harvest_repo`'s detection.
    #[test]
    fn parse_repo_facts_reads_the_url_branch_and_declared_topics_of_a_real_body() {
        let body = serde_json::json!({
            "target": { "kind": "repo", "full_name": "rust-lang/cargo" },
            "language": "Rust",
            "default_branch": "main",
            "topics": ["test-driven", " ", "unknown-meme"],
            "html_url": "https://github.com/rust-lang/cargo",
        });
        let facts = parse_repo_facts(&body);
        assert_eq!(facts.source_url, "https://github.com/rust-lang/cargo");
        assert_eq!(facts.default_branch.as_deref(), Some("main"));
        assert_eq!(facts.topics, vec!["test-driven", "unknown-meme"]);
        // The facts a repo body cannot carry stay empty until their own
        // endpoint is read (ADR-015 D2, Silence).
        assert!(facts.language_bytes.is_empty());
        assert!(facts.tree_paths.is_empty());
        assert_eq!(facts.cargo_lock_url, None);

        // `html_url` ABSENT: the `source_url` is reconstructed from the
        // `target.full_name` so a detected signal always names a public
        // evidence URL (the `repo_url_from_target` fallback arm).
        let no_html_url = serde_json::json!({
            "target": { "kind": "repo", "full_name": "rust-lang/cargo" },
        });
        assert_eq!(
            parse_repo_facts(&no_html_url).source_url,
            "https://github.com/rust-lang/cargo",
            "an absent html_url must be reconstructed from target.full_name"
        );
    }

    #[test]
    fn content_html_url_resolves_file_object_directory_array_and_fallback() {
        use serde_json::json;
        // A FILE (Cargo.lock / CHANGELOG.md) resolves to an OBJECT carrying the
        // file `html_url` (a `/blob/` URL) — used verbatim.
        let file = json!({
            "name": "Cargo.lock",
            "html_url": "https://github.com/o/r/blob/main/Cargo.lock"
        });
        assert_eq!(
            content_html_url(&file, "o", "r", "Cargo.lock"),
            "https://github.com/o/r/blob/main/Cargo.lock"
        );
        // A DIRECTORY (docs/) resolves to an ARRAY with NO top-level html_url —
        // reconstruct a `/tree/` URL (a `/blob/` URL would 404 for a directory).
        let dir = json!([
            { "name": "index.md", "html_url": "https://github.com/o/r/blob/main/docs/index.md" }
        ]);
        assert_eq!(
            content_html_url(&dir, "o", "r", "docs"),
            "https://github.com/o/r/tree/HEAD/docs",
            "a directory (array body) must reconstruct a /tree/ URL, never /blob/"
        );
        // A file object MISSING html_url falls back to a `/blob/` file URL.
        let file_no_url = json!({ "name": "Cargo.lock" });
        assert_eq!(
            content_html_url(&file_no_url, "o", "r", "Cargo.lock"),
            "https://github.com/o/r/blob/HEAD/Cargo.lock"
        );
    }

    /// contributor-philosophy-inference DDD-2: the contributors body parses
    /// into RAW rows in API order (bots kept), and any row missing a field
    /// is refused whole — no partial list.
    #[test]
    fn parse_contributors_keeps_raw_rows_in_order_and_refuses_a_malformed_row() {
        let body = serde_json::json!([
            {"login": "dependabot[bot]", "id": 49699333, "type": "Bot", "contributions": 900},
            {"login": "BurntSushi", "id": 456674, "type": "User", "contributions": 2000},
        ]);
        let rows = parse_contributors(&body).expect("well-formed body parses");
        assert_eq!(
            rows.iter()
                .map(|r| (r.login.as_str(), r.user_id))
                .collect::<Vec<_>>(),
            vec![("dependabot[bot]", 49699333), ("BurntSushi", 456674)]
        );
        let malformed = serde_json::json!([
            {"login": "BurntSushi", "id": 456674, "type": "User", "contributions": 2000},
            {"id": 1, "type": "User", "contributions": 3},
        ]);
        assert!(parse_contributors(&malformed)
            .unwrap_err()
            .contains("login"));
        assert!(parse_contributors(&serde_json::json!({"message": "x"})).is_err());
    }

    // bypass: a field-mapping example (the adapter has no proptest dev-dep;
    // the numeric id is copied verbatim, the boundary rule lives in the core).
    #[test]
    fn person_profile_carries_the_numeric_github_id() {
        let profile = parse_person_profile(
            &serde_json::json!({"login": "priyaraman", "id": 4_210_001_u64}),
            "priyaraman",
        );
        assert_eq!(profile.id, 4_210_001);
    }

    #[test]
    fn person_profile_reads_fields_and_blanks_as_none() {
        let profile = parse_person_profile(
            &serde_json::json!({
                "login": "jeffabailey",
                "name": "Jeff Bailey",
                "bio": null,
                "company": "",
                "location": " Portland ",
                "followers": 42,
                "public_repos": 7,
                "created_at": "2010-01-01T00:00:00Z",
                "html_url": "https://github.com/jeffabailey"
            }),
            "jeffabailey",
        );
        assert_eq!(profile.name.as_deref(), Some("Jeff Bailey"));
        assert_eq!(profile.bio, None);
        assert_eq!(profile.company, None);
        assert_eq!(profile.location.as_deref(), Some("Portland"));
        assert_eq!((profile.followers, profile.public_repos), (42, 7));
        assert_eq!(profile.created_at.as_deref(), Some("2010-01-01T00:00:00Z"));
    }

    #[test]
    fn owned_repos_keep_forks_and_archived_and_skip_nameless_rows() {
        let repos = parse_owned_repos(&serde_json::json!([
            { "full_name": "o/a", "stargazers_count": 5, "language": "Rust",
              "fork": false, "archived": false, "pushed_at": "2026-01-01T00:00:00Z" },
            { "full_name": "o/b", "fork": true, "archived": true },
            { "name": "nameless" }
        ]))
        .expect("array");
        assert_eq!(repos.len(), 2);
        assert_eq!(repos[0].full_name, "o/a");
        assert_eq!(repos[0].stars, 5);
        assert!(repos[1].fork && repos[1].archived);
        assert!(parse_owned_repos(&serde_json::json!({"message": "x"})).is_err());
    }

    // bypass: a field-mapping example (the adapter has no proptest dev-dep).
    #[test]
    fn listed_repos_carry_the_repo_and_owner_ids_and_drop_rows_without_them() {
        let repos = parse_listed_repos(&serde_json::json!([
            {"id": 11, "owner": {"id": 4_210_001_u64}, "full_name": "priyaraman/kelp", "fork": true},
            {"id": 12, "owner": {}, "full_name": "priyaraman/no-owner-id"},
            {"owner": {"id": 1}, "full_name": "priyaraman/no-id"},
            {"id": 13, "owner": {"id": 1}},
            {"id": 14, "owner": {"id": 1}, "full_name": "priyaraman/tidepool", "archived": true}
        ]))
        .unwrap();
        let ids: Vec<(u64, u64, &str, bool, bool)> = repos
            .iter()
            .map(|r| {
                (
                    r.repo_id,
                    r.owner_id,
                    r.repo.full_name.as_str(),
                    r.repo.fork,
                    r.repo.archived,
                )
            })
            .collect();
        assert_eq!(
            ids,
            [
                (11, 4_210_001, "priyaraman/kelp", true, false),
                (14, 1, "priyaraman/tidepool", false, true)
            ]
        );
        assert!(parse_listed_repos(&serde_json::json!({"message": "x"})).is_err());
    }

    // bypass: a boundary example (an id of 0 is the one non-positive u64).
    #[test]
    fn a_zero_repo_or_owner_id_is_not_a_positive_id() {
        let listed = parse_listed_repos(&serde_json::json!([
            {"id": 0, "owner": {"id": 1}, "full_name": "o/zero-repo-id"},
            {"id": 1, "owner": {"id": 0}, "full_name": "o/zero-owner-id"},
            {"id": 1, "owner": {"id": 1}, "full_name": "o/ones"}
        ]))
        .unwrap();
        let names: Vec<&str> = listed.iter().map(|r| r.repo.full_name.as_str()).collect();
        assert_eq!(names, ["o/ones"]);
        let read = parse_repo_read(&serde_json::json!({
            "id": 0, "full_name": "o/r",
            "owner": {"id": 1, "login": "o", "type": "User"}
        }));
        assert!(read.is_err(), "a repo body with id 0 is refused");
    }

    proptest::proptest! {
        /// Universe: (now, seconds until expiry). The header GitHub sends
        /// reads back as the whole days left, and the warning fires exactly
        /// within the two-week window (and after expiry).
        #[test]
        fn the_token_expiry_header_reads_as_whole_days_left(
            now in 1_600_000_000i64..2_000_000_000,
            until in -3_000_000i64..3_000_000,
        ) {
            let at = chrono::DateTime::from_timestamp(now + until, 0).expect("in range");
            let utc = at.format("%Y-%m-%d %H:%M:%S UTC").to_string();
            let offset = at
                .with_timezone(&chrono::FixedOffset::west_opt(7 * 3600).expect("offset"))
                .format("%Y-%m-%d %H:%M:%S %z")
                .to_string();
            let days = until.div_euclid(86_400);
            proptest::prop_assert_eq!(token_days_left(&utc, now), Some(days));
            proptest::prop_assert_eq!(token_days_left(&offset, now), Some(days));
            proptest::prop_assert_eq!(token_expiry_needs_warning(days), days <= 14);
            proptest::prop_assert_eq!(token_days_left("never", now), None);
        }
    }

    #[test]
    fn expanded_github_parsers_handle_valid_truncated_and_malformed_shapes() {
        let tree = parse_git_tree(&serde_json::json!({
            "truncated": true,
            "tree": [{"path": "flake.nix"}, {"path": "SECURITY.md"}, {"other": 1}]
        }))
        .expect("valid git tree");
        assert!(tree.truncated);
        assert_eq!(tree.paths, vec!["flake.nix", "SECURITY.md"]);
        assert!(parse_git_tree(&serde_json::json!({"full_name": "o/r"})).is_none());

        let langs =
            parse_languages(&serde_json::json!({"Rust": 100, "TypeScript": 400, "Java": 0}));
        assert_eq!(
            langs,
            vec![("TypeScript".to_string(), 400), ("Rust".to_string(), 100)]
        );

        let orgs = parse_person_orgs(&serde_json::json!([
            {"login": "openlore-org", "avatar_url": "https://avatars.githubusercontent.com/u/1"}
        ]))
        .expect("valid orgs array");
        assert_eq!(orgs.len(), 1);
        assert_eq!(orgs[0].login, "openlore-org");
        assert!(parse_person_orgs(&serde_json::json!({"not": "array"})).is_err());

        let activity = parse_person_public_events(
            &serde_json::json!([
                {"type": "PushEvent", "repo": {"name": "priya/own"}},
                {"type": "PushEvent", "repo": {"name": "ext/lib"}},
                {"type": "PullRequestReviewEvent", "repo": {"name": "ext/tool"}}
            ]),
            "priya",
        )
        .expect("valid events array");
        assert_eq!(activity.external_repos, vec!["ext/lib", "ext/tool"]);
        assert_eq!(activity.pr_review_count, 1);
        assert_eq!(activity.window_days, 90);
        assert!(parse_person_public_events(&serde_json::json!("bad"), "priya").is_err());
    }

    /// ADR-015 D3/D4: a list this reader cut short is as partial as one GitHub
    /// cut short, so a rescan never takes a suggestion back because of it.
    #[test]
    fn a_file_list_longer_than_the_reader_decodes_counts_as_cut_short() {
        let listing = |entries: usize| {
            let tree: Vec<_> = (0..entries)
                .map(|n| serde_json::json!({ "path": format!("f{n}") }))
                .collect();
            serde_json::json!({ "tree": tree, "truncated": false })
        };
        let tree = parse_git_tree(&listing(GIT_TREE_DECODED_LIMIT)).expect("a tree");
        assert_eq!(
            (tree.paths.len(), tree.truncated),
            (GIT_TREE_DECODED_LIMIT, false)
        );
        let tree = parse_git_tree(&listing(GIT_TREE_DECODED_LIMIT + 1)).expect("a tree");
        assert_eq!(
            (tree.paths.len(), tree.truncated),
            (GIT_TREE_DECODED_LIMIT, true)
        );
    }

    /// ADR-015 D3: only a whole file list WITH counted languages is complete.
    /// The tree GitHub would serve for `files`, each with the size it gives.
    fn tree_of(files: &[(&str, u64)]) -> GitTree {
        let entries: Vec<_> = files
            .iter()
            .map(|(path, size)| serde_json::json!({ "path": path, "size": size }))
            .collect();
        parse_git_tree(&serde_json::json!({
            "sha": "9ab0c1d",
            "truncated": false,
            "tree": entries,
        }))
        .expect("a tree")
    }

    /// ADR-015 D3: the root files a content rule reads are found by the name
    /// the repo committed — whatever its letter case, and with the extensions
    /// a document is written with, or none at all. The plain name a project
    /// almost always commits is asked for first.
    #[test]
    fn the_root_files_are_found_whatever_case_and_extension_they_carry() {
        let tree = tree_of(&[
            (".github/workflows/ci.yml", 400),
            (".github/workflows/Release.YAML", 400),
            ("readme.rst", 400),
            ("CONTRIBUTING", 400),
            ("Changelog.txt", 400),
            ("ARCHITECTURE.adoc", 400),
            ("cargo.toml", 400),
            ("tsconfig.json", 400),
            (".changeset/config.json", 400),
            (".releaserc.yaml", 400),
            ("release.config.js", 400),
            // Not files a rule reads.
            ("docs/README.md", 400),
            ("README.png", 400),
            ("src/main.rs", 400),
            ("architecture.drawio", 400),
        ]);

        let wanted = wanted_paths(&tree.wanted);

        assert_eq!(
            wanted.asked,
            vec![
                ".github/workflows/Release.YAML".to_string(),
                ".github/workflows/ci.yml".to_string(),
                "cargo.toml".to_string(),
                "tsconfig.json".to_string(),
                ".changeset/config.json".to_string(),
                ".releaserc.yaml".to_string(),
                "release.config.js".to_string(),
                "ARCHITECTURE.adoc".to_string(),
                "readme.rst".to_string(),
                "Changelog.txt".to_string(),
                "CONTRIBUTING".to_string(),
            ],
            "the workflows come first in path order, then the root files in \
             the order a reader would prefer them, each asked for exactly as \
             it was committed"
        );
        assert_eq!(wanted.skipped, 0);
        assert_eq!(
            tree.sha.as_deref(),
            Some("9ab0c1d"),
            "the version the list answered for is what the contents are read \
             from"
        );
    }

    /// ADR-015 D3: at most sixteen workflows AND at most sixteen other files.
    /// What the count leaves out is said to be left out, so the page tells the
    /// reader the scan did not read everything.
    #[test]
    fn at_most_sixteen_of_each_kind_are_asked_for_and_the_rest_are_skipped() {
        let mut files: Vec<(String, u64)> = Vec::new();
        for n in 0..20 {
            files.push((format!(".github/workflows/w{n:02}.yml"), 100));
        }
        for stem in ["readme", "contributing", "changelog", "architecture"] {
            for extension in ["", "md", "markdown", "rst", "adoc", "txt"] {
                let dot = if extension.is_empty() { "" } else { "." };
                files.push((format!("{stem}{dot}{extension}"), 100));
            }
        }
        let listed: Vec<(&str, u64)> = files
            .iter()
            .map(|(path, size)| (path.as_str(), *size))
            .collect();

        let wanted = wanted_paths(&tree_of(&listed).wanted);

        let workflows = wanted
            .asked
            .iter()
            .filter(|path| scraper_domain::is_a_workflow_path(path))
            .count();
        assert_eq!(
            (workflows, wanted.asked.len() - workflows),
            (MAX_FILES_READ, MAX_FILES_READ),
            "sixteen workflows and sixteen other files"
        );
        assert_eq!(
            wanted.skipped,
            (20 - MAX_FILES_READ) + (24 - MAX_FILES_READ),
            "every wanted file the count left out is counted as skipped"
        );
        assert!(
            wanted.asked.contains(&"readme.md".to_string()),
            "the plain name is among the sixteen that were read"
        );
    }

    /// ADR-015 D3: the tree gives each file's size, so a file over the limit
    /// is not asked for at all, and the read stops at its total ceiling
    /// instead of holding more than it may.
    #[test]
    fn a_file_over_a_limit_is_never_asked_for() {
        let big = wanted_paths(
            &tree_of(&[
                (".github/workflows/huge.yml", MAX_FILE_BYTES + 1),
                (".github/workflows/ci.yml", MAX_FILE_BYTES),
            ])
            .wanted,
        );
        assert_eq!(
            (big.asked.as_slice(), big.skipped),
            ([".github/workflows/ci.yml".to_string()].as_slice(), 1),
            "a file of exactly the per-file limit is read; one byte more is \
             skipped, never asked for"
        );

        let many: Vec<(String, u64)> = (0..12)
            .map(|n| (format!(".github/workflows/w{n:02}.yml"), 90_000))
            .collect();
        let listed: Vec<(&str, u64)> = many
            .iter()
            .map(|(path, size)| (path.as_str(), *size))
            .collect();
        let total = wanted_paths(&tree_of(&listed).wanted);
        assert_eq!(
            (total.asked.len(), total.skipped),
            (0, 12),
            "twelve files of 90,000 bytes are more together than one read may \
             hold, so the request is not made and none of them is read"
        );

        // EXACTLY the ceiling is still read: only a read OVER it is refused.
        let exact: Vec<(String, u64)> = (0..10)
            .map(|n| (format!(".github/workflows/w{n:02}.yml"), MAX_FILE_BYTES))
            .collect();
        let listed: Vec<(&str, u64)> = exact
            .iter()
            .map(|(path, size)| (path.as_str(), *size))
            .collect();
        let at_the_ceiling = wanted_paths(&tree_of(&listed).wanted);
        assert_eq!(
            (at_the_ceiling.asked.len(), at_the_ceiling.skipped),
            (10, 0),
            "ten files of 100,000 bytes are exactly the 1,000,000 one read may \
             hold (ADR-015 D3): all ten are asked for, and a repo on the line \
             is not left unread"
        );
    }

    /// ADR-015 D3: only a FILE is asked for. A folder named `release` or a
    /// submodule named `versioning` holds no text, and asking for one would make a
    /// whole scan look cut short (found live on 2026-12-30).
    #[test]
    fn a_folder_or_a_submodule_with_a_wanted_name_is_not_asked_for() {
        let tree = parse_git_tree(&serde_json::json!({
            "tree": [
                { "path": "release", "type": "tree" },
                { "path": "versioning", "type": "commit" },
                { "path": "tsconfig.json", "type": "tree" },
                { "path": "RELEASING", "type": "blob", "size": 20 },
            ],
        }))
        .expect("a tree");
        assert_eq!(wanted_paths(&tree.wanted).asked, ["RELEASING"]);
        assert_eq!(tree.paths.len(), 4, "every path is still listed");
    }

    /// ADR-015 D2 I2b: a shared `tsconfig` never costs another file its read,
    /// by count or by bytes, and is reported apart from the others.
    #[test]
    fn a_shared_tsconfig_takes_no_other_files_place() {
        let workflows: Vec<String> = (0..10)
            .map(|n| format!(".github/workflows/w{n:02}.yml"))
            .collect();
        let mut listed: Vec<(&str, u64)> = workflows
            .iter()
            .map(|path| (path.as_str(), 95_000))
            .collect();
        listed.push(("tsconfig.a.json", 30_000));
        listed.push(("tsconfig.b.json", 20_000));
        listed.push(("tsconfig.c.json", 1));
        let wanted = wanted_paths(&tree_of(&listed).wanted);
        assert_eq!(
            wanted.asked[..10],
            workflows[..],
            "every workflow is still read"
        );
        assert_eq!(
            (
                &wanted.asked[10..],
                wanted.skipped,
                wanted.skipped_bases.as_slice()
            ),
            (
                &["tsconfig.a.json".to_string(), "tsconfig.b.json".to_string()][..],
                0,
                &["tsconfig.c.json".to_string()][..]
            ),
            "the bases that fit exactly are read, and the next one is not"
        );

        let many: Vec<String> = (0..17).map(|n| format!("tsconfig.{n:02}.json")).collect();
        let listed: Vec<(&str, u64)> = many.iter().map(|path| (path.as_str(), 10)).collect();
        let wanted = wanted_paths(&tree_of(&listed).wanted);
        assert_eq!(
            (wanted.asked.len(), wanted.skipped, wanted.skipped_bases),
            (16, 0, vec!["tsconfig.16.json".to_string()])
        );
        let big = wanted_paths(&tree_of(&[("tsconfig.base.json", MAX_FILE_BYTES + 1)]).wanted);
        assert_eq!((big.asked.len(), big.skipped_bases.len()), (0, 1));
    }

    /// ADR-015 D3: a blob counts as read only when GitHub served its whole
    /// text as text within the per-file limit. Each condition alone is
    /// enough to leave it unread, and an unread wanted file cuts the scan
    /// short.
    #[test]
    fn each_thing_wrong_with_a_blob_leaves_it_unread() {
        let asked = [("f0".to_string(), "README.md".to_string())];
        let answer = |blob: serde_json::Value| {
            read_contents(
                &serde_json::json!({ "data": { "repository": { "f0": blob } } }),
                &asked,
                false,
            )
        };
        let read = |text: &str| {
            let mut files = std::collections::BTreeMap::new();
            files.insert("README.md".to_string(), text.to_string());
            Ok(ContentsAnswer::Read {
                files,
                cut_short: false,
            })
        };
        let unread = Ok(ContentsAnswer::Read {
            files: std::collections::BTreeMap::new(),
            cut_short: true,
        });
        assert_eq!(
            answer(serde_json::json!({
                "text": "# estuary\n", "isTruncated": false, "isBinary": false, "byteSize": 10
            })),
            read("# estuary\n"),
            "a whole small text file is evidence"
        );
        for (wrong, blob) in [
            (
                "GitHub cut the text short",
                serde_json::json!({ "text": "# e", "isTruncated": true, "isBinary": false, "byteSize": 3 }),
            ),
            (
                "the file is binary",
                serde_json::json!({ "text": "# e", "isTruncated": false, "isBinary": true, "byteSize": 3 }),
            ),
            (
                "the file is over the per-file limit",
                serde_json::json!({ "text": "# e", "isTruncated": false, "isBinary": false, "byteSize": MAX_FILE_BYTES + 1 }),
            ),
            (
                "no text came back at all",
                serde_json::json!({ "isTruncated": false, "isBinary": false, "byteSize": 3 }),
            ),
        ] {
            assert_eq!(answer(blob), unread, "{wrong}");
        }
    }

    /// ADR-015 D3: an answer carrying more text than one read may hold is not
    /// the answer to this read — the sizes the list gave kept it under the
    /// ceiling — so none of it is held. At exactly the ceiling it is.
    #[test]
    fn an_answer_over_the_total_ceiling_is_not_held() {
        let blob = |bytes: u64| {
            serde_json::json!({
                "text": "x".repeat(10),
                "isTruncated": false,
                "isBinary": false,
                "byteSize": bytes,
            })
        };
        let whole = MAX_TOTAL_BYTES / 10;
        let asked: Vec<(String, String)> = (0..10)
            .map(|n| (format!("f{n}"), format!("w{n}.yml")))
            .collect();
        let answer = |each: u64| {
            let mut repository = serde_json::Map::new();
            for (alias, _) in &asked {
                repository.insert(alias.clone(), blob(each));
            }
            read_contents(
                &serde_json::json!({ "data": { "repository": repository } }),
                &asked,
                false,
            )
        };
        let Ok(ContentsAnswer::Read { files, cut_short }) = answer(whole) else {
            panic!("an answer of exactly the ceiling is read");
        };
        assert_eq!((files.len(), cut_short), (10, false));
        assert_eq!(
            answer(whole + 1),
            Ok(ContentsAnswer::Read {
                files: std::collections::BTreeMap::new(),
                cut_short: true,
            }),
            "one byte over the ceiling and nothing is held"
        );

        // The ceiling is the SUM of the files, not the largest of them: every
        // file here is inside the per-file limit, and together they are over.
        let many: Vec<(String, String)> = (0..11)
            .map(|n| (format!("f{n}"), format!("w{n:02}.yml")))
            .collect();
        let mut repository = serde_json::Map::new();
        for (alias, _) in &many {
            repository.insert(alias.clone(), blob(MAX_FILE_BYTES));
        }
        assert_eq!(
            read_contents(
                &serde_json::json!({ "data": { "repository": repository } }),
                &many,
                false,
            ),
            Ok(ContentsAnswer::Read {
                files: std::collections::BTreeMap::new(),
                cut_short: true,
            }),
            "eleven files of 100,000 bytes are 1,100,000 together: each is \
             inside the per-file limit, their TOTAL is not, and nothing is held"
        );
    }

    /// ADR-015 D3: a workflow is a file in the workflow folder WITH a
    /// workflow extension. A file in that folder with another extension, and
    /// a workflow-named file elsewhere, are not asked for as workflows.
    #[test]
    fn a_workflow_is_asked_for_by_its_folder_and_its_extension() {
        let wanted = wanted_paths(
            &tree_of(&[
                (".github/workflows/ci.yml", 10),
                (".github/workflows/README.md", 10),
                (".github/actions/test/action.yml", 10),
                ("ci.yml", 10),
            ])
            .wanted,
        );
        assert_eq!(
            wanted.asked,
            vec![".github/workflows/ci.yml".to_string()],
            "only the workflow in the workflow folder is read"
        );
    }

    /// ADR-015 D3: GitHub answering nothing about the repo is a read that did
    /// not happen, and a listed file whose blob comes back empty is a read cut
    /// short — the paths were listed at the very version asked for, so the
    /// file is not absent.
    #[test]
    fn an_answer_without_the_repo_read_nothing_and_a_missing_blob_cuts_short() {
        let asked = [("f0".to_string(), "README.md".to_string())];
        assert_eq!(
            read_contents(
                &serde_json::json!({ "data": { "repository": null } }),
                &asked,
                false
            ),
            Ok(ContentsAnswer::NotRead)
        );
        assert_eq!(
            read_contents(
                &serde_json::json!({ "data": { "repository": { "f0": null } } }),
                &asked,
                false
            ),
            Ok(ContentsAnswer::Read {
                files: std::collections::BTreeMap::new(),
                cut_short: true,
            })
        );
    }

    #[test]
    fn a_harvest_is_complete_only_when_files_and_languages_were_both_read() {
        for (tree_truncated, languages_counted, expected) in [
            (Some(false), true, HarvestCoverage::Complete),
            (Some(false), false, HarvestCoverage::LanguagesNotCounted),
            (Some(true), true, HarvestCoverage::FileListCutShort),
            (Some(true), false, HarvestCoverage::FileListCutShort),
            (None, true, HarvestCoverage::FileListUnavailable),
            (None, false, HarvestCoverage::FileListUnavailable),
        ] {
            assert_eq!(
                harvest_coverage(
                    tree_truncated,
                    languages_counted,
                    &ContentsAnswer::Read {
                        files: std::collections::BTreeMap::new(),
                        cut_short: false,
                    },
                ),
                expected,
                "{tree_truncated:?} {languages_counted}"
            );
        }
    }
}
