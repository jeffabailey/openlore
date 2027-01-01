//! The claim index on Lambda, slice P3 (ADR-016 D9, and the list settled on
//! 2026-12-31): *older versions of the file are deleted by the pass itself,
//! once the new file is stored, and only after a pass that deleted a claim. A
//! claim about a repo that must not show is worth more than a rollback copy,
//! so here this rule goes before the retention of ADR-090. If that deletion
//! fails, the pass fails and says so, and the next pass tries again.*
//!
//! A deleted claim that stays readable in an older version of the object is
//! not deleted: an operator restore, or anybody who can read a version, gets
//! the private repo's claims back. The index object has no read gate, so the
//! only observation is the bucket's own version history and the order of the
//! requests it saw.
//!
//! Driving port: the real pass function of `openlore-indexer-lambda`,
//! invoked by its schedule, over the fake versioned bucket
//! (`FakeIndexBucket`, the double every scale-to-zero suite uses). There is
//! no process-level seam for a Lambda pass, so this is read at the object
//! port.
//!
//! The record rule (D9, settled 2026-12-31): the index file records when a
//! pass last deleted a claim, in the same write; `last-pass.json` records the
//! last time the older versions were deleted after that. Missing, unreadable
//! or older means delete again, also in a pass that deleted no claim itself.
//! Losing that record costs one more deletion, never a kept copy.
//!
//! The deleting pass here is the one deletion the pass already does — an
//! author the operator removed from the DID list (ADR-082). ADR-016 D9 puts
//! the repo deletions of D8 on the same path, so the rule holds for both, and
//! the ADR-082 purge contract itself is unchanged.
#![cfg(unix)]

#[path = "../common/state_delta.rs"]
mod state_delta;

#[path = "support/indexer_lambda.rs"]
mod indexer_lambda;

use std::time::Duration;

use serde_json::Value;

use indexer_lambda::claims::*;
use indexer_lambda::*;

/// How many versions of the index object the bucket still holds.
fn versions_held(world: &LambdaWorld) -> usize {
    world.bucket.versions().len()
}

/// Where the bucket saw each request of this kind, in order.
fn request_positions(world: &LambdaWorld, kind: BucketRequest) -> Vec<usize> {
    world
        .bucket
        .requests()
        .into_iter()
        .enumerate()
        .filter(|(_, seen)| *seen == kind)
        .map(|(at, _)| at)
        .collect()
}

/// After a pass that deletes a claim, nothing older is left to read — and the
/// new file was stored first, so a failed deletion can never lose the index.
#[test]
fn a_pass_that_deletes_a_claim_leaves_no_older_version_of_the_index() {
    let world = LambdaWorld::listing(&[Author::Priya, Author::Dmitri]);
    world.publishes(Author::Priya, &[CARGO_PIN_REPRODUCIBLE_BUILDS]);
    world.publishes(Author::Dmitri, &[FERRITE_REPRODUCIBLE_BUILDS]);
    world.given_a_pass_published_the_index();
    assert_eq!(versions_held(&world), 1, "one version to start from");
    world.operator_lists(&[Author::Priya]);
    let pass = world.cold_pass_instance();

    let run = pass.schedule_fires();

    run.assert_exit(Exit::Completed);
    assert!(
        run.published(),
        "the deleting pass published: {}",
        run.dump()
    );
    let held = versions_held(&world);
    assert_eq!(
        held,
        1,
        "WHAT: the bucket still holds {held} versions of the index after a pass \
         that deleted a claim.\n\
         WHY: ADR-016 D9 deletes the older versions after such a pass, because a \
         claim that is still readable in an older version — by a restore, or by \
         anybody who can read a version — is not deleted at all.\n\
         HOW: after the publish of a pass that deleted a claim, delete every \
         older version of the index object.\n{}",
        run.dump()
    );
    // The surviving version IS this pass's own file, byte for byte.
    let local = std::fs::read(pass.scratch.join("index.duckdb")).expect("the closed file");
    assert_eq!(
        world.bucket.current().expect("an object").bytes,
        local,
        "the version that survived is the file this pass wrote"
    );
    // Stored first, deleted after: the order the settled rule names.
    let published = request_positions(&world, BucketRequest::Publish);
    let deleted = request_positions(&world, BucketRequest::DeleteOlderVersions);
    assert!(
        deleted
            .first()
            .zip(published.last())
            .is_some_and(|(deleted_at, published_at)| deleted_at > published_at),
        "WHAT: the older versions were not deleted after the new file was stored \
         (publishes at {published:?}, deletions at {deleted:?}).\n\
         WHY: the settled rule deletes them ONCE the new file is stored, so a \
         failure cannot leave the bucket with nothing to serve.\n\
         HOW: publish, then delete.\n{:?}",
        world.bucket.requests()
    );
}

