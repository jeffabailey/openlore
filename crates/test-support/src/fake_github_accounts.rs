//! `FakeGithubAccounts` — a MULTI-account, MUTABLE double of the public GitHub
//! REST API for the bluesky-claim-review-app (DISTILL 2026-10-04).
//!
//! Why not a posture on [`crate::FakeGithub`]: that double is single-target and
//! constructor-pinned (DD-SCR-3), which is right for one `openlore scrape` run.
//! The hosted review app serves several people at once and re-reads a bio
//! before every scan (D-12), so the scenarios need (a) several accounts on one
//! server, (b) a bio that changes mid-scenario (remove / restore the DID),
//! (c) per-repo facts that change between scans (US-BRA-010), (d) a rate-limit
//! window that opens and closes, and (e) an ORDERED request log so the
//! "ownership re-checked before every scrape" invariant (I-BRA-4) is observable.
//!
//! The served shapes are byte-compatible with `FakeGithub` (the shapes
//! `adapter-github` already parses), plus the numeric `id` on `/users/{u}`
//! (component-boundaries §2: `PersonProfile.id`). Read-only: any non-GET is a
//! 405. The token the app sends is recorded (never echoed) so a no-leak check
//! can assert it never reaches logs.
//!
//! github-did-identity-link (DISTILL 2026-10-14) adds the ADR-085 lie
//! catalogue for proof checks: `GET /user/{id}` (the id read), a rename whose
//! old login 404s or redirects ([`OldLogin`]), a deleted account, a
//! re-registered login (a different id), and a profile served ~60 s stale
//! ([`FakeGithubAccounts::serve_stale_profile`] until
//! [`FakeGithubAccounts::end_stale_profile`]).

use std::collections::BTreeMap;
use std::convert::Infallible;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::review_http::{
    header, json, json_with_headers, test_runtime, AbortOnDrop, HttpRequest, HttpResponse,
};

/// The file list GitHub serves for a repo (`GET /git/trees/{ref}?recursive=1`).
/// `cut_short` is GitHub's `truncated: true` — it listed only part of the repo.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FileList {
    pub paths: Vec<String>,
    pub cut_short: bool,
}

/// One file's contents as GitHub's GraphQL `object(expression:)` serves it
/// (ADR-015 D3). `cut_short` is GitHub's `isTruncated` and `binary` its
/// `isBinary`: both mean GitHub served no text, so the file COUNTS AS NOT READ.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FileBlob {
    pub text: String,
    pub cut_short: bool,
    pub binary: bool,
}

/// How the one GraphQL request of a scan breaks instead of serving the file
/// contents (ADR-015 D3, §8: "GraphQL answers" is an assumption that fails).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GraphqlTrouble {
    /// `503`: GitHub's GraphQL endpoint stopped answering.
    Unavailable,
    /// `403` with its OWN budget exhausted (GraphQL's hourly points, ADR-015
    /// D3) — the REST budget the same answer reports is untouched.
    RateLimited,
    /// `200` with a body that is not the documented answer at all (a proxy's
    /// HTML error page, which real GitHub does serve).
    Malformed,
    /// `200` carrying `data` AND `errors`: some fields resolved, the rest came
    /// back `null` with an error beside them.
    PartialErrors,
    /// `200` carrying `{"data": {"repository": null}}` and NO errors at all —
    /// an answer that tells nothing and admits nothing.
    NullRepository,
}

impl GraphqlTrouble {
    pub const ALL: [GraphqlTrouble; 5] = [
        GraphqlTrouble::Unavailable,
        GraphqlTrouble::RateLimited,
        GraphqlTrouble::Malformed,
        GraphqlTrouble::PartialErrors,
        GraphqlTrouble::NullRepository,
    ];
}

/// ADR-016 D8: how the fake answers the gate's CONTROL repo, `rust-lang/rust`
/// — the one repo that is always public. Every gate request asks about it, and
/// an answer that does not call it public counts as no answer at all, so a bad
/// token cannot empty the store.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ControlRepo {
    /// GitHub calls it public (what GitHub really does).
    #[default]
    Public,
    /// GitHub answers `NOT_FOUND` for it.
    Missing,
    /// GitHub answers for it, but does not call it public.
    NotPublic,
}

/// The repo ADR-016 D8 asks about beside every name of a gate request.
pub const CONTROL_REPO: (&str, &str) = ("rust-lang", "rust");

/// Public facts a repo exposes (each maps to one shipped detector).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RepoFacts {
    pub cargo_lock: bool,
    pub changelog: bool,
    pub tags: Vec<String>,
    pub docs_dir: bool,
    pub readme_bytes: Option<u64>,
    pub ci_workflows: bool,
    pub tests_dir: bool,
    /// How many bytes of each language GitHub counted, as
    /// `GET /repos/{o}/{r}/languages` reports them. Empty = GitHub answers
    /// `200 {}`: it counted nothing, so a share-based rule has nothing to read.
    pub language_bytes: Vec<(String, u64)>,
    /// The repo's files, when GitHub lists them. `None` = no file list at all
    /// (`404`), which is what an empty repo answers.
    pub files: Option<FileList>,
    /// What each file HOLDS, as the GraphQL read serves it (ADR-015 D3). A
    /// listed file with no entry here is served as an EMPTY file: GitHub
    /// answers for every path its tree lists, so a repo nobody gave contents
    /// to is still read COMPLETELY — it simply holds nothing a rule reads.
    pub file_contents: BTreeMap<String, FileBlob>,
}

/// One repo listed by `GET /users/{u}/repos`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GithubRepo {
    /// The numeric repo id (review-app-repos-and-accounts, ADR-088/089: repos
    /// are keyed by id; a rename or transfer keeps it). `0` = assigned by the
    /// fake when the repo is first served.
    pub id: u64,
    pub name: String,
    pub stars: u32,
    pub language: Option<String>,
    pub fork: bool,
    pub archived: bool,
    pub pushed_at: String,
    pub facts: RepoFacts,
    /// What `GET /repos/{o}/{r}` says the repo is (ADR-014).
    pub details: RepoDisplay,
    /// What `GET /repos/{o}/{r}/contributors` answers (ADR-014).
    pub contributors: ContributorList,
}

/// What GitHub answers when asked who contributes to a repo (ADR-014).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ContributorList {
    /// The accounts, in the order GitHub serves them.
    Rows(Vec<ContributorRow>),
    /// GitHub's own refusal: the list is too large to serve (`403`).
    TooLarge,
    /// An empty repo: `204` and no body.
    EmptyRepo,
    /// GitHub answers `503` to this read only.
    ServerError,
}

/// One row of a repo's contributor list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContributorRow {
    pub login: String,
    pub id: u64,
    /// GitHub's account `type`: `User` or `Bot`.
    pub account_type: String,
    pub contributions: u64,
}

impl ContributorRow {
    /// A row GitHub types `User`.
    pub fn user(login: &str, id: u64, contributions: u64) -> Self {
        Self {
            login: login.to_string(),
            id,
            account_type: "User".to_string(),
            contributions,
        }
    }

    /// A row GitHub types `Bot`.
    pub fn bot(login: &str, id: u64, contributions: u64) -> Self {
        Self {
            account_type: "Bot".to_string(),
            ..Self::user(login, id, contributions)
        }
    }
}

/// The display fields of `GET /repos/{o}/{r}`, blank unless set (ADR-014).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RepoDisplay {
    pub description: Option<String>,
    pub homepage: Option<String>,
    pub topics: Vec<String>,
    /// The license's SPDX id.
    pub license: Option<String>,
    pub forks: u32,
    /// A private repo the server token can read: a 200 body saying so.
    pub private: bool,
}

impl GithubRepo {
    /// An owned, non-fork, non-archived repo with no detectable facts.
    pub fn owned(name: &str) -> Self {
        Self {
            id: 0,
            name: name.to_string(),
            stars: 10,
            language: None,
            fork: false,
            archived: false,
            pushed_at: "2026-09-01T00:00:00Z".to_string(),
            facts: RepoFacts::default(),
            details: RepoDisplay::default(),
            contributors: ContributorList::Rows(Vec::new()),
        }
    }

    /// What GitHub answers when asked who contributes to the repo.
    pub fn contributors(mut self, contributors: ContributorList) -> Self {
        self.contributors = contributors;
        self
    }

    /// The display fields GitHub serves for the repo.
    pub fn details(mut self, details: RepoDisplay) -> Self {
        self.details = details;
        self
    }

    /// A fork (listed, but skipped by `select_person_repos`, BR-3).
    pub fn forked(name: &str) -> Self {
        Self {
            fork: true,
            ..Self::owned(name)
        }
    }

    /// An archived repo (skipped, BR-3).
    pub fn archived(name: &str) -> Self {
        Self {
            archived: true,
            ..Self::owned(name)
        }
    }

    /// Pin the numeric repo id (otherwise the fake assigns one).
    pub fn id(mut self, id: u64) -> Self {
        self.id = id;
        self
    }

    /// The last push time (`pushed_at`, RFC 3339), a ranking tie-break.
    pub fn pushed_at(mut self, pushed_at: &str) -> Self {
        self.pushed_at = pushed_at.to_string();
        self
    }

    pub fn stars(mut self, stars: u32) -> Self {
        self.stars = stars;
        self
    }

    /// The language GitHub names first for the repo. ADR-015 D2 reads SHARES,
    /// not that name, so unless the fixture counts the bytes itself this also
    /// says the language is 90% of the code — what a repo GitHub labels with
    /// one language normally looks like.
    pub fn language(mut self, language: &str) -> Self {
        self.language = Some(language.to_string());
        if self.facts.language_bytes.is_empty() {
            self.facts.language_bytes = vec![
                (language.to_string(), 90_000),
                ("Shell".to_string(), 10_000),
            ];
        }
        self
    }

    /// `Cargo.lock` committed → dependency-pinning.
    pub fn with_cargo_lock(mut self) -> Self {
        self.facts.cargo_lock = true;
        // ADR-015 D2: a lockfile counts only at the ROOT, which is a fact
        // about the file list, so the repo lists one.
        self.add_files(&["Cargo.lock", "src/lib.rs"]);
        self
    }

    /// A repo that publishes version tags and keeps a CHANGELOG, and whose
    /// owner declares semantic-versioning as a topic.
    ///
    /// ADR-015 D2: the tags and the CHANGELOG earn nothing on their own — they
    /// do not promise compatibility, and the rule that weighs them is I2's.
    /// They stay here on purpose, so every scenario that reads this fixture
    /// says they earn nothing; the declared topic is what shows the philosophy
    /// in I1.
    pub fn with_semver_and_changelog(mut self) -> Self {
        self.facts.changelog = true;
        self.facts.tags = vec!["v1.0.0".into(), "v1.1.0".into(), "v1.2.0".into()];
        self.add_topic("semantic-versioning");
        self
    }

    /// A repo that documents itself: a long README, a `docs/` folder, and a
    /// specification folder inside it holding Markdown → documentation-first.
    ///
    /// ADR-015 D2: the README's size and the `docs/` folder earn nothing — they
    /// do not show that the contract came before the code. They stay here on
    /// purpose; `docs/specifications/` is what the rule reads.
    pub fn with_docs(mut self) -> Self {
        self.facts.docs_dir = true;
        self.facts.readme_bytes = Some(12_000);
        self.add_files(&["README.md", "docs/specifications/0001-wire-format.md"]);
        self
    }

    /// A repo that runs CI over a tests folder, and whose owner declares
    /// test-driven as a topic.
    ///
    /// ADR-015 D2: the CI folder and the tests folder earn nothing — they show
    /// that tests exist, not that they came first, and tests in CI mean
    /// continuous-integration (I2). They stay here on purpose; the declared
    /// topic is what shows the philosophy in I1.
    pub fn with_ci_and_tests(mut self) -> Self {
        self.facts.ci_workflows = true;
        self.facts.tests_dir = true;
        self.add_files(&[".github/workflows/ci.yml", "tests/smoke.rs"]);
        self.add_topic("test-driven");
        self
    }

    /// How many bytes of each language GitHub counted for the repo, so a
    /// share-based rule (ADR-015 D2: "a language counts only at 50% or more")
    /// has real numbers to read.
    pub fn language_bytes(mut self, counted: &[(&str, u64)]) -> Self {
        self.facts.language_bytes = counted
            .iter()
            .map(|(name, bytes)| ((*name).to_string(), *bytes))
            .collect();
        self
    }

    /// GitHub lists every one of the repo's files.
    pub fn files(mut self, paths: &[&str]) -> Self {
        self.facts.files = Some(FileList {
            paths: paths.iter().map(|p| (*p).to_string()).collect(),
            cut_short: false,
        });
        self
    }

    /// GitHub lists only part of the repo's files (`truncated: true`).
    pub fn files_cut_short(mut self, paths: &[&str]) -> Self {
        self.facts.files = Some(FileList {
            paths: paths.iter().map(|p| (*p).to_string()).collect(),
            cut_short: true,
        });
        self
    }

    /// The repo commits `path`, holding exactly `text` (ADR-015 D3: the
    /// contents one GraphQL request reads). The file joins the file list, so
    /// the paths the query is built from are the paths GitHub listed.
    pub fn file(mut self, path: &str, text: &str) -> Self {
        self.add_files(&[path]);
        self.facts.file_contents.insert(
            path.to_string(),
            FileBlob {
                text: text.to_string(),
                ..FileBlob::default()
            },
        );
        self
    }

    /// The repo commits `path`, and GitHub marks the answer CUT SHORT
    /// (`isTruncated`) — over 100 KB, so the file counts as not read
    /// (ADR-015 D3). `text` is what it would have held.
    pub fn cut_file(mut self, path: &str, text: &str) -> Self {
        self.add_files(&[path]);
        self.facts.file_contents.insert(
            path.to_string(),
            FileBlob {
                text: text.to_string(),
                cut_short: true,
                binary: false,
            },
        );
        self
    }

    /// The repo commits `path`, and GitHub marks it BINARY (`isBinary`): no
    /// text at all, so the file counts as not read (ADR-015 D3).
    pub fn binary_file(mut self, path: &str) -> Self {
        self.add_files(&[path]);
        self.facts.file_contents.insert(
            path.to_string(),
            FileBlob {
                text: String::new(),
                cut_short: false,
                binary: true,
            },
        );
        self
    }

    /// The repo topics its owner declared.
    pub fn topics(mut self, topics: &[&str]) -> Self {
        self.details.topics = topics.iter().map(|t| (*t).to_string()).collect();
        self
    }

    /// The version tags the repo published, as `GET /tags` lists them.
    pub fn tags(mut self, tags: &[&str]) -> Self {
        self.facts.tags = tags.iter().map(|t| (*t).to_string()).collect();
        self
    }

    /// Add `paths` to the file list GitHub serves, creating it when the repo
    /// had none. Additive, so the evidence builders compose in any order;
    /// [`GithubRepo::files`] still SETS the list exactly, for a scenario that
    /// is about what the list holds.
    fn add_files(&mut self, paths: &[&str]) {
        let list = self.facts.files.get_or_insert_with(FileList::default);
        for path in paths {
            if !list.paths.iter().any(|held| held == path) {
                list.paths.push((*path).to_string());
            }
        }
    }

    /// Declare one more repo topic, keeping the ones already declared.
    fn add_topic(&mut self, topic: &str) {
        if !self.details.topics.iter().any(|held| held == topic) {
            self.details.topics.push(topic.to_string());
        }
    }
}

/// One entry of the profile's social-accounts list, as
/// `GET /users/{login}/social_accounts` serves it: the provider slug GitHub
/// assigned (`bluesky`, `generic`, `mastodon`, …) and the URL the account
/// holder stored. The slug is a designation, never a decision input.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SocialAccountEntry {
    pub provider: String,
    pub url: String,
}

impl SocialAccountEntry {
    /// An entry GitHub recognised as Bluesky.
    pub fn bluesky(url: &str) -> Self {
        Self {
            provider: "bluesky".to_string(),
            url: url.to_string(),
        }
    }

