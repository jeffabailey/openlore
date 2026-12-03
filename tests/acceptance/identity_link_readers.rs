//! github-did-identity-link — slice 2 acceptance: how every reader treats a
//! link (ADR-085 §5/§6/§8, GDL-D3/D8/D11/D12/D14, KPI-GDL-1/2/3/4).
//!
//! The rule under test: a link is an ASSOCIATION only when THIS reader's own
//! latest check is Verified and no other DID is Verified for the same account;
//! otherwise it is an ASSERTION ("claims … — not checked / proof gone"), and
//! two Verified DIDs make the account CONTESTED. A squatter can neither hijack
//! nor grief a genuine link. Links never change a weighted result, never merge
//! people, and are never inferred from a scraped bio or a rename flag.
//!
//! Strategy C: REAL `openlore` (`identity list/verify`, `infer people`,
//! `scrape github <user>`, `claim retract`, `graph query --weighted`, `search`)
//! and the REAL `openlore ui` viewer (`/score`). Peers' links arrive app-signed
//! through the unchanged `peer add`/`peer pull` path. FAKE (driven-external
//! only): `FakeGithubAccounts`, `FakeGithub` (repo scrapes), `PeerPds`,
//! `FakePds`, `FakeIdentity`, `FakeIngestServer`.
//!
//! Layer 3/4 — example-only (Mandate 9). PRIMARY Thens through driving ports;
//! the store universe is a secondary guardrail (D-e). The slice-2 review
//! scenarios IR-8c, IR-8d (B2) and IR-18b (B1) were RED and pass since the
//! review fixes; IR-12b and IR-12c (H2) held already and run as regression guards.

use crate::support;

#[allow(unused_imports)]
use support::identity_links::*;
#[allow(unused_imports)]
use support::people::*;
#[allow(unused_imports)]
use support::*;

// =============================================================================
// Association, assertion, contest (ADR-085 §5)
// =============================================================================

/// IR-1
/// ```gherkin
/// @driving_port @real-io @gdl-d11 @gdl-d14 @kpi-gdl-1 @contract-shape:pure-function
/// Scenario: Rachel's link reads as her claim until Jeff checks it himself
///   Given Jeff follows Rachel, who published a link to github "rachelk"
///   When Jeff lists linked identities
///   Then he sees "did:plc:rachel-test claims github:rachelk — not checked"
///   And GitHub was not asked anything
/// ```
#[test]
fn rachels_link_reads_as_her_claim_until_jeff_checks_it_himself() {
    let mut world = LinkWorld::with(&[RACHEL_GH]);
    bio_names(&world, RACHEL_GH, RACHEL_DID);
    given_peer_published(
        &mut world,
        Peer::Rachel,
        vec![link_spec(RACHEL_DID, RACHEL_GH)],
    );

    let listed = when_i_list(&world, None);

    assert_eq!(listed.status, 0, "{}\n{}", listed.stdout, listed.stderr);
    assert_shown(&listed, RACHEL_DID, RACHEL_GH, Shown::NotChecked);
    assert!(
        world.github_paths().is_empty(),
        "{:?}",
        world.github_paths()
    );
}

/// IR-2 (KPI-GDL-4 analog; chained on IR-1)
/// ```gherkin
/// @driving_port @real-io @gdl-d11 @gdl-d14 @kpi-gdl-4 @contract-shape:bounded-change
/// Scenario: Once Jeff has checked Rachel's link himself, it shows as her GitHub account
///   Given Jeff sees Rachel's link to github "rachelk" as not checked
///   And Rachel's GitHub bio names her DID
///   When Jeff re-checks Rachel's links
///   Then he is told github:rachelk is verified
///   And his linked identities show "did:plc:rachel-test is github:rachelk (verified today)"
/// ```
#[test]
fn once_jeff_has_checked_rachels_link_himself_it_shows_as_her_github_account() {
    let mut world = LinkWorld::with(&[RACHEL_GH]);
    bio_names(&world, RACHEL_GH, RACHEL_DID);
    given_peer_published(
        &mut world,
        Peer::Rachel,
        vec![link_spec(RACHEL_DID, RACHEL_GH)],
    );
    let before = capture_link_universe(&world.env);

    let checked = when_i_verify(&world, &["--did", RACHEL_DID]);

    assert_verify_reported(&checked, RACHEL_GH, Verdict::Verified);
    let listed = when_i_list(&world, None);
    assert_shown(&listed, RACHEL_DID, RACHEL_GH, Shown::Associated);
    assert_check_age(&listed, RACHEL_DID, RACHEL_GH, "today", false);
    assert_link_store_delta(
        &before,
        &world.env,
        &[(
            "local.identity_link_checks",
            checks_with(
                &[],
                &[CheckRow::of(RACHEL_DID, RACHEL_GH, Verdict::Verified)],
            ),
        )],
    );
}

/// IR-3 (error, squatter)
/// ```gherkin
/// @driving_port @real-io @error @gdl-d14 @h-2 @kpi-gdl-1 @contract-shape:pure-function
/// Scenario: A stranger's unchecked link to Jeff's account never displaces Jeff
///   Given Jeff linked github "jeffbailey" and it is verified
///   And Rachel published a link claiming github "jeffbailey" is her
///   When Jeff lists linked identities
///   Then he is still shown as github:jeffbailey, verified
///   And Rachel's link reads only as her unchecked claim, and the account is not contested
/// ```
#[test]
fn a_strangers_unchecked_link_to_jeffs_account_never_displaces_jeff() {
    let mut world = LinkWorld::with(&[JEFF_GH]);
    given_i_linked(&world, JEFF_GH, None);
    given_peer_published(
        &mut world,
        Peer::Rachel,
        vec![link_spec(RACHEL_DID, JEFF_GH)],
    );

    let listed = when_i_list(&world, None);

    assert_shown(&listed, MY_DID, JEFF_GH, Shown::Associated);
    assert_shown(&listed, RACHEL_DID, JEFF_GH, Shown::NotChecked);
    assert!(!listed.stdout.contains("contested"), "{}", listed.stdout);
}

/// IR-4 (error, squatter after a check; chained on IR-3)
/// ```gherkin
/// @driving_port @real-io @error @gdl-d14 @h-2 @kpi-gdl-1 @contract-shape:bounded-change
/// Scenario: A stranger's disproved link to Jeff's account never displaces Jeff
///   Given Jeff linked github "jeffbailey", whose bio names only Jeff's DID
///   And Rachel published an unchecked link claiming github "jeffbailey" is her
///   When Jeff re-checks every link
///   Then he is told Rachel's claim fails because no Bluesky profile link in the social accounts names her DID
///   And his linked identities show Rachel's link as "proof gone", Jeff still verified, nothing contested
/// ```
///
/// ADR-ADR-002: Jeff's bio proves Jeff's DID and nothing else, and the
/// account lists no Bluesky profile link, so Rachel's claim ends in the
/// actionable refusal rather than in the retired bio refusal. What this
/// scenario guards is unchanged: a stranger's failed claim never displaces
/// Jeff and never makes the account contested.
#[test]
fn a_strangers_disproved_link_to_jeffs_account_never_displaces_jeff() {
    let mut world = LinkWorld::with(&[JEFF_GH]);
    given_i_linked(&world, JEFF_GH, None);
    given_peer_published(
        &mut world,
        Peer::Rachel,
        vec![link_spec(RACHEL_DID, JEFF_GH)],
    );

    let checked = when_i_verify(&world, &[]);

    assert_verify_reported(&checked, JEFF_GH, Verdict::LinkAbsent);
    let listed = when_i_list(&world, None);
    assert_shown(
        &listed,
        RACHEL_DID,
        JEFF_GH,
        Shown::ProofGone(Verdict::LinkAbsent),
    );
    assert_shown(&listed, MY_DID, JEFF_GH, Shown::Associated);
    assert!(!listed.stdout.contains("contested"), "{}", listed.stdout);
}

