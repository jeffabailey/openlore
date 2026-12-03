//! github-proof-social-accounts — the two-source GitHub-DID proof: a Bluesky
//! profile link in the GitHub profile's social accounts, resolved to the DID,
//! with the DID in the bio as the migration fallback, and a fail-closed
//! refusal that names what was found (ADR-ADR-002).
//!
//! Every WHEN drives the REAL `openlore` binary through its production
//! composition root. The only doubles are driven-EXTERNAL and already in the
//! project policy: `FakeGithubAccounts` (now serving
//! `/users/{login}/social_accounts`) and `FakeAtprotoNetwork` (the public
//! handle resolver and the DID documents), both on loopback. Nothing here
//! imports a production symbol: every stimulus and every observation goes
//! through the CLI, the user's PDS and the store the CLI wrote.
//!
//! ## What this oracle observes, and what it does not
//!
//! | Observed here, at the public port | Observed at its own declared locator |
//! |---|---|
//! | the verdict and the source a reader shows (L8, L5, L6, L7) | L1/L6/L7 over the generated world: `claim-domain::identity_link` |
//! | which link forms prove and which prove nothing (the user-visible half of L2, L3, L4) | L2/L3/L4 over `bluesky_profile_ref`: `cargo test -p claim-domain identity_link` |
//! | the GitHub and resolver cost of one check (L5, L6) | L10 the review-app gate; L9/L11 the store |
//!
//! The three parser laws L2, L3, L4 carry the human waiver of 2026-11-30 and
//! their declared site is the pure function `bluesky_profile_ref`; their
//! generated domains (864 / 2400 / 256 cases) are microsecond-cheap there and
//! would cost ~0.5 s per case through a subprocess here. This file pins their
//! user-visible consequence by example (every form a user pastes proves the
//! same DID; a look-alike, a traversal, an oversize query or a non-ASCII byte
//! proves nothing and asks no resolver); it does not replace them.
//!
//! ## RED mode at hand-off
//!
//! The file compiles today: it names no symbol that does not exist yet. Every
//! scenario fails on a PUBLIC assertion — the current binary knows nothing of
//! the social-accounts source, so a profile with no DID in its bio is refused
//! where the promise says verified, and the three new verdict tokens are never
//! printed. No scenario is `#[ignore]`d, skipped or bridged.

use crate::support;

#[allow(unused_imports)]
use support::identity_links::*;
#[allow(unused_imports)]
use support::people::*;
#[allow(unused_imports)]
use support::*;

use proptest::prelude::*;

/// The most Bluesky profile links one proof check looks at (`BLUESKY_LINK_LIMIT`).
const LINKS_READ: usize = 4;

/// A bio with ordinary words and no DID anywhere.
const NO_DID_BIO: &str = "Builder of small tools.";

/// The social-accounts read path of an account.
fn social_path(account: Account) -> String {
    format!("{}/social_accounts", account.login_path())
}

/// A world in which my GitHub profile is public, my bio names no DID, and the
/// public Bluesky side knows my handle, my custom-domain handle and the
/// strangers the scenarios need.
fn a_world_where_my_bio_names_no_did() -> LinkWorld {
    let world = LinkWorld::with_bluesky(&[JEFF_GH], bluesky_world());
    bio_is(&world, JEFF_GH, Some(NO_DID_BIO));
    world
}

/// A world in which my link is already published (proved by the DID my bio
/// held) and my bio has since stopped naming it, so every later check must
/// decide on the social accounts alone.
fn a_world_where_only_my_social_accounts_can_prove_it() -> LinkWorld {
    let world = LinkWorld::with_bluesky(&[JEFF_GH], bluesky_world());
    given_my_link_is_published_by_my_bio(&world, JEFF_GH);
    bio_drops_the_did(&world, JEFF_GH);
    world
}

// =============================================================================
// Proving a DID from the social accounts (P1)
// =============================================================================