/// A pass that deletes nothing leaves the history alone: the 7-day
/// noncurrent window of ADR-090 §2 is how the index is rolled back. This does
/// not clash with the record rule (D9, settled: delete again when the second
/// record is missing, unreadable or older than the first): this index never
/// had a claim deleted, so there is no recorded deletion and nothing to
/// delete.
#[test]
fn a_pass_that_deletes_nothing_keeps_the_older_versions() {
    let world = LambdaWorld::listing(&[Author::Priya]);
    world.publishes(Author::Priya, &[CARGO_PIN_REPRODUCIBLE_BUILDS]);
    world.given_a_pass_published_the_index();
    world.publishes(Author::Priya, &[CARGO_PIN_TEST_DRIVEN]);

    let run = world.cold_pass_instance().schedule_fires();

    run.assert_exit(Exit::Completed);
    assert!(run.published(), "the pass published: {}", run.dump());
    let held = versions_held(&world);
    assert_eq!(
        held,
        2,
        "WHAT: the bucket holds {held} versions after a pass that deleted \
         nothing.\n\
         WHY: ADR-090 §2 keeps noncurrent versions for 7 days, which is how an \
         index is rolled back; only a pass that DELETED a claim clears them \
         (ADR-016 D9).\n\
         HOW: delete older versions only after a deleting pass.\n{}",
        run.dump()
    );
    assert_eq!(
        request_positions(&world, BucketRequest::DeleteOlderVersions),
        Vec::<usize>::new(),
        "a pass that deleted nothing asks for no deletion"
    );
}

/// The deletion fails, so the pass fails and says so; the next pass finishes
/// it, even though that pass deletes no claim of its own.
#[test]
fn a_failed_deletion_of_older_versions_fails_the_pass_and_the_next_one_finishes_it() {
    let world = LambdaWorld::listing(&[Author::Priya, Author::Dmitri]);
    world.publishes(Author::Priya, &[CARGO_PIN_REPRODUCIBLE_BUILDS]);
    world.publishes(Author::Dmitri, &[FERRITE_REPRODUCIBLE_BUILDS]);
    world.given_a_pass_published_the_index();
    world.operator_lists(&[Author::Priya]);
    world
        .bucket
        .has_trouble(ObjectTrouble::OlderVersionsCannotBeDeleted);

    let failed = world.cold_pass_instance().schedule_fires();

    let summary = failed.assert_exit(Exit::Failed);
    assert!(
        summary["cause"].is_string(),
        "WHAT: the pass whose version deletion failed did not fail with a named \
         cause.\n\
         WHY: the settled rule says the pass fails and says so, otherwise an \
         older version keeps a deleted claim readable and nobody knows.\n\
         HOW: fail the pass with its own cause when the deletion fails.\n{}",
        failed.dump()
    );

    // The next pass deletes no claim of its own, and still finishes the job.
    world.bucket.recovers();
    let next = world.cold_pass_instance().schedule_fires();

    let held = versions_held(&world);
    assert_eq!(
        held,
        1,
        "WHAT: the bucket still holds {held} versions after the next pass.\n\
         WHY: the settled rule has the next pass try the deletion again, so a \
         deleted claim does not stay readable in an older version until \
         something else happens to delete a claim.\n\
         HOW: remember that older versions are still to be deleted, and do it on \
         the next pass.\n{}",
        next.dump()
    );
}