    /// An entry GitHub did not recognise, stored under `generic`.
    pub fn generic(url: &str) -> Self {
        Self {
            provider: "generic".to_string(),
            url: url.to_string(),
        }
    }

    /// An entry of another platform.
    pub fn of(provider: &str, url: &str) -> Self {
        Self {
            provider: provider.to_string(),
            url: url.to_string(),
        }
    }
}

/// How `GET /users/{login}/social_accounts` breaks, instead of serving the
/// account's list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SocialAccountsTrouble {
    /// `403` + rate-limit headers: the anonymous budget ran out between the
    /// profile read and this one.
    RateLimited,
    /// `503`: GitHub stopped answering this endpoint.
    Unavailable,
    /// `404`: the endpoint answers nothing for this account.
    NotFound,
    /// `200` with a JSON object instead of an array.
    NotAnArray,
    /// `200` with an array whose first entry has `"url": null`.
    NullUrl,
    /// `200` with an array of 65 entries (one over the decoded bound).
    OverLongList,
}

impl SocialAccountsTrouble {
    pub const ALL: [SocialAccountsTrouble; 6] = [
        SocialAccountsTrouble::RateLimited,
        SocialAccountsTrouble::Unavailable,
        SocialAccountsTrouble::NotFound,
        SocialAccountsTrouble::NotAnArray,
        SocialAccountsTrouble::NullUrl,
        SocialAccountsTrouble::OverLongList,
    ];
}

/// One public GitHub user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GithubAccount {
    pub login: String,
    pub id: u64,
    pub name: Option<String>,
    pub bio: Option<String>,
    pub company: Option<String>,
    pub location: Option<String>,
    pub blog: Option<String>,
    pub avatar_url: Option<String>,
    pub repos: Vec<GithubRepo>,
    /// `type: "Organization"` instead of `"User"` (an org cannot hold a DID
    /// in a bio; its repos are never owner-publishable, ADR-089 `OrgOwned`).
    pub organization: bool,
    /// The profile's social accounts, in the order GitHub serves them.
    pub social_accounts: Vec<SocialAccountEntry>,
    /// Public organization logins served by `GET /users/{login}/orgs`.
    pub orgs: Vec<String>,
}

impl GithubAccount {
    pub fn new(login: &str, id: u64) -> Self {
        Self {
            login: login.to_string(),
            id,
            name: None,
            bio: None,
            company: None,
            location: None,
            blog: None,
            avatar_url: None,
            repos: Vec::new(),
            organization: false,
            social_accounts: Vec::new(),
            orgs: Vec::new(),
        }
    }

    /// The account also lists `entry` among its social accounts.
    pub fn social_account(mut self, entry: SocialAccountEntry) -> Self {
        self.social_accounts.push(entry);
        self
    }

    /// The account is a GitHub organization.
    pub fn organization(mut self) -> Self {
        self.organization = true;
        self
    }

    pub fn bio(mut self, bio: &str) -> Self {
        self.bio = Some(bio.to_string());
        self
    }

    pub fn repo(mut self, repo: GithubRepo) -> Self {
        self.repos.push(repo);
        self
    }
}

/// One request the app made, in arrival order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GithubRequest {
    pub seq: u64,
    pub path: String,
}

impl GithubRequest {
    /// `GET /users/{login}` — a profile (bio) read.
    pub fn is_profile_read_of(&self, login: &str) -> bool {
        self.path.eq_ignore_ascii_case(&format!("/users/{login}"))
    }

    /// Any read of a repo or repo list belonging to `login` (a scrape).
    pub fn is_scrape_of(&self, login: &str) -> bool {
        let lower = self.path.to_ascii_lowercase();
        let login = login.to_ascii_lowercase();
        lower == format!("/users/{login}/repos") || lower.starts_with(&format!("/repos/{login}/"))
    }
}

/// What GitHub answers on the OLD login after a rename (ADR-085 §4, A-10 —
/// partly unverified, so both answers are modelled).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OldLogin {
    /// `GET /users/{old}` → 404 (the check falls back to the id read).
    NotFound,
    /// `GET /users/{old}` → 301 to `/users/{new}` (same host).
    Redirects,
    /// `GET /users/{old}` → 301 to `http://elsewhere.invalid/users/{new}`
    /// (another host — the adapter must refuse it, ADR-085 §4).
    RedirectsToAnotherHost,
}

/// How a `200` profile answer breaks the account shape (review D1). Applies
/// to every profile read of the account, by login and by id.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProfileFlaw {
    /// The body has no `id` field.
    NoId,
    /// `"id": 0` — no GitHub account has that number.
    ZeroId,
    /// `"id"` is a JSON string, not a number.
    IdAsText,
    /// The body has no `login` field.
    NoLogin,
}

impl ProfileFlaw {
    pub const ALL: [ProfileFlaw; 4] = [
        ProfileFlaw::NoId,
        ProfileFlaw::ZeroId,
        ProfileFlaw::IdAsText,
        ProfileFlaw::NoLogin,
    ];

    fn apply(self, profile: &mut serde_json::Value) {
        let Some(fields) = profile.as_object_mut() else {
            return;
        };
        match self {
            ProfileFlaw::NoId => {
                fields.remove("id");
            }
            ProfileFlaw::ZeroId => {
                fields.insert("id".to_string(), serde_json::json!(0));
            }
            ProfileFlaw::IdAsText => {
                let text = fields
                    .get("id")
                    .map(|id| id.to_string())
                    .unwrap_or_default();
                fields.insert("id".to_string(), serde_json::Value::String(text));
            }
            ProfileFlaw::NoLogin => {
                fields.remove("login");
            }
        }
    }
}

/// The repo's authority file `.github/openlore-authority` as GitHub's contents
/// API serves it on the DEFAULT branch (ADR-087 §3). Format: UTF-8 text, one
/// DID per line, `#` starts a comment, at most 4 KiB; every other shape is
/// `file_invalid` and grants nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AuthorityFile {
    /// A regular file with exactly this text (base64, as GitHub encodes it).
    Lists(String),
    /// The path is a symlink (contents API `type: "symlink"`).
    Symlink,
    /// The path is a git submodule (`type: "submodule"`).
    Submodule,
    /// The path is a directory (the contents API answers an array).
    Directory,
    /// A regular file holding this text, padded with comment lines past 4 KiB.
    Oversize(String),
    /// A regular file holding this text followed by bytes that are not UTF-8.
    NotUtf8(String),
    /// The file exists only on a non-default branch: the default-branch read
    /// is a 404 (ADR-087 lie catalogue: "ignored").
    OnlyOnAnotherBranch(String),
}

impl AuthorityFile {
    /// The fixed path every authority read asks for.
    pub const PATH: &'static str = ".github/openlore-authority";

    fn served(&self) -> (serde_json::Value, u16) {
        use base64::Engine as _;
        let file = |bytes: Vec<u8>| {
            let encoded = base64::engine::general_purpose::STANDARD.encode(&bytes);
            // GitHub wraps the base64 body at 60 characters.
            let wrapped = encoded
                .as_bytes()
                .chunks(60)
                .map(|c| String::from_utf8_lossy(c).into_owned())
                .collect::<Vec<_>>()
                .join("\n");
            serde_json::json!({
                "type": "file",
                "encoding": "base64",
                "size": bytes.len(),
                "name": "openlore-authority",
                "path": Self::PATH,
                "content": wrapped,
            })
        };
        match self {
            AuthorityFile::Lists(text) => (file(text.as_bytes().to_vec()), 200),
            AuthorityFile::Oversize(text) => {
                let mut padded = text.clone();
                while padded.len() <= 4 * 1024 {
                    padded.push_str("# padding line to push the file past four kibibytes\n");
                }
                (file(padded.into_bytes()), 200)
            }
            AuthorityFile::NotUtf8(text) => {
                let mut bytes = text.as_bytes().to_vec();
                bytes.extend_from_slice(&[0xff, 0xfe, 0x0a]);
                (file(bytes), 200)
            }
            AuthorityFile::Symlink => (
                serde_json::json!({
                    "type": "symlink",
                    "target": "../OWNERS",
                    "size": 9,
                    "name": "openlore-authority",
                    "path": Self::PATH,
                }),
                200,
            ),
            AuthorityFile::Submodule => (
                serde_json::json!({
                    "type": "submodule",
                    "submodule_git_url": "https://github.com/someone/authority.git",
                    "size": 0,
                    "name": "openlore-authority",
                    "path": Self::PATH,
                }),
                200,
            ),
            AuthorityFile::Directory => (
                serde_json::json!([{
                    "type": "file",
                    "name": "dids",
                    "path": format!("{}/dids", Self::PATH),
                    "size": 20,
                }]),
                200,
            ),
            AuthorityFile::OnlyOnAnotherBranch(_) => {
                (serde_json::json!({"message": "Not Found"}), 404)
            }
        }
    }
}

#[derive(Default)]
struct GhState {
    accounts: Mutex<BTreeMap<String, GithubAccount>>,
    rate_limited_until: Mutex<Option<u64>>,
    remaining: AtomicU64,
    /// Seconds from now until the reported budget resets.
    reset_in: AtomicU64,
    token_rejected: AtomicBool,
    token_expiration: Mutex<Option<String>>,
    offline: AtomicBool,
    requests: Mutex<Vec<GithubRequest>>,
    seen_tokens: Mutex<Vec<String>>,
    seq: AtomicU64,
    /// Renamed logins that redirect: old (lowercase) → `Location` value.
    redirects: Mutex<BTreeMap<String, String>>,
    /// Accounts whose profile is served stale (lowercase login → stale bio).
    stale_bio: Mutex<BTreeMap<String, Option<String>>>,
    /// Accounts whose profile is served with a broken shape (lowercase login).
    flawed: Mutex<BTreeMap<String, ProfileFlaw>>,
    /// The next repo id the fake hands out (review-app-repos-and-accounts).
    next_repo_id: AtomicU64,
    /// Renamed or transferred repos: old `owner/name` (lowercase) → new
    /// `owner/name`, answered with a same-host `301` (ADR-089 §1).
    repo_redirects: Mutex<BTreeMap<String, String>>,
    /// Accounts whose profile reads (by login or id) answer `503` — GitHub
    /// unreachable for that one check (lowercase login).
    profile_outage: Mutex<std::collections::BTreeSet<String>>,
    /// `budget_runs_low_after_repos`: (n, remaining to report, repos read so
    /// far) — once the n-th distinct repo is read, responses report the low
    /// remaining budget (a scan pauses part way, after real reads).
    low_after_repos: Mutex<Option<(usize, u64, std::collections::BTreeSet<String>)>>,
    /// Owned-repo listings answered only after a delay (lowercase login →
    /// milliseconds): GitHub slow on one account's listing, so a request
    /// that lists it stays in flight while another request lands.
    slow_listings: Mutex<BTreeMap<String, u64>>,
    /// owner-only-signing: authority files by repo (`owner/name` lowercase,
    /// keyed by the repo's CURRENT path, so a transfer or rename keeps it).
    authority_files: Mutex<BTreeMap<String, AuthorityFile>>,
    /// owner-only-signing: repos whose root read answers a `301` to another
    /// host (`owner/name` lowercase).
    cross_host_repos: Mutex<std::collections::BTreeSet<String>>,
    /// owner-only-signing: authority-file reads answer `403` rate-limited
    /// (the budget runs out after the harvest, before the authority read).
    authority_reads_rate_limited: AtomicBool,
    /// owner-only-signing (sign-time refresh, DWD-OOS-19): profile reads of
    /// an account (lowercase login) are served normally `served` more times,
    /// then answer `403` rate-limited (`true`) or `503` (`false`) — GitHub
    /// stops answering one account's profile part way through an import.
    profile_trouble_after: Mutex<BTreeMap<String, (usize, bool)>>,
    /// github-proof-social-accounts: accounts whose
    /// `GET /users/{login}/social_accounts` breaks instead of serving the
    /// list (lowercase login → trouble).
    social_trouble: Mutex<BTreeMap<String, SocialAccountsTrouble>>,
    /// The user tokens the paired GitHub sign-in side minted. `GET /user`
    /// answers for exactly these and refuses every other token, the app's own
    /// server token included, as real GitHub does.
    minted_user_tokens: Mutex<Option<crate::fake_github::MintedUserTokens>>,
    /// Repos (`owner/name` lowercase) whose reads past the root answer `503`
    /// (ADR-014: a scan that fails after the repo's details were read).
    harvest_outage: Mutex<std::collections::BTreeSet<String>>,
    /// Each `GET /user` answered: (request number, the login served).
    identity_reads: Mutex<Vec<(u64, String)>>,
    /// Each request that carried a minted user token: (request number, path).
    user_token_requests: Mutex<Vec<(u64, String)>>,
    /// `GET /user` reads refused for want of a minted user token.
    refused_identity_reads: AtomicU64,
    /// ADR-015 D3: how the one GraphQL read of a scan breaks, if it does.
    graphql_trouble: Mutex<Option<GraphqlTrouble>>,
    /// What GraphQL answers report left of ITS OWN hourly budget
    /// (`x-ratelimit-remaining`), when a scenario pins it.
    graphql_remaining: Mutex<Option<u64>>,
    /// Repos (`owner/name` lowercase) GraphQL answers `isPrivate: true` for,
    /// while the REST reads still say public: the repo was made private
    /// between the two reads (ADR-015 D3, I-SCR-2).
    graphql_private: Mutex<std::collections::BTreeSet<String>>,
    /// ADR-016 D1: what the gate's `visibility` field reads for a repo,
    /// where a scenario pins it (`INTERNAL`, a value nobody has seen yet).
    graphql_visibility: Mutex<std::collections::BTreeMap<String, String>>,
    /// ADR-016 D8: the repos the gate answer carries a `FORBIDDEN` error for
    /// (`owner/name` lowercase): GitHub answered, and refused that ONE name,
    /// while every other name of the same request answered normally.
    graphql_forbidden: Mutex<std::collections::BTreeSet<String>>,
    /// ADR-016 D8: how the control repo `rust-lang/rust` is answered.
    control_repo: Mutex<ControlRepo>,
    /// ADR-016 D8: how long GraphQL HOLDS an answer before giving it — a
    /// GitHub that neither answers nor refuses, which is what a timeout is.
    graphql_held_ms: AtomicU64,
    /// Answer EVERY name the gate asks about as a public repo, with a
    /// stable id of the name itself. The shared acceptance harness switches
    /// this on so a scenario about something else than the public-repo gate
    /// gets a GitHub that calls its fixtures public (ADR-016 D9); the gate's
    /// own suites keep their explicit fixtures and leave it off.
    graphql_every_name_public: AtomicBool,
    /// ADR-016 D1: the repos whose gate answer LACKS `visibility` and
    /// `isPrivate` — the answer a page must never read as public.
    graphql_without_fields: Mutex<std::collections::BTreeSet<String>>,
    /// The `query` text of every GraphQL request, in arrival order — so a
    /// scenario can count the requests and read what was asked.
    graphql_queries: Mutex<Vec<String>>,
    /// The file paths each GraphQL request asked for, resolved out of the
    /// query exactly as GitHub resolves them (variables included).
    graphql_paths: Mutex<Vec<String>>,
    /// ADR-015 D3: the tree answer names the exact version it listed. Each
    /// repo (`owner/name` lowercase) has a current tree sha, and every version
    /// ever served stays readable by its own sha, as git keeps a commit.
    tree_sha: Mutex<BTreeMap<String, String>>,
    snapshots: Mutex<BTreeMap<String, BTreeMap<String, GithubRepo>>>,
    /// A commit that lands the moment the tree answer has been served
    /// (`owner/name` lowercase → the repo as it is after that commit).
    commit_after_tree: Mutex<BTreeMap<String, GithubRepo>>,
    /// The next tree sha the fake hands out.
    next_sha: AtomicU64,
}

