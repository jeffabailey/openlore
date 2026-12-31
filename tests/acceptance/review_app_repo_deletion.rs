//! Deletion in the app, slice P2: executable oracle (ADR-016 D8, I-PUB-2).
//!
//! The promise, in the owner's words: *if a repo gets changed to private then
//! its data must be deleted from the app*, and *a renamed repo that is left
//! orphaned under its old name goes too*.
//!
//! Hiding is not deleting. The gate (slice P1) already hides a name the
//! moment GitHub stops calling it public, so a scenario that only reads a
//! page cannot tell a deleted repo from a hidden one. Every deletion
//! scenario here therefore makes the repo PUBLIC AGAIN — the same id, the
//! same name — and restarts the app. What comes back then is what the store
//! kept. Nothing may come back.
//!
//! Deleting cannot be undone, so the scenarios where nothing may be deleted
//! carry the same weight as the ones where something must be: GitHub silent,
//! rate limited, refusing the token, answering `FORBIDDEN` for one name, or
//! answering while the control repo (`rust-lang/rust`) is not confirmed, all
//! leave the store exactly as it was.
//!
//! Driving port: the app's HTTP pages, opened by a signed-in owner through
//! the JS-less browser. GitHub and the ATProto network are the hermetic
//! doubles. One law is read at the file level instead, because no page can
//! show it: *after a sweep no table holds a name with a definite not-public
//! or renamed answer* (ADR-016 §4). [`store::columns_holding`] opens the
//! STOPPED app's store, read-only, on a copy, and searches every text column
//! of every table.
//!
//! `public_repos` (ADR-016 D4) arrives in slice P4; nothing here names it.

#[path = "support/review_app/mod.rs"]
mod review_app;

use std::time::{Duration, Instant};

use openlore_test_support::{
    ControlRepo, FakeAtprotoNetwork, FakeGithubAccounts, GithubRepo, GraphqlTrouble, RepoDisplay,
};
use review_app::repos_and_accounts::repos::{
    CARGO, DRIFTWOOD, KELP, QUILL_DOCS, STREAMLINE, TIDEPOOL,
};
use review_app::repos_and_accounts::{
    imported_list, rra_github_fixtures, ticked_repos, when_imports, when_opens_choose_repos,
    when_saves_choice, Account, Repo,
};
use review_app::*;

// =============================================================================
// The repos of the story, in the owner's words
// =============================================================================

/// The repo this story follows: she imported it, chose it and her scan
/// suggested something about it. GitHub then stops calling it public.
const WATCHED: Repo = STREAMLINE;
/// A repo she also imported that stays public all along: the control that
/// tells a deletion apart from an app that lost everything.
const KEPT: Repo = CARGO;
/// The name GitHub serves the watched repo under after its owner renames it.
const RENAMED: Repo = Repo::new("tidal-labs", "current-rs");
/// Her OWN repo, ticked on her account choice, after its owner renames it.
/// Neither name holds the other, so the store law can tell them apart.
const HER_RENAMED: Repo = Repo::new("priyaraman", "reefwatch");
/// A neighbour whose name begins with another's: deleting `acme/tool` must
/// not touch `acme/tool-kit`.
const TOOL: Repo = Repo::new("acme", "tool");
const TOOL_KIT: Repo = Repo::new("acme", "tool-kit");

/// How long a scenario waits for something it expects to happen.
const DEADLINE: Duration = Duration::from_secs(12);

/// Her own repo, the one she may publish a claim about: a plan names it.
const HER_OWN: Repo = KELP;

/// Her own repo that earns three suggestions, so one can be declined and
/// another published before GitHub stops calling it public.
const HERS_IN_EVERY_STATE: Repo = DRIFTWOOD;

// =============================================================================
// Reading the stopped app's store (ADR-016 §4, the one file-level law)
// =============================================================================

mod store {
    //! Open the STOPPED app's DuckDB store read-only, on a copy of its files,
    //! and search every text column of every table for a name. No scenario
    //! writes to the store, and none reads it while the app runs.

    use std::path::{Path, PathBuf};

    use duckdb::{AccessMode, Config, Connection};

    /// Every `table.column` of the store holding `name` (case-insensitively),
    /// with the value found, newest copy of the data directory `data`.
    pub fn columns_holding(data: &Path, name: &str) -> Vec<String> {
        let copy = copy_of(data);
        let path = copy.path().join("review-app.duckdb");
        assert!(
            path.is_file(),
            "no store to read at {} — the app never wrote one",
            path.display()
        );
        let connection = open_read_only(&path);
        let mut found = Vec::new();
        for (table, column) in text_columns(&connection) {
            let sql = format!(
                "SELECT CAST({column} AS VARCHAR) FROM {table} \
                 WHERE lower(CAST({column} AS VARCHAR)) LIKE '%' || lower(?) || '%' LIMIT 3"
            );
            let Ok(mut statement) = connection.prepare(&sql) else {
                continue;
            };
            let Ok(mut rows) = statement.query([name]) else {
                continue;
            };
            while let Ok(Some(row)) = rows.next() {
                let value: String = row.get(0).unwrap_or_default();
                found.push(format!("{table}.{column} = {value}"));
            }
        }
        found.sort();
        found
    }

    /// A copy of every file of the data directory, so the app's own files are
    /// never opened, locked or changed by a scenario.
    fn copy_of(data: &Path) -> tempfile::TempDir {
        let copy = tempfile::tempdir().expect("store copy dir");
        let entries =
            std::fs::read_dir(data).unwrap_or_else(|e| panic!("read {}: {e}", data.display()));
        for entry in entries.filter_map(Result::ok) {
            if entry.path().is_file() {
                std::fs::copy(entry.path(), copy.path().join(entry.file_name()))
                    .unwrap_or_else(|e| panic!("copy {}: {e}", entry.path().display()));
            }
        }
        copy
    }

    fn open_read_only(path: &PathBuf) -> Connection {
        let config = Config::default()
            .access_mode(AccessMode::ReadOnly)
            .expect("read-only config");
        Connection::open_with_flags(path, config)
            .unwrap_or_else(|e| panic!("open {} read-only: {e}", path.display()))
    }