/// The deletion was done, then its record in `last-pass.json` is lost: the
/// next pass deletes the older versions again (D9, settled: *losing the
/// second record costs one more deletion, never a kept copy*).
#[test]
fn a_lost_record_of_the_deletion_makes_the_next_pass_delete_the_older_versions_again() {
    let world = LambdaWorld::listing(&[Author::Priya, Author::Dmitri]);
    world.publishes(Author::Priya, &[CARGO_PIN_REPRODUCIBLE_BUILDS]);
    world.publishes(Author::Dmitri, &[FERRITE_REPRODUCIBLE_BUILDS]);
    world.given_a_pass_published_the_index();
    world.operator_lists(&[Author::Priya]);
    world
        .cold_pass_instance()
        .schedule_fires()
        .assert_exit(Exit::Completed);
    let deletions_before = request_positions(&world, BucketRequest::DeleteOlderVersions).len();

    // The record of that deletion cannot be read any more, and the next pass
    // publishes a new version because Priya published another claim. It
    // deletes no claim of its own.
    world.bucket.last_pass_cannot_be_read();
    world.publishes(Author::Priya, &[CARGO_PIN_TEST_DRIVEN]);

    let next = world.cold_pass_instance().schedule_fires();

    let deletions = request_positions(&world, BucketRequest::DeleteOlderVersions).len();
    assert!(
        deletions > deletions_before,
        "WHAT: the next pass asked for no deletion of the older versions \
         ({deletions_before} before, {deletions} after).\n\
         WHY: D9 (settled 2026-12-31) has the pass delete again when the record \
         of the last deletion is missing, unreadable or older than the index's \
         own record of its last claim deletion.\n\
         HOW: compare the two records at every pass, and delete when the second \
         does not cover the first.\n{}",
        next.dump()
    );
    let held = versions_held(&world);
    assert_eq!(
        held,
        1,
        "WHAT: the bucket holds {held} versions after that pass.\n\
         WHY: a claim deleted earlier must not stay readable in an older \
         version because one record was lost.\n\
         HOW: delete the older versions again, then record it.\n{}",
        next.dump()
    );
}

// =============================================================================
// The token the pass reads for the gate (ADR-016 D9: *the pass needs a GitHub
// token … read from SSM*, and settled: *on Lambda the token is read from SSM
// when the pass starts, never from the function's configuration*)
// =============================================================================

/// A claim that names no repo at all (ADR-016 D2: a GitHub account is
/// public), so the gate leaves it as it is.
const ABOUT_AN_ACCOUNT: Claim = Claim {
    subject: "github:priyaraman",
    philosophy: "local-first",
    basis_points: 5200,
};

/// A GitHub of this scenario's own, which calls every repo public and records
/// the token each request carried.
fn a_github_of_its_own(world: &LambdaWorld) -> openlore_test_support::FakeGithubAccounts {
    let github =
        openlore_test_support::FakeGithubAccounts::start(Vec::new()).answering_every_repo_public();
    world.setting(GATE_API_BASE_VAR, github.base_url());
    github
}

/// A GitHub that holds this one repo, and nothing else, so the scenario can
/// make it private (ADR-016 D8).
fn a_github_holding(
    world: &LambdaWorld,
    owner: &str,
    name: &str,
) -> openlore_test_support::FakeGithubAccounts {
    let github = openlore_test_support::FakeGithubAccounts::start(vec![
        openlore_test_support::GithubAccount::new(owner, 9_001)
            .repo(openlore_test_support::GithubRepo::owned(name)),
    ]);
    world.setting(GATE_API_BASE_VAR, github.base_url());
    github
}

/// Where a GitHub read goes when a scenario takes GitHub away: a port nothing
/// listens on, so nothing can reach the real github.com.
const DEAD_GITHUB: &str = "http://127.0.0.1:1";