/// ```gherkin
/// @driving_port @real-io @adapter-integration @p1 @l1 @l5 @l6
/// Scenario: My Bluesky link in my GitHub social accounts proves my DID with nothing in my bio
///   Given my GitHub bio names no DID at all
///   And my GitHub social accounts hold my Bluesky profile link
///   When I link my GitHub account and confirm
///   Then my published repo holds the link from my DID to my GitHub account
///   And my linked identities show it verified today, proved by the social accounts
///   And re-checking it records exactly one further check, still proved by the social accounts
///   And that re-check asked GitHub for my profile and my social accounts, and resolved my handle once
/// ```
#[test]
fn my_bluesky_link_in_my_social_accounts_proves_my_did_with_nothing_in_my_bio() {
    let world = a_world_where_my_bio_names_no_did();
    social_accounts_link_to(&world, JEFF_GH, MY_HANDLE);
    let before = capture_link_universe(&world.env);

    let proved = when_i_prove_the_link(&world, JEFF_GH);

    // PRIMARY: the published record, then what a reader shows me.
    let record = assert_link_published(&proved);
    assert_link_on_pds(&world.env, &record, MY_DID, JEFF_GH);
    let listed = when_i_list_my_links(&world);
    assert_proved_by(
        &listed,
        MY_DID,
        JEFF_GH,
        ProofSource::SocialAccounts,
        "first proof",
    );
    assert_check_age(&listed, MY_DID, JEFF_GH, "today", false);

    // The re-check: its verdict, its source, and what it cost.
    let github_so_far = world.github_paths().len();
    world.forget_bluesky_requests();

    let rechecked = when_i_recheck(&world, &[]);

    assert_recheck_verified_by(&rechecked, JEFF_GH, ProofSource::SocialAccounts);
    assert_eq!(
        world.github_paths_since(github_so_far),
        vec![JEFF_GH.login_path(), social_path(JEFF_GH)],
        "one proof check reads my profile and my social accounts, nothing else"
    );
    assert_eq!(
        world.handle_resolutions(),
        1,
        "my one handle is resolved once;\natproto paths: {:?}",
        world.bluesky_paths()
    );

    // GUARDRAIL: one claim, one file, one published record, two proof checks.
    assert_link_store_delta(
        &before,
        &world.env,
        &[
            ("local.claims.row_count", claims_plus(&before, 1)),
            ("local.claim_files", claim_file_slot(&world.env)),
            ("pds.records.len", pds_plus(&before, 1)),
            (
                "local.identity_link_checks",
                checks_with(
                    &[],
                    &[
                        CheckRow::of(MY_DID, JEFF_GH, Verdict::Verified),
                        CheckRow::of(MY_DID, JEFF_GH, Verdict::Verified),
                    ],
                ),
            ),
        ],
    );
}

/// ```gherkin
/// @driving_port @real-io @p2 @l5 @n3
/// Scenario Outline: The DID in my bio still proves my account, and my social accounts are not read at all
///   Given my GitHub bio names my DID
///   And my social accounts <social accounts>
///   When I link my GitHub account and confirm
///   Then my linked identities show it verified, proved by the bio
///   And GitHub was asked for my profile only
///   And no Bluesky handle was resolved
///   Examples:
///     | social accounts                                    |
///     | hold nothing                                       |
///     | hold other platforms and a stranger's Bluesky link |
/// ```
#[test]
fn the_did_in_my_bio_still_proves_my_account_and_my_social_accounts_are_not_read_at_all() {
    let rows: [(&str, Vec<SocialAccountEntry>); 2] = [
        ("nothing listed", Vec::new()),
        (
            "other platforms and a stranger's Bluesky link",
            vec![
                SocialAccountEntry::of("mastodon", "https://mastodon.social/@jeffbailey"),
                SocialAccountEntry::bluesky(&bluesky_link(STRANGER_HANDLE)),
            ],
        ),
    ];
    for (row, entries) in rows {
        let world = LinkWorld::with_bluesky(&[JEFF_GH], bluesky_world());
        bio_names(&world, JEFF_GH, MY_DID);
        social_accounts_are(&world, JEFF_GH, entries);

        let proved = when_i_prove_the_link(&world, JEFF_GH);

        let record = assert_link_published(&proved);
        assert_link_on_pds(&world.env, &record, MY_DID, JEFF_GH);
        assert_proved_by(
            &when_i_list_my_links(&world),
            MY_DID,
            JEFF_GH,
            ProofSource::Bio,
            row,
        );
        assert_eq!(
            world.github_paths(),
            vec![JEFF_GH.login_path()],
            "[{row}] a bio that proves the DID costs no second GitHub read"
        );
        assert_eq!(
            world.github.social_accounts_reads_of(JEFF_GH.login),
            0,
            "[{row}] my social accounts were never read"
        );
        assert_eq!(
            world.handle_resolutions(),
            0,
            "[{row}] no handle was resolved; atproto paths: {:?}",
            world.bluesky_paths()
        );
    }
}

/// ```gherkin
/// @driving_port @real-io @p1 @p2 @l1
/// Scenario: My Bluesky link proves my DID even when my bio names another DID
///   Given my GitHub bio names a stranger's DID
///   And my GitHub social accounts hold my Bluesky profile link
///   When I link my GitHub account and confirm
///   Then my linked identities show it verified, proved by the social accounts
///   And nothing is refused
/// ```
#[test]
fn my_bluesky_link_proves_my_did_even_when_my_bio_names_another_did() {
    let world = LinkWorld::with_bluesky(&[JEFF_GH], bluesky_world());
    bio_names(&world, JEFF_GH, STRANGER_DID);
    social_accounts_link_to(&world, JEFF_GH, MY_HANDLE);

    let proved = when_i_prove_the_link(&world, JEFF_GH);

    let record = assert_link_published(&proved);
    assert_link_on_pds(&world.env, &record, MY_DID, JEFF_GH);
    assert_proved_by(
        &when_i_list_my_links(&world),
        MY_DID,
        JEFF_GH,
        ProofSource::SocialAccounts,
        "two sources naming different DIDs",
    );
}

