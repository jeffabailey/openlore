//! The claim index on Lambda, slice P3 (ADR-016 D9, last line): *the index
//! file is kept in a versioned bucket. After a pass that deletes a claim,
//! older versions of the file are deleted too.*
//!
//! A deleted claim that stays readable in an older version of the object is
//! not deleted: an operator restore, or anybody who can read a version, gets
//! the private repo's claims back. The index object has no read gate, so the
//! only observation is the bucket's own version history.
//!
//! Driving port: the real pass function of `openlore-indexer-lambda`,
//! invoked by its schedule, over the fake versioned bucket (`FakeIndexBucket`,
//! the same double every scale-to-zero suite uses). There is no process-level
//! seam for a Lambda pass, so this is read at the object port.
//!
//! The deleting pass here is the one deletion the pass already does — an
//! author the operator removed from the DID list (ADR-082). ADR-016 D9 puts
//! the repo deletions of D8 on the same path, so the rule holds for both.
#![cfg(unix)]

#[path = "../common/state_delta.rs"]
mod state_delta;

#[path = "support/indexer_lambda.rs"]
mod indexer_lambda;

use indexer_lambda::claims::*;
use indexer_lambda::*;

/// Every version the bucket still holds, newest last.
fn versions_held(world: &LambdaWorld) -> usize {
    world.bucket.versions().len()
}

/// After a pass that deletes a claim, nothing older is left to read.
#[test]
fn a_pass_that_deletes_a_claim_leaves_no_older_version_of_the_index() {
    let world = LambdaWorld::listing(&[Author::Priya, Author::Dmitri]);
    world.publishes(Author::Priya, &[CARGO_PIN_REPRODUCIBLE_BUILDS]);
    world.publishes(Author::Dmitri, &[FERRITE_REPRODUCIBLE_BUILDS]);
    world.given_a_pass_published_the_index();
    assert_eq!(versions_held(&world), 1, "one version to start from");
    world.operator_lists(&[Author::Priya]);

    let run = world.cold_pass_instance().schedule_fires();

    run.assert_exit(Exit::Completed);
    assert!(
        run.published(),
        "the deleting pass published: {}",
        run.dump()
    );
    assert_eq!(
        versions_held(&world),
        1,
        "WHAT: the bucket still holds {} versions of the index after a pass that \
         deleted a claim.\n\
         WHY: ADR-016 D9 deletes the older versions after such a pass, because a \
         claim that is still readable in an older version — by a restore, or by \
         anybody who can read a version — is not deleted at all.\n\
         HOW: after a publish that followed a deletion, delete the noncurrent \
         versions of the index object.\n{}",
        versions_held(&world),
        run.dump()
    );
}

/// A pass that deletes nothing leaves the history alone: the 7-day
/// noncurrent window of ADR-090 §2 is how the index is rolled back.
#[test]
fn a_pass_that_deletes_nothing_keeps_the_older_versions() {
    let world = LambdaWorld::listing(&[Author::Priya]);
    world.publishes(Author::Priya, &[CARGO_PIN_REPRODUCIBLE_BUILDS]);
    world.given_a_pass_published_the_index();
    world.publishes(Author::Priya, &[CARGO_PIN_TEST_DRIVEN]);

    let run = world.cold_pass_instance().schedule_fires();

    run.assert_exit(Exit::Completed);
    assert!(run.published(), "the pass published: {}", run.dump());
    assert_eq!(
        versions_held(&world),
        2,
        "WHAT: the bucket holds {} versions after a pass that deleted nothing.\n\
         WHY: ADR-090 §2 keeps noncurrent versions for 7 days, which is how an \
         index is rolled back; only a pass that DELETED a claim clears them \
         (ADR-016 D9).\n\
         HOW: delete older versions only after a deleting pass.\n{}",
        versions_held(&world),
        run.dump()
    );
}