/// IR-5 (edge, contested)
/// ```gherkin
/// @driving_port @real-io @edge @gdl-d14 @a-4 @contract-shape:pure-function
/// Scenario: An account whose bio names two people who both linked it reads as contested
///   Given the bio of github "jeffbailey" names both Jeff's DID and Rachel's DID
///   And both Jeff and Rachel linked github "jeffbailey"
///   And Jeff re-checked every link
///   When Jeff lists linked identities
///   Then github:jeffbailey is shown as contested, naming both DIDs, and neither as its owner
/// ```
#[test]
fn an_account_whose_bio_names_two_people_who_both_linked_it_reads_as_contested() {
    let mut world = LinkWorld::with(&[JEFF_GH]);
    given_i_linked(&world, JEFF_GH, None);
    bio_names_both(&world, JEFF_GH, MY_DID, RACHEL_DID);
    given_peer_published(
        &mut world,
        Peer::Rachel,
        vec![link_spec(RACHEL_DID, JEFF_GH)],
    );
    given_i_verified(&world, None);

    let listed = when_i_list(&world, None);

    assert_shown(&listed, MY_DID, JEFF_GH, Shown::Contested);
    assert_shown(&listed, RACHEL_DID, JEFF_GH, Shown::Contested);
}

/// IR-6 (error, third party)
/// ```gherkin
/// @driving_port @real-io @error @gdl-d3 @c-gdl-1 @kpi-gdl-1 @contract-shape:pure-function
/// Scenario: Rachel cannot link Tobias's GitHub account to Tobias
///   Given Rachel published "did:plc:tobias-test sameAs github:tobiasw"
///   And the bio of github "tobiasw" names Tobias's DID
///   And Jeff re-checked every link
///   When Jeff lists linked identities
///   Then nothing links did:plc:tobias-test to github:tobiasw
///   And GitHub was never asked about "tobiasw"
/// ```
#[test]
fn rachel_cannot_link_tobiass_github_account_to_tobias() {
    let mut world = LinkWorld::with(&[TOBIAS_GH]);
    bio_names(&world, TOBIAS_GH, TOBIAS_DID);
    given_peer_published(
        &mut world,
        Peer::Rachel,
        vec![link_spec(TOBIAS_DID, TOBIAS_GH)],
    );
    given_i_verified(&world, None);

    let listed = when_i_list(&world, None);

    assert_shown(&listed, TOBIAS_DID, TOBIAS_GH, Shown::Nothing);
    assert!(
        world.github_paths().is_empty(),
        "{:?}",
        world.github_paths()
    );
}

/// IR-7 (error, table)
/// ```gherkin
/// @driving_port @real-io @error @adr-084-3 @n-4 @kpi-gdl-1 @contract-shape:pure-function
/// Scenario Outline: A link record with a flaw never links anyone
///   Given Rachel published a link to github "rachelk" whose <flaw>
///   And Rachel's GitHub bio names her DID
///   And Jeff re-checked every link
///   When Jeff lists linked identities
///   Then nothing links did:plc:rachel-test to github:rachelk, and GitHub was never asked
///   Examples:
///     | flaw                                              |
///     | profile page names another login                  |
///     | account number is missing                         |
///     | account number appears twice                      |
///     | object is a repository, not a GitHub user         |
///     | predicate is "SameAs" rather than "sameAs"        |
/// ```
#[test]
fn a_link_record_with_a_flaw_never_links_anyone() {
    for flaw in LinkFlaw::ALL {
        let mut world = LinkWorld::with(&[RACHEL_GH]);
        bio_names(&world, RACHEL_GH, RACHEL_DID);
        given_peer_published(
            &mut world,
            Peer::Rachel,
            vec![flawed_link_spec(RACHEL_DID, RACHEL_GH, flaw)],
        );
        given_i_verified(&world, None);

        let listed = when_i_list(&world, None);

        assert_eq!(
            listed.status, 0,
            "[{flaw:?}] {}\n{}",
            listed.stdout, listed.stderr
        );
        assert_shown_in(
            &format!("{flaw:?}"),
            &listed,
            RACHEL_DID,
            RACHEL_GH,
            Shown::Nothing,
        );
        assert!(
            world.github_paths().is_empty(),
            "[{flaw:?}] GitHub must not be asked: {:?}",
            world.github_paths()
        );
    }
}

/// IR-8a (edge, lifecycle)
/// ```gherkin
/// @driving_port @real-io @edge @gdl-d5 @adr-060 @c2a @contract-shape:bounded-change
/// Scenario: A link Jeff retracted no longer shows among his identities
///   Given Jeff linked github "jeffbailey"
///   And Jeff retracted the link
///   When Jeff lists linked identities
///   Then nothing links him to github:jeffbailey
/// ```
#[test]
fn a_link_jeff_retracted_no_longer_shows_among_his_identities() {
    let world = LinkWorld::with(&[JEFF_GH]);
    let cid = given_i_linked(&world, JEFF_GH, None);
    given_i_retracted(&world.env, &cid);

    let listed = when_i_list(&world, None);

    assert_eq!(listed.status, 0, "{}\n{}", listed.stdout, listed.stderr);
    assert_shown(&listed, MY_DID, JEFF_GH, Shown::Nothing);
}

/// IR-8b (edge, lifecycle)
/// ```gherkin
/// @driving_port @real-io @edge @gdl-d5 @c2b @contract-shape:unbounded-preservation
/// Scenario: A link Jeff retracted is no longer re-checked
///   Given Jeff linked github "jeffbailey" and retracted the link
///   When Jeff re-checks his links
///   Then he is told there are no identity links to verify, and GitHub was not asked
/// ```
#[test]
fn a_link_jeff_retracted_is_no_longer_rechecked() {
    let world = LinkWorld::with(&[JEFF_GH]);
    let cid = given_i_linked(&world, JEFF_GH, None);
    given_i_retracted(&world.env, &cid);
    let asked_before = world.github_paths().len();
    let before = capture_link_universe(&world.env);

    let checked = when_i_verify(&world, &[]);

    assert_eq!(checked.status, 0, "{}\n{}", checked.stdout, checked.stderr);
    assert!(
        checked.stdout.contains("No identity links to verify"),
        "{}",
        checked.stdout
    );
    assert!(world.github_paths_since(asked_before).is_empty());
    assert_link_store_unchanged(&before, &world.env);
}

