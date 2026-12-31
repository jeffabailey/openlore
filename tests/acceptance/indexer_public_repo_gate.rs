//! The claim index and the public-repo gate, slice P3 (ADR-016 D9, I-PUB-1/2,
//! and the list settled on 2026-12-31).
//!
//! The promise, in the owner's words: *no private repo may ever show on
//! openlore.space*, *if a repo gets changed to private then its data is
//! deleted from the index*, and *a renamed repo left orphaned under its old
//! name goes too*. The index is the one surface that keeps serving a name
//! after a page stopped showing it (ADR-016 §1), so every scenario here is
//! read through the index's OWN public answer.
//!
//! Driving port: the real `openlore-indexer serve` process, its `trigger`
//! (the host timer), and the public `searchClaims` method over HTTP. GitHub
//! and the ATProto network are the hermetic doubles. Every observation is
//! made three ways — a search by subject, by object and by contributor — and
//! then by looking for the repo's name ANYWHERE in those answers and in every
//! line the index logged. A name a person cannot reach by any of the three is
//! a name the index does not serve.
//!
//! Hiding is not deleting here: the index has no gate at read time, so a
//! claim that is still in the index is still served. Nothing in this file
//! reads the index file directly.
//!
//! ## Obligations this file states but cannot observe yet
//!
//! * The 24-hour rule needs the index's own clock to be moved on, so these
//!   scenarios set [`github_var::TEST_CLOCK_OFFSET`]. That seam does not
//!   exist yet. When it is built it belongs under `cfg(debug_assertions)`,
//!   beside `OPENLORE_INDEXER_TEST_FAULT`, so a release build ignores it;
//!   the structural check that proves it is the crafter's, in the same step
//!   that adds the reading (there is nothing to check while nothing reads
//!   the variable).
//!
//! Slice P1 (the gate) and P2 (deletion in the app) own the app's pages;
//! `review_app_public_repo_gate.rs` and `review_app_repo_deletion.rs` hold
//! those laws. Nothing here reads a page.
#![cfg(unix)]

use crate::indexer_live;
use crate::indexer_network;

use std::time::Duration;

use chrono::{SecondsFormat, Utc};
use indexer_live::journey::dids;
use indexer_live::{assert_one_summary_matching, Deployment, LiveIndex, PassExit};
use indexer_network::{recomputed_cid, self_attested_value, Author, Claim, IndexerWorld};
use openlore_test_support::{
    ControlRepo, FakeGithubAccounts, GithubAccount, GithubRepo, GraphqlTrouble,
};

// =============================================================================
// What the pass needs to reach GitHub (ADR-016 D9, settled 2026-12-31)
// =============================================================================

/// The settled configuration: *the GitHub setting names are the indexer's
/// own*. Nothing else is set to the fake, so an index that reads only the
/// `adapter-github` seam fails these scenarios instead of passing them.
mod github_var {
    /// The GitHub base address the pass asks.
    pub const API_BASE: &str = "OPENLORE_INDEXER_GITHUB_API_BASE";
    /// The token the pass sends (from SSM on Lambda).
    pub const TOKEN: &str = "OPENLORE_INDEXER_GITHUB_TOKEN";
    /// The `adapter-github` seam, pinned to a dead address in every scenario:
    /// an index that reads this instead of [`API_BASE`] must not reach the
    /// real github.com, and must not reach the fake either.
    pub const ADAPTER_API_BASE: &str = "OPENLORE_GITHUB_API_BASE";
    /// The `adapter-github` token seam, pinned to a token GitHub would refuse.
    pub const ADAPTER_TOKEN: &str = "GITHUB_TOKEN";
    /// TEST-ONLY (proposed, debug builds only, beside
    /// `OPENLORE_INDEXER_TEST_FAULT`): how far the index's own clock is moved
    /// on, so the 24-hour rule of D9 can be observed in a test.
    pub const TEST_CLOCK_OFFSET: &str = "OPENLORE_INDEXER_TEST_CLOCK_OFFSET_SECS";
}

/// The pass's own fine-grained token (public repos, no permissions). It must
/// never reach a log line or an answer, so every scenario looks for it.
const PASS_TOKEN: &str = "github_pat_indexergatefixture_0000000000000000000000";

/// Where a GitHub read goes if the pass reads the old seam instead of the
/// settled name: a port nothing listens on. A scenario must never reach the
/// real github.com, so the fallback is dead, not absent (absent would mean
/// `https://api.github.com`).
const DEAD_GITHUB: &str = "http://127.0.0.1:1";
/// A token the real GitHub would refuse, on the dead address.
const NOT_A_TOKEN: &str = "github_pat_this_token_is_not_valid_00000000000000000";

/// How many seconds a day is, the span after which an unconfirmed repo's
/// claims go (D9).
const A_DAY_SECS: u64 = 24 * 60 * 60;
/// An hour, used where a scenario needs a known, non-zero age.
const AN_HOUR_SECS: u64 = 60 * 60;

/// How long a scenario waits for an event it expects. The pass has already
/// ended when a scenario looks, so this covers the collector thread only.
const DEADLINE: Duration = Duration::from_secs(2);

/// The event each pass writes about the repo names it could not confirm (D9,
/// settled: *each pass logs how many repo names it could not confirm and the
/// age of the oldest one, never a name*). Proposed name and fields.
mod unconfirmed_event {
    pub const NAME: &str = "indexer.ingest.repos_unconfirmed";
    /// How many repo names this pass could not confirm.
    pub const COUNT: &str = "count";
    /// How long ago the oldest of them was last confirmed public, in seconds.
    pub const OLDEST_AGE: &str = "oldest_age_secs";
}

/// The field a deletion of repo claims reports (ADR-016 D8: a log line says
/// how many rows went, never a name). `indexer.ingest.author_purged` carries
/// the same field for the ADR-082 purge, so the two are told apart by the
/// event name.
const CLAIMS_REMOVED: &str = "claims_removed";
const AUTHOR_PURGED: &str = "indexer.ingest.author_purged";

// =============================================================================
// The repos and claims of the story (invented; `rust-lang/rust` is the one
// real name, because ADR-016 D8 makes it the control repo)
// =============================================================================

