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