impl GhState {
    /// Keep this version of the repo readable by its own sha, and make it the
    /// version the tree answer names from now on (ADR-015 D3).
    fn record_version(&self, login: &str, repo: &GithubRepo) {
        let key = format!("{login}/{}", repo.name).to_ascii_lowercase();
        let sha = format!("{:040x}", self.next_sha.fetch_add(1, Ordering::SeqCst));
        self.snapshots
            .lock()
            .unwrap()
            .entry(key.clone())
            .or_default()
            .insert(sha.clone(), repo.clone());
        self.tree_sha.lock().unwrap().insert(key, sha);
    }

    /// The repo as the version `git_ref` names holds it: the current one for
    /// `HEAD` or the current sha, an older one for the sha the tree named, and
    /// nothing at all for a ref GitHub knows nothing about.
    fn version_at(
        &self,
        full_name: &str,
        git_ref: &str,
        current: &GithubRepo,
    ) -> Option<GithubRepo> {
        let key = full_name.to_ascii_lowercase();
        let now = self.tree_sha.lock().unwrap().get(&key).cloned();
        if git_ref.eq_ignore_ascii_case("HEAD") || Some(git_ref.to_string()) == now {
            return Some(current.clone());
        }
        self.snapshots
            .lock()
            .unwrap()
            .get(&key)
            .and_then(|versions| versions.get(git_ref).cloned())
    }

    /// Give every repo with id `0` a fresh numeric id.
    fn assign_repo_ids(&self, account: &mut GithubAccount) {
        for repo in &mut account.repos {
            if repo.id == 0 {
                repo.id = self.next_repo_id.fetch_add(1, Ordering::SeqCst);
            }
        }
    }
}

/// The multi-account GitHub double, served on loopback.
pub struct FakeGithubAccounts {
    state: Arc<GhState>,
    base_url: String,
    runtime: Option<tokio::runtime::Runtime>,
    _task: Option<AbortOnDrop>,
}

impl std::fmt::Debug for FakeGithubAccounts {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FakeGithubAccounts")
            .field("base_url", &self.base_url)
            .finish_non_exhaustive()
    }
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

impl FakeGithubAccounts {
    pub fn start(accounts: Vec<GithubAccount>) -> Self {
        let runtime = test_runtime("fake-gh-accounts-rt");
        let state = Arc::new(GhState::default());
        state.remaining.store(4_990, Ordering::SeqCst);
        state.reset_in.store(3_600, Ordering::SeqCst);
        state.next_repo_id.store(900_000_001, Ordering::SeqCst);
        state.next_sha.store(0x7a1e_0001, Ordering::SeqCst);
        *state.accounts.lock().unwrap() = accounts
            .into_iter()
            .map(|mut a| {
                state.assign_repo_ids(&mut a);
                for repo in &a.repos {
                    state.record_version(&a.login, repo);
                }
                (a.login.to_ascii_lowercase(), a)
            })
            .collect();
        let (listener, base_url) = runtime.block_on(async {
            let l = tokio::net::TcpListener::bind("127.0.0.1:0")
                .await
                .expect("FakeGithubAccounts: bind");
            let addr = l.local_addr().expect("local_addr");
            (l, format!("http://{addr}"))
        });
        let st = state.clone();
        let task = runtime.spawn(async move {
            use hyper::server::conn::http1;
            use hyper_util::rt::TokioIo;
            loop {
                let (stream, _) = match listener.accept().await {
                    Ok(io) => io,
                    Err(_) => return,
                };
                if st.offline.load(Ordering::SeqCst) {
                    drop(stream);
                    continue;
                }
                let st2 = st.clone();
                tokio::spawn(async move {
                    let svc = hyper::service::service_fn(move |req| {
                        let st3 = st2.clone();
                        async move {
                            let delay = listing_delay(&st3, req.uri().path());
                            if let Some(ms) = delay {
                                tokio::time::sleep(std::time::Duration::from_millis(ms)).await;
                            }
                            // ADR-015 D3: the ONE GraphQL read of a scan is a
                            // POST, so it is answered before the read-only
                            // REST routing below refuses every non-GET.
                            if req.method() == hyper::Method::POST
                                && req.uri().path() == GRAPHQL_PATH
                            {
                                return Ok::<_, Infallible>(graphql(&st3, req).await);
                            }
                            Ok::<_, Infallible>(route(&st3, req))
                        }
                    });
                    let _ = http1::Builder::new()
                        .serve_connection(TokioIo::new(stream), svc)
                        .await;
                });
            }
        });
        Self {
            state,
            base_url,
            runtime: Some(runtime),
            _task: Some(AbortOnDrop(task)),
        }
    }

    /// The base URL fed to `adapter-github` via `OPENLORE_GITHUB_API_BASE`.
    /// Answer every name the gate asks about as a public repo (see
    /// `graphql_every_name_public`).
    pub fn answering_every_repo_public(self) -> Self {
        self.state
            .graphql_every_name_public
            .store(true, Ordering::SeqCst);
        self
    }

    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    /// Accept, at `GET /user`, exactly the user tokens `minted` holds — the
    /// tokens the paired GitHub sign-in side issued.
    pub fn accepts_user_tokens_from(&self, minted: &crate::fake_github::MintedUserTokens) {
        *self.state.minted_user_tokens.lock().unwrap() = Some(minted.clone());
    }

    /// The logins served at `GET /user`, in order.
    pub fn identity_reads(&self) -> Vec<String> {
        self.state
            .identity_reads
            .lock()
            .unwrap()
            .iter()
            .map(|(_, login)| login.clone())
            .collect()
    }

    /// The logins served at `GET /user` after `mark`.
    pub fn identity_reads_since(&self, mark: u64) -> Vec<String> {
        self.state
            .identity_reads
            .lock()
            .unwrap()
            .iter()
            .filter(|(seq, _)| *seq > mark)
            .map(|(_, login)| login.clone())
            .collect()
    }

    /// How many `GET /user` reads were refused for want of a minted token.
    pub fn refused_identity_reads(&self) -> usize {
        self.state.refused_identity_reads.load(Ordering::SeqCst) as usize
    }

    /// The paths of requests after `mark` that carried a minted user token.
    pub fn requests_carrying_a_user_token_since(&self, mark: u64) -> Vec<String> {
        self.state
            .user_token_requests
            .lock()
            .unwrap()
            .iter()
            .filter(|(seq, _)| *seq > mark)
            .map(|(_, path)| path.clone())
            .collect()
    }

    /// The request number reached so far (for a "since this moment" reading).
    pub fn mark(&self) -> u64 {
        self.state.seq.load(Ordering::SeqCst)
    }

    // -------------------------------------------------------------- mutation

    /// Replace (or clear, with `None`) a user's bio — the user edits GitHub.
    pub fn set_bio(&self, login: &str, bio: Option<&str>) {
        let mut accounts = self.state.accounts.lock().unwrap();
        let account = accounts
            .get_mut(&login.to_ascii_lowercase())
            .unwrap_or_else(|| panic!("FakeGithubAccounts: unknown login {login}"));
        account.bio = bio.map(str::to_string);
    }

    /// Replace a user's social accounts — the user edits the "Social accounts"
    /// section of their GitHub profile. The order is the order GitHub serves.
    pub fn set_social_accounts(&self, login: &str, entries: Vec<SocialAccountEntry>) {
        let mut accounts = self.state.accounts.lock().unwrap();
        let account = accounts
            .get_mut(&login.to_ascii_lowercase())
            .unwrap_or_else(|| panic!("FakeGithubAccounts: unknown login {login}"));
        account.social_accounts = entries;
    }

    /// Populate optional display fields on a user's `/users/{login}` profile.
    pub fn set_profile_details(
        &self,
        login: &str,
        name: Option<&str>,
        company: Option<&str>,
        location: Option<&str>,
        blog: Option<&str>,
        avatar_url: Option<&str>,
    ) {
        let mut accounts = self.state.accounts.lock().unwrap();
        let account = accounts
            .get_mut(&login.to_ascii_lowercase())
            .unwrap_or_else(|| panic!("FakeGithubAccounts: unknown login {login}"));
        account.name = name.map(str::to_string);
        account.company = company.map(str::to_string);
        account.location = location.map(str::to_string);
        account.blog = blog.map(str::to_string);
        account.avatar_url = avatar_url.map(str::to_string);
    }

    /// Replace the public organization logins served at `GET /users/{login}/orgs`.
    pub fn set_orgs(&self, login: &str, orgs: Vec<&str>) {
        let mut accounts = self.state.accounts.lock().unwrap();
        let account = accounts
            .get_mut(&login.to_ascii_lowercase())
            .unwrap_or_else(|| panic!("FakeGithubAccounts: unknown login {login}"));
        account.orgs = orgs.into_iter().map(str::to_string).collect();
    }

    /// `GET /users/{login}/social_accounts` breaks with `trouble` (every read,
    /// until cleared with `None`).
    pub fn set_social_accounts_trouble(&self, login: &str, trouble: Option<SocialAccountsTrouble>) {
        let mut troubles = self.state.social_trouble.lock().unwrap();
        match trouble {
            Some(t) => {
                troubles.insert(login.to_ascii_lowercase(), t);
            }
            None => {
                troubles.remove(&login.to_ascii_lowercase());
            }
        }
    }

    /// Every bearer/token credential any request carried, in arrival order.
    /// A proof must need none (the federation bound: public data only).
    pub fn tokens_seen(&self) -> Vec<String> {
        self.state.seen_tokens.lock().unwrap().clone()
    }

    /// How many times the social-accounts endpoint of `login` was read.
    pub fn social_accounts_reads_of(&self, login: &str) -> usize {
        let wanted = format!("/users/{}/social_accounts", login.to_ascii_lowercase());
        self.state
            .requests
            .lock()
            .unwrap()
            .iter()
            .filter(|r| r.path.to_ascii_lowercase() == wanted)
            .count()
    }

    /// Set what GitHub shows about an existing repo and who committed to it;
    /// its files, stars and id stay as they are.
    pub fn describe_repo(
        &self,
        login: &str,
        name: &str,
        details: RepoDisplay,
        contributors: ContributorList,
    ) {
        let mut accounts = self.state.accounts.lock().unwrap();
        let repo = accounts
            .get_mut(&login.to_ascii_lowercase())
            .and_then(|account| account.repos.iter_mut().find(|r| r.name == name))
            .unwrap_or_else(|| panic!("FakeGithubAccounts: unknown repo {login}/{name}"));
        repo.details = details;
        repo.contributors = contributors;
    }

    /// Add (or replace by name) a repo — the user pushes new work.
    pub fn put_repo(&self, login: &str, repo: GithubRepo) {
        self.state.record_version(login, &repo);
        let mut accounts = self.state.accounts.lock().unwrap();
        let account = accounts
            .get_mut(&login.to_ascii_lowercase())
            .unwrap_or_else(|| panic!("FakeGithubAccounts: unknown login {login}"));
        let mut repo = repo;
        if repo.id == 0 {
            // Replacing a repo by name keeps its id (the same repo, changed).
            repo.id = account
                .repos
                .iter()
                .find(|r| r.name == repo.name)
                .map(|r| r.id)
                .unwrap_or(0);
        }
        account.repos.retain(|r| r.name != repo.name);
        account.repos.push(repo);
        self.state.assign_repo_ids(account);
    }

    /// The owner archives a repo on GitHub (same id; listed with `archived`).
    pub fn archive_repo(&self, login: &str, name: &str) {
        let mut accounts = self.state.accounts.lock().unwrap();
        let repo = accounts
            .get_mut(&login.to_ascii_lowercase())
            .and_then(|a| {
                a.repos
                    .iter_mut()
                    .find(|r| r.name.eq_ignore_ascii_case(name))
            })
            .unwrap_or_else(|| panic!("FakeGithubAccounts: unknown repo {login}/{name}"));
        repo.archived = true;
    }

    /// `from/name` is transferred to `to` (same repo id). The old path answers
    /// a same-host `301` to `/repos/{to}/{name}` (GitHub's transfer redirect).
    pub fn transfer_repo(&self, from: &str, name: &str, to: &str) {
        let mut accounts = self.state.accounts.lock().unwrap();
        let source = accounts
            .get_mut(&from.to_ascii_lowercase())
            .unwrap_or_else(|| panic!("FakeGithubAccounts: unknown login {from}"));
        let at = source
            .repos
            .iter()
            .position(|r| r.name.eq_ignore_ascii_case(name))
            .unwrap_or_else(|| panic!("FakeGithubAccounts: unknown repo {from}/{name}"));
        let repo = source.repos.remove(at);
        let target = accounts
            .get_mut(&to.to_ascii_lowercase())
            .unwrap_or_else(|| panic!("FakeGithubAccounts: unknown login {to}"));
        let new_path = format!("{}/{}", target.login, repo.name);
        target.repos.retain(|r| !r.name.eq_ignore_ascii_case(name));
        target.repos.push(repo);
        self.state
            .repo_redirects
            .lock()
            .unwrap()
            .insert(format!("{from}/{name}").to_ascii_lowercase(), new_path);
    }

    /// The owner renames `login/old` to `login/new` (same repo id; the old
    /// path answers a same-host `301`).
    pub fn rename_repo(&self, login: &str, old: &str, new: &str) {
        let mut accounts = self.state.accounts.lock().unwrap();
        let account = accounts
            .get_mut(&login.to_ascii_lowercase())
            .unwrap_or_else(|| panic!("FakeGithubAccounts: unknown login {login}"));
        let repo = account
            .repos
            .iter_mut()
            .find(|r| r.name.eq_ignore_ascii_case(old))
            .unwrap_or_else(|| panic!("FakeGithubAccounts: unknown repo {login}/{old}"));
        repo.name = new.to_string();
        let new_path = format!("{}/{new}", account.login);
        self.state
            .repo_redirects
            .lock()
            .unwrap()
            .insert(format!("{login}/{old}").to_ascii_lowercase(), new_path);
    }

    /// owner-only-signing: the repo's default branch now holds (or, with
    /// `None`, no longer holds) the authority file. Follows the repo across a
    /// later transfer or rename (keyed by its path at the time of the read).
    pub fn set_authority_file(&self, owner: &str, name: &str, file: Option<AuthorityFile>) {
        let key = format!("{owner}/{name}").to_ascii_lowercase();
        let mut files = self.state.authority_files.lock().unwrap();
        match file {
            Some(file) => {
                files.insert(key, file);
            }
            None => {
                files.remove(&key);
            }
        }
    }

    /// owner-only-signing: `GET /repos/{owner}/{name}` answers a `301` to
    /// another host (ADR-087 §4: the adapter must refuse it).
    pub fn redirect_repo_to_another_host(&self, owner: &str, name: &str) {
        self.state
            .cross_host_repos
            .lock()
            .unwrap()
            .insert(format!("{owner}/{name}").to_ascii_lowercase());
    }

    /// owner-only-signing: GitHub's budget runs out after a scrape's harvest
    /// and before its authority read — every authority-file read answers
    /// `403` rate-limited (resetting in an hour) until called with `false`.
    pub fn exhaust_budget_at_authority_reads(&self, exhausted: bool) {
        self.state
            .authority_reads_rate_limited
            .store(exhausted, Ordering::SeqCst);
    }

    /// owner-only-signing: `login`'s profile (by login or id) is served
    /// normally `served` more times, then every read answers `403`
    /// rate-limited (resetting in an hour). `served = 1` lets `scrape person`
    /// read the profile it imports and refuses the signer's link refresh.
    pub fn rate_limit_profile_after(&self, login: &str, served: usize) {
        self.state
            .profile_trouble_after
            .lock()
            .unwrap()
            .insert(login.to_ascii_lowercase(), (served, true));
    }

    /// owner-only-signing: as [`Self::rate_limit_profile_after`], but GitHub
    /// cannot be reached for that profile (`503`).
    pub fn drop_profile_after(&self, login: &str, served: usize) {
        self.state
            .profile_trouble_after
            .lock()
            .unwrap()
            .insert(login.to_ascii_lowercase(), (served, false));
    }

    /// Number of authority-file reads of `full_name` (`owner/name`, any case).
    pub fn authority_file_reads_of(&self, full_name: &str) -> usize {
        let wanted =
            format!("/repos/{full_name}/contents/{}", AuthorityFile::PATH).to_ascii_lowercase();
        self.requests()
            .iter()
            .filter(|r| r.path.to_ascii_lowercase() == wanted)
            .count()
    }