/// The gate's own clock, in the only way a test can move it: the debug-only
/// offset seam. The record and the object still carry the world's clock, so a
/// scenario about an age moves both together.
const GATE_CLOCK_OFFSET: &str = "OPENLORE_INDEXER_TEST_CLOCK_OFFSET_SECS";

/// GIVEN/WHEN `by` has passed for the whole world: the pass record's clock and
/// the gate's own.
fn everything_ages(world: &LambdaWorld, by: Duration, total: &mut Duration) {
    world.time_passes(by);
    *total += by;
    world.setting(GATE_CLOCK_OFFSET, &total.as_secs().to_string());
}

/// The subjects a search for `philosophy` answers with.
fn subjects_found(world: &LambdaWorld, philosophy: &str) -> Vec<String> {
    let reply = world.cold_search_instance().maria_searches(philosophy);
    assert_eq!(reply.status, 200, "the search was answered");
    let answer: Value = serde_json::from_slice(&reply.body).expect("a search answer");
    answer["results"]
        .as_array()
        .expect("results")
        .iter()
        .filter_map(|row| row["subject"].as_str().map(str::to_string))
        .collect()
}

/// A1: the pass reads the token at its start, once per pass, and the token the
/// operator saved last is the one GitHub receives.
#[test]
fn every_pass_reads_the_token_once_and_sends_the_one_the_operator_saved_last() {
    let world = LambdaWorld::listing(&[Author::Priya]);
    world.publishes(Author::Priya, &[CARGO_PIN_REPRODUCIBLE_BUILDS]);
    let github = a_github_of_its_own(&world);
    world.gate_token.saves("gate-token-of-the-first-pass");

    world
        .cold_pass_instance()
        .schedule_fires()
        .assert_exit(Exit::Completed);

    assert_eq!(world.gate_token.reads(), 1, "read once in the pass");
    assert!(
        github.saw_token("gate-token-of-the-first-pass"),
        "WHAT: GitHub did not receive the token the operator saved.\n\
         WHY: ADR-016 D9 gives the pass a token of its own to read public repos \
         with; a gate that asks GitHub without it is throttled as an anonymous \
         caller and confirms nothing.\n\
         HOW: send the token the pass read as the request's Authorization.\n\
         Tokens seen: {:?}",
        github.tokens_seen()
    );

    // The operator replaces it; the next pass sends the new one.
    world.gate_token.saves("gate-token-of-the-second-pass");
    world
        .cold_pass_instance()
        .schedule_fires()
        .assert_exit(Exit::Completed);

    assert_eq!(
        world.gate_token.reads(),
        2,
        "read once per pass, not cached"
    );
    assert!(
        github.saw_token("gate-token-of-the-second-pass"),
        "WHAT: GitHub still receives the replaced token.\n\
         WHY: the token is read from the parameter store at the start of EVERY \
         pass (D9, settled), so rotating it needs no deploy.\n\
         HOW: read the parameter each pass and use what it holds.\n\
         Tokens seen: {:?}",
        github.tokens_seen()
    );
}

/// A2: no readable token is "GitHub does not answer" (D9, settled): the pass
/// completes, adds no claim about a repo, keeps the claims that name none, and
/// says so in the log.
#[test]
fn a_pass_with_no_readable_token_completes_and_adds_no_claim_about_a_repo() {
    let world = LambdaWorld::listing(&[Author::Priya]);
    world.publishes(
        Author::Priya,
        &[CARGO_PIN_REPRODUCIBLE_BUILDS, ABOUT_AN_ACCOUNT],
    );
    let _github = a_github_of_its_own(&world);
    world.gate_token.cannot_be_read();

    let run = world.cold_pass_instance().schedule_fires();

    run.assert_exit(Exit::Completed);
    let about_a_repo = subjects_found(&world, CARGO_PIN_REPRODUCIBLE_BUILDS.philosophy);
    assert!(
        !about_a_repo.contains(&CARGO_PIN_REPRODUCIBLE_BUILDS.subject.to_string()),
        "WHAT: a claim about a repo was indexed with no token to confirm it.\n\
         WHY: no token is GitHub not answering (D9, settled), and an unconfirmed \
         repo never reaches the index.\nHOW: add no repo claim when the token \
         cannot be read.\nFound: {about_a_repo:?}"
    );
    let about_an_account = subjects_found(&world, ABOUT_AN_ACCOUNT.philosophy);
    assert!(
        about_an_account.contains(&ABOUT_AN_ACCOUNT.subject.to_string()),
        "WHAT: a claim that names no repo was dropped as well.\n\
         WHY: the gate asks GitHub about repos only; a pass that cannot reach \
         GitHub still reads the accounts (D9, settled).\n\
         HOW: index the claims that name no repo as before.\nFound: \
         {about_an_account:?}"
    );
    assert!(
        !named(&run.events, "indexer.ingest.github_token_missing").is_empty(),
        "WHAT: the pass did not write `indexer.ingest.github_token_missing`.\n\
         WHY: D9 (settled) has the indexer run without a token and SAY so, \
         otherwise an operator sees an index that quietly serves no repo claim.\n\
         HOW: write that event in every pass that found no token (once per ask \
         of the gate is how the pass does it).\n{}",
        run.dump()
    );
}

