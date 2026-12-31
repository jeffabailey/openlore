//! The claim index and the public-repo gate, slice P3 (ADR-016 D9, I-PUB-1/2).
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
//! Slice P1 (the gate) and P2 (deletion in the app) own the app's pages;
//! `review_app_public_repo_gate.rs` and `review_app_repo_deletion.rs` hold
//! those laws. Nothing here reads a page.
#![cfg(unix)]

use crate::indexer_live;
use crate::indexer_network;

use std::time::Duration;

use indexer_live::journey::dids;
use indexer_live::{assert_one_summary_matching, Deployment, LiveIndex, PassExit};
use indexer_network::{recomputed_cid, self_attested_value, Author, Claim, IndexerWorld};
use openlore_test_support::{
    ControlRepo, FakeGithubAccounts, GithubAccount, GithubRepo, GraphqlTrouble,
};

// =============================================================================
// What the pass needs to reach GitHub (ADR-016 D9)
// =============================================================================

/// The configuration the indexer does not have yet. The review app names its
/// own GitHub settings `OPENLORE_GITHUB_API_BASE` (the `adapter-github` seam)
/// and keeps the server token in its secrets directory as `github-token`. The
/// indexer has no secrets directory and names every setting of its own
/// `OPENLORE_INDEXER_*`, so these follow that family. A scenario sets BOTH
/// these and the adapter's own seam, so no scenario here fails over the
/// choice of a name alone.
mod github_var {
    /// The GitHub base address the pass asks (proposed).
    pub const API_BASE: &str = "OPENLORE_INDEXER_GITHUB_API_BASE";
    /// The token the pass sends, read from SSM in production (proposed).
    pub const TOKEN: &str = "OPENLORE_INDEXER_GITHUB_TOKEN";
    /// The seam `adapter-github` already reads, set to the same values.
    pub const ADAPTER_API_BASE: &str = "OPENLORE_GITHUB_API_BASE";
    pub const ADAPTER_TOKEN: &str = "GITHUB_TOKEN";
    /// TEST-ONLY (proposed, debug builds only, beside
    /// `OPENLORE_INDEXER_TEST_FAULT`): how far the index's own clock is moved
    /// on, so the 24-hour rule of D9 can be observed in a test.
    pub const TEST_CLOCK_OFFSET: &str = "OPENLORE_INDEXER_TEST_CLOCK_OFFSET_SECS";
}

/// The pass's own fine-grained token (public repos, no permissions). It must
/// never reach a log line or an answer, so every scenario looks for it.
const PASS_TOKEN: &str = "github_pat_indexergatefixture_0000000000000000000000";

/// A day, the span after which an unconfirmed repo's claims go (D9).
const A_DAY: Duration = Duration::from_secs(24 * 60 * 60);

/// How long a scenario waits for something it expects to happen.
const DEADLINE: Duration = Duration::from_secs(10);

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
/// A claim about a GitHub ACCOUNT: it names no repo at all (ADR-016 D2), so
/// the gate leaves it exactly as it is today.
const ABOUT_AN_ACCOUNT: Claim = Claim {
    subject: "github:priyaraman",
    philosophy: "local-first",
    basis_points: 5200,
};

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

fn deployment_reading(github: &FakeGithubAccounts, authors: &[Author]) -> Deployment {
    Deployment::listing(&dids(authors))
        .setting(github_var::API_BASE, github.base_url())
        .setting(github_var::ADAPTER_API_BASE, github.base_url())
        .setting(github_var::TOKEN, PASS_TOKEN)
        .setting(github_var::ADAPTER_TOKEN, PASS_TOKEN)
}

/// GIVEN one pass of the host timer ran and ended cleanly.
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