/// IR-8c (error, lifecycle — slice-2 review B2)
/// ```gherkin
/// @driving_port @real-io @error @gdl-d5 @adr-060 @c2a @review-b2 @contract-shape:unbounded-preservation
/// Scenario: A link its peer author retracted no longer shows or is re-checked
///   Given Jeff follows Rachel, who published a link to github "rachelk" that her bio proves
///   And Rachel retracted that link, and Jeff pulled her claims again
///   When Jeff lists linked identities
///   Then nothing links did:plc:rachel-test to github:rachelk
///   And when Jeff re-checks his links he is told there are none to verify
///   And GitHub was not asked anything, and nothing was recorded
/// ```
#[test]
fn a_link_its_peer_author_retracted_no_longer_shows_or_is_rechecked() {
    let mut world = LinkWorld::with(&[RACHEL_GH]);
    bio_names(&world, RACHEL_GH, RACHEL_DID);
    let link = link_spec(RACHEL_DID, RACHEL_GH);
    let cids = given_peer_published(&mut world, Peer::Rachel, vec![link.clone()]);
    given_peer_published(
        &mut world,
        Peer::Rachel,
        vec![peer_retraction_of(&link, &cids[0])],
    );
    let before = capture_link_universe(&world.env);

    let listed = when_i_list(&world, None);

    assert_eq!(listed.status, 0, "{}\n{}", listed.stdout, listed.stderr);
    assert_shown(&listed, RACHEL_DID, RACHEL_GH, Shown::Nothing);
    let checked = when_i_verify(&world, &[]);
    assert_eq!(checked.status, 0, "{}\n{}", checked.stdout, checked.stderr);
    assert!(
        checked.stdout.contains("No identity links to verify"),
        "a retracted link is not re-checked;\n{}",
        checked.stdout
    );
    assert!(
        world.github_paths().is_empty(),
        "GitHub must not be asked about a retracted link: {:?}",
        world.github_paths()
    );
    assert_link_store_unchanged(&before, &world.env);
}

/// IR-8d (error, lifecycle — slice-2 review B2; chained on IR-10)
/// ```gherkin
/// @driving_port @real-io @error @gdl-d5 @gdl-d9 @c2a @review-b2 @contract-shape:pure-function
/// Scenario: A link its peer author superseded no longer shows
///   Given Jeff follows Rachel, who published a link to github "rachelk"
///   And Rachel replaced that link with a new one, and Jeff pulled her claims again
///   When Jeff lists linked identities
///   Then exactly one line shows Rachel's claim on github:rachelk, naming only the new record
///   And the replaced record is not listed anywhere
/// ```
#[test]
fn a_link_its_peer_author_superseded_no_longer_shows() {
    let mut world = LinkWorld::with(&[RACHEL_GH]);
    let link = link_spec(RACHEL_DID, RACHEL_GH);
    let replaced = given_peer_published(&mut world, Peer::Rachel, vec![link.clone()]);
    let successor = given_peer_published(
        &mut world,
        Peer::Rachel,
        vec![peer_supersession_of(&link, &replaced[0])],
    );

    let listed = when_i_list(&world, None);

    assert_eq!(listed.status, 0, "{}\n{}", listed.stdout, listed.stderr);
    assert_shown(&listed, RACHEL_DID, RACHEL_GH, Shown::NotChecked);
    let line = link_line(&listed.stdout, RACHEL_DID, RACHEL_GH)
        .unwrap_or_else(|| panic!("a line for Rachel's link;\n{}", listed.stdout));
    assert!(
        line.ends_with(&records_named(&successor)),
        "the line names only the new record `{}`: {line:?}",
        records_named(&successor)
    );
    assert!(
        !listed.stdout.contains(&replaced[0]),
        "the superseded record {} must not be listed;\n{}",
        replaced[0],
        listed.stdout
    );
}

/// IR-20 (error, lifecycle — U-19; chained on IR-2)
/// ```gherkin
/// @driving_port @real-io @error @u-19 @contract-shape:unbounded-preservation
/// Scenario: A link from a peer Jeff removed no longer shows or is re-checked
///   Given Jeff followed Rachel, whose link to github "rachelk" he checked and sees as her GitHub account
///   And Jeff removed Rachel from the people he follows
///   When Jeff lists linked identities
///   Then nothing links did:plc:rachel-test to github:rachelk
///   And when Jeff re-checks his links he is told there are none to verify
///   And GitHub was not asked anything, and nothing was recorded
/// ```
#[test]
fn a_link_from_a_peer_jeff_removed_no_longer_shows_or_is_rechecked() {
    let mut world = LinkWorld::with(&[RACHEL_GH]);
    bio_names(&world, RACHEL_GH, RACHEL_DID);
    given_peer_published(
        &mut world,
        Peer::Rachel,
        vec![link_spec(RACHEL_DID, RACHEL_GH)],
    );
    given_i_verified(&world, None);
    let listed_before = when_i_list(&world, None);
    assert_shown(&listed_before, RACHEL_DID, RACHEL_GH, Shown::Associated);
    given_i_removed_the_peer(&world, Peer::Rachel);
    let asked_before = world.github_paths().len();
    let before = capture_link_universe(&world.env);

    let listed = when_i_list(&world, None);

    assert_eq!(listed.status, 0, "{}\n{}", listed.stdout, listed.stderr);
    assert_shown(&listed, RACHEL_DID, RACHEL_GH, Shown::Nothing);
    let checked = when_i_verify(&world, &[]);
    assert_eq!(checked.status, 0, "{}\n{}", checked.stdout, checked.stderr);
    assert!(
        checked.stdout.contains("No identity links to verify"),
        "a removed peer's link is not re-checked;\n{}",
        checked.stdout
    );
    assert!(
        world.github_paths_since(asked_before).is_empty(),
        "GitHub must not be asked about a removed peer's link: {:?}",
        world.github_paths_since(asked_before)
    );
    assert_link_store_unchanged(&before, &world.env);
}

/// IR-20c (lifecycle — U-20; chained on IR-20)
/// ```gherkin
/// @driving_port @real-io @u-20 @contract-shape:bounded-change
/// Scenario: A link from a peer Jeff removed and then followed again shows again
///   Given Jeff followed Rachel, whose link to github "rachelk" he checked and sees as her GitHub account
///   And Jeff removed Rachel from the people he follows
///   When Jeff adds Rachel again
///   Then he is told he is following Rachel again, not that she is already followed
///   And his linked identities show did:plc:rachel-test as github:rachelk again
///   And reading the person github "rachelk" shows the link again
/// ```
#[test]
fn a_link_from_a_peer_jeff_removed_and_followed_again_shows_again() {
    let mut world = LinkWorld::with(&[RACHEL_GH]);
    bio_names(&world, RACHEL_GH, RACHEL_DID);
    given_peer_published(
        &mut world,
        Peer::Rachel,
        vec![link_spec(RACHEL_DID, RACHEL_GH)],
    );
    given_i_verified(&world, None);
    given_i_removed_the_peer(&world, Peer::Rachel);
    assert_shown(
        &when_i_list(&world, None),
        RACHEL_DID,
        RACHEL_GH,
        Shown::Nothing,
    );

    let added = given_i_followed_the_peer_again(&world, Peer::Rachel);

    assert!(
        added.stdout.contains("Following peer again")
            && !added.stdout.contains("already subscribed"),
        "`peer add` of a removed peer follows it again;\n{}",
        added.stdout
    );
    let listed = when_i_list(&world, None);
    assert_eq!(listed.status, 0, "{}\n{}", listed.stdout, listed.stderr);
    assert_shown(&listed, RACHEL_DID, RACHEL_GH, Shown::Associated);
    let read = when_i_read_the_person(&world, RACHEL_GH);
    assert_eq!(read.status, 0, "{}\n{}", read.stdout, read.stderr);
    assert_shown(&read, RACHEL_DID, RACHEL_GH, Shown::Associated);
}

