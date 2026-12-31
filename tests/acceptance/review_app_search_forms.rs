//! What a person may type in the search box (ADR-009 Amendment 2026-12-31,
//! S2 to S7), under the public-repo gate (ADR-016 D3, I-PUB-1).
//!
//! Driving port: the REAL `openlore-review-app` over HTTP, opened by a
//! signed-out, JS-less browser. Driven-external doubles: `FakeIndex` (the
//! claim index, exact matching as the real one does), `FakeGithubAccounts`
//! (profiles, social accounts, and the gate's one GraphQL question) and the
//! fake PLC directory / handle resolver.
//!
//! The report under test: "searching a recently indexed repo or any repo for
//! that matter has no results". Every scenario here types what a person
//! types, and reads what the page gives back.

#[path = "support/review_app/mod.rs"]
mod review_app;

use openlore_test_support::fake_github_accounts::SocialAccountEntry;
use openlore_test_support::{GithubAccount, GithubRepo};
use review_app::claim_index::{FakeIndex, IndexedRow};
use review_app::*;

// =============================================================================
// The world, and the steps every scenario here is written in
// =============================================================================

/// The repo the scenarios search for, in GitHub's own spelling.
const HARBOUR_OWNER: &str = "Lumenforge";
const HARBOUR_NAME: &str = "HarborLight";
/// A repo whose author stored the subject in another letter case.
const TIDEGLASS_OWNER: &str = "Fernwright";
const TIDEGLASS_NAME: &str = "TideGlass";
/// A repo of the canonical fixtures, which GitHub serves as public.
const TIDEPOOL: &str = "github:priyaraman/tidepool";

/// ADR-016 D3: what `/search` says instead of the rows it left out.
/// Dmitri's one claim about that repo.
const HARBOUR_CID: &str = "bafyreidmitriclaimaboutharborlight000000000000000001";

const HIDDEN_NOTICE: &str =
    "Some results are hidden because their repos are not public or could not be checked";

/// GIVEN the claim index holds `rows`, and the app is wired to it.
fn given_the_index_holds(rows: Vec<IndexedRow>) -> (ReviewWorld, FakeIndex) {
    let index = FakeIndex::start(rows);
    let url = index.url.clone();
    let world = ReviewWorld::with_settings(|settings| {
        settings
            .extra_env
            .push(("OPENLORE_INDEXER_URL".to_string(), url));
    });
    (world, index)
}

/// GIVEN GitHub serves `owner/name` as a plain public repo of its own.
fn given_github_serves(world: &ReviewWorld, owner: &str, name: &str, id: u64) {
    world
        .github
        .register(GithubAccount::new(owner, id).repo(GithubRepo::owned(name)));
}

/// GIVEN Dmitri published that `subject` embodies memory safety.
fn claim_about(subject: &str, cid: &str) -> IndexedRow {
    IndexedRow::by(Persona::Dmitri, cid, subject, "memory-safety")
}

/// GIVEN `persona` published that priyaraman/tidepool embodies memory safety.
fn claim_by(persona: Persona, cid: &str) -> IndexedRow {
    IndexedRow::by(persona, cid, TIDEPOOL, "memory-safety")
}

/// WHEN someone searches `dimension` for `typed`, as the page's own form
/// sends it.
fn when_searches(world: &ReviewWorld, dimension: &str, typed: &str) -> Page {
    let mut reader = world.browser();
    let page = reader
        .open(&format!("/search?dim={dimension}&q={}", encoded(typed)))
        .clone();
    show(&format!("the results for {typed:?}"), &page);
    page
}

/// Every value the index was asked for, by dimension.
fn asked_for(index: &FakeIndex) -> Vec<(String, String)> {
    index
        .asked()
        .into_iter()
        .map(|a| (a.dimension, a.value))
        .collect()
}

/// `true` when the index was asked `dimension` for `value`.
fn was_asked(index: &FakeIndex, dimension: &str, value: &str) -> bool {
    asked_for(index)
        .iter()
        .any(|(d, v)| d == dimension && v == value)
}

/// Every value the index was asked for after `mark` searches had been made.
fn asked_since(index: &FakeIndex, mark: usize) -> Vec<(String, String)> {
    asked_for(index).into_iter().skip(mark).collect()
}

/// `true` when the index was asked `dimension` for `value` after `mark`.
fn was_asked_since(index: &FakeIndex, mark: usize, dimension: &str, value: &str) -> bool {
    asked_since(index, mark)
        .iter()
        .any(|(d, v)| d == dimension && v == value)
}

/// The dimension the menu shows as chosen.
fn the_dimension_shown(page: &Page) -> String {
    let chosen: Vec<String> = page
        .html
        .split("<option ")
        .skip(1)
        .filter_map(|rest| rest.split('>').next())
        .filter(|tag| tag.contains("selected"))
        .filter_map(|tag| html::attr(&format!("<option {tag}>"), "value"))
        .collect();
    assert_eq!(
        chosen.len(),
        1,
        "the menu must show exactly one chosen dimension:\n{}",
        page.html
    );
    chosen[0].clone()
}