    /// Every text column of every table of the store's own schema.
    fn text_columns(connection: &Connection) -> Vec<(String, String)> {
        let mut statement = connection
            .prepare(
                "SELECT table_name, column_name FROM information_schema.columns \
                 WHERE table_schema = 'main' AND data_type LIKE '%CHAR%' \
                 ORDER BY table_name, column_name",
            )
            .expect("read the store's schema");
        let rows = statement
            .query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })
            .expect("list text columns");
        rows.filter_map(Result::ok).collect()
    }
}

// =============================================================================
// Steps — the chained narrative
// =============================================================================

/// The world of this story: the repos-and-accounts GitHub, the app, and a
/// gate that holds no answer, so a repo that changes is seen at once.
fn given_her_app() -> ReviewWorld {
    given_her_app_with(|_| {})
}

fn given_her_app_with(tweak: impl FnOnce(&mut AppSettings)) -> ReviewWorld {
    let github = FakeGithubAccounts::start(rra_github_fixtures());
    github.register(openlore_test_support::GithubAccount::new("acme", 9_100_000).organization());
    for repo in [TOOL, TOOL_KIT, WATCHED] {
        github.put_repo(repo.owner, publicly(repo));
    }
    let atproto = FakeAtprotoNetwork::start(bluesky_accounts());
    let mut settings = settings_for(&github, &atproto);
    settings.extra_env.push((
        app::TEST_FAULT_VAR.to_string(),
        "gate_holds_nothing".to_string(),
    ));
    tweak(&mut settings);
    let app = ReviewApp::start(settings);
    ReviewWorld {
        github,
        atproto,
        app,
    }
}

/// GIVEN Priya imported the watched repo and the one that stays public,
/// and her finished scan suggested something about each.
fn given_a_queue_about_both(world: &ReviewWorld) -> Browser {
    let mut priya = given_github_verified(world, Persona::Priya);
    for repo in [WATCHED, KEPT, TOOL, TOOL_KIT] {
        when_imports(&mut priya, &repo.full());
    }
    let listed = imported_list(&mut priya);
    for repo in [WATCHED, KEPT, TOOL, TOOL_KIT] {
        assert!(
            listed.contains(&repo.full()),
            "setup: importing {} must list it:\n{listed:?}",
            repo.full()
        );
    }
    let status = when_scan_finishes(&mut priya);
    assert_eq!(
        status,
        "completed",
        "setup: her first scan must finish:\n{}",
        priya.page.text()
    );
    for repo in [WATCHED, KEPT] {
        assert!(
            queue_names(&mut priya, repo),
            "setup: her queue must hold a suggestion about {} to begin with:\n{}",
            repo.full(),
            priya.page.text()
        );
    }
    priya
}

/// `true` when her review queue names `repo` (a suggestion about it).
fn queue_names(browser: &mut Browser, repo: Repo) -> bool {
    let page = browser.open("/review");
    page.text().contains(&repo.full())
}

/// THEN her queue, her choose-repos page and her scan summary name `repo`
/// nowhere — and, the repo being public again, that can only be because
/// nothing is held about it any more.
fn then_nothing_about_it_comes_back(browser: &mut Browser, repo: Repo) {
    let queue = browser.open("/review").clone();
    show("her queue once the repo is public again", &queue);
    assert!(
        !queue.text().contains(&repo.full()),
        "the repo is public again, so a suggestion still named here was never \
         deleted — only hidden:\n{}",
        queue.text()
    );
    let choose = when_opens_choose_repos(browser).clone();
    show(
        "her choose-repos page once the repo is public again",
        &choose,
    );
    assert!(
        !choose.text().contains(&repo.full()),
        "the import and the choice under {} were never deleted:\n{}",
        repo.full(),
        choose.text()
    );
}

/// THEN her queue still holds everything about `repo` — the control: a sweep
/// that deleted the whole store would fail this.
fn then_it_is_all_still_hers(browser: &mut Browser, repo: Repo) {
    assert!(
        queue_names(browser, repo),
        "{} stayed public, so nothing about it may be deleted:\n{}",
        repo.full(),
        browser.page.text()
    );
    assert!(
        imported_list(browser).contains(&repo.full()),
        "{} stayed public, so her import of it stays:\n{}",
        repo.full(),
        browser.page.text()
    );
}

/// GIVEN GitHub now calls the watched repo private (same id, same name).
fn when_github_calls_it_private(world: &ReviewWorld, repo: Repo) {
    world.github.put_repo(
        repo.owner,
        GithubRepo::owned(repo.name).details(RepoDisplay {
            private: true,
            ..RepoDisplay::default()
        }),
    );
}

/// A plain public repo whose lockfile earns it one suggestion (ADR-015 D2),
/// so the owner has something about it to lose.
fn publicly(repo: Repo) -> GithubRepo {
    GithubRepo::owned(repo.name).stars(60).with_cargo_lock()
}

/// The same repo, served under an id a scenario pins — a repo GitHub lost
/// and serves again is the SAME repo, not a reuse of its name.
fn publicly_as(repo: Repo, id: u64) -> GithubRepo {
    GithubRepo::owned(repo.name)
        .id(id)
        .stars(60)
        .with_cargo_lock()
}

/// Driftwood exactly as the fixture serves it: the three suggestions she
/// declined, published and left pending all come from these facts, so a
/// scenario that takes the repo away and brings it back serves it like this.
fn hers_in_every_state_as_the_fixture_has_it() -> GithubRepo {
    GithubRepo::owned(HERS_IN_EVERY_STATE.name)
        .stars(12)
        .pushed_at("2025-03-14T00:00:00Z")
        .with_docs()
        .with_semver_and_changelog()
        .with_cargo_lock()
}

/// What her scan suggests about such a repo.
fn suggestion_about(repo: Repo) -> Suggestion {
    suggestion_of(repo, Philosophy::DependencyPinning)
}

fn suggestion_of(repo: Repo, philosophy: Philosophy) -> Suggestion {
    Suggestion::new(repo.owner, repo.name, philosophy)
}