/// The result rows of the three searches a person can run about `claim`:
/// by its subject, by its object, and by its author. Returned as the JSON
/// text of each answer's `results`, so a name can be looked for ANYWHERE in
/// it — subject, object, evidence, reference or record path.
fn answers_about(live: &LiveIndex, author: Author, claim: Claim) -> Vec<(String, String)> {
    [
        ("subject", claim.subject.to_string()),
        ("object", claim.object()),
        ("contributor", author.did().to_string()),
    ]
    .into_iter()
    .map(|(dimension, value)| {
        let (status, body, _) = live.public_search(dimension, &value);
        assert_eq!(
            status, 200,
            "the index answered a {dimension} search\n{body}"
        );
        let answer: serde_json::Value =
            serde_json::from_str(&body).expect("a search response is JSON");
        let results = answer["results"].clone();
        assert!(
            results.is_array(),
            "a {dimension} search answers with results: {body}"
        );
        (dimension.to_string(), results.to_string())
    })
    .collect()
}

/// THEN nobody can reach `repo`'s name: no answer about `claim` carries it,
/// and no line the index logged carries it. `why` names the case.
fn then_nobody_can_reach(live: &LiveIndex, author: Author, claim: Claim, repo: Repo, why: &str) {
    let needle = repo.name.to_ascii_lowercase();
    for (dimension, results) in answers_about(live, author, claim) {
        assert!(
            !results.to_ascii_lowercase().contains(&needle),
            "WHAT: a {dimension} search answers with `{}`.\n\
             WHY: {why} — ADR-016 D9 lets the index serve a claim about a repo \
             only while GitHub calls that repo public under that exact name, so \
             no private, missing or renamed repo may ever be reachable here.\n\
             HOW: the pass must ask GitHub about every repo a claim names \
             (subject, object, evidence, reason) and index the claim only on a \
             PUBLIC answer.\nThe answer was: {results}",
            repo.full_name()
        );
    }
    then_no_log_line_names(live, repo, why);
}

/// THEN no line the index logged names `repo` (ADR-016 D3/D8: a log line says
/// how many rows went, never a name).
fn then_no_log_line_names(live: &LiveIndex, repo: Repo, why: &str) {
    let logs = live.dump();
    assert!(
        !logs
            .to_ascii_lowercase()
            .contains(&repo.name.to_ascii_lowercase()),
        "WHAT: the index logged the name `{}`.\n\
         WHY: {why} — a log line of this path says how many rows were deleted, \
         never a name (ADR-016 D8), so a reader of the logs cannot learn a \
         private repo's name.\nHOW: leave every repo name out of the events of \
         the pass.\n{logs}",
        repo.full_name()
    );
}

/// THEN a person reaches `claim` by all three searches.
fn then_anyone_can_reach(live: &LiveIndex, author: Author, claim: Claim, repo: Repo) {
    for (dimension, results) in answers_about(live, author, claim) {
        assert!(
            results
                .to_ascii_lowercase()
                .contains(&repo.name.to_ascii_lowercase()),
            "WHAT: a {dimension} search does not answer with the public repo `{}`.\n\
             WHY: ADR-016 D9 removes only what GitHub does not call public; a repo \
             GitHub calls public keeps its claims.\n\
             HOW: index the claim whose repos GitHub confirmed.\nThe answer was: \
             {results}",
            repo.full_name()
        );
    }
}

/// THEN the pass's token reached neither an answer nor a log line.
fn then_the_token_never_showed(live: &LiveIndex, body: &str) {
    assert!(
        !body.contains(PASS_TOKEN),
        "WHAT: an answer of the index carries the pass's GitHub token.\n\
         WHY: the token reads GitHub on OpenLore's behalf; anybody who reads it \
         can spend its budget.\nHOW: never write the token into an answer.\n{body}"
    );
    let logs = live.dump();
    assert!(
        !logs.contains(PASS_TOKEN),
        "WHAT: the index logged the pass's GitHub token.\n\
         WHY: the logs are read by the operator and shipped off the host.\n\
         HOW: never write the token into an event.\n{logs}"
    );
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

    then_anyone_can_reach(&live, Author::Priya, BEACON_REPRODUCIBLE, BEACON);
    let (_, body, _) = live.public_search("object", &BEACON_REPRODUCIBLE.object());
    then_the_token_never_showed(&live, &body);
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

    let answers = answers_about(&live, Author::Priya, ABOUT_AN_ACCOUNT);
    for (dimension, results) in answers {
        assert!(
            results.contains(ABOUT_AN_ACCOUNT.subject),
            "WHAT: a {dimension} search lost a claim that names no repo.\n\
             WHY: ADR-016 D2 asks GitHub about repos only; a claim about an \
             account names none, so the gate changes nothing for it.\n\
             HOW: ask GitHub only about the repos a claim names.\n{results}"
        );
    }
}