/// A3: the token's own text is in no event, no pass record and no answer
/// (D9, settled: *the token reaches no log line and no answer*).
#[test]
fn the_tokens_text_is_in_no_event_no_record_and_no_answer() {
    const SECRET: &str = "github_pat_lambda_gate_secret_00000000000000000000";
    let world = LambdaWorld::listing(&[Author::Priya]);
    world.publishes(Author::Priya, &[CARGO_PIN_REPRODUCIBLE_BUILDS]);
    let _github = a_github_of_its_own(&world);
    world.gate_token.saves(SECRET);

    let run = world.cold_pass_instance().schedule_fires();

    run.assert_exit(Exit::Completed);
    let events = world.events.raw().join("\n");
    assert!(
        !events.contains(SECRET),
        "an event carries the token:\n{events}"
    );
    let record = serde_json::to_string(&world.bucket.last_pass().map(|last| last.pass_id))
        .unwrap_or_default();
    assert!(
        !record.contains(SECRET),
        "the pass record carries the token"
    );
    let reply = world
        .cold_search_instance()
        .maria_searches(CARGO_PIN_REPRODUCIBLE_BUILDS.philosophy);
    let answer = String::from_utf8_lossy(&reply.body);
    assert!(
        !answer.contains(SECRET),
        "WHAT: an answer of the index carries the pass's token.\n\
         WHY: anybody who reads it can spend its budget.\n\
         HOW: never write the token anywhere but the request to GitHub.\n{answer}"
    );
    assert!(
        !run.dump().contains(SECRET),
        "the pass's own output carries the token"
    );
}

// =============================================================================
// A quiet index keeps its repo claims (D9: the 24 hours, and what a pass
// publishes)
// =============================================================================