/// ```gherkin
/// @driving_port @real-io @p1 @l2 @l3 @e3
/// Scenario Outline: Every Bluesky profile link I can paste proves the same DID
///   Given my link is published and my bio no longer names my DID
///   When my social accounts hold <link form> and I re-check my links
///   Then the re-check reports it verified, proved by the social accounts
///   Examples: the forms the app and a browser produce
///     | link form                                                   |
///     | the plain handle link                                       |
///     | the same link over http                                     |
///     | the same link in capitals                                   |
///     | the same link on the www host                               |
///     | the same link with one trailing slash                       |
///     | the same link with a share query                            |
///     | the same link with two query pairs                          |
///     | the same link with a fragment                               |
///     | the same link with a query and then a fragment              |
///     | a fragment that itself holds a question mark                |
///     | two hashes                                                  |
///     | a bare trailing question mark                               |
///     | my handle in mixed case                                     |
///     | my handle on a custom domain                                |
///     | my DID instead of my handle                                 |
///     | my DID with a trailing slash and a share query              |
/// ```
#[test]
fn every_bluesky_profile_link_i_can_paste_proves_the_same_did() {
    let handle_link = bluesky_link(MY_HANDLE);
    let did_link = bluesky_link(MY_DID);
    let rows: Vec<(&str, String)> = vec![
        ("plain handle link", handle_link.clone()),
        ("over http", format!("http://bsky.app/profile/{MY_HANDLE}")),
        (
            "in capitals",
            format!("HTTPS://BSKY.APP/profile/{MY_HANDLE}"),
        ),
        (
            "www host",
            format!("https://www.bsky.app/profile/{MY_HANDLE}"),
        ),
        ("one trailing slash", format!("{handle_link}/")),
        ("share query", format!("{handle_link}?ref=share")),
        ("two query pairs", format!("{handle_link}?a=1&b=2")),
        ("a fragment", format!("{handle_link}#bio")),
        (
            "query then fragment",
            format!("{handle_link}?ref=share#bio"),
        ),
        (
            "fragment holding a question mark",
            format!("{handle_link}#why?me"),
        ),
        ("two hashes", format!("{handle_link}#a#b")),
        ("bare trailing question mark", format!("{handle_link}?")),
        (
            "handle in mixed case",
            "https://bsky.app/profile/Jeff.OpenLore.dev".to_string(),
        ),
        ("my DID instead of my handle", did_link.clone()),
        (
            "my DID with a slash and a query",
            format!("{did_link}/?ref=share"),
        ),
    ];
    let world = a_world_where_only_my_social_accounts_can_prove_it();

    for (row, url) in rows {
        social_accounts_hold_the_url(&world, JEFF_GH, "bluesky", &url);

        let rechecked = when_i_recheck(&world, &[]);

        assert_eq!(
            rechecked.status, 0,
            "[{row}] re-checking {url} must run;\n--- stdout ---\n{}\n--- stderr ---\n{}",
            rechecked.stdout, rechecked.stderr
        );
        assert_recheck_verified_by(&rechecked, JEFF_GH, ProofSource::SocialAccounts);
    }

    // My handle on a domain of my own, in the world where that spelling is
    // the handle my DID document claims back (one DID claims one handle).
    let own_domain = LinkWorld::with_bluesky(&[JEFF_GH], bluesky_world_of_my_custom_domain());
    given_my_link_is_published_by_my_bio(&own_domain, JEFF_GH);
    bio_drops_the_did(&own_domain, JEFF_GH);
    social_accounts_hold_the_url(
        &own_domain,
        JEFF_GH,
        "bluesky",
        &bluesky_link(MY_CUSTOM_HANDLE),
    );

    let rechecked = when_i_recheck(&own_domain, &[]);

    assert_eq!(
        rechecked.status, 0,
        "[custom-domain handle] re-checking must run;\n--- stdout ---\n{}\n--- stderr ---\n{}",
        rechecked.stdout, rechecked.stderr
    );
    assert_recheck_verified_by(&rechecked, JEFF_GH, ProofSource::SocialAccounts);
}

// =============================================================================
// Refusing, fail-closed, naming what was found (P3)
// =============================================================================