/// `owner/name`, as GitHub serves it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Repo {
    owner: &'static str,
    name: &'static str,
}

impl Repo {
    const fn new(owner: &'static str, name: &'static str) -> Self {
        Self { owner, name }
    }

    fn full_name(&self) -> String {
        format!("{}/{}", self.owner, self.name)
    }
}

/// Public all along: the control that tells a deletion from an index that
/// lost everything.
const BEACON: Repo = Repo::new("orchardlabs", "beacon");
/// Public, then private: the repo this story follows.
const TIDEWELL: Repo = Repo::new("orchardlabs", "tidewell");
/// Another author's repo, public all along.
const SANDPIPER: Repo = Repo::new("harbourworks", "sandpiper");
/// Gone from GitHub (`NOT_FOUND`).
const SUNK: Repo = Repo::new("orchardlabs", "sunk");
/// Renamed: its claims are published under `curio`, GitHub serves `curio-next`.
const CURIO: Repo = Repo::new("orchardlabs", "curio");
const CURIO_RENAMED: Repo = Repo::new("orchardlabs", "curio-next");
/// An enterprise's repo: `visibility` is `INTERNAL`, never `PUBLIC`.
const VAULT: Repo = Repo::new("orchardlabs", "vault");
/// GitHub answers for it without `visibility` and `isPrivate`.
const MYSTERY: Repo = Repo::new("orchardlabs", "mystery");
/// The name another repo takes over: same owner, same name, another id.
const RELIC: Repo = Repo::new("orchardlabs", "relic");

const BEACON_REPRODUCIBLE: Claim = Claim {
    subject: "github:orchardlabs/beacon",
    philosophy: "reproducible-builds",
    basis_points: 7000,
};
const TIDEWELL_TEST_DRIVEN: Claim = Claim {
    subject: "github:orchardlabs/tidewell",
    philosophy: "test-driven",
    basis_points: 6400,
};
const SUNK_MEMORY_SAFETY: Claim = Claim {
    subject: "github:orchardlabs/sunk",
    philosophy: "memory-safety",
    basis_points: 6100,
};
const CURIO_DOCUMENTATION: Claim = Claim {
    subject: "github:orchardlabs/curio",
    philosophy: "documentation-first",
    basis_points: 5900,
};
const VAULT_SEMVER: Claim = Claim {
    subject: "github:orchardlabs/vault",
    philosophy: "semantic-versioning",
    basis_points: 5800,
};
const MYSTERY_LOCAL_FIRST: Claim = Claim {
    subject: "github:orchardlabs/mystery",
    philosophy: "local-first",
    basis_points: 5700,
};
const SANDPIPER_DEPENDENCY_PINNING: Claim = Claim {
    subject: "github:harbourworks/sandpiper",
    philosophy: "dependency-pinning",
    basis_points: 6600,
};
const RELIC_REPRODUCIBLE: Claim = Claim {
    subject: "github:orchardlabs/relic",
    philosophy: "reproducible-builds",
    basis_points: 6300,
};
/// A second claim about the same name, composed after another repo took it.
const RELIC_TEST_DRIVEN: Claim = Claim {
    subject: "github:orchardlabs/relic",
    philosophy: "test-driven",
    basis_points: 6200,
};
/// When the old repo's claim was composed: long before any takeover.
const LONG_BEFORE: &str = "2026-10-04T15:02:11Z";
/// A claim about a GitHub ACCOUNT: it names no repo at all (ADR-016 D2), so
/// the gate leaves it exactly as it is today.
const ABOUT_AN_ACCOUNT: Claim = Claim {
    subject: "github:priyaraman",
    philosophy: "local-first",
    basis_points: 5200,
};
/// A second claim about an account, published while GitHub is in trouble: a
/// pass whose GitHub request failed still reads the accounts (D9, settled).
const ALSO_ABOUT_AN_ACCOUNT: Claim = Claim {
    subject: "github:therrera",
    philosophy: "documentation-first",
    basis_points: 5100,
};

// =============================================================================
// Collected failures — a table reports every row, not only the first
// =============================================================================

/// What a scenario found wrong, one message per observation, so a table of
/// rows reports all of its rows instead of stopping at the first.
#[derive(Default)]
struct Failures(Vec<String>);

impl Failures {
    fn new() -> Self {
        Self::default()
    }

    fn check(&mut self, holds: bool, message: impl FnOnce() -> String) {
        if !holds {
            self.0.push(message());
        }
    }

    fn extend(&mut self, other: Failures) {
        self.0.extend(other.0);
    }

    /// THEN nothing was found wrong; otherwise every finding, in order.
    fn report(self) {
        assert!(
            self.0.is_empty(),
            "{} observation(s) failed:\n\n{}",
            self.0.len(),
            self.0.join("\n\n")
        );
    }
}

// =============================================================================
// Given steps
// =============================================================================

/// GIVEN GitHub holds these repos, each public, under its owner's account.
fn given_github_holds(repos: &[Repo]) -> FakeGithubAccounts {
    let mut owners: Vec<&'static str> = repos.iter().map(|r| r.owner).collect();
    owners.sort_unstable();
    owners.dedup();
    let accounts = owners
        .iter()
        .enumerate()
        .map(|(i, owner)| {
            repos
                .iter()
                .filter(|r| r.owner == *owner)
                .fold(GithubAccount::new(owner, 7_001 + i as u64), |acc, repo| {
                    acc.repo(GithubRepo::owned(repo.name))
                })
        })
        .collect();
    FakeGithubAccounts::start(accounts)
}

/// GIVEN Jeff deployed the index listing `authors`, with the GitHub the gate
/// asks (ADR-016 D9) and its own fine-grained token.
fn given_the_index_is_live(
    world: &IndexerWorld,
    github: &FakeGithubAccounts,
    authors: &[Author],
) -> LiveIndex {
    LiveIndex::deploy(world, deployment_reading(github, authors))
}

/// The production posture of slice P3: the settled names carry the fake, and
/// the old `adapter-github` seam carries a dead address and a token nobody
/// would accept.
fn deployment_reading(github: &FakeGithubAccounts, authors: &[Author]) -> Deployment {
    with_no_way_out(Deployment::listing(&dids(authors)))
        .setting(github_var::API_BASE, github.base_url())
        .setting(github_var::TOKEN, PASS_TOKEN)
}

