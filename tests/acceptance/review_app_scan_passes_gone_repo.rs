//! One repo GitHub no longer serves publicly never stops the whole scan.
//!
//! The owner chose several repos. GitHub stops serving one of them — it was
//! removed, or GitHub no longer calls it public. That one repo is hers to
//! take out of her choice; the others are still hers to read. A scan that
//! stops at it leaves every repo after it unread, keeps offering her a resume
//! that stops at the same place, and tells her only that something was
//! interrupted.
//!
//! So: the scan passes over that repo, reads the repos after it and finishes;
//! a run already stopped at such a repo finishes when she picks it up, and the
//! repo it passed over is not read again; her queue tells her a chosen repo
//! was passed over and how to take it out — without naming it, because GitHub
//! no longer calls it public; the suggestions she already has about it are
//! still hers; and a budget that runs out still pauses the scan while an
//! outage or a refused token still interrupts it, with a fixed label in the
//! log for each and no repo name anywhere in it.
//!
//! Driving port: the app's HTTP pages, opened by a signed-in owner through the
//! JS-less browser. GitHub and the ATProto network are the hermetic doubles;
//! nothing here opens the app's store.
//!
//! Each scenario shows what the owner sees — the repos GitHub was asked to
//! read and her queue's status region — before it judges them, so a reader of
//! the run reads the same thing the assertions do (`--nocapture`).

#[path = "support/review_app/mod.rs"]
mod review_app;

use std::collections::BTreeSet;

use openlore_test_support::{GithubRepo, RepoDisplay};
use review_app::app::{show_queue_evidence, show_repos_read, TEST_FAULT_VAR};
use review_app::repos_and_accounts::repos::*;
use review_app::repos_and_accounts::*;
use review_app::{html, *};

// =============================================================================
// Domain vocabulary — the repos of the story, in the owner's words
// =============================================================================

/// The repo she imported first, and reads to the end of the story.
const FIRST_GOOD: Repo = CARGO;
/// The repo GitHub stops serving publicly, imported between two good ones.
const THE_ONE_GITHUB_DROPS: Repo = STREAMLINE;
/// The repo she imported after it: the one a scan that stops never reaches.
const AFTER_IT: Repo = RIPGREP;
/// A fourth import, left for the run that picks a paused scan up.
const LAST_OF_ALL: Repo = CARGO_PLUGIN_DEMO;

/// How GitHub stops serving a repo the owner chose. The public API answers
/// both the same way: nothing public is there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NoLongerServed {
    /// The repo is gone from GitHub.
    Removed,
    /// The repo is still there, but GitHub no longer calls it public.
    NotPublic,
}

impl NoLongerServed {
    /// How the owner would say it.
    fn named(self) -> &'static str {
        match self {
            Self::Removed => "removed from GitHub",
            Self::NotPublic => "no longer called public by GitHub",
        }
    }
}

/// One thing her queue must say about the repo it passed over, with every
/// wording she would read as saying it.
#[derive(Debug, Clone, Copy)]
struct Meaning {
    what: &'static str,
    any_of: &'static [&'static str],
}

impl Meaning {
    fn said_in(&self, line: &str) -> bool {
        self.any_of.iter().any(|wording| line.contains(wording))
    }
}

/// That a repo she chose was not read by this scan.
const PASSED_OVER: Meaning = Meaning {
    what: "that a repo she chose was passed over",
    any_of: &["skipped", "passed over", "was not read", "not read"],
};

/// That GitHub no longer serves it publicly.
const NO_LONGER_PUBLIC: Meaning = Meaning {
    what: "that GitHub no longer serves it publicly",
    any_of: &[
        "no longer public",
        "not public",
        "removed",
        "missing",
        "gone",
    ],
};

/// That she takes an import out by removing it.
const REMOVE_IT: Meaning = Meaning {
    what: "that she removes it",
    any_of: &["remove"],
};

/// Where she does that: the page where she chooses her repos.
const ON_THE_CHOOSE_PAGE: Meaning = Meaning {
    what: "where she does that — the page where she chooses her repos",
    any_of: &["choose repos"],
};