/// ```gherkin
/// @driving_port @real-io @error @p3 @l8 @b4 @b5 @b6 @b7
/// Scenario Outline: Nothing is linked unless a source names my DID, and the refusal names what was found
///   Given my GitHub bio names no DID
///   And my social accounts <social accounts>
///   When I link my GitHub account and confirm
///   Then I am told it is not linked, because <reason>
///   And nothing is published and my linked identities are unchanged
///   Examples:
///     | social accounts                                      | reason                                  |
///     | hold other platforms only                            | there is no Bluesky profile link        |
///     | hold a Bluesky link naming another DID               | the link names someone else's DID       |
///     | hold a Bluesky link whose handle is a stranger's     | the link names someone else's DID       |
///     | hold a Bluesky link whose handle nobody holds        | the handle resolves to no usable account|
///     | hold a stranger's link and an unheld handle          | the link names someone else's DID       |
///     | hold two handles nobody holds                        | the handle resolves to no usable account|
///     | hold a handle whose account disowns it               | the handle resolves to no usable account|
///     | hold a handle whose account has no Bluesky server    | the handle resolves to no usable account|
/// ```
#[test]
fn nothing_is_linked_unless_a_source_names_my_did_and_the_refusal_names_what_was_found() {
    let rows: Vec<(&str, Vec<SocialAccountEntry>, Verdict)> = vec![
        (
            "other platforms only",
            vec![
                SocialAccountEntry::of("mastodon", "https://mastodon.social/@jeffbailey"),
                SocialAccountEntry::generic("https://jeffbailey.example/about"),
            ],
            Verdict::LinkAbsent,
        ),
        (
            "a link naming another DID",
            vec![SocialAccountEntry::bluesky(&bluesky_link(STRANGER_DID))],
            Verdict::LinkDifferentDid,
        ),
        (
            "a handle resolving to another DID",
            vec![SocialAccountEntry::bluesky(&bluesky_link(STRANGER_HANDLE))],
            Verdict::LinkDifferentDid,
        ),
        (
            "a handle nobody holds",
            vec![SocialAccountEntry::bluesky(&bluesky_link(UNHELD_HANDLE))],
            Verdict::HandleUnresolved,
        ),
        (
            "another DID before an unheld handle",
            vec![
                SocialAccountEntry::bluesky(&bluesky_link(UNHELD_HANDLE)),
                SocialAccountEntry::generic(&bluesky_link(STRANGER_DID)),
            ],
            Verdict::LinkDifferentDid,
        ),
        (
            "two handles nobody holds",
            vec![
                SocialAccountEntry::bluesky(&bluesky_link(UNHELD_HANDLE)),
                SocialAccountEntry::generic(&bluesky_link("alsonobody.bsky.social")),
            ],
            Verdict::HandleUnresolved,
        ),
        (
            "a handle its account disowns",
            vec![SocialAccountEntry::bluesky(&bluesky_link(DISOWNED_HANDLE))],
            Verdict::HandleUnresolved,
        ),
        (
            "a handle whose account names no Bluesky server",
            vec![SocialAccountEntry::bluesky(&bluesky_link(NO_PDS_HANDLE))],
            Verdict::HandleUnresolved,
        ),
    ];
    for (row, entries, verdict) in rows {
        let world = a_world_where_my_bio_names_no_did();
        did_document_of(&world, DISOWNED_DID, DidDocPosture::IdMismatch);
        did_document_of(&world, NO_PDS_DID, DidDocPosture::NoPdsService);
        social_accounts_are(&world, JEFF_GH, entries);
        let before = capture_link_universe(&world.env);

        let attempt = when_i_prove_the_link(&world, JEFF_GH);

        assert_link_refused(&attempt, verdict, row);
        assert_no_link_on_pds(&world.env, row);
        assert_shown_in(
            row,
            &when_i_list_my_links(&world),
            MY_DID,
            JEFF_GH,
            Shown::Nothing,
        );
        assert_link_store_unchanged_in(row, &before, &world.env);
    }

    // The account is gone under its login and its number (unchanged, B7).
    let world = LinkWorld::with_bluesky(&[], bluesky_world());
    let before = capture_link_universe(&world.env);
    let attempt = when_i_prove_the_link(&world, JEFF_GH);
    assert_link_refused(&attempt, Verdict::AccountNotFound, "the account is gone");
    assert_link_store_unchanged_in("the account is gone", &before, &world.env);
}

/// ```gherkin
/// @driving_port @real-io @error @p3 @l8 @y4 @y8 @e11
/// Scenario: When my Bluesky link is gone my published link stays published, and I am told where to put it back
///   Given my link is published and my bio no longer names my DID
///   And I have removed the Bluesky link from my social accounts
///   When I re-check my links
///   Then the re-check says there is no Bluesky profile link, and that my bio names no DID either
///   And it names the social accounts section, how many Bluesky links are read,
///     and the bio as the fallback that still works
///   And it never asks me to tidy the link I pasted
///   And my published link is still published, shown as a claim whose proof is gone
/// ```
#[test]
fn when_my_bluesky_link_is_gone_my_published_link_stays_published_and_i_am_told_where_to_put_it_back(
) {
    let world = a_world_where_only_my_social_accounts_can_prove_it();
    social_accounts_hold_other_platforms(&world, JEFF_GH);
    let published_records = world.env.pds.records().len();

    let rechecked = when_i_recheck(&world, &[]);

    assert_recheck_refused(&rechecked, JEFF_GH, Verdict::LinkAbsent, "link removed");
    assert_refusal_names_each_place(&rechecked, BioHeld::NoDid, "link removed");
    assert_eq!(
        world.env.pds.records().len(),
        published_records,
        "a refused re-check never retracts the published link"
    );
    assert_shown(
        &when_i_list_my_links(&world),
        MY_DID,
        JEFF_GH,
        Shown::ProofGone(Verdict::LinkAbsent),
    );
}

/// ```gherkin
/// @driving_port @real-io @error @p3 @l8 @e11
/// Scenario: A refusal names what each place held, the link and the bio alike
///   Given my link is published and my bio names a stranger's DID
///   And my social accounts hold a Bluesky link that proves a second stranger
///   When I re-check my links
///   Then the re-check says the Bluesky link names someone else's DID, and names that DID
///   And it says which DID my bio holds instead
///   And it offers both ways back: the Bluesky link in my social accounts, and the bio
///     while that fallback stands
/// ```
#[test]
fn a_refusal_names_what_each_place_held_the_link_and_the_bio_alike() {
    let world = LinkWorld::with_bluesky(&[JEFF_GH], bluesky_world());
    given_my_link_is_published_by_my_bio(&world, JEFF_GH);
    bio_names(&world, JEFF_GH, STRANGER_DID);
    social_accounts_hold_the_url(&world, JEFF_GH, "bluesky", &bluesky_link(DISOWNED_DID));

    let rechecked = when_i_recheck(&world, &[]);

    assert_recheck_refused(
        &rechecked,
        JEFF_GH,
        Verdict::LinkDifferentDid,
        "both places held another DID",
    );
    assert_refusal_names_the_other_did(&rechecked, DISOWNED_DID, "the link's DID");
    assert_refusal_names_each_place(
        &rechecked,
        BioHeld::AnotherDid(STRANGER_DID),
        "both places held another DID",
    );
}