    /// Profile reads of `login` (by login or by numeric id) answer `503` while
    /// `down` — a bio check GitHub cannot finish (an unfinished check, not a
    /// failed one; review-app-repos-and-accounts AC-004.8).
    pub fn set_profile_unreachable(&self, login: &str, down: bool) {
        let mut outage = self.state.profile_outage.lock().unwrap();
        if down {
            outage.insert(login.to_ascii_lowercase());
        } else {
            outage.remove(&login.to_ascii_lowercase());
        }
    }

    /// Reads past the root of `full_name` (tags, readme, contents, …) answer
    /// `503` while `down`; the root itself still answers (ADR-014).
    pub fn set_harvest_unreachable(&self, full_name: &str, down: bool) {
        let mut outage = self.state.harvest_outage.lock().unwrap();
        if down {
            outage.insert(full_name.to_ascii_lowercase());
        } else {
            outage.remove(&full_name.to_ascii_lowercase());
        }
    }

    /// GitHub answers `login`'s owned-repo listing only after `ms`
    /// milliseconds (0 = no delay): a request that lists it stays in flight
    /// while another request lands (race scenarios, review R1).
    pub fn slow_listing_of(&self, login: &str, ms: u64) {
        let mut slow = self.state.slow_listings.lock().unwrap();
        if ms == 0 {
            slow.remove(&login.to_ascii_lowercase());
        } else {
            slow.insert(login.to_ascii_lowercase(), ms);
        }
    }

    /// The numeric id GitHub reports for `login/name`, if it exists now.
    pub fn repo_id_of(&self, login: &str, name: &str) -> Option<u64> {
        self.state
            .accounts
            .lock()
            .unwrap()
            .get(&login.to_ascii_lowercase())
            .and_then(|a| a.repos.iter().find(|r| r.name.eq_ignore_ascii_case(name)))
            .map(|r| r.id)
    }

    /// Give the login a different numeric id IN PLACE (the review app reads
    /// this as `IdentityChanged`). For an identity-link check, model a rename
    /// with [`Self::rename`] and a re-registration with [`Self::register`].
    pub fn set_user_id(&self, login: &str, id: u64) {
        let mut accounts = self.state.accounts.lock().unwrap();
        if let Some(a) = accounts.get_mut(&login.to_ascii_lowercase()) {
            a.id = id;
        }
    }

    /// GitHub rate-limits every request for `seconds` from now.
    pub fn rate_limit_for(&self, seconds: u64) {
        *self.state.rate_limited_until.lock().unwrap() = Some(now_secs() + seconds);
    }

    /// The rate-limit window has passed.
    pub fn clear_rate_limit(&self) {
        *self.state.rate_limited_until.lock().unwrap() = None;
    }

    /// Every response reports the budget resetting `secs` from now
    /// (`x-ratelimit-reset`; 3600 unless set).
    pub fn set_reset_in(&self, secs: u64) {
        self.state.reset_in.store(secs, Ordering::SeqCst);
    }

    /// The `x-ratelimit-remaining` value every response reports.
    pub fn set_remaining(&self, remaining: u64) {
        *self.state.low_after_repos.lock().unwrap() = None;
        self.state.remaining.store(remaining, Ordering::SeqCst);
    }

    /// GitHub's budget runs low part way through a scan: from the first read
    /// of the `n`-th distinct repo (a request past a repo's root), every
    /// response reports `low` remaining. With `low` below the app's floor the
    /// scan pauses after reading `n` repos — not before its first read.
    /// [`Self::set_remaining`] cancels it.
    pub fn budget_runs_low_after_repos(&self, n: usize, low: u64) {
        *self.state.low_after_repos.lock().unwrap() =
            Some((n, low, std::collections::BTreeSet::new()));
    }

    /// Every request is refused with `401 Bad credentials` (expired/revoked PAT).
    pub fn reject_token(&self, rejected: bool) {
        self.state.token_rejected.store(rejected, Ordering::SeqCst);
    }

    /// Serve `github-authentication-token-expiration: <value>` on responses.
    pub fn set_token_expiration(&self, value: Option<&str>) {
        *self.state.token_expiration.lock().unwrap() = value.map(str::to_string);
    }

    /// Drop every connection (GitHub unreachable).
    pub fn set_offline(&self, offline: bool) {
        self.state.offline.store(offline, Ordering::SeqCst);
    }

    /// The account `old` renames itself to `new` (same numeric id, same bio).
    /// `GET /user/{id}` serves the new login; the old login 404s or redirects.
    pub fn rename(&self, old: &str, new: &str, old_login: OldLogin) {
        let mut accounts = self.state.accounts.lock().unwrap();
        let mut account = accounts
            .remove(&old.to_ascii_lowercase())
            .unwrap_or_else(|| panic!("FakeGithubAccounts: unknown login {old}"));
        account.login = new.to_string();
        accounts.insert(new.to_ascii_lowercase(), account);
        let location = match old_login {
            OldLogin::NotFound => None,
            OldLogin::Redirects => Some(format!("/users/{new}")),
            OldLogin::RedirectsToAnotherHost => {
                Some(format!("http://elsewhere.invalid/users/{new}"))
            }
        };
        if let Some(location) = location {
            self.state
                .redirects
                .lock()
                .unwrap()
                .insert(old.to_ascii_lowercase(), location);
        }
    }

    /// The account is deleted: its login and its id both 404 from now on.
    pub fn delete_account(&self, login: &str) {
        self.state
            .accounts
            .lock()
            .unwrap()
            .remove(&login.to_ascii_lowercase());
    }

    /// A new account appears — e.g. someone re-registers a freed login under
    /// a DIFFERENT numeric id. Takes precedence over any rename redirect.
    pub fn register(&self, account: GithubAccount) {
        let mut account = account;
        self.state.assign_repo_ids(&mut account);
        let login = account.login.to_ascii_lowercase();
        self.state.redirects.lock().unwrap().remove(&login);
        self.state.accounts.lock().unwrap().insert(login, account);
    }

    /// GitHub's ~60 s profile cache (ADR-076 §6): every profile read of
    /// `login` (by login or by id) serves `stale_bio` instead of the current
    /// bio until [`Self::end_stale_profile`].
    pub fn serve_stale_profile(&self, login: &str, stale_bio: Option<&str>) {
        self.state
            .stale_bio
            .lock()
            .unwrap()
            .insert(login.to_ascii_lowercase(), stale_bio.map(str::to_string));
    }

    /// The cache window has passed: the current bio is served again.
    pub fn end_stale_profile(&self, login: &str) {
        self.state
            .stale_bio
            .lock()
            .unwrap()
            .remove(&login.to_ascii_lowercase());
    }

    /// Every profile read of `login` (by login or by id) answers `200` with
    /// `flaw` applied to the body, until the account is renamed or deleted.
    pub fn serve_flawed_profile(&self, login: &str, flaw: ProfileFlaw) {
        self.state
            .flawed
            .lock()
            .unwrap()
            .insert(login.to_ascii_lowercase(), flaw);
    }

    // ---------------------------------------------------------- observations

    /// Every request, in order.
    pub fn requests(&self) -> Vec<GithubRequest> {
        self.state.requests.lock().unwrap().clone()
    }

    /// Every requested path, in order (`/users/{login}`, `/user/{id}`, …).
    /// ADR-015 D3: how the GraphQL read breaks from now on (`None` = it is
    /// answered normally).
    pub fn set_graphql_trouble(&self, trouble: Option<GraphqlTrouble>) {
        *self.state.graphql_trouble.lock().unwrap() = trouble;
    }

    /// What GraphQL answers report left of its OWN hourly budget. The REST
    /// answers keep reporting theirs (ADR-015 D3).
    pub fn set_graphql_remaining(&self, remaining: u64) {
        *self.state.graphql_remaining.lock().unwrap() = Some(remaining);
    }

    /// GraphQL answers `isPrivate: true` for this repo, while the REST reads
    /// still serve it as public (it was made private between the two reads).
    pub fn make_private_in_graphql(&self, owner: &str, name: &str) {
        self.state
            .graphql_private
            .lock()
            .unwrap()
            .insert(format!("{owner}/{name}").to_ascii_lowercase());
    }

    /// ADR-016 D1: what the gate's `visibility` field reads for this repo.
    /// `INTERNAL` is the one an enterprise serves; anything that is not
    /// exactly `PUBLIC` leaves the repo hidden.
    pub fn set_graphql_visibility(&self, owner: &str, name: &str, visibility: &str) {
        self.state.graphql_visibility.lock().unwrap().insert(
            format!("{owner}/{name}").to_ascii_lowercase(),
            visibility.to_string(),
        );
    }

    /// ADR-016 D1: GitHub answers for this repo WITHOUT `visibility` and
    /// `isPrivate` — a shape the gate must read as "not known to be public".
    pub fn omit_graphql_visibility_fields(&self, owner: &str, name: &str) {
        self.state
            .graphql_without_fields
            .lock()
            .unwrap()
            .insert(format!("{owner}/{name}").to_ascii_lowercase());
    }

    /// ADR-016 D8: GitHub refuses this ONE name with a `FORBIDDEN` error,
    /// answering every other name of the same request normally.
    pub fn forbid_in_graphql(&self, owner: &str, name: &str) {
        self.state
            .graphql_forbidden
            .lock()
            .unwrap()
            .insert(format!("{owner}/{name}").to_ascii_lowercase());
    }

    /// GitHub answers for every name again.
    pub fn clear_forbidden_in_graphql(&self) {
        self.state.graphql_forbidden.lock().unwrap().clear();
    }

    /// ADR-016 D8: GraphQL holds every answer for `ms` before giving it:
    /// GitHub hangs. `0` answers at once again.
    pub fn hold_graphql_for(&self, ms: u64) {
        self.state.graphql_held_ms.store(ms, Ordering::SeqCst);
    }

    /// ADR-016 D8: how the control repo `rust-lang/rust` is answered. It is
    /// public unless a scenario says otherwise.
    pub fn set_control_repo(&self, answer: ControlRepo) {
        *self.state.control_repo.lock().unwrap() = answer;
    }

    /// The repo is gone from GitHub: nothing public is there any more, and
    /// the gate is answered `NOT_FOUND` for its name (ADR-016 D8). The owner
    /// keeps every other repo.
    pub fn remove_repo(&self, login: &str, name: &str) {
        let mut accounts = self.state.accounts.lock().unwrap();
        let account = accounts
            .get_mut(&login.to_ascii_lowercase())
            .unwrap_or_else(|| panic!("FakeGithubAccounts: unknown login {login}"));
        let before = account.repos.len();
        account.repos.retain(|r| !r.name.eq_ignore_ascii_case(name));
        assert!(
            account.repos.len() < before,
            "FakeGithubAccounts: unknown repo {login}/{name}"
        );
    }

    /// ADR-015 D3: the commit that lands the instant GitHub has answered the
    /// file list — the repo as it is afterwards. The version the tree named
    /// stays readable by its sha, as git keeps a commit.
    pub fn commit_after_tree_read(&self, login: &str, repo: GithubRepo) {
        let key = format!("{login}/{}", repo.name).to_ascii_lowercase();
        self.state
            .commit_after_tree
            .lock()
            .unwrap()
            .insert(key, repo);
    }

    /// The sha the tree answer names for a repo right now.
    pub fn tree_sha_of(&self, login: &str, name: &str) -> Option<String> {
        self.state
            .tree_sha
            .lock()
            .unwrap()
            .get(&format!("{login}/{name}").to_ascii_lowercase())
            .cloned()
    }

    /// The `query` text of every GraphQL request the app made, in order.
    pub fn graphql_queries(&self) -> Vec<String> {
        self.state.graphql_queries.lock().unwrap().clone()
    }

    /// Every file path GitHub was asked to serve, resolved out of the queries
    /// the way GitHub resolves them — so a scenario can see which files a scan
    /// really asked for, whether they travelled as variables or as escaped
    /// strings.
    pub fn graphql_paths(&self) -> Vec<String> {
        self.state.graphql_paths.lock().unwrap().clone()
    }

    pub fn request_paths(&self) -> Vec<String> {
        self.requests().into_iter().map(|r| r.path).collect()
    }

    /// `true` iff the app sent exactly this token value.
    pub fn saw_token(&self, token: &str) -> bool {
        self.state
            .seen_tokens
            .lock()
            .unwrap()
            .iter()
            .any(|t| t == token)
    }

    /// Every repo (`owner/name` as requested) the app HARVESTED — read past
    /// its root (`/repos/{o}/{r}/…`: contents, tags, readme, …). A repo-facts
    /// read (`GET /repos/{o}/{r}`, the publish-time ownership read) is not a
    /// harvest. review-app-repos-and-accounts: "the repos a scan read".
    pub fn harvested_repos(&self) -> std::collections::BTreeSet<String> {
        self.requests()
            .iter()
            .filter_map(|r| {
                let segments: Vec<&str> = r.path.trim_start_matches('/').split('/').collect();
                match segments.as_slice() {
                    ["repos", owner, name, _rest, ..] => Some(format!("{owner}/{name}")),
                    _ => None,
                }
            })
            .collect()
    }

    /// Number of repo-facts reads (`GET /repos/{owner}/{name}` exactly) of
    /// `full_name` — the publish-time ownership read (ADR-089 §1).
    pub fn repo_facts_reads_of(&self, full_name: &str) -> usize {
        let wanted = format!("/repos/{full_name}").to_ascii_lowercase();
        self.requests()
            .iter()
            .filter(|r| r.path.to_ascii_lowercase() == wanted)
            .count()
    }

    /// Number of profile reads of `login` (by login) or of its numeric `id`.
    pub fn profile_reads_of(&self, login: &str, id: u64) -> usize {
        let by_id = format!("/user/{id}");
        self.requests()
            .iter()
            .filter(|r| r.is_profile_read_of(login) || r.path == by_id)
            .count()
    }

    /// U-RRA-D7: within a scan that started after request `after_seq`, every
    /// listing of `login`'s owned repos (`/users/{login}/repos`) made before
    /// that scan's first profile read of `login` (by login or numeric id).
    /// Listings outside a scan (the choose-repos page, Save) are allowed: the
    /// caller passes the request mark taken when the scan was started, and
    /// listings after the account's bio check are the scan's own.
    pub fn listings_before_bio_check_since(&self, login: &str, after_seq: u64) -> Vec<u64> {
        let lower = login.to_ascii_lowercase();
        let id_path = self
            .state
            .accounts
            .lock()
            .unwrap()
            .get(&lower)
            .map(|a| format!("/user/{}", a.id));
        let listing = format!("/users/{lower}/repos");
        let mut offending = Vec::new();
        for r in self.requests().into_iter().filter(|r| r.seq > after_seq) {
            if r.is_profile_read_of(&lower) || id_path.as_deref() == Some(r.path.as_str()) {
                break;
            }
            if r.path.to_ascii_lowercase() == listing {
                offending.push(r.seq);
            }
        }
        offending
    }

    /// Number of scrape reads (repo list or per-repo reads) of `login`.
    pub fn scrape_reads_of(&self, login: &str) -> usize {
        self.requests()
            .iter()
            .filter(|r| r.is_scrape_of(login))
            .count()
    }