/// Where every link on the page leads.
fn hrefs(page: &Page) -> Vec<String> {
    html::links(&page.html)
        .into_iter()
        .map(|(_, href)| href)
        .collect()
}

/// THEN the page shows the claim `cid` as a row of its own, exactly once, and
/// does not also say that it found nothing. The row is read by the counter
/// link that carries the claim's CID: a repo NAME alone is also rendered by
/// the link an empty answer offers, so it cannot stand for a found claim.
fn then_the_claim_shows_once(page: &Page, cid: &str, typed: &str) {
    assert_eq!(
        page.html.matches(&format!("target={cid}")).count(),
        1,
        "WHAT: typing {typed:?} did not show the claim {cid} exactly once.\n\
         WHY: each of these texts names the same thing, so each must find the \
         same one claim (ADR-009 S2, S3).\n\
         HOW: read the typed text, then show the rows it found.\nPage:\n{}",
        page.text()
    );
    assert!(
        !page.shows("No matching claims"),
        "WHAT: typing {typed:?} showed a claim AND said it found none.\n\
         WHY: a page with rows never says there are no matching claims.\n\
         Page:\n{}",
        page.text()
    );
}

/// THEN `name` is nowhere in the WHOLE response (ADR-016 I-PUB-1).
fn then_no_name_of(page: &Page, name: &str) {
    let needle = name.to_ascii_lowercase();
    assert!(
        !page.html.to_ascii_lowercase().contains(&needle),
        "the body must not carry {name:?}:\n{}",
        page.html
    );
    for (header, value) in &page.headers {
        assert!(
            !value.to_ascii_lowercase().contains(&needle),
            "header {header} must not carry {name:?}: {value}"
        );
    }
    for cookie in &page.set_cookies {
        assert!(
            !cookie.to_ascii_lowercase().contains(&needle),
            "a cookie must not carry {name:?}: {cookie}"
        );
    }
}

/// Everything but an unreserved character travels encoded, so a `#`, a `?` or
/// a `/` the person typed reaches the app as typed.
fn encoded(value: &str) -> String {
    value
        .bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                (b as char).to_string()
            }
            other => format!("%{other:02X}"),
        })
        .collect()
}

// =============================================================================
// S2 — every way of writing a GitHub repo
// =============================================================================

/// ```gherkin
/// Scenario Outline: Every way of writing a repo finds the same claim
///   Given Dmitri published that Lumenforge/HarborLight embodies memory safety
///   And GitHub serves that repo as public
///   When a visitor searches the repo dimension for <typed>
///   Then his claim shows, and the index was asked for that one repo
/// ```
#[test]
fn every_way_of_writing_a_github_repo_finds_the_same_claim() {
    const FORMS: [&str; 15] = [
        "Lumenforge/HarborLight",
        "lumenforge/harborlight",
        "LUMENFORGE/HARBORLIGHT",
        "github:lumenforge/harborlight",
        "github.com/lumenforge/harborlight",
        "www.github.com/lumenforge/harborlight",
        "http://github.com/lumenforge/harborlight",
        "https://github.com/lumenforge/harborlight",
        "https://www.github.com/lumenforge/harborlight",
        "https://github.com/lumenforge/harborlight/",
        "https://github.com/lumenforge/harborlight.git",
        "https://github.com/lumenforge/harborlight/tree/main",
        "https://github.com/lumenforge/harborlight?tab=readme-ov-file",
        "https://github.com/lumenforge/harborlight#readme",
        "git@github.com:lumenforge/harborlight.git",
    ];
    const SSH_URL: &str = "ssh://git@github.com/lumenforge/harborlight.git";
    // S1: outer spaces do not count.
    const SPACED: &str = "  lumenforge/harborlight  ";
    let subject = format!("github:{HARBOUR_OWNER}/{HARBOUR_NAME}");

    let (world, index) = given_the_index_holds(vec![claim_about(&subject, HARBOUR_CID)]);
    given_github_serves(&world, HARBOUR_OWNER, HARBOUR_NAME, 9_910_077);

    for typed in FORMS.iter().copied().chain([SSH_URL, SPACED]) {
        let mark = asked_for(&index).len();

        let page = when_searches(&world, "subject", typed);

        assert_eq!(page.status, 200, "{typed}:\n{}", page.text());
        then_the_claim_shows_once(&page, HARBOUR_CID, typed);
        assert!(
            was_asked_since(&index, mark, "subject", &subject),
            "WHAT: typing {typed:?} never asked the index for {subject:?}.\n\
             WHY: a repo's claims are stored under GitHub's spelling of it \
             (ADR-009 S2).\nHOW: ask for the spelling the gate answered with.\n\
             The index was asked: {:?}",
            asked_for(&index)
        );
    }
}