/// ```gherkin
/// @driving_port @real-io @error @p3 @l3 @l4 @c3
/// Scenario Outline: A URL that is not exactly a Bluesky profile link proves nothing and asks no resolver
///   Given my link is published and my bio no longer names my DID
///   When my social accounts hold <url> and I re-check my links
///   Then the re-check says there is no Bluesky profile link
///   And no Bluesky handle was resolved
///   Examples:
///     | url                                                        |
///     | a look-alike host                                          |
///     | the real host inside another host's path                   |
///     | a hyphenated look-alike host                               |
///     | a profile path with a second segment                       |
///     | a profile path with an empty segment                       |
///     | a path that is not a profile path                          |
///     | a percent-encoded traversal segment                        |
///     | a link carrying user information                           |
///     | a link carrying an explicit port                           |
///     | a path spelled in capitals                                 |
///     | a link over 2048 bytes only because of its query           |
///     | a query holding a non-ASCII character                      |
///     | a fragment holding a non-ASCII character                   |
/// ```
#[test]
fn a_url_that_is_not_exactly_a_bluesky_profile_link_proves_nothing_and_asks_no_resolver() {
    let oversize_query = "a".repeat(2_100);
    let rows: Vec<(&str, String)> = vec![
        (
            "look-alike host",
            format!("https://bsky.app.evil.example/profile/{MY_HANDLE}"),
        ),
        (
            "the host inside another host's path",
            format!("https://evil.example/bsky.app/profile/{MY_HANDLE}"),
        ),
        (
            "hyphenated look-alike host",
            format!("https://bsky-app.com/profile/{MY_HANDLE}"),
        ),
        (
            "a second path segment",
            format!("https://bsky.app/profile/{MY_HANDLE}/posts"),
        ),
        ("an empty segment", "https://bsky.app/profile/".to_string()),
        (
            "not a profile path",
            format!("https://bsky.app/{MY_HANDLE}"),
        ),
        (
            "a percent-encoded traversal segment",
            format!("https://bsky.app/profile/..%2f{MY_HANDLE}"),
        ),
        (
            "user information",
            format!("https://someone@bsky.app/profile/{MY_HANDLE}"),
        ),
        (
            "an explicit port",
            format!("https://bsky.app:8443/profile/{MY_HANDLE}"),
        ),
        (
            "a path in capitals",
            format!("https://bsky.app/PROFILE/{MY_HANDLE}"),
        ),
        (
            "over 2048 bytes only because of its query",
            format!("https://bsky.app/profile/{MY_HANDLE}?x={oversize_query}"),
        ),
        (
            "a non-ASCII character in the query",
            format!("https://bsky.app/profile/{MY_HANDLE}?ref=caf\u{e9}"),
        ),
        (
            "a non-ASCII character in the fragment",
            format!("https://bsky.app/profile/{MY_HANDLE}#caf\u{e9}"),
        ),
    ];
    let world = a_world_where_only_my_social_accounts_can_prove_it();

    for (row, url) in rows {
        social_accounts_hold_the_url(&world, JEFF_GH, "bluesky", &url);
        world.forget_bluesky_requests();

        let rechecked = when_i_recheck(&world, &[]);

        assert_recheck_refused(&rechecked, JEFF_GH, Verdict::LinkAbsent, row);
        assert_eq!(
            world.handle_resolutions(),
            0,
            "[{row}] a URL that is no profile link reaches no resolver; \
             atproto paths: {:?}",
            world.bluesky_paths()
        );
    }
}

/// ```gherkin
/// @driving_port @real-io @error @p3 @l4
/// Scenario Outline: A Bluesky link naming a DID that merely resembles mine proves nothing
///   Given my link is published and my bio no longer names my DID
///   When my social accounts hold a Bluesky link for <did form> and I re-check my links
///   Then the re-check says the link names someone else's DID
///   And no Bluesky handle was resolved
///   Examples:
///     | did form                        |
///     | my DID with one more character  |
///     | my DID without its last character |
///     | my DID in capitals              |
///     | a DID my DID is a prefix of     |
/// ```
#[test]
fn a_bluesky_link_naming_a_did_that_merely_resembles_mine_proves_nothing() {
    let mut shortened = MY_DID.to_string();
    shortened.pop();
    let rows: Vec<(&str, String)> = vec![
        ("one more character", format!("{MY_DID}x")),
        ("one character short", shortened),
        ("in capitals", MY_DID.to_ascii_uppercase()),
        ("a longer DID", MY_DID_PREFIX_COLLIDER.to_string()),
    ];
    let world = a_world_where_only_my_social_accounts_can_prove_it();

    for (row, did) in rows {
        social_accounts_hold_the_url(&world, JEFF_GH, "bluesky", &bluesky_link(&did));
        world.forget_bluesky_requests();

        let rechecked = when_i_recheck(&world, &[]);

        assert_recheck_refused(&rechecked, JEFF_GH, Verdict::LinkDifferentDid, row);
        assert_eq!(
            world.handle_resolutions(),
            0,
            "[{row}] a DID-form link is compared, never resolved; \
             atproto paths: {:?}",
            world.bluesky_paths()
        );
    }
}