/// A4: a quiet pass publishes once the stored confirmation is an hour old, and
/// not before, so a quiet index carries fresh confirmations and a short GitHub
/// outage removes nothing.
#[test]
fn a_quiet_pass_publishes_an_hour_after_the_stored_confirmation_and_not_before() {
    let world = LambdaWorld::listing(&[Author::Priya]);
    world.publishes(Author::Priya, &[CARGO_PIN_REPRODUCIBLE_BUILDS]);
    let _github = a_github_of_its_own(&world);
    world.given_a_pass_published_the_index();

    // 59 minutes later nothing has changed and nothing is stale.
    let mut aged = Duration::ZERO;
    everything_ages(&world, Duration::from_secs(59 * 60), &mut aged);
    let quiet = world.cold_pass_instance().schedule_fires();
    quiet.assert_exit(Exit::Completed);
    assert!(
        !quiet.published(),
        "WHAT: a pass published 59 minutes after the stored confirmation.\n\
         WHY: a publish that changes nothing costs a version and a round trip; \
         the confirmation is refreshed on the object only once it is an hour \
         old.\nHOW: publish when the memory changed or the refreshed \
         confirmation is an hour or more old.\n{}",
        quiet.dump()
    );

    // An hour after that stored confirmation, it goes out.
    everything_ages(&world, Duration::from_secs(2 * 60), &mut aged);
    let refreshing = world.cold_pass_instance().schedule_fires();
    refreshing.assert_exit(Exit::Completed);
    assert!(
        refreshing.published(),
        "WHAT: an hour-old confirmation was not published.\n\
         WHY: a quiet index must carry fresh confirmations, or the 24-hour rule \
         of D9 would delete its claims after a day of quiet.\n\
         HOW: publish when the refreshed confirmation is an hour or more old.\n{}",
        refreshing.dump()
    );

    // The consequence: many quiet passes, then a short outage, and the claim
    // is still there.
    for _ in 0..4 {
        everything_ages(&world, Duration::from_secs(60 * 60), &mut aged);
        world.cold_pass_instance().schedule_fires();
    }
    world.setting(GATE_API_BASE_VAR, DEAD_GITHUB);
    everything_ages(&world, Duration::from_secs(15 * 60), &mut aged);
    let outage = world.cold_pass_instance().schedule_fires();
    outage.assert_exit(Exit::Completed);

    let found = subjects_found(&world, CARGO_PIN_REPRODUCIBLE_BUILDS.philosophy);
    assert!(
        found.contains(&CARGO_PIN_REPRODUCIBLE_BUILDS.subject.to_string()),
        "WHAT: a short GitHub outage removed a claim from a quiet index.\n\
         WHY: the 24 hours of D9 run from the last confirmation, and a quiet \
         pass stores a fresh one, so an outage of minutes removes nothing.\n\
         HOW: store the confirmation the pass made, so the next pass counts \
         from it.\nFound: {found:?}\n{}",
        outage.dump()
    );
}

// =============================================================================
// Deleting older versions: only after a publish that carries the deletion
// =============================================================================

/// A5: a pass that published nothing deletes no older version — neither when
/// its publish failed nor when it lost the race.
#[test]
fn a_pass_that_published_nothing_deletes_no_older_version() {
    for trouble in ["the publish failed", "another writer won"] {
        let world = LambdaWorld::listing(&[Author::Priya, Author::Dmitri]);
        world.publishes(Author::Priya, &[CARGO_PIN_REPRODUCIBLE_BUILDS]);
        world.publishes(Author::Dmitri, &[FERRITE_REPRODUCIBLE_BUILDS]);
        let _github = a_github_of_its_own(&world);
        world.given_a_pass_published_the_index();
        world.operator_lists(&[Author::Priya]);
        match trouble {
            "the publish failed" => world.bucket.has_trouble(ObjectTrouble::PublishFails),
            _ => world.bucket.another_writer_publishes_during_the_next_pass(),
        }

        let run = world.cold_pass_instance().schedule_fires();

        run.assert_exit(Exit::Failed);
        assert!(!run.published(), "{trouble}: {}", run.dump());
        assert_eq!(
            request_positions(&world, BucketRequest::DeleteOlderVersions),
            Vec::<usize>::new(),
            "WHAT: older versions were deleted although nothing was published \
             ({trouble}).\n\
             WHY: D9 (settled) deletes them ONCE the new file is stored; a \
             deletion without that store would leave the index without the \
             version that holds the deletion.\n\
             HOW: delete only after a publish of this pass succeeded.\n{}",
            run.dump()
        );
    }
}