/// ```gherkin
/// Scenario Outline: A look-alike host is not GitHub
///   Given Dmitri published a claim about Lumenforge/HarborLight
///   When a visitor searches the repo dimension for <look-alike>
///   Then the index was asked for that very text, and no claim shows
/// ```
#[test]
fn a_look_alike_host_is_not_github() {
    let subject = format!("github:{HARBOUR_OWNER}/{HARBOUR_NAME}");
    for typed in [
        "github.com.example/lumenforge/harborlight",
        "https://github.com.example/lumenforge/harborlight",
        "notgithub.com/lumenforge/harborlight",
        "https://notgithub.com/lumenforge/harborlight",
    ] {
        let (world, index) = given_the_index_holds(vec![claim_about(
            &subject,
            "bafyreidmitriclaimaboutharborlight000000000000000002",
        )]);
        given_github_serves(&world, HARBOUR_OWNER, HARBOUR_NAME, 9_910_077);

        let page = when_searches(&world, "subject", typed);

        assert_eq!(page.status, 200, "{typed}:\n{}", page.text());
        assert!(
            was_asked(&index, "subject", typed),
            "WHAT: {typed:?} was not searched as typed.\n\
             WHY: a look-alike host is not GitHub (ADR-009 S2), so the text \
             is a subject of its own.\nHOW: read a GitHub repo only from \
             github.com itself.\nThe index was asked: {:?}",
            asked_for(&index)
        );
        assert!(
            !was_asked(&index, "subject", &subject),
            "WHAT: {typed:?} was read as the GitHub repo {subject:?}.\n\
             WHY: github.com.example and notgithub.com are other hosts \
             (ADR-009 S2).\nHOW: match the host exactly.\nThe index was \
             asked: {:?}",
            asked_for(&index)
        );
        assert!(
            !page.shows("memory-safety"),
            "a look-alike host must find no claim about the real repo:\n{}",
            page.text()
        );
    }
}

/// ```gherkin
/// Scenario: GitHub's spelling and the typed spelling are both searched
///   Given Fernwright/TideGlass is public, and a claim is stored under the
///     owner's own lower-case spelling of it
///   When a visitor types the repo in GitHub's spelling
///   Then both spellings were asked for, and the claim shows once
/// ```
#[test]
fn github_spelling_and_the_typed_spelling_are_both_searched() {
    let typed_subject = format!("github:{TIDEGLASS_OWNER}/{TIDEGLASS_NAME}").to_ascii_lowercase();
    let cid = "bafyreidmitriclaimabouttideglass0000000000000000001";
    let (world, index) = given_the_index_holds(vec![claim_about(&typed_subject, cid)]);
    given_github_serves(&world, TIDEGLASS_OWNER, TIDEGLASS_NAME, 9_910_078);

    let page = when_searches(
        &world,
        "subject",
        &format!("{TIDEGLASS_OWNER}/{TIDEGLASS_NAME}"),
    );

    assert_eq!(page.status, 200, "{}", page.text());
    for wanted in [
        format!("github:{TIDEGLASS_OWNER}/{TIDEGLASS_NAME}"),
        typed_subject.clone(),
    ] {
        assert!(
            was_asked(&index, "subject", &wanted),
            "WHAT: the index was never asked for {wanted:?}.\n\
             WHY: a subject is stored in the spelling its author used, so both \
             GitHub's spelling and the typed one are searched (ADR-009 S2).\n\
             HOW: ask for both when they differ.\nThe index was asked: {:?}",
            asked_for(&index)
        );
    }
    then_the_claim_shows_once(&page, cid, &format!("{TIDEGLASS_OWNER}/{TIDEGLASS_NAME}"));
}

/// ```gherkin
/// Scenario: A claim found by both spellings shows once
///   Given a claim about Fernwright/TideGlass in GitHub's own spelling
///   When a visitor searches that repo
///   Then the claim shows exactly once
/// ```
#[test]
fn a_claim_found_by_both_spellings_shows_once() {
    let subject = format!("github:{TIDEGLASS_OWNER}/{TIDEGLASS_NAME}");
    let cid = "bafyreidmitriclaimabouttideglass0000000000000000002";
    for typed in [
        format!("{TIDEGLASS_OWNER}/{TIDEGLASS_NAME}"),
        format!("{TIDEGLASS_OWNER}/{TIDEGLASS_NAME}").to_ascii_lowercase(),
    ] {
        let (world, index) = given_the_index_holds(vec![claim_about(&subject, cid)]);
        given_github_serves(&world, TIDEGLASS_OWNER, TIDEGLASS_NAME, 9_910_079);

        let page = when_searches(&world, "subject", &typed);

        let shown = page.html.matches(&format!("target={cid}")).count();
        assert!(
            shown > 0,
            "WHAT: typing {typed:?} found no claim.\nThe index was asked: \
             {:?}\nPage:\n{}",
            asked_for(&index),
            page.text()
        );
        assert_eq!(
            shown,
            1,
            "WHAT: typing {typed:?} showed the one claim {} times.\n\
             WHY: a claim found by both spellings shows once (ADR-009 S2).\n\
             HOW: join the two answers by claim.\nThe index was asked: {:?}\n\
             Page:\n{}",
            page.html.matches(&format!("target={cid}")).count(),
            asked_for(&index),
            page.text()
        );
    }
}