    /// I-BRA-4 oracle: a scan never READS an account's repos before checking
    /// that account's bio. Returns the sequence numbers of offending repo
    /// reads (empty = invariant holds).
    ///
    /// It judges reads, not listings: listing an account's repos
    /// (`/users/{login}/repos`) reads no repo content and is what the
    /// choose-repos page and Save do without a bio read (review-app-repos-and-
    /// accounts design §6.4). A repo READ is a request past a repo's root
    /// (`/repos/{login}/{name}/…`: contents, tags, readme, …); a bare
    /// `GET /repos/{login}/{name}` is the publish-time ownership read and is
    /// neutral. Rule: a profile read of the account (by login or by numeric
    /// id) arms reading; the first repo read after it starts a burst; a
    /// listing or a profile read ends the burst. A repo read that is neither
    /// in a burst nor armed — e.g. a second scan that lists and reads without
    /// a new bio check — offends. A resume (bio check, then reads, no
    /// listing) is allowed.
    pub fn scrapes_without_preceding_bio_check(&self, login: &str) -> Vec<u64> {
        let login = login.to_ascii_lowercase();
        let id_path = self
            .state
            .accounts
            .lock()
            .unwrap()
            .get(&login)
            .map(|a| format!("/user/{}", a.id));
        let mut offending = Vec::new();
        let mut armed = false;
        let mut in_burst = false;
        for r in self.requests() {
            let path = r.path.to_ascii_lowercase();
            let segments: Vec<&str> = path.trim_start_matches('/').split('/').collect();
            let profile =
                r.is_profile_read_of(&login) || id_path.as_deref() == Some(r.path.as_str());
            if profile {
                armed = true;
                in_burst = false;
            } else if segments.len() == 3
                && segments[0] == "users"
                && segments[1] == login
                && segments[2] == "repos"
            {
                in_burst = false;
            } else if segments.len() >= 4 && segments[0] == "repos" && segments[1] == login {
                if in_burst {
                    continue;
                }
                if armed {
                    armed = false;
                    in_burst = true;
                } else {
                    offending.push(r.seq);
                }
            }
        }
        offending
    }
}

impl Drop for FakeGithubAccounts {
    fn drop(&mut self) {
        self._task.take();
        if let Some(rt) = self.runtime.take() {
            rt.shutdown_background();
        }
    }
}

// =============================================================================
// Routing (shapes mirror `fake_github.rs`)
// =============================================================================

/// Where GitHub answers GraphQL, beside the REST base (ADR-015 D3).
pub const GRAPHQL_PATH: &str = "/graphql";

/// The ONE GraphQL read of a scan (ADR-015 D3): the repo's `isPrivate` and the
/// contents of the paths the query names, each under the alias the caller
/// chose. Faithful to GitHub, in BOTH documented forms: a file is read as
/// `object(expression: "<ref>:<path>")` on the repository or as
/// `file(path: "<path>")` on a Commit, and is answered as a `Blob` with
/// `text`, `isTruncated`, `isBinary` and `byteSize`. A path the repo does not
/// hold is `null`. Paths may travel as escaped string literals or as
/// variables, and the standard string escapes are decoded; an UNTERMINATED
/// string is a parse error, which is exactly what a path joined raw produces.
/// Without an `Authorization` header the answer is `401`: GraphQL needs a
/// token (ADR-015 D3).
/// Answer one public-repo gate query (ADR-016 D1): for every `o{i}`/`n{i}`
/// pair in the variables, the repo GitHub serves under exactly that name, or
/// `null` with a `NOT_FOUND` error for it. Faithful to GitHub: a repo nobody
/// registered, like a private repo seen by a token that cannot read it, is
/// answered so — the gate is never told
/// which of the two it is.
/// A repo id that follows only from the name, so two passes about the same
/// name read the same repo (ADR-016 D9: a changed id is a takeover).
fn stable_repo_id(owner: &str, name: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    format!("{owner}/{name}")
        .to_ascii_lowercase()
        .hash(&mut hasher);
    // Positive and well below GitHub's own ids: never zero, which is no id.
    (hasher.finish() % 1_000_000_000) + 1
}

fn public_repos_answer(state: &GhState, variables: &serde_json::Value) -> serde_json::Value {
    let accounts = state.accounts.lock().unwrap();
    let pinned = state.graphql_visibility.lock().unwrap();
    let without_fields = state.graphql_without_fields.lock().unwrap();
    let private_now = state.graphql_private.lock().unwrap();
    let control = *state.control_repo.lock().unwrap();
    let forbidden = state.graphql_forbidden.lock().unwrap();
    let mut data = serde_json::Map::new();
    let mut errors = Vec::new();
    let mut index = 0usize;
    while let (Some(owner), Some(name)) = (
        variables.get(format!("o{index}")).and_then(|v| v.as_str()),
        variables.get(format!("n{index}")).and_then(|v| v.as_str()),
    ) {
        let alias = format!("r{index}");
        index += 1;
        // ADR-016 D8: the control repo is GitHub's own always-public repo, so
        // the fake answers it itself, however the fixtures are built.
        if owner.eq_ignore_ascii_case(CONTROL_REPO.0) && name.eq_ignore_ascii_case(CONTROL_REPO.1) {
            match control {
                ControlRepo::Public => {
                    data.insert(
                        alias,
                        serde_json::json!({
                            "databaseId": 724_712,
                            "nameWithOwner": format!("{}/{}", CONTROL_REPO.0, CONTROL_REPO.1),
                            "visibility": "PUBLIC",
                            "isPrivate": false,
                        }),
                    );
                }
                ControlRepo::Missing => {
                    errors.push(serde_json::json!({
                        "type": "NOT_FOUND",
                        "path": [alias],
                        "message": "Could not resolve to a Repository with that name.",
                    }));
                    data.insert(alias, serde_json::Value::Null);
                }
                ControlRepo::NotPublic => {
                    data.insert(
                        alias,
                        serde_json::json!({
                            "databaseId": 724_712,
                            "nameWithOwner": format!("{}/{}", CONTROL_REPO.0, CONTROL_REPO.1),
                            "visibility": "PRIVATE",
                            "isPrivate": true,
                        }),
                    );
                }
            }
            continue;
        }
        if forbidden.contains(&format!("{owner}/{name}").to_ascii_lowercase()) {
            errors.push(serde_json::json!({
                "type": "FORBIDDEN",
                "path": [alias],
                "message": "Resource not accessible by personal access token",
            }));
            data.insert(alias, serde_json::Value::Null);
            continue;
        }
        // GitHub's `repository(owner:, name:)` follows renames and transfers
        // (`followRenames` is true by default): the old name answers with the
        // repo's CURRENT `nameWithOwner` and the same `databaseId`. A repo
        // that really holds the asked name wins over a redirect to it.
        let look_up = |owner: &str, name: &str| {
            accounts
                .get(&owner.to_ascii_lowercase())
                .and_then(|account| {
                    account
                        .repos
                        .iter()
                        .find(|repo| repo.name.eq_ignore_ascii_case(name))
                        .map(|repo| (account, repo))
                })
        };
        let mut found = look_up(owner, name);
        if found.is_none() {
            let redirects = state.repo_redirects.lock().unwrap();
            let mut path = format!("{owner}/{name}").to_ascii_lowercase();
            for _ in 0..5 {
                let Some(next) = redirects.get(&path).cloned() else {
                    break;
                };
                let (next_owner, next_name) = next.split_once('/').unwrap_or((&next, ""));
                found = look_up(next_owner, next_name);
                if found.is_some() {
                    break;
                }
                path = next.to_ascii_lowercase();
            }
        }
        let Some((account, repo)) = found else {
            if state.graphql_every_name_public.load(Ordering::SeqCst) {
                // A GitHub where every repo a scenario mentions is public,
                // with an id that stays the same across passes — the id of
                // the name, so no pass reads a takeover that never happened.
                data.insert(
                    alias,
                    serde_json::json!({
                        "databaseId": stable_repo_id(owner, name),
                        "nameWithOwner": format!("{owner}/{name}"),
                        "visibility": "PUBLIC",
                        "isPrivate": false,
                    }),
                );
                continue;
            }
            errors.push(serde_json::json!({
                "type": "NOT_FOUND",
                "path": [alias],
                "message": "Could not resolve to a Repository with that name.",
            }));
            data.insert(alias, serde_json::Value::Null);
            continue;
        };
        let full_name = format!("{}/{}", account.login, repo.name);
        let key = full_name.to_ascii_lowercase();
        let private = repo.details.private || private_now.contains(&key);
        let mut answer = serde_json::Map::new();
        answer.insert("databaseId".to_string(), serde_json::json!(repo.id));
        answer.insert("nameWithOwner".to_string(), serde_json::json!(full_name));
        if !without_fields.contains(&key) {
            let visibility = pinned
                .get(&key)
                .cloned()
                .unwrap_or_else(|| if private { "PRIVATE" } else { "PUBLIC" }.to_string());
            answer.insert("visibility".to_string(), serde_json::json!(visibility));
            answer.insert("isPrivate".to_string(), serde_json::json!(private));
        }
        data.insert(alias, serde_json::Value::Object(answer));
    }
    if errors.is_empty() {
        serde_json::json!({ "data": data })
    } else {
        serde_json::json!({ "data": data, "errors": errors })
    }
}

async fn graphql(state: &GhState, req: HttpRequest) -> HttpResponse {
    // A GitHub that hangs: the request arrives, and the answer is held back.
    let held = state.graphql_held_ms.load(Ordering::SeqCst);
    if held > 0 {
        tokio::time::sleep(std::time::Duration::from_millis(held)).await;
    }
    let seq = state.seq.fetch_add(1, Ordering::SeqCst) + 1;
    state.requests.lock().unwrap().push(GithubRequest {
        seq,
        path: GRAPHQL_PATH.to_string(),
    });
    let authorization = header(&req, "authorization");
    if let Some(auth) = authorization.as_deref() {
        for prefix in ["token ", "Bearer ", "bearer "] {
            if let Some(t) = auth.strip_prefix(prefix) {
                state.seen_tokens.lock().unwrap().push(t.to_string());
            }
        }
    }
    let remaining = state
        .graphql_remaining
        .lock()
        .unwrap()
        .unwrap_or_else(|| state.remaining.load(Ordering::SeqCst));
    let headers: Vec<(&str, String)> = vec![
        ("x-ratelimit-limit", "5000".to_string()),
        ("x-ratelimit-remaining", remaining.to_string()),
        (
            "x-ratelimit-reset",
            (now_secs() + state.reset_in.load(Ordering::SeqCst)).to_string(),
        ),
    ];
    // ADR-015 D3: GraphQL needs a token. GitHub answers 401 without one, and
    // never serves contents anonymously.
    if state.token_rejected.load(Ordering::SeqCst) || authorization.is_none() {
        return json_with_headers(
            401,
            &serde_json::json!({"message": "Bad credentials"}),
            &headers,
        );
    }
    let body = crate::review_http::body_string(req).await;
    let request: serde_json::Value = serde_json::from_str(&body).unwrap_or(serde_json::Value::Null);
    let query = request
        .get("query")
        .and_then(|q| q.as_str())
        .unwrap_or_default()
        .to_string();
    state.graphql_queries.lock().unwrap().push(query.clone());
    let variables = request
        .get("variables")
        .cloned()
        .unwrap_or(serde_json::json!({}));

    match *state.graphql_trouble.lock().unwrap() {
        Some(GraphqlTrouble::Unavailable) => {
            return json_with_headers(
                503,
                &serde_json::json!({"message": "Service Unavailable"}),
                &headers,
            )
        }
        Some(GraphqlTrouble::RateLimited) => {
            return json_with_headers(
                403,
                &serde_json::json!({"message": "API rate limit exceeded"}),
                &[
                    ("x-ratelimit-limit", "5000".to_string()),
                    ("x-ratelimit-remaining", "0".to_string()),
                    ("x-ratelimit-reset", (now_secs() + 3_600).to_string()),
                ],
            )
        }
        Some(GraphqlTrouble::NullRepository) => {
            return json_with_headers(
                200,
                &serde_json::json!({"data": {"repository": serde_json::Value::Null}}),
                &headers,
            )
        }
        Some(GraphqlTrouble::Malformed) => {
            return hyper::Response::builder()
                .status(200)
                .header("content-type", "text/html")
                .body(http_body_util::Full::new(bytes::Bytes::from(
                    "<html><body>Something went wrong</body></html>".to_string(),
                )))
                .expect("build malformed answer")
        }
        _ => {}
    }

    // ADR-016 D1: the public-repo gate asks ONE question about up to 100
    // names at once, each name travelling as a variable. It is a wholly
    // different question from the contents read, so it is answered apart.
    if query.starts_with("query PublicRepos") {
        return json_with_headers(200, &public_repos_answer(state, &variables), &headers);
    }

    let asked = match parse_graphql(&query, &variables) {
        Ok(asked) => asked,
        Err(message) => {
            return json_with_headers(
                400,
                &serde_json::json!({"errors": [{"message": message}]}),
                &headers,
            )
        }
    };
    {
        let mut seen = state.graphql_paths.lock().unwrap();
        for (_, path) in &asked.files {
            seen.push(path.clone());
        }
    }
    let accounts = state.accounts.lock().unwrap();
    let found = accounts
        .get(&asked.owner.to_ascii_lowercase())
        .and_then(|a| {
            a.repos
                .iter()
                .find(|r| r.name.eq_ignore_ascii_case(&asked.name))
                .map(|r| (a, r))
        });
    let Some((account, repo)) = found else {
        return json_with_headers(
            200,
            &serde_json::json!({"data": {"repository": serde_json::Value::Null}}),
            &headers,
        );
    };
    let full_name = format!("{}/{}", account.login, repo.name).to_ascii_lowercase();
    let private =
        repo.details.private || state.graphql_private.lock().unwrap().contains(&full_name);
    // ADR-015 D3: the contents belong to the version the query names. A ref
    // GitHub knows nothing about holds no file at all.
    let version = state.version_at(&full_name, &asked.git_ref, repo);
    let listed = |path: &str| {
        version.as_ref().is_some_and(|v| {
            v.facts
                .files
                .as_ref()
                .is_some_and(|list| list.paths.iter().any(|held| held == path))
        })
    };
    let partial = matches!(
        *state.graphql_trouble.lock().unwrap(),
        Some(GraphqlTrouble::PartialErrors)
    );

    let mut repository = serde_json::Map::new();
    repository.insert("isPrivate".to_string(), serde_json::json!(private));
    repository.insert(
        "nameWithOwner".to_string(),
        serde_json::json!(format!("{}/{}", account.login, repo.name)),
    );
    let mut errors: Vec<serde_json::Value> = Vec::new();
    for (alias, path) in &asked.files {
        if partial {
            repository.insert(alias.clone(), serde_json::Value::Null);
            errors.push(serde_json::json!({
                "message": "Something went wrong while executing your query.",
                "path": ["repository", alias],
            }));
            continue;
        }
        let blob = match version
            .as_ref()
            .and_then(|v| v.facts.file_contents.get(path))
        {
            Some(blob) => Some(blob.clone()),
            // Every path GitHub listed exists, so it answers for it: a file
            // nobody gave contents to is simply empty.
            None if listed(path) => Some(FileBlob::default()),
            None => None,
        };
        let value = match blob {
            None => serde_json::Value::Null,
            // GitHub counts a binary file's bytes and serves no text.
            Some(blob) if blob.binary => serde_json::json!({
                "isBinary": true, "isTruncated": false,
                "byteSize": 2_048, "text": serde_json::Value::Null,
            }),
            Some(blob) if blob.cut_short => serde_json::json!({
                "isBinary": false, "isTruncated": true,
                "byteSize": blob.text.len(), "text": serde_json::Value::Null,
            }),
            Some(blob) => serde_json::json!({
                "isBinary": false, "isTruncated": false,
                "byteSize": blob.text.len(), "text": blob.text,
            }),
        };
        repository.insert(alias.clone(), value);
    }
    let mut answer = serde_json::Map::new();
    answer.insert(
        "data".to_string(),
        serde_json::json!({ "repository": serde_json::Value::Object(repository) }),
    );
    if !errors.is_empty() {
        answer.insert("errors".to_string(), serde_json::Value::Array(errors));
    }
    json_with_headers(200, &serde_json::Value::Object(answer), &headers)
}

/// What one GraphQL query asks for: the repo, and each file path under the
/// alias the caller gave it.
struct GraphqlAsk {
    owner: String,
    name: String,
    /// The version the query reads from: the sha the tree named, `HEAD`, or
    /// anything else GitHub may not know (ADR-015 D3).
    git_ref: String,
    files: Vec<(String, String)>,
}