/// A6, the part the retry scenarios do not cover: once the deletion is done
/// and recorded, a later pass with nothing to delete does not delete again —
/// the recorded value is carried forward.
#[test]
fn a_later_pass_with_nothing_to_delete_does_not_delete_again() {
    let world = LambdaWorld::listing(&[Author::Priya, Author::Dmitri]);
    world.publishes(Author::Priya, &[CARGO_PIN_REPRODUCIBLE_BUILDS]);
    world.publishes(Author::Dmitri, &[FERRITE_REPRODUCIBLE_BUILDS]);
    let _github = a_github_of_its_own(&world);
    world.given_a_pass_published_the_index();
    world.operator_lists(&[Author::Priya]);
    world
        .cold_pass_instance()
        .schedule_fires()
        .assert_exit(Exit::Completed);
    let after_the_deletion = request_positions(&world, BucketRequest::DeleteOlderVersions).len();
    assert_eq!(after_the_deletion, 1, "the deleting pass deleted once");

    // A pass that publishes for another reason, with no claim deleted.
    world.publishes(Author::Priya, &[CARGO_PIN_TEST_DRIVEN]);
    let later = world.cold_pass_instance().schedule_fires();

    later.assert_exit(Exit::Completed);
    assert!(
        later.published(),
        "the later pass published: {}",
        later.dump()
    );
    assert_eq!(
        request_positions(&world, BucketRequest::DeleteOlderVersions).len(),
        after_the_deletion,
        "WHAT: the later pass deleted the older versions again.\n\
         WHY: the record of the last deletion is carried forward (D9, settled), \
         so a pass that deleted no claim and finds the record in order leaves \
         the rollback copies alone (ADR-090 §2).\n\
         HOW: compare the index's own deletion value with the record, and act \
         only when they differ.\n{}",
        later.dump()
    );
}

/// A7: after a repo turns private, its claim is in the current object no more,
/// and there is no older version left that could still hold it.
#[test]
fn a_claim_about_a_repo_that_turned_private_is_in_no_version_of_the_index() {
    let world = LambdaWorld::listing(&[Author::Priya]);
    world.publishes(Author::Priya, &[CARGO_PIN_REPRODUCIBLE_BUILDS]);
    let github = a_github_holding(&world, "priyaraman", "cargo-pin");
    world.given_a_pass_published_the_index();
    assert!(
        subjects_found(&world, CARGO_PIN_REPRODUCIBLE_BUILDS.philosophy)
            .contains(&CARGO_PIN_REPRODUCIBLE_BUILDS.subject.to_string()),
        "the claim about the public repo is there to begin with"
    );

    github.make_private_in_graphql("priyaraman", "cargo-pin");
    let run = world.cold_pass_instance().schedule_fires();

    run.assert_exit(Exit::Completed);
    let found = subjects_found(&world, CARGO_PIN_REPRODUCIBLE_BUILDS.philosophy);
    assert!(
        !found.contains(&CARGO_PIN_REPRODUCIBLE_BUILDS.subject.to_string()),
        "WHAT: the claim about the repo that turned private is still served.\n\
         WHY: I-PUB-2 deletes what OpenLore holds under a name GitHub does not \
         call public.\nHOW: delete the claim in the pass that sees it.\n\
         Found: {found:?}\n{}",
        run.dump()
    );
    let held = versions_held(&world);
    assert_eq!(
        held,
        1,
        "WHAT: the bucket holds {held} versions after the claim was deleted, so \
         an older one can still be read.\n\
         WHY: D9 deletes the older versions after a pass that deleted a claim: \
         a claim readable in an older version is not deleted.\n\
         HOW: delete the older versions in that pass.\n{}",
        run.dump()
    );
}