/// ```gherkin
/// Scenario: A renamed repo is searched under its new name
///   Given GitHub says Lumenforge/Beaconlight is now Lumenforge/HarborLight
///   And Dmitri's claim names the new name
///   When a visitor searches the old name
///   Then the claim shows, and the old name is nowhere on the page
/// ```
#[test]
fn a_renamed_repo_is_searched_under_its_new_name() {
    const OLD_NAME: &str = "Beaconlight";
    const RENAMED_CID: &str = "bafyreidmitriclaimaboutharborlight000000000000000003";
    let subject = format!("github:{HARBOUR_OWNER}/{HARBOUR_NAME}");
    let (world, index) = given_the_index_holds(vec![claim_about(&subject, RENAMED_CID)]);
    world
        .github
        .register(GithubAccount::new(HARBOUR_OWNER, 9_910_080).repo(GithubRepo::owned(OLD_NAME)));
    world
        .github
        .rename_repo(HARBOUR_OWNER, OLD_NAME, HARBOUR_NAME);

    let page = when_searches(&world, "subject", &format!("{HARBOUR_OWNER}/{OLD_NAME}"));

    assert_eq!(page.status, 200, "{}", page.text());
    assert!(
        was_asked(&index, "subject", &subject),
        "WHAT: the renamed repo was not searched under its new name.\n\
         WHY: GitHub answers the old name with the repo's current name \
         (ADR-009 S2).\nHOW: search the name the gate answered with.\n\
         The index was asked: {:?}",
        asked_for(&index)
    );
    then_the_claim_shows_once(&page, RENAMED_CID, &format!("{HARBOUR_OWNER}/{OLD_NAME}"));
    assert!(
        page.shows(&format!("{HARBOUR_OWNER}/{HARBOUR_NAME}")),
        "WHAT: the row does not name the repo's new name.\nPage:\n{}",
        page.text()
    );
    then_no_name_of(&page, OLD_NAME);
}

// =============================================================================
// S3 — every way of naming a person
// =============================================================================

/// ```gherkin
/// Scenario Outline: Every way of naming a person finds their claims
///   Given Priya published that priyaraman/tidepool embodies memory safety
///   And her GitHub bio names her DID
///   When a visitor searches the contributor dimension for <typed>
///   Then her claim shows, and the index was asked for her DID
/// ```
#[test]
fn every_way_of_naming_a_person_finds_their_claims() {
    const PRIYA_CID: &str = "bafyreipriyaclaimabouttidepool000000000000000000001";
    let did = Persona::Priya.did();
    let handle = Persona::Priya.handle();
    let login = Persona::Priya.github_login();
    let forms: Vec<String> = vec![
        did.to_string(),
        format!("{did}#atproto"),
        handle.to_string(),
        format!("@{handle}"),
        handle.to_ascii_uppercase(),
        format!("bsky.app/profile/{handle}"),
        format!("https://bsky.app/profile/{handle}"),
        format!("https://bsky.app/profile/{did}"),
        login.to_string(),
        format!("@{login}"),
        format!("github:{login}"),
        format!("github.com/{login}"),
        format!("https://github.com/{login}"),
        // S1: outer spaces do not count.
        format!("  {handle}  "),
    ];

    let (world, index) = given_the_index_holds(vec![claim_by(Persona::Priya, PRIYA_CID)]);

    for typed in forms {
        let mark = asked_for(&index).len();

        let page = when_searches(&world, "contributor", &typed);

        assert_eq!(page.status, 200, "{typed}:\n{}", page.text());
        assert!(
            was_asked_since(&index, mark, "contributor", did),
            "WHAT: typing {typed:?} never asked the index for {did}.\n\
             WHY: a DID, a handle, a bsky.app address and a GitHub login all \
             name one person (ADR-009 S3, S4).\n\
             HOW: read the typed text into one person before asking.\n\
             The index was asked: {:?}",
            asked_since(&index, mark)
        );
        then_the_claim_shows_once(&page, PRIYA_CID, &typed);
    }
}

// =============================================================================
// S4 — a GitHub login is tied to a person by public evidence only
// =============================================================================

/// ```gherkin
/// Scenario: A Bluesky link on the GitHub profile is evidence
///   Given Aisha's GitHub bio names no DID, and her profile links to her
///     Bluesky profile
///   When a visitor searches for her GitHub login
///   Then her claim shows, and the page says the profile links to her
/// ```
#[test]
fn a_bluesky_link_on_the_github_profile_is_evidence() {
    const AISHA_CID: &str = "bafyreiaishaclaimabouttidepool000000000000000000001";
    let (world, index) = given_the_index_holds(vec![claim_by(Persona::Aisha, AISHA_CID)]);
    removes_did_from_bio(&world, Persona::Aisha);
    puts_bluesky_link_in_social_accounts(&world, Persona::Aisha);

    let page = when_searches(&world, "contributor", Persona::Aisha.github_login());

    assert_eq!(page.status, 200, "{}", page.text());
    assert!(
        was_asked(&index, "contributor", Persona::Aisha.did()),
        "WHAT: the Bluesky link on the GitHub profile was not read as \
         evidence.\nWHY: the profile's Bluesky links tie a login to a person \
         (ADR-009 S4).\nThe index was asked: {:?}",
        asked_for(&index)
    );
    assert!(
        page.shows(&format!(
            "The GitHub profile {} links to",
            Persona::Aisha.github_login()
        )),
        "WHAT: the page did not say whose profile said so.\n\
         WHY: GitHub's side alone is evidence that the profile SAYS so \
         (ADR-009 S4).\nPage:\n{}",
        page.text()
    );
    then_the_claim_shows_once(&page, AISHA_CID, Persona::Aisha.github_login());
}