/// IR-9 (boundary, table)
/// ```gherkin
/// @driving_port @real-io @boundary @n-3 @adr-085-5 @contract-shape:pure-function
/// Scenario Outline: Each link line says how old its check is, and suggests a re-check after 30 days
///   Given Jeff linked github "jeffbailey" on 2026-10-01 at 09:00
///   When Jeff lists linked identities <when>
///   Then the line reads "verified <age>" <hint>
///   Examples:
///     | when                         | age         | hint                       |
///     | the same day                 | today       | without a re-check hint    |
///     | 12 days later                | 12 days ago | without a re-check hint    |
///     | 30 days later                | 30 days ago | without a re-check hint    |
///     | 31 days later                | 31 days ago | with a re-check hint       |
///     | before the check was made    | -           | reads "not checked"        |
/// ```
#[test]
fn each_link_line_says_how_old_its_check_is_and_suggests_a_recheck_after_thirty_days() {
    let world = LinkWorld::with(&[JEFF_GH]);
    given_i_linked(&world, JEFF_GH, Some(LINKED_AT));
    let rows = [
        (SAME_DAY, "today", false),
        (TWELVE_DAYS_LATER, "12 days ago", false),
        (THIRTY_DAYS_LATER, "30 days ago", false),
        (THIRTY_ONE_DAYS_LATER, "31 days ago", true),
    ];
    for (now, age, hint) in rows {
        let listed = when_i_list(&world, Some(now));
        assert_shown_in(age, &listed, MY_DID, JEFF_GH, Shown::Associated);
        assert_check_age(&listed, MY_DID, JEFF_GH, age, hint);
    }

    let listed = when_i_list(&world, Some(BEFORE_THE_CHECK));
    assert_shown(&listed, MY_DID, JEFF_GH, Shown::NotChecked);
}

/// IR-10 (edge, duplicates)
/// ```gherkin
/// @driving_port @real-io @edge @gdl-d9 @c3 @contract-shape:pure-function
/// Scenario: Two link records for the same person and account read as one link naming both
///   Given Rachel published two links to github "rachelk", composed a day apart
///   And Jeff verified them
///   When Jeff lists linked identities
///   Then exactly one line shows "did:plc:rachel-test is github:rachelk", naming both records
/// ```
#[test]
fn two_link_records_for_the_same_person_and_account_read_as_one_link_naming_both() {
    let mut world = LinkWorld::with(&[RACHEL_GH]);
    bio_names(&world, RACHEL_GH, RACHEL_DID);
    let first = link_spec(RACHEL_DID, RACHEL_GH);
    let second = PeerClaimSpec {
        composed_at: "2026-10-02T08:00:00Z".to_string(),
        ..first.clone()
    };
    let cids = given_peer_published(&mut world, Peer::Rachel, vec![first, second]);
    given_i_verified(&world, None);

    let listed = when_i_list(&world, None);

    assert_one_line_naming_records(&listed, RACHEL_DID, RACHEL_GH, &cids);
}

/// IR-18 (edge, F7)
/// ```gherkin
/// @driving_port @real-io @edge @f7 @c5a @contract-shape:pure-function
/// Scenario: Jeff can list one person's linked identities
///   Given Jeff linked github "jeffbailey" and verified Rachel's link to github "rachelk"
///   When Jeff lists linked identities for did:plc:rachel-test only
///   Then he sees Rachel as github:rachelk and nothing about himself
/// ```
#[test]
fn jeff_can_list_one_persons_linked_identities() {
    let mut world = LinkWorld::with(&[JEFF_GH, RACHEL_GH]);
    given_i_linked(&world, JEFF_GH, None);
    bio_names(&world, RACHEL_GH, RACHEL_DID);
    given_peer_published(
        &mut world,
        Peer::Rachel,
        vec![link_spec(RACHEL_DID, RACHEL_GH)],
    );
    given_i_verified(&world, None);

    let listed = when_i_list_with(&world, &["--did", RACHEL_DID], None);

    assert_eq!(listed.status, 0, "{}\n{}", listed.stdout, listed.stderr);
    assert_shown(&listed, RACHEL_DID, RACHEL_GH, Shown::Associated);
    assert_shown(&listed, MY_DID, JEFF_GH, Shown::Nothing);
}

/// IR-18b (error, contested — slice-2 review B1; chained on IR-5 and IR-18)
/// ```gherkin
/// @driving_port @real-io @error @gdl-d14 @a-4 @f7 @review-b1 @contract-shape:pure-function
/// Scenario: Listing one person never hides that their account is contested
///   Given the bio of github "jeffbailey" names both Jeff's DID and Rachel's DID
///   And both Jeff and Rachel linked github "jeffbailey", and Jeff re-checked every link
///   When Jeff lists linked identities for did:plc:test-jeff only, and then for did:plc:rachel-test only
///   Then each listing shows github:jeffbailey as contested, naming that person
///   And neither listing shows that person as github:jeffbailey, verified
/// ```
#[test]
fn listing_one_person_never_hides_that_their_account_is_contested() {
    let mut world = LinkWorld::with(&[JEFF_GH]);
    given_i_linked(&world, JEFF_GH, None);
    bio_names_both(&world, JEFF_GH, MY_DID, RACHEL_DID);
    given_peer_published(
        &mut world,
        Peer::Rachel,
        vec![link_spec(RACHEL_DID, JEFF_GH)],
    );
    given_i_verified(&world, None);

    for did in [MY_DID, RACHEL_DID] {
        let listed = when_i_list_with(&world, &["--did", did], None);

        assert_eq!(
            listed.status, 0,
            "[--did {did}] {}\n{}",
            listed.stdout, listed.stderr
        );
        assert_shown_in(
            &format!("--did {did}"),
            &listed,
            did,
            JEFF_GH,
            Shown::Contested,
        );
    }
}

// =============================================================================
// ADR-084 Earned Trust: a link survives the peer-pull wire (F14, U-11)
// =============================================================================

/// When Rachel's self-attested link was composed (the production encoder's input).
const SELF_ATTESTED_AT: &str = "2026-10-01T09:00:00Z";

/// Binding seam (Mandate 7): ONE call into the PRODUCTION encoder
/// `claim_domain::identity_link::self_attested_link_record` — the record the
/// review app writes to its owner's repo — never a test-built shape.
fn sut_self_attested_link_record(did: &str, account: Account) -> serde_json::Value {
    let observation = claim_domain::identity_link::GithubObservation {
        login: account.login.to_string(),
        user_id: account.id,
        bio: Some(bio_naming(did)),
    };
    claim_domain::identity_link::self_attested_link_record(did, &observation, SELF_ATTESTED_AT)
        .expect("a bio naming the DID proves the link")
}

/// The record key a self-attested record is published under: its own CID,
/// computed by the production codec (decode → canonicalize → CID).
fn record_key_of(record: &serde_json::Value) -> String {
    claim_domain::decode_claim_record(record, "")
        .expect("the encoder's record decodes as a claim")
        .cid()
        .0
        .clone()
}

/// GIVEN: `peer`'s own repo holds the self-attested link the production
/// encoder wrote for `account`, under its CID as record key, and Jeff
/// subscribed and pulled it (real `peer add` + `peer pull`). Returns the
/// record key and the pull's outcome.
fn given_peer_self_attested_and_jeff_pulled(
    world: &LinkWorld,
    peer: Peer,
    seed: [u8; 32],
    account: Account,
) -> (String, CliOutcome) {
    let record = sut_self_attested_link_record(peer.did(), account);
    let rkey = record_key_of(&record);
    let pds = PeerPds::for_peer(
        peer.did(),
        vec![openlore_test_support::FakePeerRecord::claim(
            rkey.clone(),
            record,
        )],
    );
    let added = run_openlore_with_peer_resolver(
        &world.env,
        &["peer", "add", peer.did()],
        peer.did(),
        pds.endpoint_url(),
    );
    assert_eq!(
        added.status, 0,
        "precondition: peer add;\n{}\n{}",
        added.stdout, added.stderr
    );
    let (_, _, pubkey) = peer_records(peer.did(), seed, &[]);
    let pulled = run_openlore_pull(
        &world.env,
        &["peer", "pull"],
        peer.did(),
        pds.endpoint_url(),
        &pubkey,
    );
    (rkey, pulled)
}