// =============================================================================
// Fail closed: an unreadable source records nothing (P3, L7)
// =============================================================================

/// ```gherkin
/// @driving_port @real-io @error @infrastructure-failure @p3 @l7 @b3 @y2 @y11
/// Scenario Outline: While Bluesky resolution cannot be reached nothing is recorded and I am offered the DID form
///   Given my link is published and my bio no longer names my DID
///   And my social accounts hold my Bluesky profile link
///   And <trouble>
///   When I re-check my links
///   Then I am told Bluesky resolution could not be reached and nothing was recorded
///   And the message offers me the DID form of the link, which needs no resolver
///   And my linked identities still show the link as verified, exactly as before
///   Examples:
///     | trouble                                     |
///     | the resolver and directory cannot be reached|
///     | the directory fails on my DID document      |
/// ```
#[test]
fn while_bluesky_resolution_cannot_be_reached_nothing_is_recorded_and_i_am_offered_the_did_form() {
    for row in ["resolution unreachable", "the DID document fails"] {
        let world = a_world_where_only_my_social_accounts_can_prove_it();
        social_accounts_link_to(&world, JEFF_GH, MY_HANDLE);
        let before = capture_link_universe(&world.env);
        if row == "resolution unreachable" {
            bluesky_resolution_is_unavailable(&world);
        } else {
            did_document_of(&world, MY_DID, DidDocPosture::ServerError);
        }

        let rechecked = when_i_recheck(&world, &[]);

        assert_eq!(
            rechecked.status, 0,
            "[{row}] a re-check that could read nothing still ends successfully;\n\
             --- stdout ---\n{}\n--- stderr ---\n{}",
            rechecked.stdout, rechecked.stderr
        );
        assert_resolution_unavailable(&rechecked, row);
        assert_link_store_unchanged_in(row, &before, &world.env);
        assert_shown_in(
            row,
            &when_i_list_my_links(&world),
            MY_DID,
            JEFF_GH,
            Shown::Associated,
        );
    }
}

/// ```gherkin
/// @driving_port @real-io @error @infrastructure-failure @p3 @l7 @b2 @y9 @n2
/// Scenario Outline: While GitHub cannot serve my social accounts nothing is recorded
///   Given my GitHub bio names no DID
///   And GitHub <trouble> on my social accounts
///   When I link my GitHub account and confirm
///   Then I am told GitHub could not be read and nothing was recorded
///   And nothing is published and my proof history is unchanged
///   Examples:
///     | trouble                                  |
///     | has run out of anonymous budget          |
///     | is unavailable                           |
///     | answers nothing for that account         |
///     | answers an object instead of a list      |
///     | answers an entry with no URL             |
///     | answers more entries than are read       |
/// ```
#[test]
fn while_github_cannot_serve_my_social_accounts_nothing_is_recorded() {
    for trouble in SocialAccountsTrouble::ALL {
        let row = format!("{trouble:?}");
        let world = a_world_where_my_bio_names_no_did();
        social_accounts_link_to(&world, JEFF_GH, MY_HANDLE);
        social_accounts_read_breaks(&world, JEFF_GH, trouble);
        let before = capture_link_universe(&world.env);

        let attempt = when_i_prove_the_link(&world, JEFF_GH);

        assert_github_unavailable(&attempt, &row);
        assert_no_link_on_pds(&world.env, &row);
        assert_link_store_unchanged_in(&row, &before, &world.env);
    }
}

// =============================================================================
// What one check may cost (L5, L6)
// =============================================================================