/// ```gherkin
/// Scenario: A profile that links to several people searches all of them
///   Given Sam's GitHub profile links to Priya's and to Dmitri's Bluesky
///     profiles
///   When a visitor searches for Sam's GitHub login
///   Then both people's claims show, each under its own author
/// ```
#[test]
fn a_profile_that_links_to_several_people_searches_all_of_them() {
    let people = [
        (
            Persona::Priya,
            "bafyreipriyaclaimabouttidepool000000000000000000002",
        ),
        (
            Persona::Dmitri,
            "bafyreidmitriclaimabouttidepool00000000000000000002",
        ),
    ];
    let (world, index) =
        given_the_index_holds(people.iter().map(|(p, cid)| claim_by(*p, cid)).collect());
    world.github.set_social_accounts(
        Persona::Sam.github_login(),
        vec![
            SocialAccountEntry::bluesky(&format!(
                "https://bsky.app/profile/{}",
                Persona::Priya.handle()
            )),
            SocialAccountEntry::bluesky(&format!(
                "https://bsky.app/profile/{}",
                Persona::Dmitri.handle()
            )),
        ],
    );

    let page = when_searches(&world, "contributor", Persona::Sam.github_login());

    assert_eq!(page.status, 200, "{}", page.text());
    for (persona, cid) in people {
        assert!(
            was_asked(&index, "contributor", persona.did()),
            "WHAT: {} was not searched.\nWHY: a profile that links to several \
             people searches all of them (ADR-009 S4).\nThe index was asked: \
             {:?}",
            persona.did(),
            asked_for(&index)
        );
        then_the_claim_shows_once(&page, cid, Persona::Sam.github_login());
        assert!(
            page.shows(persona.did()),
            "WHAT: {}'s claim lost its author (I-AV-2).\nPage:\n{}",
            persona.handle(),
            page.text()
        );
    }
}

/// ```gherkin
/// Scenario: A profile that names one person twice shows each claim once
///   Given Priya's GitHub bio names her DID, and her profile also links to
///     her Bluesky profile
///   When a visitor searches for her GitHub login
///   Then each of her claims shows once, not twice
/// ```
#[test]
fn a_profile_that_names_one_person_twice_shows_each_claim_once() {
    const FIRST: &str = "bafyreipriyaclaimabouttidepool000000000000000000004";
    const SECOND: &str = "bafyreipriyaclaimaboutquilldocs0000000000000000004";
    let (world, _index) = given_the_index_holds(vec![
        IndexedRow::by(Persona::Priya, FIRST, TIDEPOOL, "memory-safety"),
        IndexedRow::by(
            Persona::Priya,
            SECOND,
            "github:priyaraman/quill-docs",
            "documentation-first",
        ),
    ]);
    // Her bio already names her DID; the link says the same thing again.
    puts_bluesky_link_in_social_accounts(&world, Persona::Priya);

    let page = when_searches(&world, "contributor", Persona::Priya.github_login());

    assert_eq!(page.status, 200, "{}", page.text());
    for cid in [FIRST, SECOND] {
        then_the_claim_shows_once(&page, cid, Persona::Priya.github_login());
    }
}

/// ```gherkin
/// Scenario: A link only the app's own store holds is never used
///   Given Aisha verified her GitHub account in the app
///   And her GitHub profile then stopped naming any DID or Bluesky profile
///   When a visitor searches for her GitHub login
///   Then nothing of hers shows: a visitor learns no link she did not publish
/// ```
#[test]
fn a_link_only_the_apps_own_store_holds_is_never_used() {
    let (world, index) = given_the_index_holds(vec![claim_by(
        Persona::Aisha,
        "bafyreiaishaclaimabouttidepool000000000000000000002",
    )]);
    given_github_verified(&world, Persona::Aisha);
    removes_did_from_bio(&world, Persona::Aisha);
    removes_bluesky_link_from_social_accounts(&world, Persona::Aisha);

    let page = when_searches(&world, "contributor", Persona::Aisha.github_login());

    assert_eq!(page.status, 200, "{}", page.text());
    assert!(
        !was_asked(&index, "contributor", Persona::Aisha.did()),
        "WHAT: the app's own stored account link was used for a search.\n\
         WHY: a visitor must not learn a link the person did not publish \
         (ADR-009 S4).\nHOW: read public evidence only.\nThe index was \
         asked: {:?}",
        asked_for(&index)
    );
    then_no_name_of(&page, Persona::Aisha.did());
    then_no_name_of(&page, Persona::Aisha.handle());
}