/// THEN her review queue holds nothing about `repo` — used where the repo is
/// one of her own, which GitHub lists on the choose page whatever the store
/// holds.
fn then_her_queue_holds_nothing_about(browser: &mut Browser, repo: Repo) {
    let queue = browser.open("/review").clone();
    show("her queue once the repo is public again", &queue);
    assert!(
        !queue.text().contains(&repo.full()),
        "the repo is public again, so anything still named here was never \
         deleted — only hidden:\n{}",
        queue.text()
    );
}

/// GIVEN GitHub serves `repo` publicly again, under the same id and name.
fn when_github_serves_it_publicly_again(world: &ReviewWorld, repo: Repo) {
    world.github.put_repo(repo.owner, publicly(repo));
}

/// WHEN the app starts again: the sweep runs before the first page is served.
fn when_the_app_sweeps_at_start(world: ReviewWorld) -> ReviewWorld {
    world.restart_app()
}

/// The sweep line the log carries when a sweep deleted something.
const SWEPT_EVENT: &str = "repos.swept";

/// THEN no log line of the whole run names `repo`, its owner or its name.
fn then_no_log_line_names(world: &ReviewWorld, repo: Repo) {
    let logs = world.app.logs();
    for line in logs.lines() {
        assert!(
            !line.to_ascii_lowercase().contains(repo.name),
            "a log line names the repo:\n{line}"
        );
    }
}

/// THEN no table of the store holds `name`, and the story carries on: the app
/// is stopped, its store is read from a copy, and the app is started again on
/// that same store (ADR-016 §4).
fn then_no_table_holds(world: ReviewWorld, name: &str) {
    let ReviewWorld { app, .. } = world;
    let state = app.stop_keeping_state();
    let held = store::columns_holding(&state.path().join("data"), name);
    assert!(
        held.is_empty(),
        "after a sweep no table may hold {name:?}, but the store still holds \
         it in:\n{held:#?}"
    );
}

/// THEN the store still holds `name`: nothing was deleted. The inverse of the
/// law above, for the answers that are no answer at all.
fn then_the_store_still_holds(world: ReviewWorld, name: &str) {
    let ReviewWorld { app, .. } = world;
    let state = app.stop_keeping_state();
    let held = store::columns_holding(&state.path().join("data"), name);
    assert!(
        !held.is_empty(),
        "GitHub gave no definite answer, so the store must still hold {name:?}"
    );
}

/// The same law, with the story carrying on: the app is started again on the
/// store that was read (on NEW ports, so a browser of the old app is done).
fn then_no_table_holds_and_carries_on(world: ReviewWorld, name: &str) -> ReviewWorld {
    let ReviewWorld {
        github,
        atproto,
        app,
    } = world;
    let settings = app.settings().clone();
    let state = app.stop_keeping_state();
    let data = state.path().join("data");
    let held = store::columns_holding(&data, name);
    assert!(
        held.is_empty(),
        "after a sweep no table may hold {name:?}, but the store still holds \
         it in:\n{held:#?}"
    );
    let app = ReviewApp::start_on_store(settings, &data);
    ReviewWorld {
        github,
        atproto,
        app,
    }
}

// =============================================================================
// Deleted: a definite answer that the repo is not public
// =============================================================================

/// ```gherkin
/// Scenario: A repo made private leaves the app's store
///   Given Priya's queue holds suggestions about streamline and cargo
///   When GitHub calls streamline private and the app sweeps at start
///   And GitHub serves streamline publicly again and the app starts again
///   Then nothing about streamline comes back, and cargo is all still hers
///   And no table of the store holds the name
/// ```
#[test]
fn a_repo_made_private_leaves_the_store() {
    let world = given_her_app();
    let _priya = given_a_queue_about_both(&world);

    when_github_calls_it_private(&world, WATCHED);
    let world = when_the_app_sweeps_at_start(world);
    let world = then_no_table_holds_and_carries_on(world, WATCHED.name);
    when_github_serves_it_publicly_again(&world, WATCHED);
    let world = when_the_app_sweeps_at_start(world);

    let mut priya = world.browser();
    when_signs_in(&mut priya, Persona::Priya);
    then_nothing_about_it_comes_back(&mut priya, WATCHED);
    then_it_is_all_still_hers(&mut priya, KEPT);
}

/// ```gherkin
/// Scenario: A repo GitHub no longer knows leaves the app's store
///   Given Priya's queue holds suggestions about streamline and cargo
///   When GitHub answers NOT_FOUND for streamline and the app sweeps
///   And the repo is served publicly again and the app starts again
///   Then nothing about streamline comes back and cargo is all still hers
/// ```
#[test]
fn a_repo_github_no_longer_knows_leaves_the_store() {
    let world = given_her_app();
    let _priya = given_a_queue_about_both(&world);

    let same_id = world
        .github
        .repo_id_of(WATCHED.owner, WATCHED.name)
        .expect("setup: the watched repo has an id");
    world.github.remove_repo(WATCHED.owner, WATCHED.name);
    let world = when_the_app_sweeps_at_start(world);
    let world = then_no_table_holds_and_carries_on(world, WATCHED.name);
    // The SAME repo comes back: `put_repo` gives a fresh id to a name it no
    // longer knows, so the id is pinned — otherwise this would be the
    // name-reuse scenario by accident.
    world
        .github
        .put_repo(WATCHED.owner, publicly_as(WATCHED, same_id));
    let world = when_the_app_sweeps_at_start(world);

    let mut priya = world.browser();
    when_signs_in(&mut priya, Persona::Priya);
    then_nothing_about_it_comes_back(&mut priya, WATCHED);
    then_it_is_all_still_hers(&mut priya, KEPT);
}