/// ```gherkin
/// @driving_port @real-io @p1 @l6 @n4 @y4
/// Scenario Outline: A crowded profile costs at most four handle resolutions
///   Given my link is published and my bio no longer names my DID
///   When my social accounts hold <links> and I re-check my links
///   Then at most four Bluesky handles were resolved
///   And the re-check reports <outcome>
///   Examples:
///     | links                                               | outcome                    |
///     | eight handles nobody holds                          | no usable Bluesky account  |
///     | the same unheld handle eight times                  | no usable Bluesky account  |
///     | my DID first, then eight handles nobody holds       | verified, from social accounts |
/// ```
#[test]
fn a_crowded_profile_costs_at_most_four_handle_resolutions() {
    let eight_unheld: Vec<SocialAccountEntry> = (1..=8)
        .map(|i| SocialAccountEntry::generic(&bluesky_link(&format!("nobody{i}.bsky.social"))))
        .collect();
    let world = a_world_where_only_my_social_accounts_can_prove_it();

    // Eight distinct handles nobody holds: four resolutions, then it stops.
    social_accounts_are(&world, JEFF_GH, eight_unheld.clone());
    world.forget_bluesky_requests();
    let rechecked = when_i_recheck(&world, &[]);
    assert_recheck_refused(
        &rechecked,
        JEFF_GH,
        Verdict::HandleUnresolved,
        "eight unheld handles",
    );
    assert_eq!(
        world.handle_resolutions(),
        LINKS_READ,
        "eight links cost four resolutions, no more; atproto paths: {:?}",
        world.bluesky_paths()
    );

    // The same handle eight times is one reference: one resolution.
    social_accounts_are(
        &world,
        JEFF_GH,
        (0..8)
            .map(|_| SocialAccountEntry::generic(&bluesky_link(UNHELD_HANDLE)))
            .collect(),
    );
    world.forget_bluesky_requests();
    let rechecked = when_i_recheck(&world, &[]);
    assert_recheck_refused(
        &rechecked,
        JEFF_GH,
        Verdict::HandleUnresolved,
        "the same handle eight times",
    );
    assert_eq!(
        world.handle_resolutions(),
        1,
        "one reference listed eight times is resolved once; atproto paths: {:?}",
        world.bluesky_paths()
    );

    // A DID-form link naming me, before the handles: no resolution at all.
    let mut did_first = vec![SocialAccountEntry::generic(&bluesky_link(MY_DID))];
    did_first.extend(eight_unheld);
    social_accounts_are(&world, JEFF_GH, did_first);
    world.forget_bluesky_requests();
    let rechecked = when_i_recheck(&world, &[]);
    assert_recheck_verified_by(&rechecked, JEFF_GH, ProofSource::SocialAccounts);
    assert_eq!(
        world.handle_resolutions(),
        0,
        "a DID-form link that names me is compared before any handle is \
         resolved; atproto paths: {:?}",
        world.bluesky_paths()
    );
}