/// The CIDs `peer_claims` holds for `author` (secondary store observation).
fn stored_peer_claim_cids(env: &TestEnv, author: &str) -> Vec<String> {
    let conn = duckdb::Connection::open(env.duckdb_path()).expect("open DuckDB");
    let mut stmt = conn
        .prepare("SELECT cid FROM peer_claims WHERE author_did = ? ORDER BY cid")
        .expect("peer_claims");
    stmt.query_map([author], |r| r.get(0))
        .expect("query peer_claims")
        .map(|r| r.expect("cid"))
        .collect()
}

/// IR-19 (F14, ADR-084 Earned Trust)
/// ```gherkin
/// @driving_port @real-io @adapter-integration @adr-084-earned-trust @f14 @gdl-d11 @contract-shape:bounded-change
/// Scenario: A self-attested link pulled from a peer keeps its record id and reads as a link
///   Given Rachel's repo holds the self-attested link to github "rachelk" that openlore writes, filed under its own record id
///   When Jeff pulls Rachel's claims
///   Then the pull keeps the link, and it is kept under the very record id Rachel filed it under
///   And Jeff's linked identities show "did:plc:rachel-test claims github:rachelk — not checked"
///   And GitHub was not asked anything
/// ```
#[test]
fn a_self_attested_link_pulled_from_a_peer_keeps_its_record_id_and_reads_as_a_link() {
    let world = LinkWorld::with(&[RACHEL_GH]);
    bio_names(&world, RACHEL_GH, RACHEL_DID);

    let (rkey, pulled) =
        given_peer_self_attested_and_jeff_pulled(&world, Peer::Rachel, RACHEL_SEED, RACHEL_GH);

    assert_eq!(
        pulled.status, 0,
        "the pull succeeds;\n{}\n{}",
        pulled.stdout, pulled.stderr
    );
    assert!(
        !pulled.stdout.contains("integrity check failed")
            && !pulled.stderr.contains("integrity check failed"),
        "the link's content hashes to its record id;\n{}\n{}",
        pulled.stdout,
        pulled.stderr
    );
    assert_eq!(
        stored_peer_claim_cids(&world.env, RACHEL_DID),
        vec![rkey.clone()],
        "the stored claim's CID is the record key;\n{}",
        pulled.stdout
    );
    let listed = when_i_list(&world, None);
    assert_eq!(listed.status, 0, "{}\n{}", listed.stdout, listed.stderr);
    assert_shown(&listed, RACHEL_DID, RACHEL_GH, Shown::NotChecked);
    assert!(
        world.github_paths().is_empty(),
        "{:?}",
        world.github_paths()
    );
}

// =============================================================================
// Person views stay offline and private (C-GDL-7, GDL-D12, UC-8)
// =============================================================================

/// IR-11
/// ```gherkin
/// @driving_port @real-io @gdl-d10 @c-gdl-7 @contract-shape:pure-function
/// Scenario: The person view shows a verified link even with the network off
///   Given Jeff's store infers that github "BurntSushi" adheres to memory-safety
///   And Rachel (who signed one of those repo claims) published a link to github "BurntSushi", which Jeff verified
///   When Jeff lists inferred people with the network disabled
///   Then BurntSushi's entry shows "did:plc:rachel-test is github:BurntSushi (verified today)"
/// ```
#[test]
fn the_person_view_shows_a_verified_link_even_with_the_network_off() {
    // One subscribed peer only: `peer pull` resolves every subscription.
    let world = LinkWorld::with(&[BURNTSUSHI_GH]);
    let (_mine, mut rachel) = given_burntsushi_builds_two_signed_memory_safe_repos(&world.env);
    bio_names(&world, BURNTSUSHI_GH, RACHEL_DID);
    rachel.publish_and_pull(&world.env, vec![link_spec(RACHEL_DID, BURNTSUSHI_GH)]);
    given_i_verified(&world, None);

    let inferred = infer_people_offline(&world.env, &[]);

    assert_eq!(
        inferred.status, 0,
        "{}\n{}",
        inferred.stdout, inferred.stderr
    );
    assert_candidate(&inferred, 1, "github:BurntSushi", MEMORY_SAFETY);
    assert_shown(&inferred, RACHEL_DID, BURNTSUSHI_GH, Shown::Associated);
}

/// IR-11b (lifecycle — U-19/U-20; chained on IR-11)
/// ```gherkin
/// @driving_port @real-io @u-19 @u-20 @contract-shape:bounded-change
/// Scenario: Inferred people drop a removed peer's link and show it again once she is followed again
///   Given Jeff's store infers that github "BurntSushi" adheres to memory-safety
///   And Rachel published a link to github "BurntSushi", which Jeff verified
///   When Jeff removes Rachel and lists inferred people with the network disabled
///   Then no entry links did:plc:rachel-test to github:BurntSushi
///   When Jeff adds Rachel again and lists inferred people with the network disabled
///   Then BurntSushi's entry shows "did:plc:rachel-test is github:BurntSushi (verified today)"
/// ```
#[test]
fn inferred_people_drop_a_removed_peers_link_and_show_it_once_she_is_followed_again() {
    let world = LinkWorld::with(&[BURNTSUSHI_GH]);
    let (_mine, mut rachel) = given_burntsushi_builds_two_signed_memory_safe_repos(&world.env);
    bio_names(&world, BURNTSUSHI_GH, RACHEL_DID);
    rachel.publish_and_pull(&world.env, vec![link_spec(RACHEL_DID, BURNTSUSHI_GH)]);
    given_i_verified(&world, None);

    rachel.unsubscribe(&world.env);
    let while_removed = infer_people_offline(&world.env, &[]);

    assert_eq!(
        while_removed.status, 0,
        "{}\n{}",
        while_removed.stdout, while_removed.stderr
    );
    assert_shown(&while_removed, RACHEL_DID, BURNTSUSHI_GH, Shown::Nothing);

    rachel.follow_again(&world.env);
    let followed_again = infer_people_offline(&world.env, &[]);

    assert_eq!(
        followed_again.status, 0,
        "{}\n{}",
        followed_again.stdout, followed_again.stderr
    );
    assert_candidate(&followed_again, 1, "github:BurntSushi", MEMORY_SAFETY);
    assert_shown(
        &followed_again,
        RACHEL_DID,
        BURNTSUSHI_GH,
        Shown::Associated,
    );
}