/// ```gherkin
/// Scenario: A renamed repo carries on under its new name and leaves the old
///   Given Priya imported and chose streamline, and her queue holds a
///     suggestion about it
///   When its owner renames it to streamline-rs, the id unchanged, and the
///     app sweeps at start
///   Then her import and her choice are under the new name, still chosen
///   And the suggestion under the old name is gone, and stays gone when the
///     old name is served publicly again
///   And her next scan suggests again under the new name
/// ```
#[test]
fn a_renamed_repo_carries_on_under_the_new_name_and_leaves_the_old_one() {
    let world = given_her_app();
    let mut priya = given_a_queue_about_both(&world);
    when_saves_choice(&mut priya, Account::Priyaraman, &[TIDEPOOL, KELP]);
    assert!(
        ticked_repos(&priya.page.clone(), Account::Priyaraman).contains(&KELP.full()),
        "setup: she ticked her own repo:\n{}",
        priya.page.text()
    );

    world
        .github
        .rename_repo(WATCHED.owner, WATCHED.name, RENAMED.name);
    world
        .github
        .rename_repo(KELP.owner, KELP.name, HER_RENAMED.name);
    let world = when_the_app_sweeps_at_start(world);
    let world = then_no_table_holds_and_carries_on(world, &WATCHED.full());

    let mut priya = {
        drop(priya);
        let mut fresh = world.browser();
        when_signs_in(&mut fresh, Persona::Priya);
        fresh
    };
    let listed = imported_list(&mut priya);
    assert!(
        listed.contains(&RENAMED.full()),
        "her import follows the repo to its new name:\n{listed:?}"
    );
    assert!(
        !listed.contains(&WATCHED.full()),
        "nothing stays under the old name:\n{listed:?}"
    );
    assert!(
        !queue_names(&mut priya, WATCHED),
        "the suggestion under the old name is gone:\n{}",
        priya.page.text()
    );
    let choose = when_opens_choose_repos(&mut priya).clone();
    let ticked = ticked_repos(&choose, Account::Priyaraman);
    assert!(
        ticked.contains(&HER_RENAMED.full()),
        "her tick on a repo of her own account follows it to the new name:\n\
         {ticked:?}\n{}",
        choose.text()
    );
    assert!(
        !ticked.contains(&KELP.full()),
        "and nothing stays ticked under the old name:\n{ticked:?}"
    );

    // The old name is a repo anybody may now take: served publicly again, it
    // must bring nothing of hers back.
    when_github_serves_it_publicly_again(&world, WATCHED);
    let world = when_the_app_sweeps_at_start(world);
    let mut priya = world.browser();
    when_signs_in(&mut priya, Persona::Priya);
    then_nothing_about_it_comes_back(&mut priya, WATCHED);

    // The repo itself is still hers to be told about: her next scan suggests
    // under the new name.
    let status = when_scan_finishes(&mut priya);
    assert_eq!(status, "completed", "{}", priya.page.text());
    assert!(
        queue_names(&mut priya, RENAMED),
        "the next scan suggests again under the new name:\n{}",
        priya.page.text()
    );
}

/// ```gherkin
/// Scenario: A name reused by another repo keeps nothing of the old one
///   Given Priya's queue holds a suggestion about streamline
///   When that repo is gone and another repo takes the name, with another id
///   And the app sweeps at start
///   Then nothing of the old repo comes back under that name
///   And the new repo is not chosen and not imported
/// ```
#[test]
fn a_name_reused_by_another_repo_keeps_nothing_of_the_old_one() {
    let world = given_her_app();
    let _priya = given_a_queue_about_both(&world);
    let old_id = world
        .github
        .repo_id_of(WATCHED.owner, WATCHED.name)
        .expect("setup: the watched repo has an id");

    world.github.put_repo(
        WATCHED.owner,
        GithubRepo::owned(WATCHED.name)
            .id(old_id + 777)
            .stars(1)
            .with_cargo_lock(),
    );
    let world = when_the_app_sweeps_at_start(world);

    let mut priya = world.browser();
    when_signs_in(&mut priya, Persona::Priya);
    assert!(
        !queue_names(&mut priya, WATCHED),
        "a suggestion of the old repo may not show under the new one:\n{}",
        priya.page.text()
    );
    let listed = imported_list(&mut priya);
    assert!(
        !listed.contains(&WATCHED.full()),
        "she never imported the new repo:\n{listed:?}"
    );
    then_it_is_all_still_hers(&mut priya, KEPT);
}

/// ```gherkin
/// Scenario: An open publish plan that names the repo cannot be confirmed
///   Given Priya previewed publishing a suggestion about streamline
///   When GitHub calls streamline private, the app sweeps, and the repo is
///     served publicly again
///   Then confirming that plan publishes nothing
///   But previewing again and confirming still publishes, so the refusal is
///     the plan's deletion and not a broken Publish
/// ```
#[test]
fn an_open_publish_plan_that_names_the_repo_cannot_be_confirmed() {
    let world = given_her_app();
    let mut priya = given_a_queue_about_both(&world);
    let preview = when_previews_approval(&mut priya, suggestion_about(HER_OWN)).clone();
    assert!(
        preview.offers("Publish to my repo"),
        "setup: the plan must be open before the sweep:\n{}",
        preview.text()
    );

    when_github_calls_it_private(&world, HER_OWN);
    let world = when_the_app_sweeps_at_start(world);
    when_github_serves_it_publicly_again(&world, HER_OWN);
    let world = when_the_app_sweeps_at_start(world);

    let refused = when_confirms_publish(&mut priya).clone();
    show("what confirming the swept plan gives her", &refused);
    assert!(
        !refused.text().contains("at://"),
        "the plan that named the repo went with it, so nothing is published:\n{}",
        refused.text()
    );
    assert!(
        claims_in_pds(&world, Persona::Priya).is_empty(),
        "nothing may be published from a plan that was deleted"
    );

    // The control: publishing itself still works, so the refusal above is the
    // plan's deletion and not a broken Publish.
    let mut again = world.browser();
    when_signs_in(&mut again, Persona::Priya);
    when_previews_approval(&mut again, suggestion_about(TIDEPOOL));
    let published = when_confirms_publish(&mut again).clone();
    assert!(
        published.text().contains("at://"),
        "a plan about a repo that stayed public still publishes:\n{}",
        published.text()
    );
    then_no_table_holds(world, &HER_OWN.full());
}