/// That she takes a repo of one of her accounts out by unticking it.
const UNTICK_IT: Meaning = Meaning {
    what: "that she unticks it",
    any_of: &["untick"],
};

/// How soon GitHub's budget resets, so a scan paused for it is picked up
/// again while she waits.
const BUDGET_RESETS_IN_SECS: u64 = 4;

/// Every fixed label the log may carry for GitHub being unreachable.
const OUTAGE_LABELS: [&str; 4] = ["network", "unreachable", "offline", "no_network"];

/// Every fixed label the log may carry for GitHub refusing the app's token.
const REFUSED_TOKEN_LABELS: [&str; 4] = [
    "token_rejected",
    "token_refused",
    "unauthorized",
    "bad_credentials",
];

// =============================================================================
// Given / When steps
// =============================================================================

/// `tidal-labs/streamline` exactly as GitHub serves it in this world.
fn streamline_as_served() -> GithubRepo {
    GithubRepo::owned(THE_ONE_GITHUB_DROPS.name)
        .stars(60)
        .with_semver_and_changelog()
}

/// GIVEN her world, with GitHub's answer about a repo remembered for no time
/// at all: a repo served publicly again is seen as public on the next read.
fn given_a_world_that_remembers_no_answer() -> ReviewWorld {
    rra_world_with_settings(|settings| {
        settings
            .extra_env
            .push((TEST_FAULT_VAR.to_string(), "gate_holds_nothing".to_string()));
    })
}