/// IR-12 (KPI-GDL-3 via the person scrape, UC-8; ADR-ADR-002 narrowing)
/// ```gherkin
/// @driving_port @real-io @adapter-integration @kpi-gdl-3 @uc-8 @adr-adr-002 @contract-shape:unbounded-preservation
/// Scenario: Reading a person never takes a published link's proof away, and costs one GitHub request
///   Given Tobias's link to github "BurntSushi" is verified in Jeff's store
///   And BurntSushi's bio no longer names Tobias's DID
///   When Jeff reads the person github "BurntSushi"
///   Then the person view still shows Tobias's link as his GitHub account
///   And GitHub was asked once, for BurntSushi's public profile, and for nothing else
///   And no new check was recorded, and his linked identities read as before
/// ```
///
/// ADR-ADR-002: a profile already in hand can still PROVE a link but can no
/// longer disprove one, because the second source was not read. A reader's
/// person page therefore never costs an account its standing, and the person
/// read gains no request: the one profile read is the whole cost, so no
/// social-accounts read and no handle resolution can have happened.
#[test]
fn reading_a_person_never_takes_a_published_links_proof_away_at_one_github_request() {
    let mut world = LinkWorld::with(&[BURNTSUSHI_GH]);
    bio_names(&world, BURNTSUSHI_GH, TOBIAS_DID);
    given_peer_published(
        &mut world,
        Peer::Tobias,
        vec![link_spec(TOBIAS_DID, BURNTSUSHI_GH)],
    );
    given_i_verified(&world, None);
    bio_drops_the_did(&world, BURNTSUSHI_GH);
    let asked_before = world.github_paths().len();
    let before = capture_link_universe(&world.env);

    let read = when_i_read_the_person(&world, BURNTSUSHI_GH);

    assert_eq!(read.status, 0, "{}\n{}", read.stdout, read.stderr);
    assert_shown(&read, TOBIAS_DID, BURNTSUSHI_GH, Shown::Associated);
    assert_target_record_read_once(&world.github_paths_since(asked_before), BURNTSUSHI_GH.login);
    assert_shown(
        &when_i_list(&world, None),
        TOBIAS_DID,
        BURNTSUSHI_GH,
        Shown::Associated,
    );
    assert_link_store_unchanged(&before, &world.env);
}

/// IR-12b (error, fail-closed refresh — slice-2 review H2; chained on IV-5)
/// ```gherkin
/// @driving_port @real-io @adapter-integration @error @gdl-d9 @a-10 @uc-8 @review-h2 @contract-shape:unbounded-preservation
/// Scenario: Reading a re-registered login records nothing
///   Given Jeff linked github "jeffbailey" and it is verified
///   And he renamed his account, and a stranger took the login "jeffbailey"
///   When Jeff reads the person github "jeffbailey"
///   Then GitHub was asked once, for that login's profile
///   And his linked identities read exactly as before
///   And no check was recorded
/// ```
#[test]
fn reading_a_re_registered_login_records_nothing() {
    let world = LinkWorld::with(&[JEFF_GH]);
    given_i_linked(&world, JEFF_GH, None);
    my_account_meets(&world, AccountFate::RenamedAndLoginReRegistered);
    let listed_before = when_i_list(&world, None);
    assert_shown(&listed_before, MY_DID, JEFF_GH, Shown::Associated);
    let asked_before = world.github_paths().len();
    let before = capture_link_universe(&world.env);

    let read = when_i_read_the_person(&world, JEFF_LOGIN_RE_REGISTERED);

    assert_eq!(read.status, 0, "{}\n{}", read.stdout, read.stderr);
    assert_target_record_read_once(
        &world.github_paths_since(asked_before),
        JEFF_LOGIN_RE_REGISTERED.login,
    );
    let listed_after = when_i_list(&world, None);
    assert_eq!(
        link_lines(&listed_after.stdout),
        link_lines(&listed_before.stdout),
        "the prior standing is unchanged"
    );
    assert_link_store_unchanged(&before, &world.env);
}

/// IR-12c (edge, rename refresh — slice-2 review H2; chained on IV-4).
/// Written to the login-scoped refresh U-15 accepts: reading a login
/// refreshes the links signed under it or last seen under it, so the rename
/// is first recognised by a re-check that GitHub's redirect answered.
/// ```gherkin
/// @driving_port @real-io @adapter-integration @edge @gdl-d9 @n-2 @uc-8 @u-15 @review-h2 @contract-shape:bounded-change
/// Scenario: Reading a renamed account refreshes its link once
///   Given Jeff linked github "jeffbailey"
///   And he renamed his account to "jeff-b", and GitHub forwards the old name to the new one
///   And Jeff re-checked his links, so his link was last seen as github:jeff-b
///   And his bio still names his DID
///   When Jeff reads the person github "jeff-b"
///   Then GitHub was asked once, for jeff-b's profile
///   And exactly one check was recorded: his link to github:jeff-b, verified under the new login
///   And his linked identities show his link as his GitHub account under that login
/// ```
///
/// ADR-ADR-002: the proving direction is what a person read keeps, so the
/// refresh is observed where it still happens — a profile in hand that names
/// the DID records the fresh check under the login GitHub served, at no extra
/// request.
#[test]
fn reading_a_renamed_account_refreshes_its_link_once() {
    let world = LinkWorld::with(&[JEFF_GH]);
    given_i_linked(&world, JEFF_GH, None);
    i_renamed_my_account(
        &world,
        JEFF_GH,
        JEFF_RENAMED,
        openlore_test_support::OldLogin::Redirects,
    );
    given_i_verified(&world, None);
    let checks_before = link_checks(&world.env);
    let asked_before = world.github_paths().len();
    let before = capture_link_universe(&world.env);

    let read = when_i_read_the_person(&world, JEFF_RENAMED);

    assert_eq!(read.status, 0, "{}\n{}", read.stdout, read.stderr);
    assert_target_record_read_once(&world.github_paths_since(asked_before), JEFF_RENAMED.login);
    assert_link_store_delta(
        &before,
        &world.env,
        &[(
            "local.identity_link_checks",
            checks_with(
                &checks_before,
                &[CheckRow::of(MY_DID, JEFF_RENAMED, Verdict::Verified)],
            ),
        )],
    );
    assert_shown(
        &when_i_list(&world, None),
        MY_DID,
        JEFF_RENAMED,
        Shown::Associated,
    );
}

/// IR-20b (error, person view — U-19; chained on IR-20 and IR-12)
/// ```gherkin
/// @driving_port @real-io @error @u-19 @uc-8 @contract-shape:unbounded-preservation
/// Scenario: Reading a person shows no link from a peer Jeff removed, and records nothing
///   Given Jeff followed Rachel, whose link to github "rachelk" he checked and sees as her GitHub account
///   And Jeff removed Rachel from the people he follows
///   When Jeff reads the person github "rachelk"
///   Then the person view shows no link from did:plc:rachel-test to github:rachelk
///   And nothing was recorded
/// ```
#[test]
fn reading_a_person_shows_no_link_from_a_peer_jeff_removed() {
    let mut world = LinkWorld::with(&[RACHEL_GH]);
    bio_names(&world, RACHEL_GH, RACHEL_DID);
    given_peer_published(
        &mut world,
        Peer::Rachel,
        vec![link_spec(RACHEL_DID, RACHEL_GH)],
    );
    given_i_verified(&world, None);
    given_i_removed_the_peer(&world, Peer::Rachel);
    let before = capture_link_universe(&world.env);

    let read = when_i_read_the_person(&world, RACHEL_GH);

    assert_eq!(read.status, 0, "{}\n{}", read.stdout, read.stderr);
    assert_shown(&read, RACHEL_DID, RACHEL_GH, Shown::Nothing);
    assert_link_store_unchanged(&before, &world.env);
}

