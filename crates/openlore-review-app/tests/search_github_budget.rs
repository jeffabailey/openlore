//! ADR-009 S4 with ADR-014 D5 (crafter-owned): a public search never STARTS
//! the GitHub profile reads that tie a login to a person once GitHub's
//! reported budget is at the floor signed-in scans run on. Driven over HTTP
//! through the acceptance support (read-only reuse of its world and browser).

#[path = "../../../tests/acceptance/support/review_app/mod.rs"]
mod review_app;

use review_app::*;

/// Every request GitHub has seen for this login's public profile.
fn profile_reads(world: &ReviewWorld, login: &str) -> usize {
    let about = format!("/users/{login}");
    world
        .github
        .requests()
        .iter()
        .filter(|request| request.path.to_ascii_lowercase().starts_with(&about))
        .count()
}

/// WHEN someone searches the contributor dimension for `typed`.
fn when_searches(world: &ReviewWorld, typed: &str) -> Page {
    world
        .browser()
        .open(&format!("/search?dim=contributor&q={typed}"))
        .clone()
}

/// A search for a GitHub login, with GitHub reporting `remaining` requests
/// left: how many profile reads the SECOND search made, and what it said.
fn second_search_with(remaining: u64) -> (usize, u16, bool) {
    let world = ReviewWorld::new();
    let login = Persona::Sam.github_login();
    world.github.set_reset_in(3_600);
    world.github.set_remaining(remaining);

    // The first search reads the profile, so GitHub's own answer tells the
    // app what is left of its budget; the second one must obey it.
    when_searches(&world, login);
    let after_first = profile_reads(&world, login);

    let page = when_searches(&world, login);
    (
        profile_reads(&world, login) - after_first,
        page.status,
        page.shows(review_domain::views::SEARCH_GITHUB_UNAVAILABLE),
    )
}

/// ```gherkin
/// Scenario: A search at GitHub's budget floor starts no profile read
///   Given GitHub has told the app its requests are nearly used up
///   When a visitor searches for a GitHub login
///   Then no profile of that login is read, and the page says it could not
///     be checked
/// ```
#[test]
fn a_search_starts_no_github_read_at_the_budget_floor() {
    // Below the floor review_domain::budget::GITHUB_REMAINING_FLOOR keeps.
    let (reads, status, said_github) = second_search_with(10);

    assert_eq!(
        reads, 0,
        "WHAT: a public search read a GitHub profile with the budget at the \
         floor.\nWHY: the last of the server token's requests is left to \
         signed-in scans (ADR-014 D5, ADR-009 S4).\nHOW: ask the budget \
         before the profile reads are started."
    );
    assert_eq!(
        status, 503,
        "WHAT: a search that checked nothing did not say so.\n\
         WHY: an unchecked search is never an empty one (ADR-009 S7)."
    );
    assert!(
        said_github,
        "WHAT: the page did not say that GitHub could not be checked.\n\
         WHY: a nobody and an unchecked search read differently (ADR-009 S7)."
    );
}

/// The same search, with budget to spare, DOES read the profile: the floor
/// is what holds it back, and nothing else.
#[test]
fn a_search_well_above_the_floor_reads_the_profile() {
    let (reads, _status, said_github) = second_search_with(4_000);

    assert!(
        reads > 0,
        "WHAT: a search read no GitHub profile although the budget allows \
         it.\nWHY: a login is tied to a person by GitHub's public profile \
         (ADR-009 S4)."
    );
    assert!(
        !said_github,
        "WHAT: a search with budget to spare still said GitHub could not be \
         checked.\nWHY: the floor is what holds a read back, and nothing else."
    );
}