// =============================================================================
// S5 — one claim by its address
// =============================================================================

/// ```gherkin
/// Scenario Outline: A claim is found by its address
///   Given Dmitri published two claims
///   When a visitor searches for the address of one of them
///   Then that one claim shows, and the other does not
/// ```
#[test]
fn a_claim_is_found_by_its_address() {
    const WANTED: &str = "bafyreidmitriclaimabouttidepool00000000000000000003";
    const OTHER: &str = "bafyreidmitriclaimaboutquilldocs00000000000000000003";
    let did = Persona::Dmitri.did();
    let handle = Persona::Dmitri.handle();

    for author in [did, handle] {
        let (world, _index) = given_the_index_holds(vec![
            IndexedRow::by(Persona::Dmitri, WANTED, TIDEPOOL, "memory-safety"),
            IndexedRow::by(
                Persona::Dmitri,
                OTHER,
                "github:priyaraman/quill-docs",
                "documentation-first",
            ),
        ]);

        let typed = format!("at://{author}/org.openlore.claim/{WANTED}");
        let page = when_searches(&world, "contributor", &typed);

        assert_eq!(page.status, 200, "{typed}:\n{}", page.text());
        // The box keeps the typed address, so the one claim is read from the
        // row the page shows: its repo and its counter link, never the text
        // the person typed.
        assert!(
            page.shows("priyaraman/tidepool") && page.html.contains(&format!("target={WANTED}")),
            "WHAT: the claim at {typed:?} was not shown as a row.\n\
             WHY: a claim address names the rows of that author whose CID is \
             the record key (ADR-009 S5).\nPage:\n{}",
            page.text()
        );
        assert!(
            !page.shows("quill-docs") && !page.html.contains(&format!("target={OTHER}")),
            "WHAT: another claim of the same author showed too.\n\
             WHY: an address names ONE claim (ADR-009 S5).\nPage:\n{}",
            page.text()
        );
    }
}

// =============================================================================
// S6 — the dimension follows an unmistakable text
// =============================================================================

/// ```gherkin
/// Scenario Outline: An unmistakable text chooses its own dimension
///   Given claims about a repo and by a person
///   When a visitor searches <chosen dimension> for <typed>
///   Then <searched dimension> was searched, and the menu shows it
/// ```
#[test]
fn the_dimension_follows_an_unmistakable_text() {
    let did = Persona::Priya.did();
    let handle = Persona::Priya.handle();
    let repo = format!("{HARBOUR_OWNER}/{HARBOUR_NAME}");
    let repo_subject = format!("github:{HARBOUR_OWNER}/{HARBOUR_NAME}");
    let address = format!(
        "at://{handle}/org.openlore.claim/bafyreipriyaclaimabouttidepool000000000000000000003"
    );
    let cases: Vec<(&str, String, &str, String)> = vec![
        // chosen dimension, typed, searched dimension, searched value
        ("object", repo.clone(), "subject", repo_subject.clone()),
        (
            "object",
            format!("https://github.com/{repo}"),
            "subject",
            repo_subject.clone(),
        ),
        ("object", did.to_string(), "contributor", did.to_string()),
        (
            "object",
            format!("@{handle}"),
            "contributor",
            did.to_string(),
        ),
        (
            "object",
            format!("https://bsky.app/profile/{handle}"),
            "contributor",
            did.to_string(),
        ),
        ("contributor", repo.clone(), "subject", repo_subject.clone()),
        (
            "contributor",
            address.clone(),
            "contributor",
            did.to_string(),
        ),
        ("subject", address.clone(), "contributor", did.to_string()),
        ("object", address.clone(), "contributor", did.to_string()),
        // Nothing else moves the chosen dimension: a DID in the repo
        // dimension stays a subject.
        ("subject", did.to_string(), "subject", did.to_string()),
    ];

    let (world, index) = given_the_index_holds(vec![
        claim_about(
            &repo_subject,
            "bafyreidmitriclaimaboutharborlight000000000000000004",
        ),
        claim_by(
            Persona::Priya,
            "bafyreipriyaclaimabouttidepool000000000000000000003",
        ),
    ]);
    given_github_serves(&world, HARBOUR_OWNER, HARBOUR_NAME, 9_910_081);

    for (chosen, typed, searched, value) in cases {
        let mark = asked_for(&index).len();

        let page = when_searches(&world, chosen, &typed);

        assert_eq!(page.status, 200, "{typed}:\n{}", page.text());
        assert!(
            was_asked_since(&index, mark, searched, &value),
            "WHAT: typing {typed:?} in the {chosen} dimension did not search \
             the {searched} {value:?}.\n\
             WHY: an unmistakable text chooses its own dimension (ADR-009 \
             S6).\nHOW: read the text first, then pick the dimension.\n\
             The index was asked: {:?}",
            asked_for(&index)
        );
        assert_eq!(
            the_dimension_shown(&page),
            searched,
            "WHAT: the menu does not show the dimension that was searched.\n\
             WHY: a person must read back what was searched (ADR-009 S6).\n\
             Page:\n{}",
            page.text()
        );
    }
}