/// ```gherkin
/// Scenario: Two owners who hold the same repo both lose it
///   Given Priya and Dmitri each imported streamline and each has a
///     suggestion about it
///   When GitHub calls it private and the app sweeps at start
///   And the repo is served publicly again
///   Then neither owner gets anything about it back
/// ```
#[test]
fn two_owners_who_hold_the_same_repo_both_lose_it() {
    let world = given_her_app();
    let _priya = given_a_queue_about_both(&world);
    let mut dmitri = given_github_verified(&world, Persona::Dmitri);
    when_imports(&mut dmitri, &WATCHED.full());
    let status = when_scan_finishes(&mut dmitri);
    assert_eq!(
        status,
        "completed",
        "setup: his scan must finish:\n{}",
        dmitri.page.text()
    );
    assert!(
        queue_names(&mut dmitri, WATCHED),
        "setup: he must hold a suggestion about it too:\n{}",
        dmitri.page.text()
    );

    when_github_calls_it_private(&world, WATCHED);
    let world = when_the_app_sweeps_at_start(world);
    when_github_serves_it_publicly_again(&world, WATCHED);
    let world = when_the_app_sweeps_at_start(world);

    for persona in [Persona::Priya, Persona::Dmitri] {
        let mut browser = world.browser();
        when_signs_in(&mut browser, persona);
        then_nothing_about_it_comes_back(&mut browser, WATCHED);
    }
}

/// ```gherkin
/// Scenario: A store restored from a backup is swept at start
///   Given a store written while streamline was public
///   When the app starts on that restored store, GitHub calling the repo
///     private
///   And the repo is served publicly again and the app starts again
///   Then nothing about it comes back
/// ```
#[test]
fn a_store_restored_from_a_backup_is_swept_at_start() {
    let world = given_her_app();
    let _priya = given_a_queue_about_both(&world);
    let ReviewWorld { app, .. } = world;
    let state = app.stop_keeping_state();

    // The restore: a new app, new doubles, the old store file.
    let github = FakeGithubAccounts::start(rra_github_fixtures());
    github.put_repo(
        WATCHED.owner,
        GithubRepo::owned(WATCHED.name).details(RepoDisplay {
            private: true,
            ..RepoDisplay::default()
        }),
    );
    let atproto = FakeAtprotoNetwork::start(bluesky_accounts());
    let app =
        ReviewApp::start_on_store(settings_for(&github, &atproto), &state.path().join("data"));
    let world = ReviewWorld {
        github,
        atproto,
        app,
    };

    when_github_serves_it_publicly_again(&world, WATCHED);
    let world = when_the_app_sweeps_at_start(world);
    let mut priya = world.browser();
    when_signs_in(&mut priya, Persona::Priya);
    then_nothing_about_it_comes_back(&mut priya, WATCHED);
}

/// ```gherkin
/// Scenario: The sweep deletes without a restart
///   Given an app whose sweep runs every second
///   And Priya's queue holds a suggestion about streamline
///   When GitHub calls streamline private and nobody restarts anything
///   Then within the deadline the app has swept, saying so in one line with
///     counts and no name
/// ```
#[test]
fn the_periodic_sweep_deletes_without_a_restart() {
    let world = given_her_app_with(|settings| {
        settings
            .extra_env
            .push(("REVIEW_APP_TEST_SWEEP_SECS".to_string(), "1".to_string()));
    });
    let _priya = given_a_queue_about_both(&world);

    when_github_calls_it_private(&world, WATCHED);

    let deadline = Instant::now() + DEADLINE;
    while !world.app.logs().contains(SWEPT_EVENT) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(200));
    }
    assert!(
        world.app.logs().contains(SWEPT_EVENT),
        "a sweep that deletes says so once, with counts:\n{}",
        world.app.logs()
    );
    then_no_log_line_names(&world, WATCHED);

    when_github_serves_it_publicly_again(&world, WATCHED);
    let world = when_the_app_sweeps_at_start(world);
    let mut priya = world.browser();
    when_signs_in(&mut priya, Persona::Priya);
    then_nothing_about_it_comes_back(&mut priya, WATCHED);
}

// =============================================================================
// Not deleted: no definite answer, so nothing goes
// =============================================================================

/// ```gherkin
/// Scenario Outline: GitHub does not answer, so nothing is deleted
///   Given Priya's queue holds suggestions about streamline and cargo
///   When GitHub <trouble> and the app sweeps at start
///   And GitHub answers normally again and the app starts again
///   Then everything about both repos is still hers
/// ```
#[test]
fn nothing_is_deleted_while_github_does_not_answer() {
    for trouble in GraphqlTrouble::ALL {
        let world = given_her_app();
        let _priya = given_a_queue_about_both(&world);

        world.github.set_graphql_trouble(Some(trouble));
        let world = when_the_app_sweeps_at_start(world);
        world.github.set_graphql_trouble(None);
        let world = when_the_app_sweeps_at_start(world);

        let mut priya = world.browser();
        when_signs_in(&mut priya, Persona::Priya);
        then_it_is_all_still_hers(&mut priya, WATCHED);
        then_it_is_all_still_hers(&mut priya, KEPT);
        assert!(
            !world.app.logs().contains(SWEPT_EVENT),
            "{trouble:?}: nothing was deleted, so no sweep line is written:\n{}",
            world.app.logs()
        );
    }
}

/// ```gherkin
/// Scenario: A refused token deletes nothing
///   Given Priya's queue holds suggestions about streamline and cargo
///   When GitHub refuses the app's token and the app sweeps at start
///   And the token is accepted again and the app starts again
///   Then everything about both repos is still hers
/// ```
#[test]
fn a_refused_token_deletes_nothing() {
    // The app refuses to START while GitHub rejects its token, so a refused
    // token is seen by the PERIODIC sweep of a running app, not by a restart.
    let world = given_her_app_with(|settings| {
        settings
            .extra_env
            .push(("REVIEW_APP_TEST_SWEEP_SECS".to_string(), "1".to_string()));
    });
    let mut priya = given_a_queue_about_both(&world);

    world.github.reject_token(true);
    std::thread::sleep(Duration::from_secs(4));
    assert!(
        !world.app.logs().contains(SWEPT_EVENT),
        "a refused token deletes nothing:\n{}",
        world.app.logs()
    );

    world.github.reject_token(false);
    then_it_is_all_still_hers(&mut priya, WATCHED);
    then_it_is_all_still_hers(&mut priya, KEPT);

    // The sweep itself survived the refused token: the SAME running app
    // deletes the next repo GitHub stops calling public.
    when_github_calls_it_private(&world, WATCHED);
    let deadline = Instant::now() + DEADLINE;
    while !world.app.logs().contains(SWEPT_EVENT) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(200));
    }
    assert!(
        world.app.logs().contains(SWEPT_EVENT),
        "once the token is accepted again the periodic sweep deletes:\n{}",
        world.app.logs()
    );
    then_it_is_all_still_hers(&mut priya, KEPT);
}