/// One token of the subset of GraphQL this double reads.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Token {
    Name(String),
    Text(String),
    Var(String),
    Punct(char),
}

/// Split `query` into tokens. An UNTERMINATED string is a parse error, which
/// is how a path joined into the query raw (instead of escaped or passed as a
/// variable) shows up: its quote ends the literal early (ADR-015 D3).
fn tokenize(query: &str) -> Result<Vec<Token>, String> {
    let chars: Vec<char> = query.chars().collect();
    let mut tokens = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() || c == ',' {
            i += 1;
        } else if c == '"' {
            let mut text = String::new();
            i += 1;
            loop {
                let Some(&c) = chars.get(i) else {
                    return Err("Parse error: unterminated string in query".to_string());
                };
                match c {
                    '"' => {
                        i += 1;
                        break;
                    }
                    '\\' => {
                        let Some(&escaped) = chars.get(i + 1) else {
                            return Err("Parse error: unterminated escape".to_string());
                        };
                        // The escapes GraphQL defines for a string.
                        match escaped {
                            'n' => text.push('\n'),
                            't' => text.push('\t'),
                            'r' => text.push('\r'),
                            'b' => text.push('\u{8}'),
                            'f' => text.push('\u{c}'),
                            '"' | '\\' | '/' => text.push(escaped),
                            'u' => {
                                let hex: String =
                                    chars.get(i + 2..i + 6).unwrap_or_default().iter().collect();
                                let point = u32::from_str_radix(&hex, 16)
                                    .map_err(|_| "Parse error: bad unicode escape".to_string())?;
                                text.push(char::from_u32(point).unwrap_or('\u{fffd}'));
                                i += 4;
                            }
                            _ => return Err("Parse error: unknown escape".to_string()),
                        }
                        i += 2;
                    }
                    '\n' => return Err("Parse error: newline inside string".to_string()),
                    _ => {
                        text.push(c);
                        i += 1;
                    }
                }
            }
            tokens.push(Token::Text(text));
        } else if c == '$' {
            let mut name = String::new();
            i += 1;
            while let Some(&c) = chars.get(i) {
                if c.is_alphanumeric() || c == '_' {
                    name.push(c);
                    i += 1;
                } else {
                    break;
                }
            }
            tokens.push(Token::Var(name));
        } else if c.is_alphanumeric() || c == '_' {
            let mut name = String::new();
            while let Some(&c) = chars.get(i) {
                if c.is_alphanumeric() || c == '_' || c == '!' {
                    name.push(c);
                    i += 1;
                } else {
                    break;
                }
            }
            tokens.push(Token::Name(name));
        } else {
            tokens.push(Token::Punct(c));
            i += 1;
        }
    }
    Ok(tokens)
}

/// Read the repo and the file paths out of a query, resolving variables.
fn parse_graphql(query: &str, variables: &serde_json::Value) -> Result<GraphqlAsk, String> {
    let tokens = tokenize(query)?;
    let value_at = |index: usize| -> Option<String> {
        match tokens.get(index)? {
            Token::Text(text) => Some(text.clone()),
            Token::Var(name) => variables
                .get(name)
                .and_then(|v| v.as_str())
                .map(str::to_string),
            _ => None,
        }
    };
    // `repository(owner: …, name: …)`
    let mut owner = None;
    let mut name = None;
    let mut git_ref: Option<String> = None;
    let mut files: Vec<(String, String)> = Vec::new();
    for (i, token) in tokens.iter().enumerate() {
        let Token::Name(word) = token else { continue };
        let argument = |key: &str| -> Option<String> {
            let mut j = i + 2;
            while let Some(token) = tokens.get(j) {
                match token {
                    Token::Punct(')') => return None,
                    Token::Name(k) if k == key && tokens.get(j + 1) == Some(&Token::Punct(':')) => {
                        return value_at(j + 2)
                    }
                    _ => j += 1,
                }
            }
            None
        };
        if word == "repository" && tokens.get(i + 1) == Some(&Token::Punct('(')) {
            owner = owner.or_else(|| argument("owner"));
            name = name.or_else(|| argument("name"));
        }
        // GitHub documents two ways to read a file: `object(expression:)` on
        // the repository, and `file(path:)` on a Commit. Both are answered.
        if word == "file" && tokens.get(i + 1) == Some(&Token::Punct('(')) {
            let alias = match (tokens.get(i.wrapping_sub(2)), tokens.get(i.wrapping_sub(1))) {
                (Some(Token::Name(alias)), Some(Token::Punct(':'))) if i >= 2 => alias.clone(),
                _ => "file".to_string(),
            };
            if let Some(path) = argument("path") {
                files.push((alias, path));
            }
        }
        if word == "object" && tokens.get(i + 1) == Some(&Token::Punct('(')) {
            let alias = match (tokens.get(i.wrapping_sub(2)), tokens.get(i.wrapping_sub(1))) {
                (Some(Token::Name(alias)), Some(Token::Punct(':'))) if i >= 2 => alias.clone(),
                _ => "object".to_string(),
            };
            let expression = argument("expression")
                .or_else(|| argument("oid"))
                .ok_or_else(|| "Parse error: object without an expression".to_string())?;
            match expression.split_once(':') {
                // `<ref>:<path>` is a blob; the ref is the version read.
                Some((git, path)) => {
                    git_ref.get_or_insert_with(|| git.to_string());
                    files.push((alias, path.to_string()));
                }
                // `<ref>` alone is the commit the `file(path:)` form reads.
                None => {
                    git_ref.get_or_insert(expression);
                }
            }
        }
    }
    match (owner, name) {
        (Some(owner), Some(name)) => Ok(GraphqlAsk {
            owner,
            name,
            git_ref: git_ref.unwrap_or_else(|| "HEAD".to_string()),
            files,
        }),
        _ => Err("Parse error: the query names no repository".to_string()),
    }
}

fn route(state: &GhState, req: HttpRequest) -> HttpResponse {
    let path = req.uri().path().to_string();
    let seq = state.seq.fetch_add(1, Ordering::SeqCst) + 1;
    state.requests.lock().unwrap().push(GithubRequest {
        seq,
        path: path.clone(),
    });
    let mut bearer = None;
    if let Some(auth) = header(&req, "authorization") {
        for prefix in ["token ", "Bearer ", "bearer "] {
            if let Some(t) = auth.strip_prefix(prefix) {
                state.seen_tokens.lock().unwrap().push(t.to_string());
                bearer = Some(t.to_string());
            }
        }
    }
    let minted = state.minted_user_tokens.lock().unwrap().clone();
    let minted_for = bearer
        .as_deref()
        .and_then(|t| minted.as_ref().and_then(|m| m.login_for(t)));
    if minted_for.is_some() {
        state
            .user_token_requests
            .lock()
            .unwrap()
            .push((seq, path.clone()));
    }

    {
        let segments: Vec<&str> = path.trim_start_matches('/').split('/').collect();
        let mut trigger = state.low_after_repos.lock().unwrap();
        let fired = match (trigger.as_mut(), segments.as_slice()) {
            (Some((n, low, seen)), ["repos", owner, name, _rest, ..]) => {
                seen.insert(format!("{owner}/{name}").to_ascii_lowercase());
                (seen.len() >= *n).then_some(*low)
            }
            _ => None,
        };
        if let Some(low) = fired {
            state.remaining.store(low, Ordering::SeqCst);
            *trigger = None;
        }
    }
    let remaining = state.remaining.load(Ordering::SeqCst);
    let mut headers: Vec<(&str, String)> = vec![
        ("x-ratelimit-limit", "5000".to_string()),
        ("x-ratelimit-remaining", remaining.to_string()),
        (
            "x-ratelimit-reset",
            (now_secs() + state.reset_in.load(Ordering::SeqCst)).to_string(),
        ),
    ];
    if let Some(exp) = state.token_expiration.lock().unwrap().clone() {
        headers.push(("github-authentication-token-expiration", exp));
    }

    if state.token_rejected.load(Ordering::SeqCst) {
        return json_with_headers(
            401,
            &serde_json::json!({"message": "Bad credentials", "documentation_url": "https://docs.github.com/rest"}),
            &headers,
        );
    }
    if req.method() != hyper::Method::GET {
        return json(
            405,
            serde_json::json!({"message": "FakeGithubAccounts is read-only"}),
        );
    }
    if let Some(until) = *state.rate_limited_until.lock().unwrap() {
        if now_secs() < until {
            return json_with_headers(
                403,
                &serde_json::json!({
                    "message": "API rate limit exceeded",
                    "documentation_url": "https://docs.github.com/rest/overview/rate-limits"
                }),
                &[
                    ("x-ratelimit-limit", "5000".to_string()),
                    ("x-ratelimit-remaining", "0".to_string()),
                    ("x-ratelimit-reset", until.to_string()),
                    ("retry-after", (until - now_secs()).to_string()),
                ],
            );
        }
    }

    let segments: Vec<&str> = path.trim_start_matches('/').split('/').collect();
    let mut pending_commit: Option<(String, GithubRepo)> = None;
    let accounts = state.accounts.lock().unwrap();
    let not_found =
        || json_with_headers(404, &serde_json::json!({"message": "Not Found"}), &headers);
    let outage = |a: &GithubAccount| {
        state
            .profile_outage
            .lock()
            .unwrap()
            .contains(&a.login.to_ascii_lowercase())
    };
    let unavailable = || {
        json_with_headers(
            503,
            &serde_json::json!({"message": "Service Unavailable"}),
            &headers,
        )
    };
    // owner-only-signing: a profile that stops answering after `served` reads.
    let profile_login = match segments.as_slice() {
        ["users", login] => accounts
            .get(&login.to_ascii_lowercase())
            .map(|a| a.login.to_ascii_lowercase()),
        ["user", id] => accounts
            .values()
            .find(|a| a.id.to_string() == *id)
            .map(|a| a.login.to_ascii_lowercase()),
        _ => None,
    };
    if let Some(login) = profile_login {
        let mut troubles = state.profile_trouble_after.lock().unwrap();
        if let Some((served, rate_limited)) = troubles.get_mut(&login) {
            if *served > 0 {
                *served -= 1;
            } else if *rate_limited {
                let reset = now_secs() + 3_600;
                return json_with_headers(
                    403,
                    &serde_json::json!({
                        "message": "API rate limit exceeded",
                        "documentation_url": "https://docs.github.com/rest/overview/rate-limits"
                    }),
                    &[
                        ("x-ratelimit-limit", "60".to_string()),
                        ("x-ratelimit-remaining", "0".to_string()),
                        ("x-ratelimit-reset", reset.to_string()),
                    ],
                );
            } else {
                return json_with_headers(
                    503,
                    &serde_json::json!({"message": "Service Unavailable"}),
                    &headers,
                );
            }
        }
    }
    match segments.as_slice() {
        // Who the holder of this token is (`GET /user`): answered for a token
        // the paired GitHub sign-in side minted, refused for anything else.
        ["user"] => match minted_for
            .as_deref()
            .and_then(|login| accounts.get(&login.to_ascii_lowercase()))
        {
            Some(a) => {
                state
                    .identity_reads
                    .lock()
                    .unwrap()
                    .push((seq, a.login.clone()));
                json_with_headers(200, &served_profile(state, a), &headers)
            }
            None => {
                state.refused_identity_reads.fetch_add(1, Ordering::SeqCst);
                json_with_headers(
                    401,
                    &serde_json::json!({"message": "Bad credentials",
                        "documentation_url": "https://docs.github.com/rest"}),
                    &headers,
                )
            }
        },
        ["users", login]
            if accounts
                .get(&login.to_ascii_lowercase())
                .is_some_and(outage) =>
        {
            unavailable()
        }
        ["user", id]
            if accounts
                .values()
                .any(|a| a.id.to_string() == *id && outage(a)) =>
        {
            unavailable()
        }
        ["users", login] => match accounts.get(&login.to_ascii_lowercase()) {
            Some(a) => json_with_headers(200, &served_profile(state, a), &headers),
            None => match state
                .redirects
                .lock()
                .unwrap()
                .get(&login.to_ascii_lowercase())
            {
                Some(location) => {
                    let mut moved = headers.clone();
                    moved.push(("location", location.clone()));
                    json_with_headers(
                        301,
                        &serde_json::json!({"message": "Moved Permanently"}),
                        &moved,
                    )
                }
                None => not_found(),
            },
        },
        // The id read (ADR-085 §4): the current profile of the account with
        // this numeric id, whatever its login is now; 404 once deleted.
        ["user", id] => match accounts.values().find(|a| a.id.to_string() == *id) {
            Some(a) => json_with_headers(200, &served_profile(state, a), &headers),
            None => not_found(),
        },
        // github-proof-social-accounts: the profile's social accounts, an
        // array of `{provider, url}` in the order GitHub serves them.
        ["users", login, "social_accounts"] => {
            let trouble = state
                .social_trouble
                .lock()
                .unwrap()
                .get(&login.to_ascii_lowercase())
                .copied();
            match (trouble, accounts.get(&login.to_ascii_lowercase())) {
                (Some(SocialAccountsTrouble::RateLimited), _) => {
                    let reset = now_secs() + 3_600;
                    json_with_headers(
                        403,
                        &serde_json::json!({
                            "message": "API rate limit exceeded",
                            "documentation_url": "https://docs.github.com/rest/overview/rate-limits"
                        }),
                        &[
                            ("x-ratelimit-limit", "60".to_string()),
                            ("x-ratelimit-remaining", "0".to_string()),
                            ("x-ratelimit-reset", reset.to_string()),
                        ],
                    )
                }
                (Some(SocialAccountsTrouble::Unavailable), _) => unavailable(),
                (Some(SocialAccountsTrouble::NotFound), _) => not_found(),
                (Some(SocialAccountsTrouble::NotAnArray), _) => json_with_headers(
                    200,
                    &serde_json::json!({"provider": "bluesky", "url": "https://bsky.app/profile/jeff.openlore.dev"}),
                    &headers,
                ),
                (Some(SocialAccountsTrouble::NullUrl), _) => json_with_headers(
                    200,
                    &serde_json::json!([{"provider": "bluesky", "url": serde_json::Value::Null}]),
                    &headers,
                ),
                (Some(SocialAccountsTrouble::OverLongList), _) => json_with_headers(
                    200,
                    &serde_json::Value::Array(
                        (0..65)
                            .map(|i| {
                                serde_json::json!({
                                    "provider": "generic",
                                    "url": format!("https://example.invalid/{i}")
                                })
                            })
                            .collect(),
                    ),
                    &headers,
                ),
                (None, Some(a)) => json_with_headers(
                    200,
                    &serde_json::Value::Array(
                        a.social_accounts
                            .iter()
                            .map(|e| serde_json::json!({"provider": e.provider, "url": e.url}))
                            .collect(),
                    ),
                    &headers,
                ),
                (None, None) => not_found(),
            }
        }
        ["users", login, "orgs"] => match accounts.get(&login.to_ascii_lowercase()) {
            Some(a) => json_with_headers(
                200,
                &serde_json::Value::Array(
                    a.orgs
                        .iter()
                        .map(|org| {
                            serde_json::json!({
                                "login": org,
                                "avatar_url": format!("https://avatars.githubusercontent.com/{org}"),
                            })
                        })
                        .collect(),
                ),
                &headers,
            ),
            None => not_found(),
        },
        ["users", login, "repos"] => match accounts.get(&login.to_ascii_lowercase()) {
            Some(a) => json_with_headers(
                200,
                &serde_json::Value::Array(a.repos.iter().map(|r| repo_row(a, r)).collect()),
                &headers,
            ),
            None => not_found(),
        },
        ["repos", owner, name]
            if state
                .cross_host_repos
                .lock()
                .unwrap()
                .contains(&format!("{owner}/{name}").to_ascii_lowercase()) =>
        {
            let mut moved = headers.clone();
            moved.push((
                "location",
                format!("http://elsewhere.invalid/repos/{owner}/{name}"),
            ));
            json_with_headers(
                301,
                &serde_json::json!({"message": "Moved Permanently"}),
                &moved,
            )
        }
        ["repos", owner, name, rest @ ..] => {
            let found = accounts
                .get(&owner.to_ascii_lowercase())
                .and_then(|account| {
                    account
                        .repos
                        .iter()
                        .find(|r| r.name.eq_ignore_ascii_case(name))
                        .map(|repo| (account, repo))
                });
            let Some((account, repo)) = found else {
                // A renamed or transferred repo: same-host 301 (ADR-089 §1).
                let moved = state
                    .repo_redirects
                    .lock()
                    .unwrap()
                    .get(&format!("{owner}/{name}").to_ascii_lowercase())
                    .cloned();
                return match moved {
                    Some(new_path) => {
                        let mut location = format!("/repos/{new_path}");
                        for segment in rest {
                            location.push('/');
                            location.push_str(segment);
                        }
                        let mut headers = headers.clone();
                        headers.push(("location", location));
                        json_with_headers(
                            301,
                            &serde_json::json!({"message": "Moved Permanently"}),
                            &headers,
                        )
                    }
                    None => not_found(),
                };
            };
            let full_name = format!("{}/{}", account.login, repo.name).to_ascii_lowercase();
            if !rest.is_empty() && state.harvest_outage.lock().unwrap().contains(&full_name) {
                return unavailable();
            }
            if rest.join("/") == format!("contents/{}", AuthorityFile::PATH)
                && state.authority_reads_rate_limited.load(Ordering::SeqCst)
            {
                let reset = now_secs() + 3_600;
                return json_with_headers(
                    403,
                    &serde_json::json!({
                        "message": "API rate limit exceeded",
                        "documentation_url": "https://docs.github.com/rest/overview/rate-limits"
                    }),
                    &[
                        ("x-ratelimit-limit", "60".to_string()),
                        ("x-ratelimit-remaining", "0".to_string()),
                        ("x-ratelimit-reset", reset.to_string()),
                    ],
                );
            }
            if rest.join("/") == format!("contents/{}", AuthorityFile::PATH) {
                let key = format!("{}/{}", account.login, repo.name).to_ascii_lowercase();
                let (body, status) = match state.authority_files.lock().unwrap().get(&key) {
                    Some(file) => file.served(),
                    None => (serde_json::json!({"message": "Not Found"}), 404),
                };
                return json_with_headers(status, &body, &headers);
            }
            let (mut body, status) = repo_endpoint(account, repo, rest);
            if matches!(rest, ["git", "trees", _]) {
                // The tree answer NAMES the version it listed (ADR-015 D3).
                if let (Some(fields), Some(sha)) = (
                    body.as_object_mut(),
                    state.tree_sha.lock().unwrap().get(&full_name).cloned(),
                ) {
                    fields.insert("sha".to_string(), serde_json::json!(sha));
                }
                // A commit that lands the instant the list was served: the
                // version just named stays readable by its sha.
                let landed = state.commit_after_tree.lock().unwrap().remove(&full_name);
                if let Some(next) = landed {
                    pending_commit = Some((account.login.clone(), next));
                }
            }
            let answer = json_with_headers(status, &body, &headers);
            drop(accounts);
            if let Some((login, next)) = pending_commit {
                state.record_version(&login, &next);
                let mut accounts = state.accounts.lock().unwrap();
                if let Some(account) = accounts.get_mut(&login.to_ascii_lowercase()) {
                    account.repos.retain(|r| r.name != next.name);
                    account.repos.push(next);
                    state.assign_repo_ids(account);
                }
            }
            answer
        }
        _ => not_found(),
    }
}