/// WHEN GitHub's budget resets and the run that was paused ends — picked up
/// by the app itself at the reset, or by her if it is still waiting. Returns
/// the status it ended on; every wait has a deadline.
fn when_the_budget_resets_and_the_run_ends(browser: &mut Browser) -> String {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    loop {
        let status = scan_status(browser);
        let waiting = status == "rate_limited" || status == "running";
        if !waiting {
            return status;
        }
        if std::time::Instant::now() > deadline {
            // It never picked itself up: she presses the action her queue
            // offers, and the run must finish all the same.
            return when_scan_finishes(browser);
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
}

/// GIVEN the owner, with no GitHub account of her own, imported `repos` in
/// that order (so the scan reads them in it).
fn given_she_imported(world: &ReviewWorld, repos: &[Repo]) -> Browser {
    let mut browser = given_signed_in(world, Persona::Priya);
    for repo in repos {
        given_imported(&mut browser, *repo);
    }
    browser
}

/// WHEN GitHub stops serving `repo` publicly.
fn when_github_stops_serving(world: &ReviewWorld, repo: Repo, way: NoLongerServed) {
    match way {
        NoLongerServed::Removed => world.github.delete_account(repo.owner),
        NoLongerServed::NotPublic => world.github.put_repo(
            repo.owner,
            GithubRepo::owned(repo.name).details(RepoDisplay {
                private: true,
                ..RepoDisplay::default()
            }),
        ),
    }
}

/// WHEN GitHub calls `tidal-labs/streamline` public again.
fn when_github_serves_it_publicly_again(world: &ReviewWorld) {
    world
        .github
        .put_repo(THE_ONE_GITHUB_DROPS.owner, streamline_as_served());
}

/// Every log line the app has written, as JSON objects.
fn log_lines(world: &ReviewWorld) -> Vec<String> {
    world
        .app
        .logs()
        .lines()
        .map(str::to_string)
        .filter(|line| line.trim_start().starts_with('{'))
        .collect()
}

/// A mark in the app's log: the lines after it belong to what follows.
fn log_mark(world: &ReviewWorld) -> usize {
    log_lines(world).len()
}

/// The log lines the app wrote after `mark`.
fn log_lines_since(world: &ReviewWorld, mark: usize) -> Vec<String> {
    log_lines(world).into_iter().skip(mark).collect()
}

/// Every whole value those log lines carry as a label of its own — never a
/// word inside a sentence.
fn labels_in(lines: &[String]) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    for line in lines {
        let Ok(serde_json::Value::Object(fields)) = serde_json::from_str(line) else {
            continue;
        };
        for value in fields.values() {
            if let serde_json::Value::String(text) = value {
                found.insert(text.to_ascii_lowercase());
            }
        }
    }
    found
}

// =============================================================================
// Then steps
// =============================================================================

/// THEN the scan read `expected` of the repos she chose.
fn then_the_scan_read(read: &BTreeSet<String>, expected: &[Repo], moment: &str) {
    for repo in expected {
        assert!(
            read.contains(&repo.full()),
            "WHAT: {moment}, the scan never read {}; it read {read:?}.\n\
             WHY: she chose that repo and GitHub serves it: a repo GitHub no longer \
             serves is hers to take out, and nothing about it says the repos after \
             it may be left unread.\n\
             HOW: a chosen repo GitHub answers nothing public for is passed over, and \
             the scan goes on to the next one.",
            repo.full()
        );
    }
}

/// THEN the scan never read the repo GitHub no longer serves.
fn then_it_never_read(read: &BTreeSet<String>, repo: Repo) {
    assert!(
        !read.contains(&repo.full()),
        "WHAT: the scan read past the root of {}, which GitHub no longer serves \
         publicly; it read {read:?}.\n\
         WHY: nothing public is there to read, and the app reads public data only.\n\
         HOW: ask GitHub for the repo once, and on an answer that nothing public is \
         there pass it over instead of reading on.",
        repo.full()
    );
}

/// Show every log line one scan wrote, whole, beside the repos she chose, so
/// a reader sees the fixed label of the failure and that no line names one of
/// her repos. Every run shows it; a run reads it with `--nocapture`.
fn show_the_scans_log(moment: &str, lines: &[String], chosen: &[Repo]) {
    println!("==== the log of her scan: {moment} ====");
    println!(
        "  the repos she chose: {}",
        chosen
            .iter()
            .map(|repo| repo.full())
            .collect::<Vec<_>>()
            .join(", ")
    );
    if lines.is_empty() {
        println!("  (her scan wrote no log line)");
    }
    for line in lines {
        println!("  | {line}");
    }
    println!("  {} log line(s) in all", lines.len());
    println!("==== end of the log of her scan ====");
}

/// Show the suggestions she has about one repo, one to a line.
fn show_suggestions_about(moment: &str, repo: Repo, phrases: &[String]) {
    println!(
        "==== her pending suggestions about {}: {moment} ====",
        repo.full()
    );
    if phrases.is_empty() {
        println!("  (she has none about it)");
    }
    for phrase in phrases {
        println!("  - {phrase}");
    }
    println!("  {} in all", phrases.len());
    println!("==== end of her pending suggestions ====");
}

/// THEN GitHub was asked nothing at all about `repo` after `mark` — not even
/// the one request that would ask whether it is back.
fn then_github_was_not_asked_about_it(world: &ReviewWorld, mark: u64, repo: Repo, moment: &str) {
    let about = format!("/repos/{}/", repo.full());
    let asked: Vec<String> = world
        .github
        .requests()
        .into_iter()
        .filter(|r| r.seq > mark)
        .map(|r| r.path)
        .filter(|path| {
            let lower = path.to_ascii_lowercase();
            lower == about.trim_end_matches('/') || lower.starts_with(&about)
        })
        .collect();
    assert!(
        asked.is_empty(),
        "WHAT: {moment}, GitHub was asked {asked:?} about {}, which this scan had \
         already passed over.\n\
         WHY: the scan found out once that nothing public is there. Asking again every \
         time she picks the run up spends her GitHub budget — the very budget that \
         paused her — on a repo nothing can be read from, and brings the pause back \
         sooner for the repos she still has.\n\
         HOW: save the pass-over on that repo's row of the plan, so a run picking the \
         plan up treats it as done rather than as still to read.",
        repo.full()
    );
}

/// THEN the run finished.
fn then_the_run_finished(status: &str, moment: &str) {
    assert_eq!(
        status, "completed",
        "WHAT: {moment}, the run ended {status:?} instead of finishing.\n\
         WHY: nothing else failed — one chosen repo is simply hers to take out — so a \
         run reported as interrupted tells her the app could not do her scan, keeps \
         offering her a resume that ends the same way, and spends her day's scans on \
         nothing.\n\
         HOW: a repo GitHub answers nothing public for is passed over; a run that met \
         nothing else completes."
    );
}

/// Every line of her queue's status region, in the order she reads them.
fn status_lines(browser: &mut Browser) -> Vec<String> {
    let page = browser.open("/review");
    html::elements(&page.html, "p")
        .into_iter()
        .filter(|raw| raw.contains("role=\"status\""))
        .map(html::visible_text)
        .map(|text| text.to_ascii_lowercase())
        .collect()
}

/// THEN one line of her queue says all of `meanings` together, and offers
/// her none of `never` — the way out of a choice she did not make.
fn then_one_line_says(browser: &mut Browser, meanings: &[Meaning], never: &[&str], about: &str) {
    let lines = status_lines(browser);
    let saying: Vec<&String> = lines
        .iter()
        .filter(|line| meanings.iter().all(|meaning| meaning.said_in(line)))
        .collect();
    for line in &saying {
        for wrong in never {
            assert!(
                !line.contains(wrong),
                "WHAT: the line of her queue about {about} offers her {wrong:?}: {line:?}.\n\
                 WHY: that is how she takes a different kind of repo out of her choice. \
                 Told to do the wrong one, she looks for a control that is not there and \
                 leaves the repo in, so every later scan passes it over again.\n\
                 HOW: name the way out that this repo actually has."
            );
        }
    }
    assert!(
        !saying.is_empty(),
        "WHAT: no single line of her queue says, about {about}, {}.\n\
         Her queue says: {lines:#?}\n\
         WHY: a scan that quietly reads one repo fewer leaves her guessing which of \
         her repos it was and what to do; the line is the only place she is told that \
         a repo she chose was passed over and how to take it out of her choice.\n\
         HOW: when a scan passes a chosen repo over, say so in one line of the scan's \
         summary, with what she does about it — and, for a repo GitHub no longer \
         calls public, with no name in it.",
        meanings
            .iter()
            .map(|m| m.what)
            .collect::<Vec<_>>()
            .join(", and ")
    );
}

/// THEN nothing on her queue names `repo` — not its path, not its name.
fn then_her_queue_names_it_nowhere(browser: &mut Browser, repo: Repo) {
    let page = browser.open("/review");
    let shown = page.html.to_ascii_lowercase();
    for named in [repo.full(), repo.name.to_string()] {
        assert!(
            !shown.contains(&named.to_ascii_lowercase()),
            "WHAT: her queue names {named:?}, a repo GitHub does not call public.\n\
             queue:\n{}\n\
             WHY: naming it publishes the fact that the repo exists and who owns it, \
             which is exactly what GitHub no longer discloses.\n\
             HOW: say a repo she chose was passed over without naming it.",
            page.text()
        );
    }
}

/// THEN those log lines carry a fixed label for this kind of GitHub failure
/// and for no other kind.
fn then_the_log_labels_the_failure(
    lines: &[String],
    kind: &str,
    own: &[&str],
    other_kind: &str,
    other: &[&str],
) {
    let labels = labels_in(lines);
    let mine: Vec<&&str> = own.iter().filter(|l| labels.contains(**l)).collect();
    assert!(
        !mine.is_empty(),
        "WHAT: the log of a scan {kind} ended carries none of {own:?}; it carries \
         {labels:?}.\n\
         lines:\n{lines:#?}\n\
         WHY: a run reported only as interrupted tells whoever is called out at night \
         nothing about what GitHub did, and the error's own text cannot be logged — it \
         carries the repo's name.\n\
         HOW: log one fixed label for the kind of GitHub failure that ended the run."
    );
    let crossed: Vec<&&str> = other.iter().filter(|l| labels.contains(**l)).collect();
    assert!(
        crossed.is_empty(),
        "WHAT: the log of a scan {kind} ended also carries {crossed:?}, the label of a \
         scan {other_kind} ended.\n\
         lines:\n{lines:#?}\n\
         WHY: a label that fits two different failures tells them apart for nobody.\n\
         HOW: one fixed label per kind of GitHub failure."
    );
}

/// THEN no log line names any of `repos`.
fn then_the_log_names_no_repo(lines: &[String], repos: &[Repo]) {
    let text = lines.join("\n").to_ascii_lowercase();
    for repo in repos {
        for named in [repo.full(), repo.name.to_string()] {
            assert!(
                !text.contains(&named.to_ascii_lowercase()),
                "WHAT: a log line names {named:?}.\n\
                 lines:\n{lines:#?}\n\
                 WHY: the log is kept and read elsewhere; a repo the owner chose, and \
                 above all one GitHub no longer calls public, is named in no line of \
                 it.\n\
                 HOW: log a fixed label for the failure, never the error's own text."
            );
        }
    }
}

// =============================================================================
// Scenarios — P1: the scan reads the repos after the one GitHub dropped
// =============================================================================

/// The journey both ways of losing a repo share.
fn she_scans_with_one_import_github_no_longer_serves(way: NoLongerServed) {
    let world = rra_world();
    let mut browser = given_she_imported(&world, &[FIRST_GOOD, THE_ONE_GITHUB_DROPS, AFTER_IT]);
    when_github_stops_serving(&world, THE_ONE_GITHUB_DROPS, way);

    let (status, read) = when_scans(&world, &mut browser);

    show_repos_read(&format!("her scan, with one import {}", way.named()), &read);
    show_queue_evidence("her scan over", &mut browser);
    then_the_scan_read(
        &read,
        &[FIRST_GOOD, AFTER_IT],
        "with one import between them",
    );
    then_it_never_read(&read, THE_ONE_GITHUB_DROPS);
    then_the_run_finished(&status, "with one import GitHub no longer serves");
    then_one_line_says(
        &mut browser,
        &[PASSED_OVER, NO_LONGER_PUBLIC, REMOVE_IT, ON_THE_CHOOSE_PAGE],
        &["untick"],
        "the import it passed over",
    );
    then_her_queue_names_it_nowhere(&mut browser, THE_ONE_GITHUB_DROPS);
}

/// ```gherkin
/// Scenario: A scan reads the repos after an import GitHub removed
///   Given Priya imported rust-lang/cargo, tidal-labs/streamline and BurntSushi/ripgrep
///   And GitHub removed tidal-labs/streamline
///   When she scans her repos
///   Then the scan read rust-lang/cargo and BurntSushi/ripgrep, and finished
///   And one line of her queue says a repo she chose was passed over, that GitHub
///       no longer serves it, and that she removes it on Choose repos
///   And nothing on her queue names it
/// ```
#[test]
fn a_scan_reads_the_repos_after_an_import_github_removed() {
    she_scans_with_one_import_github_no_longer_serves(NoLongerServed::Removed);
}

/// ```gherkin
/// Scenario: A scan reads the repos after an import GitHub no longer calls public
///   Given Priya imported rust-lang/cargo, tidal-labs/streamline and BurntSushi/ripgrep
///   And GitHub no longer calls tidal-labs/streamline public
///   When she scans her repos
///   Then the scan read rust-lang/cargo and BurntSushi/ripgrep, and finished
///   And one line of her queue says a repo she chose was passed over, that GitHub
///       no longer serves it, and that she removes it on Choose repos
///   And nothing on her queue names it
/// ```
#[test]
fn a_scan_reads_the_repos_after_an_import_github_no_longer_calls_public() {
    she_scans_with_one_import_github_no_longer_serves(NoLongerServed::NotPublic);
}

/// ```gherkin
/// Scenario: A scan reads on past a repo of her account that went while it ran
///   Given Priya's GitHub account is verified and she chose three of its repos
///   And GitHub stops calling the second of them public once it has listed it
///   When she scans her repos
///   Then the scan read the first and the third, and finished
///   And one line of her queue says that repo was passed over and that she unticks it
///   And nothing on her queue names it
/// ```
#[test]
fn a_scan_reads_on_past_a_repo_of_her_account_that_went_while_it_ran() {
    let world = rra_world();
    let mut browser = given_owner_verified(&world, Account::Priyaraman);
    given_saved_choice(&mut browser, Account::Priyaraman, &PRIYA_CHOICE_OF_THREE);
    // GitHub lists it with her other repos and then answers, when the scan
    // reads the repo itself, that nothing public is there.
    when_github_stops_serving(&world, QUILL_DOCS, NoLongerServed::NotPublic);

    let (status, read) = when_scans(&world, &mut browser);

    show_repos_read("her scan, with one chosen repo gone from under it", &read);
    show_queue_evidence("her scan over", &mut browser);
    then_the_scan_read(&read, &[TIDEPOOL, KELP], "with one chosen repo gone");
    then_it_never_read(&read, QUILL_DOCS);
    then_the_run_finished(&status, "with one chosen repo gone from under it");
    then_one_line_says(
        &mut browser,
        &[PASSED_OVER, NO_LONGER_PUBLIC, UNTICK_IT],
        &["remove it"],
        "the repo of her account it passed over",
    );
    then_her_queue_names_it_nowhere(&mut browser, QUILL_DOCS);
}

// =============================================================================
// Scenarios — P2: a run already stopped at such a repo
// =============================================================================

/// ```gherkin
/// Scenario: A run already stopped at a repo that then went finishes when she resumes it
///   Given Priya imported rust-lang/cargo, tidal-labs/streamline and BurntSushi/ripgrep
///   And GitHub could not be reached for tidal-labs/streamline, so her scan stopped there
///   When GitHub is reachable again but has removed tidal-labs/streamline
///   And she picks that run up
///   Then the run read BurntSushi/ripgrep and finished
/// ```
#[test]
fn a_run_already_stopped_at_a_repo_that_then_went_finishes_when_she_resumes_it() {
    let world = rra_world();
    let mut browser = given_she_imported(&world, &[FIRST_GOOD, THE_ONE_GITHUB_DROPS, AFTER_IT]);
    world
        .github
        .set_harvest_unreachable(&THE_ONE_GITHUB_DROPS.full(), true);
    let (stopped_status, read_before) = when_scans(&world, &mut browser);
    show_repos_read("her scan, stopped by an outage at one import", &read_before);
    assert_eq!(
        stopped_status,
        "interrupted",
        "precondition: an outage at one import stops the run:\n{}",
        browser.page.text()
    );
    assert!(
        !read_before.contains(&AFTER_IT.full()),
        "precondition: the run stopped before the import after it ({read_before:?})"
    );

    world
        .github
        .set_harvest_unreachable(&THE_ONE_GITHUB_DROPS.full(), false);
    when_github_stops_serving(&world, THE_ONE_GITHUB_DROPS, NoLongerServed::Removed);
    let (status, read) = when_she_picks_the_run_up(&world, &mut browser);

    show_repos_read("the run she picked up", &read);
    show_queue_evidence("the run she picked up over", &mut browser);
    then_the_scan_read(
        &read,
        &[AFTER_IT],
        "picking up a run stopped at that import",
    );
    then_the_run_finished(&status, "picking up a run stopped at that import");
}

/// ```gherkin
/// Scenario: A repo passed over is not read again when she picks the scan up
///   Given Priya imported four repos and GitHub removed the second
///   And GitHub's budget runs out after her scan has read two repos
///   When she scans her repos, the budget refills and she picks that run up
///   Then the run she picked up read the last import, and asked GitHub nothing
///       at all about the removed one
/// ```
#[test]
fn a_repo_passed_over_is_not_read_again_when_she_picks_the_scan_up() {
    let world = rra_world();
    let mut browser = given_she_imported(
        &world,
        &[FIRST_GOOD, THE_ONE_GITHUB_DROPS, AFTER_IT, LAST_OF_ALL],
    );
    when_github_stops_serving(&world, THE_ONE_GITHUB_DROPS, NoLongerServed::Removed);
    // GitHub's budget resets in a few seconds, and runs out once the scan has
    // read two repos: the pause it leaves really passes while she waits.
    world.github.set_reset_in(BUDGET_RESETS_IN_SECS);
    world.github.budget_runs_low_after_repos(2, 120);

    let (paused_status, read_before) = when_scans(&world, &mut browser);
    show_repos_read("her scan, up to GitHub's budget running out", &read_before);
    assert_eq!(
        paused_status,
        "rate_limited",
        "WHAT: her scan ended {paused_status:?} instead of pausing for GitHub's budget, \
         though the budget ran out after it had read two repos.\n\
         WHY: a repo GitHub no longer serves is passed over, so the run goes on to the \
         next repos and meets the budget there; ending at the dropped repo instead \
         leaves the repos after it unread.\n\
         HOW: pass the dropped repo over and read on.\n{}",
        browser.page.text()
    );

    world.github.set_remaining(4_990);
    let before_pick_up = github_mark(&world);
    let status = when_the_budget_resets_and_the_run_ends(&mut browser);
    let read = repos_read_since(&world, before_pick_up);

    show_repos_read("the run she picked up", &read);
    then_the_run_finished(&status, "picking the paused run up");
    then_the_scan_read(&read, &[LAST_OF_ALL], "picking the paused run up");
    then_it_never_read(&read, THE_ONE_GITHUB_DROPS);
    then_github_was_not_asked_about_it(
        &world,
        before_pick_up,
        THE_ONE_GITHUB_DROPS,
        "picking the paused run up",
    );
}

// =============================================================================
// Scenario — P6: the suggestions she already has are still hers
// =============================================================================

/// ```gherkin
/// Scenario: Her suggestions about a repo GitHub dropped are still hers
///   Given Priya imported three repos and her scan found suggestions about all of them
///   And GitHub no longer calls the second of them public
///   When she scans again
///   Then that scan finished
///   And when GitHub calls that repo public again her suggestions about it are all there
/// ```
#[test]
fn her_suggestions_about_a_repo_github_dropped_are_still_hers() {
    // Her queue asks GitHub afresh whether a repo is public, so what she sees
    // once it is public again is what her queue holds, not what GitHub said a
    // few minutes ago.
    let world = given_a_world_that_remembers_no_answer();
    let mut browser = given_she_imported(&world, &[FIRST_GOOD, THE_ONE_GITHUB_DROPS, AFTER_IT]);
    given_scanned(&world, &mut browser);
    let hers = phrases_about(&mut browser, THE_ONE_GITHUB_DROPS);
    show_suggestions_about(
        "before GitHub stopped calling it public",
        THE_ONE_GITHUB_DROPS,
        &hers,
    );
    assert!(
        !hers.is_empty(),
        "precondition: her first scan found suggestions about that import"
    );
    when_github_stops_serving(&world, THE_ONE_GITHUB_DROPS, NoLongerServed::NotPublic);

    let (status, _read) = when_scans(&world, &mut browser);

    show_queue_evidence(
        "her queue, right after the scan that passed the repo over",
        &mut browser,
    );
    then_the_run_finished(&status, "with one import GitHub no longer calls public");
    when_github_serves_it_publicly_again(&world);
    let still_hers = phrases_about(&mut browser, THE_ONE_GITHUB_DROPS);
    show_queue_evidence("her queue, the repo public again", &mut browser);
    show_suggestions_about(
        "after GitHub serves it publicly again",
        THE_ONE_GITHUB_DROPS,
        &still_hers,
    );
    assert_eq!(
        still_hers, hers,
        "WHAT: her queue now holds {still_hers:?} about that repo, not the {hers:?} her \
         earlier scan found.\n\
         WHY: a scan withdraws a suggestion when it reads the repo and no longer finds \
         the evidence for it. It did not read this repo at all, so it found nothing \
         out: taking her suggestions away would delete work on no evidence, and she may \
         well get the repo back.\n\
         HOW: a repo the scan passed over counts as unread — nothing about it is \
         withdrawn."
    );
}

// =============================================================================
// Scenarios — P4 and P5: the failures that still stop a scan
// =============================================================================

/// ```gherkin
/// Scenario: GitHub's budget still pauses her scan
///   Given Priya imported two repos and GitHub is rate-limiting the app
///   When she scans her repos
///   Then the scan is paused, not interrupted
/// ```
#[test]
fn githubs_budget_still_pauses_her_scan() {
    let world = rra_world();
    let mut browser = given_she_imported(&world, &[FIRST_GOOD, AFTER_IT]);
    world.github.rate_limit_for(120);

    let (status, _read) = when_scans(&world, &mut browser);

    show_queue_evidence("her scan over, GitHub rate-limiting the app", &mut browser);
    assert_eq!(
        status,
        "rate_limited",
        "WHAT: a scan GitHub rate-limited ended {status:?}.\n\
         WHY: a budget that runs out is not a repo she must take out: it refills, and \
         the same scan then reads on. Reporting it as interrupted, or passing the repo \
         over, loses reads she is owed.\n\
         HOW: keep a rate limit a pause.\n{}",
        browser.page.text()
    );
    world.github.clear_rate_limit();
}

/// ```gherkin
/// Scenario: A GitHub outage still interrupts her scan, labelled in the log
///   Given Priya imported two repos and GitHub cannot be reached for the first
///   When she scans her repos
///   Then the scan is interrupted
///   And its log carries the fixed label of an unreachable GitHub and no repo name
/// ```
#[test]
fn a_github_outage_still_interrupts_her_scan_and_is_labelled_in_the_log() {
    let world = rra_world();
    let mut browser = given_she_imported(&world, &[THE_ONE_GITHUB_DROPS, AFTER_IT]);
    world
        .github
        .set_harvest_unreachable(&THE_ONE_GITHUB_DROPS.full(), true);
    let mark = log_mark(&world);

    let (status, _read) = when_scans(&world, &mut browser);

    show_queue_evidence("her scan over, GitHub unreachable", &mut browser);
    assert_eq!(
        status,
        "interrupted",
        "WHAT: a scan GitHub could not be reached for ended {status:?}.\n\
         WHY: an outage says nothing about the repo: passing it over would drop a repo \
         she still has and the suggestions it would bring. She is owed that read once \
         GitHub answers again.\n\
         HOW: keep an unreachable GitHub an interruption.\n{}",
        browser.page.text()
    );
    let lines = log_lines_since(&world, mark);
    show_the_scans_log(
        "GitHub unreachable for one of her two imports",
        &lines,
        &[THE_ONE_GITHUB_DROPS, AFTER_IT],
    );
    then_the_log_labels_the_failure(
        &lines,
        "an unreachable GitHub",
        &OUTAGE_LABELS,
        "a refused token",
        &REFUSED_TOKEN_LABELS,
    );
    then_the_log_names_no_repo(&lines, &[THE_ONE_GITHUB_DROPS, AFTER_IT]);
}

/// ```gherkin
/// Scenario: A refused token still interrupts her scan, labelled in the log
///   Given Priya imported two repos and GitHub then refuses the app's token
///   When she scans her repos
///   Then the scan is interrupted
///   And its log carries the fixed label of a refused token and no repo name
/// ```
#[test]
fn a_refused_token_still_interrupts_her_scan_and_is_labelled_in_the_log() {
    let world = rra_world();
    let mut browser = given_she_imported(&world, &[THE_ONE_GITHUB_DROPS, AFTER_IT]);
    world.github.reject_token(true);
    let mark = log_mark(&world);

    let (status, _read) = when_scans(&world, &mut browser);

    show_queue_evidence("her scan over, her token refused", &mut browser);
    assert_eq!(
        status,
        "interrupted",
        "WHAT: a scan whose token GitHub refused ended {status:?}.\n\
         WHY: a refused token says nothing about any of her repos; passing them over \
         would drop every one of them at once.\n\
         HOW: keep a refused token an interruption.\n{}",
        browser.page.text()
    );
    let lines = log_lines_since(&world, mark);
    show_the_scans_log(
        "her token refused, with two imports chosen",
        &lines,
        &[THE_ONE_GITHUB_DROPS, AFTER_IT],
    );
    then_the_log_labels_the_failure(
        &lines,
        "a refused token",
        &REFUSED_TOKEN_LABELS,
        "an unreachable GitHub",
        &OUTAGE_LABELS,
    );
    then_the_log_names_no_repo(&lines, &[THE_ONE_GITHUB_DROPS, AFTER_IT]);
    world.github.reject_token(false);
}