/// A pass that fails its deletion of a repo's claims must not record the name
/// as settled: the next pass has to try the deletion again (ADR-016 D8/D9,
/// settled 2026-12-31). Two rows, one table: another repo took the name, and
/// the repo turned private.
///
/// The defect it guards (`row_after` in `appview-domain/src/repo_gate.rs`): the
/// row carrying the new `repo_id` written although the deletion had failed. The
/// next pass then sees nothing to do, and the old claims stay for ever.
///
/// Needs the `repo_purge_fails` fault token; until the indexer's configuration
/// knows it, a run of this scenario refuses at startup (BROKEN), which is not
/// the RED this scenario is about.
#[test]
fn a_failed_deletion_of_a_repos_claims_is_finished_by_the_next_pass_and_stays_done() {
    for taken_away in ["another repo took the name", "the repo turned private"] {
        let world = LambdaWorld::listing(&[Author::Priya]);
        world.publishes(Author::Priya, &[CARGO_PIN_REPRODUCIBLE_BUILDS]);
        let github = a_github_holding(&world, "priyaraman", "cargo-pin");
        world.given_a_pass_published_the_index();
        assert!(
            subjects_found(&world, CARGO_PIN_REPRODUCIBLE_BUILDS.philosophy)
                .contains(&CARGO_PIN_REPRODUCIBLE_BUILDS.subject.to_string()),
            "{taken_away}: the claim about the public repo is there to begin with"
        );

        match taken_away {
            "another repo took the name" => {
                github.remove_repo("priyaraman", "cargo-pin");
                github.put_repo(
                    "priyaraman",
                    openlore_test_support::GithubRepo::owned("cargo-pin"),
                );
            }
            _ => github.make_private_in_graphql("priyaraman", "cargo-pin"),
        }

        // Pass 1: the deletion fails, so the pass does not report success.
        world.with_fault(Fault::RepoPurgeFails);
        let failed = world.cold_pass_instance().schedule_fires();
        failed.assert_exit(Exit::Failed);
        let after_a_failed_deletion =
            subjects_found(&world, CARGO_PIN_REPRODUCIBLE_BUILDS.philosophy);
        assert!(
            after_a_failed_deletion.contains(&CARGO_PIN_REPRODUCIBLE_BUILDS.subject.to_string()),
            "{taken_away}: the claim is still there, because the deletion \
             failed; this row's point is what the NEXT pass does.\nFound: \
             {after_a_failed_deletion:?}"
        );

        // Pass 2: the deletion works, and it is tried again although no new
        // answer of GitHub changed.
        world.without_a_fault();
        let finishing = world.cold_pass_instance().schedule_fires();
        finishing.assert_exit(Exit::Completed);
        let found = subjects_found(&world, CARGO_PIN_REPRODUCIBLE_BUILDS.philosophy);
        assert!(
            !found.contains(&CARGO_PIN_REPRODUCIBLE_BUILDS.subject.to_string()),
            "WHAT: the pass after a failed deletion left the old claims in the \
             index ({taken_away}).\n\
             WHY: a pass that could not delete them must not record the name as \
             settled, or the claims stay for ever behind a row that says there \
             is nothing to do (ADR-016 D8/D9, settled).\n\
             HOW: write the row only after the deletion went through.\n\
             Found: {found:?}\n{}",
            finishing.dump()
        );
        let held = versions_held(&world);
        assert_eq!(
            held,
            1,
            "WHAT: the bucket holds {held} versions after the claims were \
             deleted ({taken_away}), so an older one can still be read.\n\
             WHY: D9 deletes the older versions after a pass that deleted a \
             claim.\nHOW: delete them in that pass.\n{}",
            finishing.dump()
        );

        // Pass 3: they do not come back, and nothing is deleted twice.
        let deletions_so_far = request_positions(&world, BucketRequest::DeleteOlderVersions).len();
        let later = world.cold_pass_instance().schedule_fires();
        later.assert_exit(Exit::Completed);
        let back = subjects_found(&world, CARGO_PIN_REPRODUCIBLE_BUILDS.philosophy);
        assert!(
            !back.contains(&CARGO_PIN_REPRODUCIBLE_BUILDS.subject.to_string()),
            "WHAT: a later pass indexed the old claims again ({taken_away}).\n\
             WHY: a name another repo took keeps the old claims out, and a repo \
             GitHub does not call public is never indexed (I-PUB-1/2).\n\
             HOW: keep the deletion's own record, so a later pass adds \
             nothing.\nFound: {back:?}\n{}",
            later.dump()
        );
        assert_eq!(
            request_positions(&world, BucketRequest::DeleteOlderVersions).len(),
            deletions_so_far,
            "WHAT: the later pass deleted the older versions again \
             ({taken_away}).\n\
             WHY: the record of the last deletion is carried forward, so a pass \
             that deleted no claim leaves the rollback copies alone (D9, \
             settled; ADR-090 §2).\nHOW: compare the index's own deletion value \
             with the record.\n{}",
            later.dump()
        );
    }
}