/// How long the owned-repo listing at `path` is held back, if at all.
fn listing_delay(state: &GhState, path: &str) -> Option<u64> {
    let segments: Vec<&str> = path.trim_start_matches('/').split('/').collect();
    match segments.as_slice() {
        ["users", login, "repos"] => state
            .slow_listings
            .lock()
            .unwrap()
            .get(&login.to_ascii_lowercase())
            .copied(),
        _ => None,
    }
}

/// The profile as served now: the account, with its stale bio while a cache window is open.
fn served_profile(state: &GhState, a: &GithubAccount) -> serde_json::Value {
    let stale = state
        .stale_bio
        .lock()
        .unwrap()
        .get(&a.login.to_ascii_lowercase())
        .cloned();
    let mut profile = match stale {
        Some(bio) => profile_json(&GithubAccount { bio, ..a.clone() }),
        None => profile_json(a),
    };
    if let Some(flaw) = state
        .flawed
        .lock()
        .unwrap()
        .get(&a.login.to_ascii_lowercase())
    {
        flaw.apply(&mut profile);
    }
    profile
}

fn profile_json(a: &GithubAccount) -> serde_json::Value {
    serde_json::json!({
        "login": a.login,
        "id": a.id,
        "name": a.name,
        "bio": a.bio,
        "company": a.company,
        "location": a.location,
        "blog": a.blog.as_deref().unwrap_or(""),
        "avatar_url": a.avatar_url,
        "followers": 0,
        "following": 0,
        "public_repos": a.repos.len(),
        "created_at": "2015-01-01T00:00:00Z",
        "html_url": format!("https://github.com/{}", a.login),
        "type": if a.organization { "Organization" } else { "User" },
    })
}

fn owner_json(a: &GithubAccount) -> serde_json::Value {
    serde_json::json!({
        "login": a.login,
        "id": a.id,
        "type": if a.organization { "Organization" } else { "User" },
    })
}

/// The owner as a repo's own body names it, avatar included.
fn repo_owner_json(a: &GithubAccount) -> serde_json::Value {
    let mut owner = owner_json(a);
    owner["avatar_url"] = serde_json::json!(a.avatar_url);
    owner
}

fn repo_row(a: &GithubAccount, r: &GithubRepo) -> serde_json::Value {
    serde_json::json!({
        "id": r.id,
        "owner": owner_json(a),
        "private": false,
        "name": r.name,
        "full_name": format!("{}/{}", a.login, r.name),
        "description": serde_json::Value::Null,
        "language": r.language,
        "stargazers_count": r.stars,
        "fork": r.fork,
        "archived": r.archived,
        "pushed_at": r.pushed_at,
        "html_url": format!("https://github.com/{}/{}", a.login, r.name),
    })
}

fn contributors_reply(list: &ContributorList) -> (serde_json::Value, u16) {
    match list {
        ContributorList::Rows(rows) => (
            rows.iter()
                .map(|row| {
                    serde_json::json!({
                        "login": row.login,
                        "id": row.id,
                        "type": row.account_type,
                        "contributions": row.contributions,
                    })
                })
                .collect(),
            200,
        ),
        ContributorList::TooLarge => (
            serde_json::json!({"message": "The history or contributor list is too large to list contributors for this repository via the API."}),
            403,
        ),
        ContributorList::EmptyRepo => (serde_json::Value::Null, 204),
        ContributorList::ServerError => {
            (serde_json::json!({"message": "Service Unavailable"}), 503)
        }
    }
}