// =============================================================================
// Out: every answer that is not "public under this exact name"
// =============================================================================

/// One pass, one answer per repo: the five shapes of ADR-016 D8 that are not
/// "public, same name", beside one repo that is public. Every row is read the
/// same three ways.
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
        then_nobody_can_reach(&live, Author::Priya, claim, repo, why);
    }
    then_anyone_can_reach(&live, Author::Priya, BEACON_REPRODUCIBLE, BEACON);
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

    for (claim, (_, disguise)) in claims.iter().zip(DISGUISES) {
        then_nobody_can_reach(
            &live,
            Author::Priya,
            *claim,
            TIDEWELL,
            &format!("the claim names the private repo as {disguise}"),
        );
    }
}

/// The subject is a public repo; the private name is in one of the other
/// texts an answer carries (ADR-016 D2 reads them all).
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

    for (claim, text) in [
        (in_reason, "reason"),
        (in_evidence, "evidence"),
        (in_object, "object"),
    ] {
        then_nobody_can_reach(
            &live,
            Author::Priya,
            claim,
            TIDEWELL,
            &format!("the claim's {text} names the private repo"),
        );
    }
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
    then_anyone_can_reach(&live, Author::Priya, TIDEWELL_TEST_DRIVEN, TIDEWELL);

    github.make_private_in_graphql(TIDEWELL.owner, TIDEWELL.name);
    when_the_timer_fires(&live);

    then_nobody_can_reach(
        &live,
        Author::Priya,
        TIDEWELL_TEST_DRIVEN,
        TIDEWELL,
        "the repo was made private between the two passes",
    );
    then_anyone_can_reach(&live, Author::Priya, BEACON_REPRODUCIBLE, BEACON);
    then_anyone_can_reach(
        &live,
        Author::Tomas,
        SANDPIPER_DEPENDENCY_PINNING,
        SANDPIPER,
    );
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
    then_anyone_can_reach(&live, Author::Priya, CURIO_DOCUMENTATION, CURIO);

    github.rename_repo(CURIO.owner, CURIO.name, CURIO_RENAMED.name);
    when_the_timer_fires(&live);

    then_nobody_can_reach(
        &live,
        Author::Priya,
        CURIO_DOCUMENTATION,
        CURIO,
        "the repo was renamed, so nothing is public under the old name",
    );
    then_anyone_can_reach(&live, Author::Priya, BEACON_REPRODUCIBLE, BEACON);
}

// =============================================================================
// No answer: nothing is deleted, and nothing new is added
// =============================================================================

/// Every way GitHub can fail to answer (ADR-016 D8, last two rows). Each row
/// gets its own index, because a deletion cannot be undone: what the first
/// pass indexed stays, and a claim about a repo nobody could confirm is not
/// added.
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
            "the control repo rust-lang/rust comes back NOT_FOUND",
        ),
        (
            Trouble::ControlRepoNotPublic,
            "the control repo rust-lang/rust is not called public",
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

    for (trouble, why) in rows {
        let world = IndexerWorld::configured_with(&[Author::Priya, Author::Tomas]);
        world.publishes_self_attested(Author::Priya, &[BEACON_REPRODUCIBLE]);
        let github = given_github_holds(&[BEACON, SANDPIPER]);
        let live = given_the_index_is_live(&world, &github, &[Author::Priya, Author::Tomas]);
        when_the_timer_fires(&live);
        then_anyone_can_reach(&live, Author::Priya, BEACON_REPRODUCIBLE, BEACON);

        // Tomas publishes while GitHub is in trouble: nobody can confirm his
        // repo, so his claim waits instead of being indexed.
        world.publishes_self_attested(Author::Tomas, &[SANDPIPER_DEPENDENCY_PINNING]);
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

        then_anyone_can_reach(&live, Author::Priya, BEACON_REPRODUCIBLE, BEACON);
        then_nobody_can_reach(
            &live,
            Author::Tomas,
            SANDPIPER_DEPENDENCY_PINNING,
            SANDPIPER,
            &format!("{why}, so no repo is confirmed and no new claim about one is indexed"),
        );
    }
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
    then_nobody_can_reach(
        &live,
        Author::Priya,
        BEACON_REPRODUCIBLE,
        BEACON,
        "GitHub said nothing, so the claim waits",
    );

    github.set_offline(false);
    when_the_timer_fires(&live);

    then_anyone_can_reach(&live, Author::Priya, BEACON_REPRODUCIBLE, BEACON);
}