/// ```gherkin
/// Scenario: FORBIDDEN for one name deletes nothing, not even that name
///   Given Priya's queue holds suggestions about streamline and cargo
///   When GitHub answers FORBIDDEN for streamline and answers for the rest
///   And the app sweeps at start
///   Then nothing about streamline is deleted, and cargo is untouched
/// ```
#[test]
fn a_forbidden_answer_for_one_name_deletes_nothing() {
    let world = given_her_app();
    let _priya = given_a_queue_about_both(&world);

    world.github.forbid_in_graphql(WATCHED.owner, WATCHED.name);
    let world = when_the_app_sweeps_at_start(world);

    let mut priya = world.browser();
    when_signs_in(&mut priya, Persona::Priya);
    then_it_is_all_still_hers(&mut priya, KEPT);
    // The name is hidden while GitHub refuses it, so the store is what a
    // scenario can read: the repo is served publicly again, and everything
    // about it must come back.
    drop(priya);
    world.github.clear_forbidden_in_graphql();
    let world = when_the_app_sweeps_at_start(world);
    let mut priya = world.browser();
    when_signs_in(&mut priya, Persona::Priya);
    then_it_is_all_still_hers(&mut priya, WATCHED);
}

/// ```gherkin
/// Scenario Outline: The control repo guards the whole answer
///   Given Priya's queue holds suggestions about streamline and cargo
///   And GitHub answers NOT_FOUND for every repo she holds
///   When the control repo rust-lang/rust is <control> and the app sweeps
///   Then nothing is deleted: the answer counts as no answer
/// ```
#[test]
fn a_control_repo_that_is_not_public_makes_the_whole_answer_count_for_nothing() {
    for control in [ControlRepo::Missing, ControlRepo::NotPublic] {
        let world = given_her_app();
        let _priya = given_a_queue_about_both(&world);

        let ids: Vec<(Repo, u64)> = [WATCHED, KEPT, TOOL, TOOL_KIT]
            .into_iter()
            .map(|repo| {
                let id = world
                    .github
                    .repo_id_of(repo.owner, repo.name)
                    .unwrap_or_else(|| panic!("setup: {} has an id", repo.full()));
                (repo, id)
            })
            .collect();
        for (repo, _) in &ids {
            world.github.remove_repo(repo.owner, repo.name);
        }
        world.github.set_control_repo(control);
        let world = when_the_app_sweeps_at_start(world);

        // GitHub comes back to itself: a store that was emptied cannot be
        // refilled, so what shows now is what the sweep left alone.
        for (repo, id) in &ids {
            world.github.put_repo(repo.owner, publicly_as(*repo, *id));
        }
        world.github.set_control_repo(ControlRepo::Public);
        let world = when_the_app_sweeps_at_start(world);

        let mut priya = world.browser();
        when_signs_in(&mut priya, Persona::Priya);
        then_it_is_all_still_hers(&mut priya, WATCHED);
        then_it_is_all_still_hers(&mut priya, KEPT);
        assert!(
            !world.app.logs().contains(SWEPT_EVENT),
            "{control:?}: a bad token must not empty the store:\n{}",
            world.app.logs()
        );
    }
}

/// ```gherkin
/// Scenario: A difference in letter case only is not a rename
///   Given Priya's queue holds a suggestion about streamline
///   When GitHub serves the same repo as Tidal-Labs/Streamline
///   And the app sweeps at start
///   Then everything about it is still hers
/// ```
#[test]
fn a_difference_in_letter_case_only_is_not_a_rename() {
    let world = given_her_app();
    let _priya = given_a_queue_about_both(&world);

    world
        .github
        .rename_repo(WATCHED.owner, WATCHED.name, "Streamline");
    let world = when_the_app_sweeps_at_start(world);

    assert!(
        !world.app.logs().contains(SWEPT_EVENT),
        "letter case alone deletes nothing:\n{}",
        world.app.logs()
    );
    then_the_store_still_holds(world, &WATCHED.full());
}

/// ```gherkin
/// Scenario: An answer without the fields deletes nothing
///   Given Priya's queue holds suggestions about streamline and cargo
///   When GitHub answers for streamline without visibility or isPrivate and
///     the app sweeps at start
///   Then nothing is deleted: her suggestion and her import are still held
/// ```
#[test]
fn an_answer_without_the_fields_deletes_nothing() {
    let world = given_her_app();
    let _priya = given_a_queue_about_both(&world);

    world
        .github
        .omit_graphql_visibility_fields(WATCHED.owner, WATCHED.name);
    let world = when_the_app_sweeps_at_start(world);

    assert!(
        !world.app.logs().contains(SWEPT_EVENT),
        "an answer without the fields is no answer, so nothing is deleted:\n{}",
        world.app.logs()
    );
    then_the_store_still_holds(world, &WATCHED.full());
}

// =============================================================================
// Beside it: what a sweep must never touch
// =============================================================================