fn repo_endpoint(a: &GithubAccount, r: &GithubRepo, rest: &[&str]) -> (serde_json::Value, u16) {
    let blob = |file: &str| {
        format!(
            "https://github.com/{}/{}/blob/master/{file}",
            a.login, r.name
        )
    };
    let tree = |dir: &str| {
        format!(
            "https://github.com/{}/{}/tree/master/{dir}",
            a.login, r.name
        )
    };
    match rest {
        [] => (
            serde_json::json!({
                "id": r.id,
                "name": r.name,
                "full_name": format!("{}/{}", a.login, r.name),
                "owner": repo_owner_json(a),
                "private": r.details.private,
                "description": r.details.description,
                "homepage": r.details.homepage,
                "topics": r.details.topics,
                "license": r.details.license.as_ref().map(|id| serde_json::json!({"spdx_id": id})),
                "forks_count": r.details.forks,
                "fork": r.fork,
                "archived": r.archived,
                "stargazers_count": r.stars,
                "pushed_at": r.pushed_at,
                "target": {"kind": "repo", "owner": a.login, "repo": r.name, "full_name": format!("{}/{}", a.login, r.name), "private": false},
                "language": r.language,
                "html_url": format!("https://github.com/{}/{}", a.login, r.name),
            }),
            200,
        ),
        ["tags"] => (
            serde_json::Value::Array(
                r.facts
                    .tags
                    .iter()
                    .map(|t| serde_json::json!({"name": t}))
                    .collect(),
            ),
            200,
        ),
        ["contributors"] => contributors_reply(&r.contributors),
        ["languages"] => (
            r.facts
                .language_bytes
                .iter()
                .map(|(name, bytes)| (name.clone(), serde_json::json!(bytes)))
                .collect::<serde_json::Map<String, serde_json::Value>>()
                .into(),
            200,
        ),
        ["git", "trees", _git_ref] => match &r.facts.files {
            Some(list) => (
                serde_json::json!({
                    "sha": "fakegithubaccounts",
                    "truncated": list.cut_short,
                    // GitHub gives each blob's size, which is how a reader
                    // knows a file is over a limit before asking for it
                    // (ADR-015 D3).
                    "tree": list
                        .paths
                        .iter()
                        .map(|path| {
                            let size = r
                                .facts
                                .file_contents
                                .get(path)
                                .map_or(0, |blob| blob.text.len());
                            serde_json::json!({"path": path, "type": "blob", "size": size})
                        })
                        .collect::<Vec<_>>(),
                }),
                200,
            ),
            None => (serde_json::json!({"message": "Not Found"}), 404),
        },
        ["readme"] => match r.facts.readme_bytes {
            Some(size) => (
                serde_json::json!({"name": "README.md", "path": "README.md", "type": "file", "size": size, "html_url": blob("README.md")}),
                200,
            ),
            None => (serde_json::json!({"message": "Not Found"}), 404),
        },
        ["contents", file @ ..] => {
            let file = file.join("/");
            let present = match file.as_str() {
                "Cargo.lock" => r.facts.cargo_lock,
                "CHANGELOG.md" => r.facts.changelog,
                "docs" => r.facts.docs_dir,
                ".github/workflows" => r.facts.ci_workflows,
                "tests" => r.facts.tests_dir,
                _ => false,
            };
            if !present {
                return (serde_json::json!({"message": "Not Found"}), 404);
            }
            if matches!(file.as_str(), "docs" | ".github/workflows" | "tests") {
                let entry = format!("{file}/index.md");
                (
                    serde_json::json!([{"name": "index.md", "path": entry, "type": "file", "html_url": blob(&entry), "_dir_html_url": tree(&file)}]),
                    200,
                )
            } else {
                (
                    serde_json::json!({"name": file, "path": file, "type": "file", "html_url": blob(&file)}),
                    200,
                )
            }
        }
        _ => (serde_json::json!({"message": "Not Found"}), 404),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn get(fake: &FakeGithubAccounts, path: &str) -> (u16, String) {
        fake.runtime
            .as_ref()
            .unwrap()
            .block_on(crate::review_http::http_get(&format!(
                "{}{path}",
                fake.base_url()
            )))
            .expect("GET")
    }

    fn priya() -> GithubAccount {
        GithubAccount::new("priyaraman", 4_210_001)
            .bio("Rust, tide models. did:plc:7x3kq2mzv5rj4w6hbn2tqclp")
            .repo(
                GithubRepo::owned("tidepool")
                    .language("Rust")
                    .with_cargo_lock(),
            )
            .repo(GithubRepo::forked("serde"))
    }

    /// The gate's question about `names`, as the app sends it.
    fn asked_about(names: &[(&str, &str)]) -> serde_json::Value {
        let mut vars = serde_json::Map::new();
        for (i, (owner, name)) in names.iter().enumerate() {
            vars.insert(format!("o{i}"), serde_json::json!(owner));
            vars.insert(format!("n{i}"), serde_json::json!(name));
        }
        serde_json::Value::Object(vars)
    }

    /// The gate's answer for one alias: `None` when it was not answered.
    fn answered(answer: &serde_json::Value, alias: &str) -> Option<serde_json::Value> {
        answer
            .get("data")
            .and_then(|d| d.get(alias))
            .filter(|v| !v.is_null())
            .cloned()
    }

    /// The `type` of the error the answer carries for one alias.
    fn error_type(answer: &serde_json::Value, alias: &str) -> Option<String> {
        answer
            .get("errors")?
            .as_array()?
            .iter()
            .find(|e| e.get("path").and_then(|p| p.get(0)) == Some(&serde_json::json!(alias)))
            .and_then(|e| e.get("type"))
            .and_then(|t| t.as_str())
            .map(str::to_string)
    }

    /// One POST to the fake's GraphQL endpoint, written by hand (the shared
    /// helper only does GET). Returns the status line's code.
    fn post_graphql(fake: &FakeGithubAccounts, body: &str) -> u16 {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let base = fake.base_url().to_string();
        let body = body.to_string();
        fake.runtime.as_ref().unwrap().block_on(async move {
            let authority = base.trim_start_matches("http://").to_string();
            let mut stream = tokio::net::TcpStream::connect(&authority)
                .await
                .expect("connect");
            let request = format!(
                "POST {GRAPHQL_PATH} HTTP/1.1\r\nHost: {authority}\r\n\
                 Authorization: token t\r\nContent-Type: application/json\r\n\
                 Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            stream.write_all(request.as_bytes()).await.expect("write");
            let mut raw = Vec::new();
            stream.read_to_end(&mut raw).await.expect("read");
            let head = String::from_utf8_lossy(&raw);
            head.split_whitespace()
                .nth(1)
                .and_then(|code| code.parse().ok())
                .unwrap_or(0)
        })
    }

    #[test]
    fn a_held_graphql_answer_arrives_only_after_the_hold() {
        let gh = FakeGithubAccounts::start(vec![priya()]);
        let question =
            r#"{"query":"query PublicRepos","variables":{"o0":"rust-lang","n0":"rust"}}"#;
        gh.hold_graphql_for(300);

        let started = std::time::Instant::now();
        let status = post_graphql(&gh, question);
        let held = started.elapsed();

        assert!(
            held >= std::time::Duration::from_millis(300),
            "the answer must be held back: {held:?}"
        );
        assert_eq!(status, 200, "and then answered as GitHub answers it");

        gh.hold_graphql_for(0);
        let started = std::time::Instant::now();
        assert_eq!(post_graphql(&gh, question), 200);
        assert!(
            started.elapsed() < std::time::Duration::from_millis(300),
            "and nothing is held once the hold is lifted"
        );
    }

    #[test]
    fn the_control_repo_is_public_unless_a_scenario_says_otherwise() {
        let gh = FakeGithubAccounts::start(vec![priya()]);
        let question = asked_about(&[CONTROL_REPO]);

        let public = public_repos_answer(&gh.state, &question);
        assert_eq!(
            answered(&public, "r0").and_then(|r| r.get("visibility").cloned()),
            Some(serde_json::json!("PUBLIC")),
            "{public}"
        );

        gh.set_control_repo(ControlRepo::Missing);
        let missing = public_repos_answer(&gh.state, &question);
        assert_eq!(error_type(&missing, "r0").as_deref(), Some("NOT_FOUND"));
        assert!(answered(&missing, "r0").is_none(), "{missing}");

        gh.set_control_repo(ControlRepo::NotPublic);
        let not_public = public_repos_answer(&gh.state, &question);
        assert_eq!(
            answered(&not_public, "r0").and_then(|r| r.get("isPrivate").cloned()),
            Some(serde_json::json!(true)),
            "{not_public}"
        );
    }

    #[test]
    fn a_forbidden_name_is_refused_while_the_others_answer() {
        let gh = FakeGithubAccounts::start(vec![priya()]);
        let question = asked_about(&[("priyaraman", "tidepool"), CONTROL_REPO]);
        gh.forbid_in_graphql("priyaraman", "tidepool");

        let refused = public_repos_answer(&gh.state, &question);
        assert_eq!(error_type(&refused, "r0").as_deref(), Some("FORBIDDEN"));
        assert!(answered(&refused, "r0").is_none(), "{refused}");
        assert!(answered(&refused, "r1").is_some(), "{refused}");

        gh.clear_forbidden_in_graphql();
        let answer = public_repos_answer(&gh.state, &question);
        assert!(answered(&answer, "r0").is_some(), "{answer}");
    }

    #[test]
    fn the_gate_follows_a_rename_the_way_github_does() {
        let gh = FakeGithubAccounts::start(vec![priya()]);
        let id = gh.repo_id_of("priyaraman", "tidepool").expect("an id");
        gh.rename_repo("priyaraman", "tidepool", "tidewatch");

        // The old name answers with the CURRENT name and the same id.
        let old_name = asked_about(&[("priyaraman", "tidepool")]);
        let answer = public_repos_answer(&gh.state, &old_name);
        let served = answered(&answer, "r0").expect("an answer for the old name");
        assert_eq!(
            served["nameWithOwner"],
            serde_json::json!("priyaraman/tidewatch")
        );
        assert_eq!(served["databaseId"], serde_json::json!(id));
        assert_eq!(served["visibility"], serde_json::json!("PUBLIC"));

        // The repo that really holds the name wins over the redirect to it.
        gh.put_repo("priyaraman", GithubRepo::owned("tidepool").id(id + 991));
        let reused = public_repos_answer(&gh.state, &old_name);
        let served = answered(&reused, "r0").expect("an answer for the new repo");
        assert_eq!(
            served["nameWithOwner"],
            serde_json::json!("priyaraman/tidepool")
        );
        assert_eq!(served["databaseId"], serde_json::json!(id + 991));

        // What the renamed repo is now applies under its old name too.
        gh.make_private_in_graphql("priyaraman", "tidewatch");
        let private = public_repos_answer(
            &gh.state,
            &asked_about(&[("priyaraman", "tidewatch"), ("priyaraman", "quill")]),
        );
        let served = answered(&private, "r0").expect("an answer for the new name");
        assert_eq!(served["isPrivate"], serde_json::json!(true));
        assert_eq!(error_type(&private, "r1").as_deref(), Some("NOT_FOUND"));
    }

    #[test]
    fn a_removed_repo_is_not_found_and_leaves_its_neighbours() {
        let gh = FakeGithubAccounts::start(vec![priya()]);
        gh.remove_repo("priyaraman", "tidepool");

        let answer = public_repos_answer(
            &gh.state,
            &asked_about(&[("priyaraman", "tidepool"), ("priyaraman", "serde")]),
        );
        assert_eq!(error_type(&answer, "r0").as_deref(), Some("NOT_FOUND"));
        assert!(answered(&answer, "r0").is_none(), "{answer}");
        assert!(answered(&answer, "r1").is_some(), "{answer}");

        let (status, _) = get(&gh, "/repos/priyaraman/tidepool");
        assert_eq!(status, 404, "the repo is gone from the REST side too");
    }

    #[test]
    fn profile_carries_numeric_id_and_the_current_bio() {
        let gh = FakeGithubAccounts::start(vec![priya()]);
        let (status, body) = get(&gh, "/users/priyaraman");
        assert_eq!(status, 200);
        let v: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(v["id"], 4_210_001);
        assert!(v["bio"]
            .as_str()
            .unwrap()
            .contains("did:plc:7x3kq2mzv5rj4w6hbn2tqclp"));

        gh.set_bio("priyaraman", Some("Rust, tide models."));
        let (_, body) = get(&gh, "/users/priyaraman");
        assert!(!body.contains("did:plc"), "the edited bio is served");
    }

    #[test]
    fn repo_facts_are_per_repo_and_absent_files_are_404() {
        let gh = FakeGithubAccounts::start(vec![priya()]);
        assert_eq!(
            get(&gh, "/repos/priyaraman/tidepool/contents/Cargo.lock").0,
            200
        );
        assert_eq!(
            get(&gh, "/repos/priyaraman/tidepool/contents/CHANGELOG.md").0,
            404
        );
        assert_eq!(get(&gh, "/repos/priyaraman/nope").0, 404);
    }

    #[test]
    fn rate_limit_window_opens_and_closes() {
        let gh = FakeGithubAccounts::start(vec![priya()]);
        gh.rate_limit_for(240);
        assert_eq!(get(&gh, "/users/priyaraman").0, 403);
        gh.clear_rate_limit();
        assert_eq!(get(&gh, "/users/priyaraman").0, 200);
    }

    #[test]
    fn the_id_read_follows_a_rename_and_the_old_login_404s() {
        let gh = FakeGithubAccounts::start(vec![priya()]);
        gh.rename("priyaraman", "priya-r", OldLogin::NotFound);
        assert_eq!(get(&gh, "/users/priyaraman").0, 404);
        let (status, body) = get(&gh, "/user/4210001");
        assert_eq!(status, 200);
        let v: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(v["login"], "priya-r");
        assert_eq!(gh.request_paths(), ["/users/priyaraman", "/user/4210001"]);
    }

    #[test]
    fn a_redirecting_rename_and_a_re_registration_are_distinguishable() {
        let gh = FakeGithubAccounts::start(vec![priya()]);
        gh.rename("priyaraman", "priya-r", OldLogin::Redirects);
        assert_eq!(get(&gh, "/users/priyaraman").0, 301);
        gh.register(GithubAccount::new("priyaraman", 9_000_001));
        let (status, body) = get(&gh, "/users/priyaraman");
        assert_eq!(status, 200);
        assert!(body.contains("9000001"), "the new holder of the login");
        gh.delete_account("priya-r");
        assert_eq!(get(&gh, "/user/4210001").0, 404);
    }

    #[test]
    fn chained_and_cross_host_redirects_are_served_as_301s() {
        let gh = FakeGithubAccounts::start(vec![priya()]);
        gh.rename("priyaraman", "priya-r", OldLogin::Redirects);
        gh.rename("priya-r", "priya-z", OldLogin::Redirects);
        assert_eq!(get(&gh, "/users/priyaraman").0, 301);
        assert_eq!(get(&gh, "/users/priya-r").0, 301);
        assert_eq!(get(&gh, "/users/priya-z").0, 200);
        gh.rename("priya-z", "priya-x", OldLogin::RedirectsToAnotherHost);
        assert_eq!(get(&gh, "/users/priya-z").0, 301);
    }

    #[test]
    fn a_stale_profile_is_served_until_the_window_ends() {
        let gh = FakeGithubAccounts::start(vec![priya()]);
        gh.set_bio("priyaraman", Some("Rust, tide models."));
        gh.serve_stale_profile("priyaraman", Some("did:plc:7x3kq2mzv5rj4w6hbn2tqclp"));
        assert!(get(&gh, "/users/priyaraman").1.contains("did:plc:"));
        assert!(get(&gh, "/user/4210001").1.contains("did:plc:"));
        gh.end_stale_profile("priyaraman");
        assert!(!get(&gh, "/users/priyaraman").1.contains("did:plc:"));
    }

    #[test]
    fn a_flawed_profile_breaks_the_account_shape_on_both_reads() {
        for flaw in ProfileFlaw::ALL {
            let gh = FakeGithubAccounts::start(vec![priya()]);
            gh.serve_flawed_profile("priyaraman", flaw);
            for path in ["/users/priyaraman", "/user/4210001"] {
                let (status, body) = get(&gh, path);
                assert_eq!(status, 200, "[{flaw:?}] {path}");
                let v: serde_json::Value = serde_json::from_str(&body).unwrap();
                let shape_broken = match flaw {
                    ProfileFlaw::NoId => v.get("id").is_none(),
                    ProfileFlaw::ZeroId => v["id"] == 0,
                    ProfileFlaw::IdAsText => v["id"] == "4210001",
                    ProfileFlaw::NoLogin => v.get("login").is_none(),
                };
                assert!(shape_broken, "[{flaw:?}] {path}: {v}");
                assert!(
                    v["bio"].as_str().unwrap().contains("did:plc:"),
                    "[{flaw:?}] bio kept"
                );
            }
        }
    }

    #[test]
    fn scrape_without_a_preceding_bio_check_is_detected() {
        let gh = FakeGithubAccounts::start(vec![priya()]);
        // A scan: bio check, listing, repo reads.
        get(&gh, "/users/priyaraman");
        get(&gh, "/users/priyaraman/repos");
        get(&gh, "/repos/priyaraman/tidepool/contents/Cargo.lock");
        get(&gh, "/repos/priyaraman/tidepool/tags");
        assert!(gh
            .scrapes_without_preceding_bio_check("priyaraman")
            .is_empty());
        // The choose-repos page lists without a bio read: not a scan read.
        get(&gh, "/users/priyaraman/repos");
        // So is the publish-time ownership read of a repo's root.
        get(&gh, "/repos/priyaraman/tidepool");
        assert!(gh
            .scrapes_without_preceding_bio_check("priyaraman")
            .is_empty());
        // A resume: bio check by numeric id, then reads with no listing.
        get(&gh, "/user/4210001");
        get(&gh, "/repos/priyaraman/tidepool/readme");
        assert!(gh
            .scrapes_without_preceding_bio_check("priyaraman")
            .is_empty());
        // A second scan that lists and reads without a new bio check offends.
        get(&gh, "/users/priyaraman/repos");
        get(&gh, "/repos/priyaraman/tidepool/contents/Cargo.lock");
        assert_eq!(
            gh.scrapes_without_preceding_bio_check("priyaraman").len(),
            1
        );
    }

    // review-app-repos-and-accounts (DISTILL 2026-10-19): repo ids, owners,
    // transfers and per-account outages.

    #[test]
    fn a_scan_listing_before_the_bio_check_is_flagged_but_page_listings_are_not() {
        let gh = FakeGithubAccounts::start(vec![priya()]);
        get(&gh, "/users/priyaraman/repos"); // the choose-repos page
        let scan_start = gh.requests().last().map(|r| r.seq).unwrap_or(0);
        get(&gh, "/user/4210001"); // the scan's bio check, by id
        get(&gh, "/users/priyaraman/repos");
        assert!(gh
            .listings_before_bio_check_since("priyaraman", scan_start)
            .is_empty());
        let second_scan = gh.requests().last().map(|r| r.seq).unwrap_or(0);
        get(&gh, "/users/priyaraman/repos"); // listed before its bio check
        get(&gh, "/users/priyaraman");
        assert_eq!(
            gh.listings_before_bio_check_since("priyaraman", second_scan)
                .len(),
            1
        );
    }

    #[test]
    fn listing_rows_and_repo_facts_carry_ids_and_the_owner() {
        let gh = FakeGithubAccounts::start(vec![
            priya(),
            GithubAccount::new("rust-lang", 5_430_000)
                .organization()
                .repo(GithubRepo::owned("cargo").id(77)),
        ]);
        let (_, listing) = get(&gh, "/users/priyaraman/repos");
        let rows: serde_json::Value = serde_json::from_str(&listing).unwrap();
        assert!(rows[0]["id"].as_u64().unwrap() > 0);
        assert_eq!(rows[0]["owner"]["id"], 4_210_001);
        assert_eq!(rows[0]["owner"]["type"], "User");
        let (status, facts) = get(&gh, "/repos/rust-lang/cargo");
        assert_eq!(status, 200);
        let facts: serde_json::Value = serde_json::from_str(&facts).unwrap();
        assert_eq!(facts["id"], 77);
        assert_eq!(facts["full_name"], "rust-lang/cargo");
        assert_eq!(facts["owner"]["type"], "Organization");
        assert_eq!(facts["private"], false);
    }

    #[test]
    fn a_transferred_repo_keeps_its_id_and_its_old_path_redirects() {
        let gh = FakeGithubAccounts::start(vec![
            priya(),
            GithubAccount::new("tidal-labs", 8_100_000).organization(),
        ]);
        let id = gh.repo_id_of("priyaraman", "tidepool").unwrap();
        gh.transfer_repo("priyaraman", "tidepool", "tidal-labs");
        assert_eq!(gh.repo_id_of("tidal-labs", "tidepool"), Some(id));
        assert_eq!(gh.repo_id_of("priyaraman", "tidepool"), None);
        assert_eq!(get(&gh, "/repos/priyaraman/tidepool").0, 301);
        assert_eq!(get(&gh, "/repos/tidal-labs/tidepool").0, 200);
        gh.rename_repo("tidal-labs", "tidepool", "tidepool-2");
        assert_eq!(gh.repo_id_of("tidal-labs", "tidepool-2"), Some(id));
        assert_eq!(get(&gh, "/repos/tidal-labs/tidepool").0, 301);
    }

    #[test]
    fn the_authority_file_is_served_per_shape_and_a_cross_host_repo_redirects() {
        let gh = FakeGithubAccounts::start(vec![priya()]);
        let path = "/repos/priyaraman/tidepool/contents/.github/openlore-authority";
        assert_eq!(get(&gh, path).0, 404, "absent by default");
        gh.set_authority_file(
            "priyaraman",
            "tidepool",
            Some(AuthorityFile::Lists("did:plc:a\n# note\n".into())),
        );
        let (status, body) = get(&gh, path);
        assert_eq!(status, 200);
        let body: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(body["type"], "file");
        assert_eq!(body["encoding"], "base64");
        assert_eq!(body["size"], 17);
        for (file, kind) in [
            (AuthorityFile::Symlink, "symlink"),
            (AuthorityFile::Submodule, "submodule"),
        ] {
            gh.set_authority_file("priyaraman", "tidepool", Some(file));
            let body: serde_json::Value = serde_json::from_str(&get(&gh, path).1).unwrap();
            assert_eq!(body["type"], kind);
        }
        gh.set_authority_file("priyaraman", "tidepool", Some(AuthorityFile::Directory));
        assert!(get(&gh, path).1.starts_with('['));
        gh.set_authority_file(
            "priyaraman",
            "tidepool",
            Some(AuthorityFile::Oversize("did:plc:a\n".into())),
        );
        let body: serde_json::Value = serde_json::from_str(&get(&gh, path).1).unwrap();
        assert!(body["size"].as_u64().unwrap() > 4096);
        gh.set_authority_file(
            "priyaraman",
            "tidepool",
            Some(AuthorityFile::OnlyOnAnotherBranch("did:plc:a\n".into())),
        );
        assert_eq!(get(&gh, path).0, 404);
        assert_eq!(gh.authority_file_reads_of("priyaraman/tidepool"), 7);
        gh.redirect_repo_to_another_host("priyaraman", "tidepool");
        assert_eq!(get(&gh, "/repos/priyaraman/tidepool").0, 301);
    }

    #[test]
    fn a_profile_stops_answering_after_the_reads_it_serves() {
        let gh = FakeGithubAccounts::start(vec![priya(), GithubAccount::new("other", 9)]);
        gh.rate_limit_profile_after("priyaraman", 1);
        assert_eq!(
            get(&gh, "/users/priyaraman").0,
            200,
            "the first read is served"
        );
        assert_eq!(get(&gh, "/users/priyaraman").0, 403);
        assert_eq!(get(&gh, "/user/4210001").0, 403, "by id too");
        assert_eq!(get(&gh, "/users/other").0, 200, "per account");
        gh.drop_profile_after("priyaraman", 0);
        assert_eq!(get(&gh, "/users/priyaraman").0, 503);
    }

    #[test]
    fn a_profile_outage_is_per_account_and_a_harvest_is_not_a_facts_read() {
        let gh = FakeGithubAccounts::start(vec![priya(), GithubAccount::new("other", 9)]);
        gh.set_profile_unreachable("priyaraman", true);
        assert_eq!(get(&gh, "/users/priyaraman").0, 503);
        assert_eq!(get(&gh, "/user/4210001").0, 503);
        assert_eq!(get(&gh, "/users/other").0, 200);
        gh.set_profile_unreachable("priyaraman", false);
        assert_eq!(get(&gh, "/users/priyaraman").0, 200);
        get(&gh, "/repos/priyaraman/tidepool");
        get(&gh, "/repos/priyaraman/tidepool/contents/Cargo.lock");
        assert_eq!(gh.repo_facts_reads_of("priyaraman/tidepool"), 1);
        assert_eq!(
            gh.harvested_repos().into_iter().collect::<Vec<_>>(),
            ["priyaraman/tidepool"]
        );
    }
}