/// IR-13 (guardrail, privacy — ACTIVE regression guard, D-d)
/// ```gherkin
/// @driving_port @real-io @guardrail @gdl-d12 @a-2 @contract-shape:unbounded-preservation
/// Scenario: Reading a person whose bio names a DID never surfaces or suggests a link
///   Given nobody published a link to github "BurntSushi"
///   And BurntSushi's bio names a DID
///   When Jeff reads the person github "BurntSushi"
///   Then the view does not mention that DID, shows no link for it, and does not suggest "openlore identity link"
///   And nothing is recorded, signed or published
/// ```
#[test]
fn reading_a_person_whose_bio_names_a_did_never_surfaces_or_suggests_a_link() {
    let world = LinkWorld::with(&[BURNTSUSHI_GH]);
    bio_names(&world, BURNTSUSHI_GH, STRANGER_DID);
    let before = capture_link_universe(&world.env);

    let read = when_i_read_the_person(&world, BURNTSUSHI_GH);

    assert_eq!(read.status, 0, "{}\n{}", read.stdout, read.stderr);
    assert_shown(&read, STRANGER_DID, BURNTSUSHI_GH, Shown::Nothing);
    let text = format!("{}\n{}", read.stdout, read.stderr);
    assert!(
        !text.contains(STRANGER_DID),
        "the bio DID must not surface;\n{text}"
    );
    assert!(
        !text.contains("openlore identity link"),
        "no link suggestion;\n{text}"
    );
    assert_link_store_unchanged(&before, &world.env);
}

/// IR-17 (guardrail, F3 — ACTIVE regression guard, D-d)
/// ```gherkin
/// @driving_port @real-io @guardrail @a-2 @gdl-d12 @f3 @contract-shape:unbounded-preservation
/// Scenario: A possible rename among inferred people never becomes a link
///   Given Jeff's store infers that github "BurntSushi" adheres to memory-safety
///   And another login, "burnt-old", was recorded with BurntSushi's account number
///   When Jeff lists inferred people
///   Then BurntSushi's entry flags "burnt-old" as a possible rename
///   And no line links any DID to either login
///   And the GitHub accounts double was never asked, and nothing was recorded
/// ```
#[test]
fn a_possible_rename_among_inferred_people_never_becomes_a_link() {
    let world = LinkWorld::with(&[BURNTSUSHI_GH]);
    given_burntsushi_builds_two_signed_memory_safe_repos(&world.env);
    given_repo_scraped(
        &world.env,
        "acme/old",
        vec![FakeContributor::human("burnt-old", BURNTSUSHI_ID, 10)],
        None,
    );
    let before = capture_link_universe(&world.env);

    let inferred = when_i_infer_people(&world);

    assert_eq!(
        inferred.status, 0,
        "{}\n{}",
        inferred.stdout, inferred.stderr
    );
    let block = candidate_block(&inferred.stdout, 1).unwrap_or_default();
    assert!(
        block.contains("github:BurntSushi") && block.contains("possible rename: github:burnt-old"),
        "precondition: the rename flag names both logins;\n{}",
        inferred.stdout
    );
    assert!(
        link_lines(&inferred.stdout).is_empty(),
        "no `did:… is/claims github:…` line;\n{}",
        inferred.stdout
    );
    assert!(
        world.github_paths().is_empty(),
        "the GitHub accounts double was asked: {:?}",
        world.github_paths()
    );
    assert_link_store_unchanged(&before, &world.env);
}

// =============================================================================
// Links never weigh (KPI-GDL-2, GDL-D8) and are labelled in network search
// =============================================================================

/// Rachel's memory-safety claim, with or without her link beside it.
fn rachels_store(with_link: bool) -> LinkWorld {
    let mut world = LinkWorld::with(&[RACHEL_GH]);
    let mut specs = vec![PeerClaimSpec::repo_claim(
        "rust-lang/regex",
        MEMORY_SAFETY,
        0.60,
    )];
    if with_link {
        specs.push(link_spec(RACHEL_DID, RACHEL_GH));
    }
    given_peer_published(&mut world, Peer::Rachel, specs);
    given_every_repo_lists_its_claim_authors(&world.env);
    world
}

/// IR-14 (guardrail, KPI-GDL-2, CLI)
/// ```gherkin
/// @driving_port @real-io @guardrail @gdl-d8 @kpi-gdl-2 @adr-022 @contract-shape:unbounded-preservation
/// Scenario: A link never changes weighted results in the terminal
///   Given two stores holding Rachel's memory-safety claim, one also holding her link to github "rachelk"
///   When Jeff asks each store for the weighted view of memory-safety and of github:rachelk
///   Then memory-safety has the same weighted rows in both stores
///   And github:rachelk has no weighted row in either
/// ```
#[test]
fn a_link_never_changes_weighted_results_in_the_terminal() {
    let without = rachels_store(false);
    let with = rachels_store(true);
    let weighted = |w: &LinkWorld, object: &str| {
        let out = run_openlore(
            &w.env,
            &["graph", "query", "--object", object, "--weighted"],
        );
        assert_eq!(out.status, 0, "[{object}] {}\n{}", out.stdout, out.stderr);
        weighted_rows(&out.stdout)
    };

    let rows_without = weighted(&without, MEMORY_SAFETY);
    let rows_with = weighted(&with, MEMORY_SAFETY);
    assert!(
        !rows_without.is_empty(),
        "precondition: memory-safety is weighted"
    );
    assert_eq!(
        rows_with, rows_without,
        "[memory-safety] identical weighted rows"
    );

    let object = RACHEL_GH.subject();
    let baseline = weighted(&without, &object);
    assert!(
        baseline.is_empty(),
        "[github:rachelk] baseline: {baseline:#?}"
    );
    let linked = weighted(&with, &object);
    assert!(
        linked.is_empty(),
        "[github:rachelk] a link is never weighted: {linked:#?}"
    );
}

/// IR-15 (guardrail, KPI-GDL-2, viewer)
/// ```gherkin
/// @driving_port @real-io @guardrail @gdl-d8 @kpi-gdl-2 @contract-shape:unbounded-preservation
/// Scenario: A link never changes a contributor's score page
///   Given two stores holding Rachel's memory-safety claim, one also holding her link to github "rachelk"
///   When Jeff opens Rachel's score page in each store's viewer
///   Then both pages weigh Rachel's memory-safety claim on github:rust-lang/regex
///   And the scored results are identical, and github:rachelk is not scored
/// ```
#[test]
fn a_link_never_changes_a_contributors_score_page() {
    let path = format!("/score?contributor={RACHEL_DID}");
    let render = |world: &LinkWorld| {
        let viewer = ViewerServer::start(&world.env);
        let page = viewer.get(&path);
        assert_eq!(page.status, 200, "{}", page.body);
        page.body
    };
    let without = render(&rachels_store(false));
    let with = render(&rachels_store(true));

    // Slice 4 (D-VL-1, review VL-M2): the score page also carries Rachel's
    // linked-identity line, so this guardrail compares the SCORED pairings by
    // their own selector, and checks no scored pairing sits in that region.
    let (rows_without, rows_with) = (scored_pairings(&without), scored_pairings(&with));
    // Precondition (review H1): the page scores Rachel's memory-safety
    // pairing, so the equality below compares a weighted row, not two empty
    // pages.
    let pairing = format!("github:rust-lang/regex — {MEMORY_SAFETY}");
    for (store, rows) in [
        ("without the link", &rows_without),
        ("with the link", &rows_with),
    ] {
        assert!(
            rows.iter().any(|r| r.contains(&pairing)),
            "[{store}] precondition: the score page weighs `{pairing}`;\n{rows:#?}"
        );
    }
    assert_eq!(
        rows_without, rows_with,
        "the scored pairings must not change with a link"
    );
    assert!(
        rows_with.iter().all(|r| !r.contains(&RACHEL_GH.subject())),
        "github:rachelk is not scored: {rows_with:#?}"
    );
    for region in support::viewer_identities::regions_html(&with) {
        assert!(
            !region.contains("Weight: "),
            "the linked-identities region holds no scored pairing: {region}"
        );
    }
}