// =============================================================================
// S7 — an empty answer says what happened and where to go
// =============================================================================

/// ```gherkin
/// Scenario: A public repo with no claims links to its page
///   Given GitHub serves Lumenforge/HarborLight as public
///   And no claim names it
///   When a visitor searches for it
///   Then the page links to its repo page, in GitHub's spelling
/// ```
#[test]
fn a_public_repo_with_no_claims_links_to_its_page() {
    let (world, _index) = given_the_index_holds(Vec::new());
    given_github_serves(&world, HARBOUR_OWNER, HARBOUR_NAME, 9_910_082);

    let page = when_searches(
        &world,
        "subject",
        &format!("github.com/{HARBOUR_OWNER}/{HARBOUR_NAME}"),
    );

    assert_eq!(page.status, 200, "{}", page.text());
    let wanted = format!("/repo/{HARBOUR_OWNER}/{HARBOUR_NAME}");
    assert!(
        hrefs(&page).iter().any(|href| href == &wanted),
        "WHAT: the page does not link to {wanted}.\n\
         WHY: a public repo with no claims says so and shows the way on \
         (ADR-009 S7).\nHOW: link the repo page in GitHub's spelling.\n\
         Links: {:?}\nPage:\n{}",
        hrefs(&page),
        page.text()
    );
    // How the page says it is the page's own; that nothing was found is not.
    assert!(
        !page.html.contains("target="),
        "WHAT: a claim shows for a repo nobody claimed anything about.\nPage:\n{}",
        page.text()
    );
}

/// ```gherkin
/// Scenario: A person who was found is linked to their profile
///   Given Priya has published nothing the index holds
///   When a visitor searches for her handle
///   Then the page links to her profile, which reads her account live
/// ```
#[test]
fn a_person_who_was_found_is_linked_to_their_profile() {
    let (world, _index) = given_the_index_holds(Vec::new());

    let page = when_searches(&world, "contributor", Persona::Priya.handle());

    assert_eq!(page.status, 200, "{}", page.text());
    // S7 takes either address of the one profile.
    let wanted = [
        format!("/@{}", Persona::Priya.handle()),
        format!("/@{}", Persona::Priya.did()),
    ];
    assert!(
        hrefs(&page).iter().any(|href| wanted.contains(href)),
        "WHAT: the page does not link to her profile, at {wanted:?}.\n\
         WHY: a person who was found is linked to their profile, which shows \
         claims the index does not hold (ADR-009 S7).\n\
         Links: {:?}\nPage:\n{}",
        hrefs(&page),
        page.text()
    );
}

/// ```gherkin
/// Scenario Outline: Each nobody gets its own plain sentence
///   When a visitor searches for a handle nobody has, a GitHub login GitHub
///     does not know, or a GitHub profile that links to nobody
///   Then each says what happened in its own words, with no way on
/// ```
#[test]
fn each_nobody_gets_its_own_plain_sentence() {
    let (world, _index) = given_the_index_holds(Vec::new());
    // Sam's GitHub profile names no DID and links to no Bluesky profile.
    world
        .github
        .set_social_accounts(Persona::Sam.github_login(), Vec::new());

    let nobody_has_this_handle = when_searches(&world, "contributor", "driftwood.bsky.social");
    let github_knows_no_such_login = when_searches(&world, "contributor", "driftwoodsmith");
    let the_profile_links_to_nobody =
        when_searches(&world, "contributor", Persona::Sam.github_login());

    let said: Vec<(&str, &str, String)> = vec![
        (
            "a handle nobody has",
            "driftwood.bsky.social",
            nobody_has_this_handle.text(),
        ),
        (
            "a login GitHub does not know",
            "driftwoodsmith",
            github_knows_no_such_login.text(),
        ),
        (
            "a profile that links to nobody",
            Persona::Sam.github_login(),
            the_profile_links_to_nobody.text(),
        ),
    ];
    for page in [
        &nobody_has_this_handle,
        &github_knows_no_such_login,
        &the_profile_links_to_nobody,
    ] {
        assert_eq!(page.status, 200, "{}", page.text());
        assert!(
            !hrefs(page).iter().any(|href| href.starts_with("/@")),
            "WHAT: a nobody was linked to a profile.\n\
             WHY: only a person who was found is linked (ADR-009 S7).\n\
             Links: {:?}",
            hrefs(page)
        );
    }
    // Without the typed text: three pages that differ only in the name they
    // read back would say one thing three times.
    let words = |(_, typed, text): &(&str, &str, String)| text.replace(typed, "");
    for (one, other) in [(0, 1), (0, 2), (1, 2)] {
        assert_ne!(
            words(&said[one]),
            words(&said[other]),
            "WHAT: {} and {} read the same.\n\
             WHY: each case gets one plain sentence of its own (ADR-009 S7).",
            said[one].0,
            said[other].0
        );
    }
}