/// What one generated GitHub profile says about a DID, as a user would
/// describe it: the bio, then the social accounts in the order GitHub serves.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ProfileWorld {
    bio: BioState,
    entries: Vec<LinkKind>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BioState {
    NamesMe,
    NamesAnother,
    NamesNoDid,
    Absent,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LinkKind {
    MyDid,
    AnotherDid,
    MyHandle,
    AnotherHandle,
    UnheldHandle,
    NotBluesky,
}

impl LinkKind {
    fn entry(self) -> SocialAccountEntry {
        match self {
            LinkKind::MyDid => SocialAccountEntry::bluesky(&bluesky_link(MY_DID)),
            LinkKind::AnotherDid => SocialAccountEntry::bluesky(&bluesky_link(STRANGER_DID)),
            LinkKind::MyHandle => SocialAccountEntry::bluesky(&bluesky_link(MY_HANDLE)),
            LinkKind::AnotherHandle => SocialAccountEntry::bluesky(&bluesky_link(STRANGER_HANDLE)),
            LinkKind::UnheldHandle => SocialAccountEntry::bluesky(&bluesky_link(UNHELD_HANDLE)),
            LinkKind::NotBluesky => {
                SocialAccountEntry::of("mastodon", "https://mastodon.social/@jeffbailey")
            }
        }
    }
}

fn a_generated_profile() -> impl Strategy<Value = ProfileWorld> {
    let bio = prop_oneof![
        Just(BioState::NamesMe),
        Just(BioState::NamesAnother),
        Just(BioState::NamesNoDid),
        Just(BioState::Absent),
    ];
    let kind = prop_oneof![
        Just(LinkKind::MyDid),
        Just(LinkKind::AnotherDid),
        Just(LinkKind::MyHandle),
        Just(LinkKind::AnotherHandle),
        Just(LinkKind::UnheldHandle),
        Just(LinkKind::NotBluesky),
    ];
    (bio, prop::collection::vec(kind, 0..=5))
        .prop_map(|(bio, entries)| ProfileWorld { bio, entries })
}

/// L5: one proof check asks GitHub at most once more, and not at all when the
/// bio already proved the DID; L6: it resolves at most `BLUESKY_LINK_LIMIT`
/// handles, and none when the bio or a DID-form link already proved it. The
/// observation is the request-path log of the loopback doubles, never a
/// production counter. The must-include worlds (a bio that proves it, a bio
/// naming another DID, an account with no bio) are the explicit rows below.
#[test]
fn one_proof_check_asks_github_at_most_once_more_and_not_at_all_when_my_bio_proves_it() {
    let world = LinkWorld::with_bluesky(&[JEFF_GH], bluesky_world());
    given_my_link_is_published_by_my_bio(&world, JEFF_GH);

    let check = |profile: &ProfileWorld| {
        match profile.bio {
            BioState::NamesMe => bio_names(&world, JEFF_GH, MY_DID),
            BioState::NamesAnother => bio_names(&world, JEFF_GH, STRANGER_DID),
            BioState::NamesNoDid => bio_is(&world, JEFF_GH, Some(NO_DID_BIO)),
            BioState::Absent => bio_is(&world, JEFF_GH, None),
        }
        social_accounts_are(
            &world,
            JEFF_GH,
            profile.entries.iter().map(|k| k.entry()).collect(),
        );
        let github_so_far = world.github_paths().len();
        world.forget_bluesky_requests();

        let rechecked = when_i_recheck(&world, &[]);

        assert_eq!(
            rechecked.status, 0,
            "re-checking must run for {profile:?};\n--- stdout ---\n{}\n--- stderr ---\n{}",
            rechecked.stdout, rechecked.stderr
        );
        // The reference prediction, written from the rule and not from the
        // production decision: the bio proves it exactly when it names my DID.
        let bio_proves = profile.bio == BioState::NamesMe;
        let expected: Vec<String> = if bio_proves {
            vec![JEFF_GH.login_path()]
        } else {
            vec![JEFF_GH.login_path(), social_path(JEFF_GH)]
        };
        assert_eq!(
            world.github_paths_since(github_so_far),
            expected,
            "one check costs one GitHub read when the bio proves it and two \
             when it does not, for {profile:?}"
        );
        let resolutions = world.handle_resolutions();
        assert!(
            resolutions <= LINKS_READ,
            "at most {LINKS_READ} handle resolutions per check, saw \
             {resolutions} for {profile:?}"
        );
        let a_did_form_names_me = profile
            .entries
            .iter()
            .filter(|k| **k != LinkKind::NotBluesky)
            .take(LINKS_READ)
            .any(|k| *k == LinkKind::MyDid);
        if bio_proves || a_did_form_names_me {
            assert_eq!(
                resolutions, 0,
                "nothing is resolved once the bio or a DID-form link proved \
                 it, for {profile:?}"
            );
        }
    };

    // The must-include worlds, as explicit cases.
    for profile in [
        ProfileWorld {
            bio: BioState::NamesMe,
            entries: vec![LinkKind::MyHandle],
        },
        ProfileWorld {
            bio: BioState::NamesAnother,
            entries: vec![LinkKind::MyHandle],
        },
        ProfileWorld {
            bio: BioState::Absent,
            entries: vec![LinkKind::MyHandle],
        },
    ] {
        check(&profile);
    }

    proptest!(ProptestConfig::with_cases(32), |(profile in a_generated_profile())| {
        check(&profile);
    });
}

// =============================================================================
// Any reader re-checks it from public data (P4)
// =============================================================================

/// ```gherkin
/// @driving_port @real-io @p4 @federation
/// Scenario: Anyone can re-check my proof from public data, with no token of mine
///   Given my link is published, my bio no longer names my DID, and my social
///     accounts hold my Bluesky profile link
///   When I re-check my links with no GitHub token configured
///   Then it is verified from the social accounts
///   And the only things asked for were my public GitHub profile, my public social accounts, my handle and my DID document
///   And no credential was ever sent
///   And my published link names my DID, my GitHub account and the two public evidence URLs
/// ```
#[test]
fn anyone_can_recheck_my_proof_from_public_data_with_no_token_of_mine() {
    let world = LinkWorld::with_bluesky(&[JEFF_GH], bluesky_world());
    let record = given_my_link_is_published_by_my_bio(&world, JEFF_GH);
    bio_drops_the_did(&world, JEFF_GH);
    social_accounts_link_to(&world, JEFF_GH, MY_HANDLE);
    let github_so_far = world.github_paths().len();
    world.forget_bluesky_requests();

    let rechecked = when_i_recheck(&world, &[]);

    assert_recheck_verified_by(&rechecked, JEFF_GH, ProofSource::SocialAccounts);
    assert_eq!(
        world.github_paths_since(github_so_far),
        vec![JEFF_GH.login_path(), social_path(JEFF_GH)],
        "a re-check reads only the two public GitHub endpoints"
    );
    assert_eq!(
        world.bluesky_paths(),
        vec![
            "/xrpc/com.atproto.identity.resolveHandle".to_string(),
            format!("/{MY_DID}"),
        ],
        "a re-check resolves the handle and reads the DID document, both public"
    );
    assert!(
        world.github.tokens_seen().is_empty(),
        "a proof needs no credential of mine: GitHub was sent {:?}",
        world.github.tokens_seen()
    );
    assert_link_on_pds(&world.env, &record, MY_DID, JEFF_GH);
}

/// ```gherkin
/// @driving_port @real-io @p2 @p4 @uc-8
/// Scenario: Reading my GitHub profile alone never takes my verified standing away
///   Given my link is published and my bio no longer names my DID
///   When someone reads my GitHub person page
///   Then my profile was read and my social accounts were not
///   And nothing new is recorded about my proof
///   And my linked identities still show the link as verified
/// ```
#[test]
fn reading_my_github_profile_alone_never_takes_my_verified_standing_away() {
    let world = a_world_where_only_my_social_accounts_can_prove_it();
    social_accounts_link_to(&world, JEFF_GH, MY_HANDLE);
    let checks_before = link_checks(&world.env);
    let github_so_far = world.github_paths().len();

    when_i_read_the_profile(&world, JEFF_GH);

    let asked = world.github_paths_since(github_so_far);
    assert!(
        asked.contains(&JEFF_GH.login_path()),
        "reading the person reads the public profile; asked for {asked:?}"
    );
    assert_eq!(
        world.github.social_accounts_reads_of(JEFF_GH.login),
        0,
        "a person read costs no social-accounts request; asked for {asked:?}"
    );
    assert_eq!(
        link_checks(&world.env),
        checks_before,
        "a profile in hand can prove a link, never disprove one"
    );
    assert_proved_by(
        &when_i_list_my_links(&world),
        MY_DID,
        JEFF_GH,
        ProofSource::Bio,
        "after a person read",
    );
}