/// The scored pairings of a `/score` page, by their own selector: each is a
/// `<section>` headed by the pairing and carrying its `Weight:` line.
fn scored_pairings(body: &str) -> Vec<String> {
    body.split("<section>")
        .skip(1)
        .map(|rest| rest.split("</section>").next().unwrap_or(rest))
        .filter(|section| section.contains("<p>Weight: "))
        .map(str::to_string)
        .collect()
}

/// IR-16 (federation label, decision D-c)
/// ```gherkin
/// @driving_port @real-io @gdl-d11 @adr-085-8 @c-gdl-8 @d-c @contract-shape:pure-function
/// Scenario: Network search lists a link as not checked here
///   Given the network index holds Priya's link to github "priyaraman"
///   When Jeff searches the network for github:priyaraman
///   Then the link is listed, attributed to Priya, and her row is labelled "authority not checked here"
/// ```
#[test]
fn network_search_lists_a_link_as_not_checked_here() {
    let env = TestEnv::initialized();
    let priya = Account {
        login: "priyaraman",
        id: 4_210_001,
    };
    let link = openlore_test_support::RawRecordSpec {
        predicate: SAME_AS.to_string(),
        evidence: vec![priya.profile_url(), priya.id_uri()],
        ..openlore_test_support::RawRecordSpec::valid(
            openlore_test_support::PRIYA_DID,
            openlore_test_support::PRIYA_DID,
            &priya.subject(),
            1.0,
        )
    };
    let indexer = seed_network_index_from_specs(&env, vec![link]);

    let found = run_openlore_search(&env, &["search", "--object", &priya.subject()], &indexer);

    assert_eq!(found.status, 0, "{}\n{}", found.stdout, found.stderr);
    assert!(
        found.stdout.contains(openlore_test_support::PRIYA_DID)
            && found.stdout.contains(&priya.subject()),
        "the link is listed and attributed;\n{}",
        found.stdout
    );
    let priyas = search_group_of(&found.stdout, openlore_test_support::PRIYA_DID);
    assert!(
        priyas.iter().any(|l| l.contains(SEARCH_LABEL)),
        "Priya's link carries the `{SEARCH_LABEL}` label in her own group (review L1);\n{}",
        found.stdout
    );
}

/// The lines of `author`'s group in network search output: its `author:`
/// header and every row under it, up to the next author's header.
fn search_group_of<'a>(stdout: &'a str, author: &str) -> Vec<&'a str> {
    let header = format!("author: {author}");
    stdout
        .lines()
        .skip_while(|l| !l.starts_with(&header))
        .enumerate()
        .take_while(|(i, l)| *i == 0 || !l.starts_with("author:"))
        .map(|(_, l)| l)
        .collect()
}

/// IR-16b (guardrail, U-7 — ACTIVE regression guard, D-d; chained on IR-16)
/// ```gherkin
/// @driving_port @real-io @guardrail @u-7 @d-c @adr-085-8 @contract-shape:unbounded-preservation
/// Scenario: Network search leaves a GitHub row that is not a link unlabelled
///   Given the network index holds Priya's link to github "priyaraman"
///   And Sven's claim that github "rust-lang/regex" is maintained by github "priyaraman"
///   When Jeff searches the network for github:priyaraman
///   Then both rows are listed
///   And Sven's row is not labelled "authority not checked here"
/// ```
#[test]
fn network_search_leaves_a_github_row_that_is_not_a_link_unlabelled() {
    let env = TestEnv::initialized();
    let priya = Account {
        login: "priyaraman",
        id: 4_210_001,
    };
    let link = openlore_test_support::RawRecordSpec {
        predicate: SAME_AS.to_string(),
        evidence: vec![priya.profile_url(), priya.id_uri()],
        ..openlore_test_support::RawRecordSpec::valid(
            openlore_test_support::PRIYA_DID,
            openlore_test_support::PRIYA_DID,
            &priya.subject(),
            1.0,
        )
    };
    let not_a_link = openlore_test_support::RawRecordSpec {
        predicate: "maintainedBy".to_string(),
        ..openlore_test_support::RawRecordSpec::valid(
            openlore_test_support::SVEN_DID,
            "github:rust-lang/regex",
            &priya.subject(),
            0.8,
        )
    };
    let indexer = seed_network_index_from_specs(&env, vec![link, not_a_link]);

    let found = run_openlore_search(&env, &["search", "--object", &priya.subject()], &indexer);

    assert_eq!(found.status, 0, "{}\n{}", found.stdout, found.stderr);
    assert!(
        found.stdout.contains(openlore_test_support::PRIYA_DID),
        "precondition: Priya's link is listed;\n{}",
        found.stdout
    );
    let svens = search_group_of(&found.stdout, openlore_test_support::SVEN_DID);
    assert!(
        svens.iter().any(|l| l.contains("github:rust-lang/regex")),
        "Sven's row is listed;\n{}",
        found.stdout
    );
    // owner-only-signing RD-7 supersedes this guard: every github: assertion
    // row is labelled, and Jeff holds no check of rust-lang/regex.
    assert!(
        svens.iter().any(|l| l.contains(SEARCH_LABEL)),
        "a github assertion row Jeff has not checked reads `{SEARCH_LABEL}` (RD-7);\n{}",
        found.stdout
    );
}

/// IR-8e (error, lifecycle — U-51 / U-39; chained on IR-8c)
/// ```gherkin
/// @driving_port @real-io @error @u-51 @u-39 @gdl-d5 @c2b @contract-shape:unbounded-preservation
/// Scenario: A retraction that repeats the link's evidence never shows as a link
///   Given Jeff follows Rachel, who published a link to github "rachelk"
///   And Rachel retracted that link with a record repeating its subject, predicate, object and evidence, and Jeff pulled her claims again
///   When Jeff lists linked identities for did:plc:rachel-test
///   Then nothing links did:plc:rachel-test to github:rachelk
///   And Rachel's contributor page in his viewer shows no linked-identities region
/// ```
#[test]
fn a_retraction_that_repeats_the_links_evidence_never_shows_as_a_link() {
    let mut world = LinkWorld::with(&[RACHEL_GH]);
    let link = link_spec(RACHEL_DID, RACHEL_GH);
    let cids = given_peer_published(&mut world, Peer::Rachel, vec![link.clone()]);
    // Another client's retraction: the `retracts` reference plus the link's
    // full triple AND evidence (U-51) — a well-formed link apart from that
    // reference.
    let retraction = PeerClaimSpec {
        evidence: link.evidence.clone(),
        ..peer_retraction_of(&link, &cids[0])
    };
    given_peer_published(&mut world, Peer::Rachel, vec![retraction]);

    let listed = when_i_list_with(&world, &["--did", RACHEL_DID], None);

    assert_eq!(listed.status, 0, "{}\n{}", listed.stdout, listed.stderr);
    assert_shown(&listed, RACHEL_DID, RACHEL_GH, Shown::Nothing);
    let page = support::viewer_identities::when_i_open_page(
        &world,
        None,
        &support::viewer_identities::PersonPage::Contributor(RACHEL_DID),
    );
    support::viewer_identities::assert_no_region("Rachel's page", &page);
}