/// D9: *claims whose repo was not confirmed for 24 hours are deleted. They
/// come back at the next pass that confirms it.*
#[test]
fn claims_unconfirmed_for_a_day_are_deleted_and_come_back() {
    let world = IndexerWorld::configured_with(&[Author::Priya]);
    world.publishes_self_attested(Author::Priya, &[BEACON_REPRODUCIBLE]);
    let github = given_github_holds(&[BEACON]);
    let live = LiveIndex::deploy(
        &world,
        deployment_reading(&github, &[Author::Priya]).setting(github_var::TEST_CLOCK_OFFSET, "0"),
    );
    when_the_timer_fires(&live);
    then_anyone_can_reach(&live, Author::Priya, BEACON_REPRODUCIBLE, BEACON);
    // One process holds the index file, so the first one goes before the
    // next starts over the SAME file.
    live.stop();

    // GitHub stops answering, and a day of the index's own time goes by.
    github.set_offline(true);
    let a_day_on = LiveIndex::deploy(
        &world,
        deployment_reading(&github, &[Author::Priya])
            .setting(github_var::TEST_CLOCK_OFFSET, &A_DAY.as_secs().to_string()),
    );
    a_day_on.timer_fires();

    then_nobody_can_reach(
        &a_day_on,
        Author::Priya,
        BEACON_REPRODUCIBLE,
        BEACON,
        "the repo went a whole day without being confirmed",
    );

    github.set_offline(false);
    when_the_timer_fires(&a_day_on);

    then_anyone_can_reach(&a_day_on, Author::Priya, BEACON_REPRODUCIBLE, BEACON);
}

/// An index deployed with no GitHub token can confirm nothing, so no claim
/// that names a repo may be reachable through it. D9 says the pass NEEDS a
/// token; it does not say whether the pass refuses to start or runs and
/// confirms nothing, so this scenario asserts only what both readings
/// promise a person: not one repo claim.
#[test]
fn an_index_with_no_github_token_serves_no_claim_about_a_repo() {
    let world = IndexerWorld::configured_with(&[Author::Priya]);
    world.publishes_self_attested(Author::Priya, &[BEACON_REPRODUCIBLE]);
    let github = given_github_holds(&[BEACON]);
    let without_a_token = Deployment::listing(&dids(&[Author::Priya]))
        .setting(github_var::API_BASE, github.base_url())
        .setting(github_var::ADAPTER_API_BASE, github.base_url());

    match LiveIndex::launch(&world, without_a_token) {
        indexer_live::Startup::Refused(report) => {
            // The pass refused to start: nobody can search at all, and the
            // refusal says what is missing without naming a repo.
            assert!(
                !report.text().to_ascii_lowercase().contains(BEACON.name),
                "a refusal names no repo\n{}",
                report.dump()
            );
        }
        indexer_live::Startup::Ready(live) => {
            live.timer_fires();
            then_nobody_can_reach(
                &live,
                Author::Priya,
                BEACON_REPRODUCIBLE,
                BEACON,
                "the index has no GitHub token, so it can confirm no repo",
            );
            let _ = live.await_events_named("indexer.ingest.pass_summary", DEADLINE);
        }
    }
}