/// No scenario may reach the real github.com: the seam `adapter-github`
/// resolves by itself points at a dead local port, so a pass that reads it
/// instead of the settled name gets no answer rather than a real one.
fn with_no_way_out(deployment: Deployment) -> Deployment {
    deployment
        .setting(github_var::ADAPTER_API_BASE, DEAD_GITHUB)
        .setting(github_var::ADAPTER_TOKEN, NOT_A_TOKEN)
}

/// GIVEN/WHEN the host timer fires and the pass ends cleanly.
fn when_the_timer_fires(live: &LiveIndex) {
    let pass = live.timer_fires();
    assert_one_summary_matching(live, &pass, PassExit::Completed);
}

/// GIVEN `author` published this claim, with `evidence`, `object` and
/// `reason` exactly as given (the texts a page and an answer carry besides
/// the subject, ADR-016 D2).
fn given_published_with_texts(
    world: &IndexerWorld,
    author: Author,
    base: Claim,
    edit: impl Fn(&mut serde_json::Value),
) {
    let mut value = self_attested_value(author.did(), base);
    edit(&mut value);
    let cid = cid_of(&value);
    world
        .net
        .seed_record(author.did(), "org.openlore.claim", &cid, value);
}

/// The CID an honest PDS keys this record under. `recomputed_cid` leaves a
/// `reason` out, and a counter-claim's reason is one of the texts ADR-016 D2
/// reads, so this one carries it: a record keyed by a CID that does not match
/// its own bytes would be refused for its CID, never by the gate.
fn cid_of(value: &serde_json::Value) -> String {
    let Some(reason) = value.get("reason").and_then(|r| r.as_str()) else {
        return recomputed_cid(value);
    };
    let text = |k: &str| {
        value
            .get(k)
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string()
    };
    let claim = claim_domain::UnsignedClaim {
        subject: text("subject"),
        predicate: text("predicate"),
        object: text("object"),
        evidence: value
            .get("evidence")
            .and_then(|v| v.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|e| e.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default(),
        confidence: value
            .get("confidence")
            .and_then(claim_domain::Confidence::from_wire)
            .unwrap_or_else(|| claim_domain::Confidence::from_basis_points(-1)),
        author_did: claim_domain::Did(text("author")),
        composed_at: text("composedAt"),
        references: Vec::new(),
        reason: Some(reason.to_string()),
    };
    let bytes = claim_domain::canonicalize(&claim).expect("canonicalize a claim value");
    claim_domain::compute_cid(&bytes).0
}

// =============================================================================
// Then steps — the three searches, the answers and the logs
// =============================================================================

/// The result rows of one search, as JSON text, so a name can be looked for
/// ANYWHERE in it — subject, object, evidence, reference or record path.
fn results_of(live: &LiveIndex, dimension: &str, value: &str) -> String {
    let (status, body, _) = live.public_search(dimension, value);
    assert_eq!(
        status, 200,
        "the index answered a {dimension} search\n{body}"
    );
    let answer: serde_json::Value = serde_json::from_str(&body).expect("a search response is JSON");
    let results = answer["results"].clone();
    assert!(
        results.is_array(),
        "a {dimension} search answers with results: {body}"
    );
    results.to_string()
}

/// The three searches a person can run about `claim`: by its subject, by its
/// object, and by its author.
fn answers_about(live: &LiveIndex, author: Author, claim: Claim) -> Vec<(String, String)> {
    [
        ("subject", claim.subject.to_string()),
        ("object", claim.object()),
        ("contributor", author.did().to_string()),
    ]
    .into_iter()
    .map(|(dimension, value)| (dimension.to_string(), results_of(live, dimension, &value)))
    .collect()
}

/// THEN nobody can reach `repo`'s name: no answer about `claim` carries it,
/// and no line the index logged carries it. `why` names the case.
fn nobody_can_reach(
    live: &LiveIndex,
    author: Author,
    claim: Claim,
    repo: Repo,
    why: &str,
) -> Failures {
    let mut failures = Failures::new();
    let needle = repo.name.to_ascii_lowercase();
    for (dimension, results) in answers_about(live, author, claim) {
        failures.check(!results.to_ascii_lowercase().contains(&needle), || {
            format!(
                "WHAT: a {dimension} search answers with `{}`.\n\
                 WHY: {why} — ADR-016 D9 lets the index serve a claim about a repo \
                 only while GitHub calls that repo public under that exact name, so \
                 no private, missing or renamed repo may ever be reachable here.\n\
                 HOW: the pass must ask GitHub about every repo a claim names \
                 (subject, object, evidence, reason) and index the claim only on a \
                 PUBLIC answer.\nThe answer was: {results}",
                repo.full_name()
            )
        });
    }
    failures.extend(no_log_line_names(live, repo, why));
    failures
}

/// THEN no line the index logged names `repo` (ADR-016 D3/D8: a log line says
/// how many rows went, never a name).
fn no_log_line_names(live: &LiveIndex, repo: Repo, why: &str) -> Failures {
    let mut failures = Failures::new();
    let logs = live.dump();
    failures.check(
        !logs
            .to_ascii_lowercase()
            .contains(&repo.name.to_ascii_lowercase()),
        || {
            format!(
                "WHAT: the index logged the name `{}`.\n\
                 WHY: {why} — a log line of this path says how many rows were \
                 deleted, never a name (ADR-016 D8), so a reader of the logs cannot \
                 learn a private repo's name.\nHOW: leave every repo name out of the \
                 events of the pass.\n{logs}",
                repo.full_name()
            )
        },
    );
    failures
}

/// THEN a person reaches `claim` by all three searches.
fn anyone_can_reach(live: &LiveIndex, author: Author, claim: Claim, repo: Repo) -> Failures {
    let mut failures = Failures::new();
    for (dimension, results) in answers_about(live, author, claim) {
        failures.check(
            results
                .to_ascii_lowercase()
                .contains(&repo.name.to_ascii_lowercase()),
            || {
                format!(
                    "WHAT: a {dimension} search does not answer with the public repo \
                     `{}`.\nWHY: ADR-016 D9 removes only what GitHub does not call \
                     public; a repo GitHub calls public keeps its claims.\n\
                     HOW: index the claim whose repos GitHub confirmed.\nThe answer \
                     was: {results}",
                    repo.full_name()
                )
            },
        );
    }
    failures
}

/// THEN a person reaches a claim that names no repo (an account claim).
fn anyone_can_reach_the_account_claim(live: &LiveIndex, author: Author, claim: Claim) -> Failures {
    let mut failures = Failures::new();
    for (dimension, results) in answers_about(live, author, claim) {
        failures.check(results.contains(claim.subject), || {
            format!(
                "WHAT: a {dimension} search does not answer with `{}`, a claim that \
                 names no repo.\nWHY: ADR-016 D2 asks GitHub about repos only, and \
                 a pass whose GitHub request failed still reads the accounts (D9, \
                 settled 2026-12-31).\nHOW: ask GitHub only about the repos a claim \
                 names, and index the rest as before.\nThe answer was: {results}",
                claim.subject
            )
        });
    }
    failures
}

/// THEN the pass's token reached neither an answer nor a log line.
fn the_token_never_showed(live: &LiveIndex, body: &str) -> Failures {
    let mut failures = Failures::new();
    failures.check(!body.contains(PASS_TOKEN), || {
        format!(
            "WHAT: an answer of the index carries the pass's GitHub token.\n\
             WHY: anybody who reads it can spend its budget.\n\
             HOW: never write the token into an answer.\n{body}"
        )
    });
    let logs = live.dump();
    failures.check(!logs.contains(PASS_TOKEN), || {
        format!(
            "WHAT: the index logged the pass's GitHub token.\n\
             WHY: the logs are read by the operator and shipped off the host.\n\
             HOW: never write the token into an event.\n{logs}"
        )
    });
    failures
}

/// The pass events that report a deletion of repo claims: any event but the
/// ADR-082 author purge that says how many claims went.
fn repo_claim_deletions(live: &LiveIndex) -> Vec<serde_json::Value> {
    live.events()
        .into_iter()
        .filter(|e| e["event"] != AUTHOR_PURGED)
        .filter(|e| e.get(CLAIMS_REMOVED).and_then(|c| c.as_u64()).unwrap_or(0) >= 1)
        .collect()
}

// =============================================================================
// In: a claim about a public repo
// =============================================================================

/// A named guard: the gate takes nothing away from a public repo. It passes
/// today (the index asks GitHub nothing) and must keep passing after P3.
#[test]
fn a_claim_about_a_public_repo_is_indexed() {
    let world = IndexerWorld::configured_with(&[Author::Priya]);
    world.publishes_self_attested(Author::Priya, &[BEACON_REPRODUCIBLE]);
    let github = given_github_holds(&[BEACON]);
    let live = given_the_index_is_live(&world, &github, &[Author::Priya]);

    when_the_timer_fires(&live);

    let mut failures = anyone_can_reach(&live, Author::Priya, BEACON_REPRODUCIBLE, BEACON);
    let (_, body, _) = live.public_search("object", &BEACON_REPRODUCIBLE.object());
    failures.extend(the_token_never_showed(&live, &body));
    failures.report();
}

/// A named guard: a claim that names no repo at all (ADR-016 D2: a GitHub
/// account is public) is served exactly as it is today.
#[test]
fn a_claim_that_names_no_repo_is_indexed_as_before() {
    let world = IndexerWorld::configured_with(&[Author::Priya]);
    world.publishes_self_attested(Author::Priya, &[ABOUT_AN_ACCOUNT]);
    let github = given_github_holds(&[BEACON]);
    let live = given_the_index_is_live(&world, &github, &[Author::Priya]);

    when_the_timer_fires(&live);

    anyone_can_reach_the_account_claim(&live, Author::Priya, ABOUT_AN_ACCOUNT).report();
}

// =============================================================================
// Out: every answer that is not "public under this exact name"
// =============================================================================

/// One pass, one answer per repo: the five shapes of ADR-016 D8 that are not
/// "public, same name", beside one repo that is public. Every row is read the
/// same three ways, and every row is reported.
#[test]
fn a_claim_about_a_repo_github_does_not_call_public_is_never_indexed() {
    let world = IndexerWorld::configured_with(&[Author::Priya]);
    world.publishes_self_attested(
        Author::Priya,
        &[
            BEACON_REPRODUCIBLE,
            TIDEWELL_TEST_DRIVEN,
            SUNK_MEMORY_SAFETY,
            CURIO_DOCUMENTATION,
            VAULT_SEMVER,
            MYSTERY_LOCAL_FIRST,
        ],
    );
    let github = given_github_holds(&[BEACON, TIDEWELL, SUNK, CURIO, VAULT, MYSTERY]);
    github.make_private_in_graphql(TIDEWELL.owner, TIDEWELL.name);
    github.remove_repo(SUNK.owner, SUNK.name);
    github.rename_repo(CURIO.owner, CURIO.name, CURIO_RENAMED.name);
    github.set_graphql_visibility(VAULT.owner, VAULT.name, "INTERNAL");
    github.omit_graphql_visibility_fields(MYSTERY.owner, MYSTERY.name);
    let live = given_the_index_is_live(&world, &github, &[Author::Priya]);

    when_the_timer_fires(&live);

    let mut failures = Failures::new();
    for (repo, claim, why) in [
        (
            TIDEWELL,
            TIDEWELL_TEST_DRIVEN,
            "GitHub calls the repo private",
        ),
        (SUNK, SUNK_MEMORY_SAFETY, "GitHub answers NOT_FOUND"),
        (
            CURIO,
            CURIO_DOCUMENTATION,
            "the repo now has another name, so nothing is public under this one",
        ),
        (
            VAULT,
            VAULT_SEMVER,
            "visibility is INTERNAL, which is not PUBLIC",
        ),
        (
            MYSTERY,
            MYSTERY_LOCAL_FIRST,
            "the answer carries neither visibility nor isPrivate",
        ),
    ] {
        failures.extend(nobody_can_reach(&live, Author::Priya, claim, repo, why));
    }
    failures.extend(anyone_can_reach(
        &live,
        Author::Priya,
        BEACON_REPRODUCIBLE,
        BEACON,
    ));
    failures.report();
}

/// A name in disguise is still the name (ADR-016 §3). One claim per spelling
/// of the SAME private repo; none of them may be reachable.
#[test]
fn a_private_repos_name_in_disguise_is_still_its_name() {
    const DISGUISES: [(&str, &str); 7] = [
        ("github:orchardlabs/tidewell", "the plain reference"),
        ("GitHub:OrchardLabs/Tidewell", "another letter case"),
        ("github:orchardlabs%2Ftidewell", "an encoded slash"),
        (
            "github:orchardlabs%252Ftidewell",
            "an encoded encoded slash",
        ),
        (
            "https://github.com/orchardlabs/tidewell",
            "the repo's address",
        ),
        (
            "HTTPS://GitHub.com/orchardlabs/tidewell.git",
            "the address to clone",
        ),
        (
            "github.com/orchardlabs/tidewell/tree/main",
            "a link into the repo",
        ),
    ];

    let world = IndexerWorld::configured_with(&[Author::Priya]);
    let claims: Vec<Claim> = DISGUISES
        .iter()
        .enumerate()
        .map(|(i, (subject, _))| Claim {
            subject,
            philosophy: "test-driven",
            basis_points: 6000 + i as i64,
        })
        .collect();
    world.publishes_self_attested(Author::Priya, &claims);
    let github = given_github_holds(&[TIDEWELL]);
    github.make_private_in_graphql(TIDEWELL.owner, TIDEWELL.name);
    let live = given_the_index_is_live(&world, &github, &[Author::Priya]);

    when_the_timer_fires(&live);

    let mut failures = Failures::new();
    for (claim, (_, disguise)) in claims.iter().zip(DISGUISES) {
        failures.extend(nobody_can_reach(
            &live,
            Author::Priya,
            *claim,
            TIDEWELL,
            &format!("the claim names the private repo as {disguise}"),
        ));
    }
    failures.report();
}

/// The subject is a public repo; the private name is in one of the other
/// texts an answer carries (ADR-016 D2 reads them all). The object row is
/// read by the object the claim really carries — the private repo's address —
/// not by the philosophy the other rows use.
#[test]
fn a_claim_that_names_a_private_repo_only_in_another_text_is_never_indexed() {
    let world = IndexerWorld::configured_with(&[Author::Priya]);
    let address = format!("https://github.com/{}", TIDEWELL.full_name());

    // Its evidence links to the private repo.
    let in_evidence = Claim {
        philosophy: "reproducible-builds",
        ..BEACON_REPRODUCIBLE
    };
    let link = address.clone();
    given_published_with_texts(&world, Author::Priya, in_evidence, move |value| {
        value["evidence"] = serde_json::json!([link]);
    });

    // Its object IS the private repo's address.
    let in_object = Claim {
        philosophy: "documentation-first",
        ..BEACON_REPRODUCIBLE
    };
    let object_text = address.clone();
    given_published_with_texts(&world, Author::Priya, in_object, move |value| {
        value["object"] = serde_json::json!(object_text);
    });

    // Its reason explains itself by naming the private repo.
    let in_reason = Claim {
        philosophy: "memory-safety",
        ..BEACON_REPRODUCIBLE
    };
    let reason_text = format!("it reuses {address}");
    given_published_with_texts(&world, Author::Priya, in_reason, move |value| {
        value["reason"] = serde_json::json!(reason_text);
    });

    let github = given_github_holds(&[BEACON, TIDEWELL]);
    github.make_private_in_graphql(TIDEWELL.owner, TIDEWELL.name);
    let live = given_the_index_is_live(&world, &github, &[Author::Priya]);

    when_the_timer_fires(&live);

    let mut failures = Failures::new();
    for (claim, text) in [
        (in_reason, "reason"),
        (in_evidence, "evidence"),
        (in_object, "object"),
    ] {
        failures.extend(nobody_can_reach(
            &live,
            Author::Priya,
            claim,
            TIDEWELL,
            &format!("the claim's {text} names the private repo"),
        ));
    }
    // The object row's own object is the address, so it is searched by that.
    let by_its_object = results_of(&live, "object", &address);
    failures.check(
        !by_its_object
            .to_ascii_lowercase()
            .contains(&TIDEWELL.name.to_ascii_lowercase()),
        || {
            format!(
                "WHAT: a search for the object `{address}` answers with `{}`.\n\
                 WHY: the object is one of the texts ADR-016 D2 reads, and it names \
                 a repo GitHub calls private.\nHOW: read the claim's own object, \
                 not only its subject.\nThe answer was: {by_its_object}",
                TIDEWELL.full_name()
            )
        },
    );
    failures.report();
}

// =============================================================================
// Deletion between two passes (I-PUB-2)
// =============================================================================

/// The owner's words: *if it gets changed to private then data should be
/// deleted from the index*. One repo turns private; another author's repo
/// does not.
#[test]
fn a_repo_that_turns_private_between_two_passes_loses_its_claims_while_another_repos_stay() {
    let world = IndexerWorld::configured_with(&[Author::Priya, Author::Tomas]);
    world.publishes_self_attested(Author::Priya, &[TIDEWELL_TEST_DRIVEN, BEACON_REPRODUCIBLE]);
    world.publishes_self_attested(Author::Tomas, &[SANDPIPER_DEPENDENCY_PINNING]);
    let github = given_github_holds(&[BEACON, TIDEWELL, SANDPIPER]);
    let live = given_the_index_is_live(&world, &github, &[Author::Priya, Author::Tomas]);
    when_the_timer_fires(&live);
    anyone_can_reach(&live, Author::Priya, TIDEWELL_TEST_DRIVEN, TIDEWELL).report();

    github.make_private_in_graphql(TIDEWELL.owner, TIDEWELL.name);
    when_the_timer_fires(&live);

    let mut failures = nobody_can_reach(
        &live,
        Author::Priya,
        TIDEWELL_TEST_DRIVEN,
        TIDEWELL,
        "the repo was made private between the two passes",
    );
    failures.extend(anyone_can_reach(
        &live,
        Author::Priya,
        BEACON_REPRODUCIBLE,
        BEACON,
    ));
    failures.extend(anyone_can_reach(
        &live,
        Author::Tomas,
        SANDPIPER_DEPENDENCY_PINNING,
        SANDPIPER,
    ));
    failures.report();
}

/// The owner's words: *also auto delete renamed repos that are orphaned*.
/// GitHub serves the repo under its new name; nothing is public under the old
/// one, so what the index holds under the old name goes (ADR-016 D8/D9).
#[test]
fn a_claim_under_a_renamed_repos_old_name_is_deleted() {
    let world = IndexerWorld::configured_with(&[Author::Priya]);
    world.publishes_self_attested(Author::Priya, &[CURIO_DOCUMENTATION, BEACON_REPRODUCIBLE]);
    let github = given_github_holds(&[BEACON, CURIO]);
    let live = given_the_index_is_live(&world, &github, &[Author::Priya]);
    when_the_timer_fires(&live);
    anyone_can_reach(&live, Author::Priya, CURIO_DOCUMENTATION, CURIO).report();

    github.rename_repo(CURIO.owner, CURIO.name, CURIO_RENAMED.name);
    when_the_timer_fires(&live);

    let mut failures = nobody_can_reach(
        &live,
        Author::Priya,
        CURIO_DOCUMENTATION,
        CURIO,
        "the repo was renamed, so nothing is public under the old name",
    );
    failures.extend(anyone_can_reach(
        &live,
        Author::Priya,
        BEACON_REPRODUCIBLE,
        BEACON,
    ));
    failures.report();
}

/// A name taken over by ANOTHER repo (D9, settled 2026-12-31: *a reused name:
/// the old claims stay out*). The name's row records GitHub's `repo_id` and
/// the time of the pass that saw the new one; from then on a claim about the
/// name is indexed only if it was composed after that time, so the pass that
/// deleted the old claims does not take them in again from the account. An
/// author who means the new repo can publish again.
#[test]
fn a_name_taken_over_by_another_repo_keeps_the_old_claims_out_and_takes_a_new_one() {
    let world = IndexerWorld::configured_with(&[Author::Priya]);
    // The old repo's claim, composed long before any takeover.
    given_published_with_texts(&world, Author::Priya, RELIC_REPRODUCIBLE, |value| {
        value["composedAt"] = serde_json::json!(LONG_BEFORE);
    });
    world.publishes_self_attested(Author::Priya, &[BEACON_REPRODUCIBLE]);
    let github = given_github_holds(&[BEACON, RELIC]);
    let live = at_offset(&world, &github, 0);
    when_the_timer_fires(&live);
    anyone_can_reach(&live, Author::Priya, RELIC_REPRODUCIBLE, RELIC).report();
    let deletions_before = repo_claim_deletions(&live).len();

    // The repo is gone, and another public repo takes the same owner/name.
    // The fake gives a new repo its own id, so the name now answers with
    // another `repo_id`.
    github.remove_repo(RELIC.owner, RELIC.name);
    github.put_repo(RELIC.owner, GithubRepo::owned(RELIC.name));
    when_the_timer_fires(&live);

    let mut failures = Failures::new();
    let deletions = repo_claim_deletions(&live);
    failures.check(deletions.len() > deletions_before, || {
        format!(
            "WHAT: no pass event reports a deleted claim after another repo took \
             the name `{}`.\n\
             WHY: ADR-016 D9 (settled 2026-12-31) remembers GitHub's repo_id per \
             name, and another repo_id means the old claims are deleted; D8 has \
             the pass say how many rows went.\n\
             HOW: compare the remembered repo_id with the answer, delete what \
             belongs to the old one, and report the count (never a name).\n{}",
            RELIC.full_name(),
            live.dump()
        )
    });
    failures.extend(nobody_can_reach(
        &live,
        Author::Priya,
        RELIC_REPRODUCIBLE,
        RELIC,
        "another repo took the name, so the old repo's claim is deleted",
    ));

    // The record is still in her account, and one more pass must not take it
    // back in: it was composed before the pass that saw the new repo.
    when_the_timer_fires(&live);
    failures.extend(nobody_can_reach(
        &live,
        Author::Priya,
        RELIC_REPRODUCIBLE,
        RELIC,
        "a claim composed before the takeover stays out, pass after pass",
    ));
    failures.extend(anyone_can_reach(
        &live,
        Author::Priya,
        BEACON_REPRODUCIBLE,
        BEACON,
    ));
    // One process holds the index file.
    live.stop();

    // She publishes again, meaning the repo that holds the name now: composed
    // after the pass that saw it, so the next pass indexes it.
    let after_the_takeover =
        (Utc::now() + chrono::Duration::seconds(1)).to_rfc3339_opts(SecondsFormat::Secs, true);
    given_published_with_texts(&world, Author::Priya, RELIC_TEST_DRIVEN, move |value| {
        value["composedAt"] = serde_json::json!(after_the_takeover);
    });
    let later = at_offset(&world, &github, AN_HOUR_SECS);
    when_the_timer_fires(&later);

    failures.extend(anyone_can_reach(
        &later,
        Author::Priya,
        RELIC_TEST_DRIVEN,
        RELIC,
    ));
    failures.report();
}

// =============================================================================
// No answer: nothing is deleted, nothing new about a repo is added, and the
// accounts are still read
// =============================================================================

/// Every way GitHub can fail to answer (ADR-016 D8, last two rows). Each row
/// gets its own index, because a deletion cannot be undone: what the first
/// pass indexed stays, a claim about a repo nobody could confirm is not
/// added, and a claim that names no repo is still indexed (D9, settled:
/// *a pass whose GitHub request failed still reads the accounts*).
#[test]
fn an_answer_github_cannot_give_deletes_nothing_and_adds_no_new_repo_claim() {
    #[derive(Clone, Copy)]
    enum Trouble {
        Silent,
        TokenRefused,
        WithoutTheFields,
        ControlRepoMissing,
        ControlRepoNotPublic,
        GraphqlTrouble(GraphqlTrouble),
    }

    let rows = [
        (Trouble::Silent, "GitHub answers nothing at all"),
        (Trouble::TokenRefused, "GitHub refuses the token"),
        (
            Trouble::WithoutTheFields,
            "GitHub answers without visibility and isPrivate",
        ),
        (
            Trouble::ControlRepoMissing,
            "the control repo comes back NOT_FOUND",
        ),
        (
            Trouble::ControlRepoNotPublic,
            "the control repo is not called public",
        ),
        (
            Trouble::GraphqlTrouble(GraphqlTrouble::Unavailable),
            "GitHub's GraphQL endpoint is down",
        ),
        (
            Trouble::GraphqlTrouble(GraphqlTrouble::RateLimited),
            "the GraphQL budget is spent",
        ),
        (
            Trouble::GraphqlTrouble(GraphqlTrouble::NullRepository),
            "GitHub answers a bare null with no error",
        ),
    ];

    let mut failures = Failures::new();
    for (trouble, why) in rows {
        let world = IndexerWorld::configured_with(&[Author::Priya, Author::Tomas]);
        world.publishes_self_attested(Author::Priya, &[BEACON_REPRODUCIBLE]);
        let github = given_github_holds(&[BEACON, SANDPIPER]);
        let live = given_the_index_is_live(&world, &github, &[Author::Priya, Author::Tomas]);
        when_the_timer_fires(&live);
        failures.extend(anyone_can_reach(
            &live,
            Author::Priya,
            BEACON_REPRODUCIBLE,
            BEACON,
        ));

        // Tomás publishes two claims while GitHub is in trouble: one names his
        // repo, which nobody can confirm, and one names an account only.
        world.publishes_self_attested(
            Author::Tomas,
            &[SANDPIPER_DEPENDENCY_PINNING, ALSO_ABOUT_AN_ACCOUNT],
        );
        match trouble {
            Trouble::Silent => github.set_offline(true),
            Trouble::TokenRefused => github.reject_token(true),
            Trouble::WithoutTheFields => {
                github.omit_graphql_visibility_fields(BEACON.owner, BEACON.name);
                github.omit_graphql_visibility_fields(SANDPIPER.owner, SANDPIPER.name);
            }
            Trouble::ControlRepoMissing => github.set_control_repo(ControlRepo::Missing),
            Trouble::ControlRepoNotPublic => github.set_control_repo(ControlRepo::NotPublic),
            Trouble::GraphqlTrouble(t) => github.set_graphql_trouble(Some(t)),
        }
        live.timer_fires();

        failures.extend(anyone_can_reach(
            &live,
            Author::Priya,
            BEACON_REPRODUCIBLE,
            BEACON,
        ));
        failures.extend(nobody_can_reach(
            &live,
            Author::Tomas,
            SANDPIPER_DEPENDENCY_PINNING,
            SANDPIPER,
            &format!("{why}, so no repo is confirmed and no new claim about one is indexed"),
        ));
        failures.extend(anyone_can_reach_the_account_claim(
            &live,
            Author::Tomas,
            ALSO_ABOUT_AN_ACCOUNT,
        ));
    }
    failures.report();
}

/// A claim that waited is indexed by the pass that can confirm its repo (D9:
/// *if GitHub does not answer, the claim waits for the next pass*).
#[test]
fn a_claim_that_waited_is_indexed_when_github_answers() {
    let world = IndexerWorld::configured_with(&[Author::Priya]);
    world.publishes_self_attested(Author::Priya, &[BEACON_REPRODUCIBLE]);
    let github = given_github_holds(&[BEACON]);
    github.set_offline(true);
    let live = given_the_index_is_live(&world, &github, &[Author::Priya]);
    live.timer_fires();
    let mut failures = nobody_can_reach(
        &live,
        Author::Priya,
        BEACON_REPRODUCIBLE,
        BEACON,
        "GitHub said nothing, so the claim waits",
    );

    github.set_offline(false);
    when_the_timer_fires(&live);

    failures.extend(anyone_can_reach(
        &live,
        Author::Priya,
        BEACON_REPRODUCIBLE,
        BEACON,
    ));
    failures.report();
}

// =============================================================================
// The 24 hours, counted from the LAST confirmation
// =============================================================================

/// D9: *claims whose repo was not confirmed for 24 hours are deleted. They
/// come back at the next pass that confirms it.* The day runs from the LAST
/// confirmation, so a second confirmation moves it on.
#[test]
fn claims_unconfirmed_for_a_day_from_the_last_confirmation_are_deleted_and_come_back() {
    let world = IndexerWorld::configured_with(&[Author::Priya]);
    world.publishes_self_attested(Author::Priya, &[BEACON_REPRODUCIBLE]);
    let github = given_github_holds(&[BEACON]);

    // Confirmed at the start, and confirmed again ten hours later.
    let first = at_offset(&world, &github, 0);
    when_the_timer_fires(&first);
    anyone_can_reach(&first, Author::Priya, BEACON_REPRODUCIBLE, BEACON).report();
    first.stop();

    let ten_hours = 10 * AN_HOUR_SECS;
    let second = at_offset(&world, &github, ten_hours);
    when_the_timer_fires(&second);
    anyone_can_reach(&second, Author::Priya, BEACON_REPRODUCIBLE, BEACON).report();
    second.stop();

    // Then GitHub goes quiet. A day after the FIRST confirmation is not a day
    // after the last one, so the claim stays.
    github.set_offline(true);
    let nearly = at_offset(&world, &github, ten_hours + A_DAY_SECS - AN_HOUR_SECS);
    nearly.timer_fires();
    let mut failures = anyone_can_reach(&nearly, Author::Priya, BEACON_REPRODUCIBLE, BEACON);
    nearly.stop();

    // A day after the LAST confirmation, it goes.
    let a_day_on = at_offset(&world, &github, ten_hours + A_DAY_SECS + AN_HOUR_SECS);
    a_day_on.timer_fires();
    failures.extend(nobody_can_reach(
        &a_day_on,
        Author::Priya,
        BEACON_REPRODUCIBLE,
        BEACON,
        "the repo went a whole day without being confirmed",
    ));

    // And it comes back at the next pass that confirms the repo.
    github.set_offline(false);
    when_the_timer_fires(&a_day_on);
    failures.extend(anyone_can_reach(
        &a_day_on,
        Author::Priya,
        BEACON_REPRODUCIBLE,
        BEACON,
    ));
    failures.report();
}

/// The same index, started again with its clock `offset` seconds on. One
/// process holds the index file, so the caller stops the previous one first.
fn at_offset(world: &IndexerWorld, github: &FakeGithubAccounts, offset: u64) -> LiveIndex {
    LiveIndex::deploy(
        world,
        deployment_reading(github, &[Author::Priya])
            .setting(github_var::TEST_CLOCK_OFFSET, &offset.to_string()),
    )
}

/// D9, settled: *each pass logs how many repo names it could not confirm and
/// the age of the oldest one, never a name* — the figure the one-hour alarm
/// watches.
#[test]
fn every_pass_reports_how_many_repo_names_it_could_not_confirm_and_the_oldest_age() {
    // Both claims are Priya's: `at_offset` deploys an index that lists her.
    let world = IndexerWorld::configured_with(&[Author::Priya]);
    world.publishes_self_attested(
        Author::Priya,
        &[BEACON_REPRODUCIBLE, SANDPIPER_DEPENDENCY_PINNING],
    );
    let github = given_github_holds(&[BEACON, SANDPIPER]);

    let confirmed = at_offset(&world, &github, 0);
    when_the_timer_fires(&confirmed);
    let mut failures = Failures::new();
    failures.extend(reports_unconfirmed(&confirmed, 0, 0));
    confirmed.stop();

    // GitHub goes quiet for an hour: two names, the oldest an hour old.
    github.set_offline(true);
    let an_hour_on = at_offset(&world, &github, AN_HOUR_SECS);
    an_hour_on.timer_fires();
    failures.extend(reports_unconfirmed(&an_hour_on, 2, AN_HOUR_SECS));
    failures.extend(no_log_line_names(
        &an_hour_on,
        BEACON,
        "the figure is a count and an age, never a name",
    ));
    failures.extend(no_log_line_names(
        &an_hour_on,
        SANDPIPER,
        "the figure is a count and an age, never a name",
    ));
    failures.report();
}

/// THEN the last pass reported exactly `count` unconfirmed repo names, and an
/// oldest age of at least `oldest_age_secs` (zero when `count` is zero).
fn reports_unconfirmed(live: &LiveIndex, count: u64, oldest_age_secs: u64) -> Failures {
    let mut failures = Failures::new();
    let reports = live.await_events_named(unconfirmed_event::NAME, DEADLINE);
    let Some(last) = reports.last().cloned() else {
        failures.check(false, || {
            format!(
                "WHAT: no pass wrote `{}`.\n\
                 WHY: ADR-016 D9 (settled 2026-12-31) gives the one-hour alarm a \
                 figure to watch: how many repo names the pass could not confirm, \
                 and the age of the oldest.\n\
                 HOW: emit `{}` once per pass with `{}` and `{}`, and no name.\n{}",
                unconfirmed_event::NAME,
                unconfirmed_event::NAME,
                unconfirmed_event::COUNT,
                unconfirmed_event::OLDEST_AGE,
                live.dump()
            )
        });
        return failures;
    };
    let reported = last[unconfirmed_event::COUNT].as_u64();
    failures.check(reported == Some(count), || {
        format!(
            "WHAT: the pass reported `{}` = {reported:?}, not {count}.\n\
             WHY: the alarm counts the repo names a pass could not confirm.\n\
             HOW: count the names this pass asked about and did not get a PUBLIC \
             answer for.\n{last}",
            unconfirmed_event::COUNT
        )
    });
    let age = last[unconfirmed_event::OLDEST_AGE].as_u64();
    failures.check(
        age.map(|seen| {
            if count == 0 {
                seen == 0
            } else {
                seen >= oldest_age_secs
            }
        }) == Some(true),
        || {
            format!(
                "WHAT: the pass reported `{}` = {age:?}, not {} or more.\n\
                 WHY: the age is counted from when the oldest unconfirmed name was \
                 last confirmed public (D9, settled), and it is what tells a blip \
                 from an outage.\nHOW: keep the last confirmation per name and \
                 report the oldest age.\n{last}",
                unconfirmed_event::OLDEST_AGE,
                if count == 0 { 0 } else { oldest_age_secs }
            )
        },
    );
    failures
}

// =============================================================================
// No token configured (D9, settled: that is "GitHub does not answer")
// =============================================================================

/// D9, settled: *no token configured is "GitHub does not answer". The indexer
/// starts and runs, adds no repo claim, says so in the log, and the 24-hour
/// rule applies.*
#[test]
fn an_index_with_no_github_token_runs_and_serves_no_claim_about_a_repo() {
    let world = IndexerWorld::configured_with(&[Author::Priya]);
    world.publishes_self_attested(Author::Priya, &[BEACON_REPRODUCIBLE, ABOUT_AN_ACCOUNT]);
    let github = given_github_holds(&[BEACON]);
    let live = LiveIndex::deploy(
        &world,
        with_no_way_out(Deployment::listing(&dids(&[Author::Priya])))
            .setting(github_var::API_BASE, github.base_url()),
    );

    when_the_timer_fires(&live);

    let mut failures = nobody_can_reach(
        &live,
        Author::Priya,
        BEACON_REPRODUCIBLE,
        BEACON,
        "the index has no GitHub token, so GitHub does not answer",
    );
    failures.extend(anyone_can_reach_the_account_claim(
        &live,
        Author::Priya,
        ABOUT_AN_ACCOUNT,
    ));
    let logs = live.dump();
    failures.check(logs.to_ascii_lowercase().contains("token"), || {
        format!(
            "WHAT: nothing in the log says the GitHub token is missing.\n\
             WHY: D9 (settled 2026-12-31) has the indexer run without one and SAY \
             so, otherwise an operator sees an index that quietly serves no repo \
             claim.\nHOW: write one event when the token is not configured, naming \
             no repo.\n{logs}"
        )
    });
    failures.extend(no_log_line_names(
        &live,
        BEACON,
        "the missing-token line names no repo",
    ));
    failures.report();
}