/// ```gherkin
/// Scenario Outline: What could not be checked is never "no matching claims"
///   Given the directory, or GitHub, does not answer
///   When a visitor searches for a handle or a GitHub login
///   Then the page says it could not be checked, with status 503
/// ```
#[test]
fn what_could_not_be_checked_is_never_no_matching_claims() {
    let (world, _index) = given_the_index_holds(Vec::new());
    bluesky_resolution_cannot_be_reached(&world);
    let directory_silent = when_searches(&world, "contributor", Persona::Priya.handle());

    let (other_world, _other_index) = given_the_index_holds(Vec::new());
    other_world
        .github
        .set_profile_unreachable(Persona::Sam.github_login(), true);
    let github_silent = when_searches(&other_world, "contributor", Persona::Sam.github_login());

    for (what, page) in [
        ("the directory", &directory_silent),
        ("GitHub", &github_silent),
    ] {
        assert_eq!(
            page.status,
            503,
            "WHAT: {what} did not answer, and the page did not say so with \
             503.\nWHY: an unchecked search is not an empty one (ADR-009 \
             S7).\nPage:\n{}",
            page.text()
        );
        assert!(
            !page.shows("No matching claims"),
            "WHAT: {what} did not answer, and the page said there were no \
             matching claims.\nWHY: that is never said when nothing could be \
             checked (ADR-009 S7).\nPage:\n{}",
            page.text()
        );
    }
}

/// ```gherkin
/// Scenario: A repo that is not public and one GitHub says nothing about
///   read the same
///   Given a claim names Lumenforge/HarborLight
///   When GitHub serves it as private, and when GitHub does not answer at all
///   Then neither page names it or links to it, and the two read alike
/// ```
#[test]
fn a_private_repo_and_an_unanswering_github_are_not_told_apart() {
    let subject = format!("github:{HARBOUR_OWNER}/{HARBOUR_NAME}");
    let cid = "bafyreidmitriclaimaboutharborlight000000000000000005";

    let (private_world, _private_index) = given_the_index_holds(vec![claim_about(&subject, cid)]);
    private_world.github.register(
        GithubAccount::new(HARBOUR_OWNER, 9_910_083).repo(GithubRepo::owned(HARBOUR_NAME)),
    );
    private_world
        .github
        .make_private_in_graphql(HARBOUR_OWNER, HARBOUR_NAME);
    let not_public = when_searches(
        &private_world,
        "subject",
        &format!("{HARBOUR_OWNER}/{HARBOUR_NAME}"),
    );

    let (silent_world, _silent_index) = given_the_index_holds(vec![claim_about(&subject, cid)]);
    given_github_serves(&silent_world, HARBOUR_OWNER, HARBOUR_NAME, 9_910_084);
    silent_world
        .github
        .set_graphql_trouble(Some(openlore_test_support::GraphqlTrouble::Unavailable));
    let not_answered = when_searches(
        &silent_world,
        "subject",
        &format!("{HARBOUR_OWNER}/{HARBOUR_NAME}"),
    );

    for page in [&not_public, &not_answered] {
        then_no_name_of(page, HARBOUR_NAME);
        assert!(
            !hrefs(page).iter().any(|href| href.contains("/repo/")),
            "WHAT: a repo nobody may learn of was linked to.\n\
             WHY: the page names no such repo and links to none (ADR-016 D3, \
             I-PUB-1).\nLinks: {:?}",
            hrefs(page)
        );
        assert!(
            page.shows(HIDDEN_NOTICE),
            "the page must say that something is hidden:\n{}",
            page.text()
        );
    }
    assert_eq!(
        not_public.status, not_answered.status,
        "the two cases must not be told apart by status (I-PUB-1)"
    );
    assert_eq!(
        not_public.text(),
        not_answered.text(),
        "WHAT: a private repo and one GitHub said nothing about read \
         differently.\nWHY: the page does not tell the two cases apart \
         (ADR-016 D3, I-PUB-1)."
    );
}

/// ```gherkin
/// Scenario Outline: A disguised private name is not read back either
///   Given GitHub says Lumenforge/HarborLight is private
///   When a visitor types it as <form>, in any dimension
///   Then the name is nowhere in the page
/// ```
#[test]
fn a_private_name_in_an_unexpected_form_is_not_read_back() {
    let (world, _index) = given_the_index_holds(Vec::new());
    world.github.register(
        GithubAccount::new(HARBOUR_OWNER, 9_910_085).repo(GithubRepo::owned(HARBOUR_NAME)),
    );
    world
        .github
        .make_private_in_graphql(HARBOUR_OWNER, HARBOUR_NAME);
    for form in [
        "Lumenforge%2FHarborLight",
        "Lumenforge%252FHarborLight",
        "Lumenforge\\HarborLight",
        "Lumenforge/HarborLight/",
        "Lumenforge/HarborLight/issues",
        "Lumenforge / HarborLight",
    ] {
        for dimension in ["object", "subject", "contributor"] {
            then_no_name_of(&when_searches(&world, dimension, form), HARBOUR_NAME);
        }
    }
}