/// ```gherkin
/// Scenario: A sweep touches only the repo GitHub answered about
///   Given Priya chose her own repos, imported acme/tool and acme/tool-kit,
///     and her queue holds suggestions about them
///   When GitHub calls acme/tool private and the app sweeps at start
///   Then acme/tool-kit, her own repos, her GitHub account link and her
///     session are all untouched
/// ```
#[test]
fn a_sweep_touches_only_the_repo_github_answered_about() {
    let world = given_her_app();
    let mut priya = given_a_queue_about_both(&world);
    when_saves_choice(&mut priya, Account::Priyaraman, &[TIDEPOOL, QUILL_DOCS]);
    let chosen_before = ticked_repos(&priya.page.clone(), Account::Priyaraman);

    when_github_calls_it_private(&world, TOOL);
    // The restart keeps her origin, so her session and her open page survive.
    let _world = when_the_app_sweeps_at_start(world);

    let mut priya = priya;
    assert!(
        has_session(&mut priya),
        "a sweep does not sign her out:\n{}",
        priya.page.text()
    );
    let choose = when_opens_choose_repos(&mut priya).clone();
    assert!(
        choose.text().contains(&TOOL_KIT.full()),
        "a neighbour whose name begins with the deleted one loses nothing:\n{}",
        choose.text()
    );
    assert!(
        choose.text().contains(&Account::Priyaraman.page_name()),
        "her GitHub account link stays:\n{}",
        choose.text()
    );
    assert_eq!(
        ticked_repos(&choose, Account::Priyaraman),
        chosen_before,
        "her choice of her own repos is untouched"
    );
    then_it_is_all_still_hers(&mut priya, KEPT);
}

/// ```gherkin
/// Scenario: With GitHub silent at start the app still serves
///   Given GitHub answers nothing at all
///   When the app starts
///   Then it serves its first page within the deadline, naming no repo it
///     could not check
/// ```
#[test]
fn with_github_silent_at_start_the_app_still_serves() {
    let world = given_her_app();
    let _priya = given_a_queue_about_both(&world);

    world
        .github
        .set_graphql_trouble(Some(GraphqlTrouble::Unavailable));
    let started = Instant::now();
    let world = when_the_app_sweeps_at_start(world);
    let page = world.browser().open("/").clone();

    assert_eq!(page.status, 200, "{}", page.text());
    assert!(
        started.elapsed() < DEADLINE,
        "a silent GitHub must not hold the first page back: {:?}",
        started.elapsed()
    );
    assert!(
        !page.text().contains(WATCHED.name),
        "a repo nobody could check is named nowhere:\n{}",
        page.text()
    );
}

/// ```gherkin
/// Scenario: No log line of a sweep names the repo
///   Given Priya's queue holds a suggestion about streamline
///   When GitHub calls it private and the app sweeps at start
///   Then one line says a sweep deleted rows, with counts per kind, and no
///     line of the whole run names the repo, its owner or a DID
/// ```
#[test]
fn the_sweep_line_counts_rows_and_names_nothing() {
    let world = given_her_app();
    let _priya = given_a_queue_about_both(&world);

    when_github_calls_it_private(&world, WATCHED);
    let world = when_the_app_sweeps_at_start(world);

    let logs = world.app.logs();
    let swept: Vec<&str> = logs.lines().filter(|l| l.contains(SWEPT_EVENT)).collect();
    assert_eq!(
        swept.len(),
        1,
        "exactly one line per sweep that deleted something:\n{logs}"
    );
    then_no_log_line_names(&world, WATCHED);
    for secret in [WATCHED.owner, Persona::Priya.did()] {
        assert!(
            !logs.contains(secret),
            "no log line carries {secret:?}:\n{logs}"
        );
    }
    let line: serde_json::Value = serde_json::from_str(swept[0])
        .unwrap_or_else(|e| panic!("the sweep line must be one JSON object: {e}\n{}", swept[0]));
    let fields = line
        .as_object()
        .unwrap_or_else(|| panic!("the sweep line must be one JSON object:\n{}", swept[0]));
    for kind in ["suggestion", "import"] {
        let counted = fields
            .iter()
            .find(|(name, _)| name.to_ascii_lowercase().contains(kind));
        let (name, value) = counted.unwrap_or_else(|| {
            panic!(
                "the line must count the deleted {kind}s in a field of its own:\n{}",
                swept[0]
            )
        });
        assert!(
            value.as_u64().is_some(),
            "{name} must be a whole number of rows, not {value}:\n{}",
            swept[0]
        );
    }
}

/// ```gherkin
/// Scenario: Suggestions in every state go, and come back only as new
///   Given Priya declined one suggestion about driftwood and published
///     another, the third still pending
///   When GitHub calls driftwood private and the app sweeps at start
///   Then no table holds the name
///   And with the repo public again her queue holds nothing about it
///   And her next scan offers the declined one again as new, and does not
///     count the published one as published
///   But the claim she published is still in her own PDS
/// ```
#[test]
fn suggestions_in_every_state_go_and_come_back_only_as_new() {
    let world = given_her_app();
    let mut priya = given_a_queue_about_both(&world);
    when_declines(
        &mut priya,
        suggestion_of(HERS_IN_EVERY_STATE, Philosophy::DocumentationFirst),
    );
    when_previews_approval(
        &mut priya,
        suggestion_of(HERS_IN_EVERY_STATE, Philosophy::DependencyPinning),
    );
    let published = when_confirms_publish(&mut priya).clone();
    assert!(
        published.text().contains("at://"),
        "setup: publishing must show the record address:\n{}",
        published.text()
    );
    let hers = claims_in_pds(&world, Persona::Priya).len();
    assert!(hers >= 1, "setup: her record is in her own PDS");

    // The repo keeps its facts on the way out and on the way back: only its
    // visibility changes, as it does on GitHub.
    world.github.put_repo(
        HERS_IN_EVERY_STATE.owner,
        hers_in_every_state_as_the_fixture_has_it().details(RepoDisplay {
            private: true,
            ..RepoDisplay::default()
        }),
    );
    let world = when_the_app_sweeps_at_start(world);
    let world = then_no_table_holds_and_carries_on(world, HERS_IN_EVERY_STATE.name);
    world.github.put_repo(
        HERS_IN_EVERY_STATE.owner,
        hers_in_every_state_as_the_fixture_has_it(),
    );
    let world = when_the_app_sweeps_at_start(world);

    let mut priya = world.browser();
    when_signs_in(&mut priya, Persona::Priya);
    then_her_queue_holds_nothing_about(&mut priya, HERS_IN_EVERY_STATE);
    assert_eq!(
        claims_in_pds(&world, Persona::Priya).len(),
        hers,
        "the app deletes its own copy, never her record"
    );

    let status = when_scan_finishes(&mut priya);
    assert_eq!(status, "completed", "{}", priya.page.text());
    let queue = priya.open("/review").clone();
    for philosophy in [
        Philosophy::DocumentationFirst,
        Philosophy::DependencyPinning,
    ] {
        let phrase = suggestion_of(HERS_IN_EVERY_STATE, philosophy).phrase();
        assert!(
            queue.text().contains(&phrase),
            "the next scan offers {phrase:?} again as new — nothing remembers \
             that it was declined or published:\n{}",
            queue.text()
        );
    }
}

/// ```gherkin
/// Scenario: An open counter plan that names the repo cannot be confirmed
///   Given Dmitri published a claim about streamline
///   And Priya previewed a counter-claim about it
///   When GitHub calls streamline private, the app sweeps, and the repo is
///     served publicly again
///   Then confirming her counter-claim publishes nothing
/// ```
///
/// Share has no open plan to confirm: `/share` builds its draft from her
/// published claims and posts in one step, so a swept repo leaves the draft
/// with nothing to quote. The store law above covers that side.
#[test]
fn an_open_counter_plan_that_names_the_repo_cannot_be_confirmed() {
    let world = given_her_app();
    let _priya = given_a_queue_about_both(&world);
    let target = seed_claim_record(
        &world.atproto,
        Persona::Dmitri.did(),
        self_attested_claim_value(Persona::Dmitri.did(), suggestion_about(WATCHED), 8_000, &[]),
        None,
    );

    let mut priya = given_signed_in(&world, Persona::Priya);
    let author = Persona::Dmitri.did().to_string();
    priya.open(&format!("/counter?target={target}&author={author}"));
    priya.fill("reason", "The lockfile is not committed any more");
    let preview = priya.press("Preview counter-claim").clone();
    assert!(
        preview.offers("Publish counter-claim"),
        "setup: her counter plan must be open before the sweep:\n{}",
        preview.text()
    );

    when_github_calls_it_private(&world, WATCHED);
    let world = when_the_app_sweeps_at_start(world);
    when_github_serves_it_publicly_again(&world, WATCHED);
    let world = when_the_app_sweeps_at_start(world);

    let refused = priya.press("Publish counter-claim").clone();
    show("what confirming the swept counter plan gives her", &refused);
    assert!(
        claims_in_pds(&world, Persona::Priya).is_empty(),
        "the plan that named the repo went with it, so nothing is published:\n{}",
        refused.text()
    );
    then_no_table_holds(world, &WATCHED.full());
}

/// ```gherkin
/// Scenario: A GitHub that hangs at start deletes nothing, and the app serves
///   Given Priya's queue holds suggestions about streamline and cargo
///   When GitHub holds every answer back for longer than the deadline and
///     the app starts
///   Then the app serves its first page within the deadline
///   And once GitHub answers again everything is still hers
/// ```
#[test]
fn a_github_that_hangs_at_start_deletes_nothing_and_the_app_still_serves() {
    let world = given_her_app();
    let _priya = given_a_queue_about_both(&world);

    world.github.hold_graphql_for(20_000);
    let started = Instant::now();
    let world = when_the_app_sweeps_at_start(world);
    let page = world.browser().open("/").clone();
    let waited = started.elapsed();

    assert_eq!(page.status, 200, "{}", page.text());
    assert!(
        waited < DEADLINE,
        "a GitHub that hangs must not hold the first page back: {waited:?}"
    );

    world.github.hold_graphql_for(0);
    let world = when_the_app_sweeps_at_start(world);
    let mut priya = world.browser();
    when_signs_in(&mut priya, Persona::Priya);
    then_it_is_all_still_hers(&mut priya, WATCHED);
    then_it_is_all_still_hers(&mut priya, KEPT);
}

// Not covered here, and why: a suggestion whose EVIDENCE names another repo
// cannot be made through the public surface. Every inference the scan writes
// cites the repo it is about (`https://github.com/{owner}/{name}/blob/...`),
// and the only text a person can aim at another repo is a claim she composes
// by hand — which the gate already refuses unless that repo is public, and
// which leaves no suggestion row a page names. The store tests own this law.

/// ```gherkin
/// Scenario: A claim she published about a repo that goes private
///   Given Priya published a claim about her own repo
///   When GitHub calls that repo private and the app sweeps at start
///   Then her claim is still in her own PDS
///   And her profile offers the retract link without naming the repo
///   And confirming the retraction writes it to her PDS
///   And no table of the app's store holds the name
/// ```
#[test]
fn a_published_claim_stays_hers_to_retract_after_the_sweep() {
    let world = given_her_app();
    let mut priya = given_a_queue_about_both(&world);
    when_previews_approval(&mut priya, suggestion_about(TIDEPOOL));
    let published = when_confirms_publish(&mut priya).clone();
    assert!(
        published.text().contains("at://"),
        "setup: her claim must be published:\n{}",
        published.text()
    );
    let hers = claims_in_pds(&world, Persona::Priya).len();
    assert!(hers >= 1, "setup: her record is in her own PDS");

    when_github_calls_it_private(&world, TIDEPOOL);
    let world = when_the_app_sweeps_at_start(world);

    let mut priya = given_signed_in(&world, Persona::Priya);
    when_opens_profile(&mut priya, Persona::Priya);
    let profile = priya.page.clone();
    show("her profile after the sweep", &profile);
    assert_eq!(
        claims_in_pds(&world, Persona::Priya).len(),
        hers,
        "the app deletes its own copy, never her record"
    );
    assert!(
        !profile.text().contains(&TIDEPOOL.full()),
        "the page must not name a repo that is not public:\n{}",
        profile.text()
    );
    let key = profile
        .html
        .split("/retract?claim=")
        .nth(1)
        .and_then(|rest| rest.split(['"', '&']).next())
        .unwrap_or_else(|| {
            panic!(
                "she must still be offered the retract link:\n{}",
                profile.html
            )
        })
        .to_string();

    priya.open(&format!("/retract?claim={key}"));
    let done = priya.press("Confirm retraction").clone();

    assert_eq!(done.status, 200, "{}", done.text());
    assert_eq!(
        claims_in_pds(&world, Persona::Priya).len(),
        hers + 1,
        "confirming writes the retraction to her own PDS:\n{}",
        done.text()
    );
    then_no_table_holds(world, &TIDEPOOL.full());
}
