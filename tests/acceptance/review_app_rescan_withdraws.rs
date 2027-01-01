//! evidence-based-philosophy-inference, slice I1: a rescan takes the weak
//! suggestions the old rules made out of the owner's queue (ADR-015 D4).
//!
//! Driving port: the REAL `openlore-review-app` over HTTP, driven by a JS-less
//! browser as the owner. Driven-external double: `FakeGithubAccounts`, which
//! serves each repo's real public answers, including the file list a complete
//! scan reads.
//!
//! Not tested here, and who owns it:
//! - what `reconcile` decides, over every coverage and state: the crafter's
//!   property tests (`decisionsSurviveScans`, `partialReadWithdrawsNothing`,
//!   `completeScanLeavesNoStaleRule`, ADR-015 §7);
//! - what the public page shows: `review_app_evidence_based_inference.rs`.

#[path = "support/review_app/mod.rs"]
mod review_app;

use openlore_test_support::{GithubRepo, GraphqlTrouble};
use review_app::*;

/// Tidepool as GitHub serves it while its root lockfile is committed: a
/// mostly-Rust repo that pins its dependencies and declares test-driven.
fn tidepool_with_a_root_lockfile() -> GithubRepo {
    GithubRepo::owned("tidepool")
        .language("Rust")
        .stars(120)
        .language_bytes(&[("Rust", 60_000), ("C", 40_000)])
        .topics(&["test-driven"])
        .files(&["Cargo.lock", "src/main.rs"])
}

/// The same repo after its owner deleted the lockfile: nothing supports
/// dependency-pinning any more.
fn tidepool_without_a_lockfile() -> GithubRepo {
    GithubRepo::owned("tidepool")
        .language("Rust")
        .stars(120)
        .language_bytes(&[("Rust", 60_000), ("C", 40_000)])
        .topics(&["test-driven"])
        .files(&["src/main.rs"])
}

/// Quill-docs keeps its own root lockfile throughout, so its own suggestion
/// stays supported before and after Priya's rescan: a withdrawal is decided
/// repo by repo, not over the whole queue.
fn quill_docs_keeping_its_lockfile() -> GithubRepo {
    GithubRepo::owned("quill-docs")
        .stars(40)
        .files(&["Cargo.lock", "src/lib.rs"])
}

/// Ferrite is Dmitri's, and its lockfile goes the same way as Priya's.
fn ferrite_with_a_root_lockfile() -> GithubRepo {
    GithubRepo::owned("ferrite")
        .stars(30)
        .files(&["Cargo.lock", "src/lib.rs"])
}

fn ferrite_without_a_lockfile() -> GithubRepo {
    GithubRepo::owned("ferrite")
        .stars(30)
        .files(&["src/lib.rs"])
}

/// GIVEN GitHub serves the repos every scenario here reads.
fn given_the_repos_as_they_were(world: &ReviewWorld) {
    world
        .github
        .put_repo("priyaraman", tidepool_with_a_root_lockfile());
    world
        .github
        .put_repo("priyaraman", quill_docs_keeping_its_lockfile());
    world
        .github
        .put_repo("dvolkov", ferrite_with_a_root_lockfile());
}

/// WHEN both owners delete the lockfile their suggestion rested on.
fn when_the_lockfiles_are_deleted(world: &ReviewWorld) {
    world
        .github
        .put_repo("priyaraman", tidepool_without_a_lockfile());
    world
        .github
        .put_repo("dvolkov", ferrite_without_a_lockfile());
}

/// ```gherkin
/// Scenario: A rescan takes a suggestion nothing supports any more
///   Given Priya published tidepool's memory-safety, published and retracted
///     its type-safety, declined its test-driven, and still has its
///     dependency-pinning waiting
///   And Dmitri has ferrite's dependency-pinning waiting
///   When both lockfiles are deleted and Priya scans again
///   Then only her dependency-pinning leaves her queue
///   And her published and retracted claims stay in her repo, and neither they
///     nor the declined one are offered again
///   And quill-docs keeps its own suggestion, and Dmitri keeps his
///   And her scan says one suggestion was withdrawn
/// ```
#[test]
fn a_complete_rescan_withdraws_only_the_suggestions_nothing_supports() {
    let world = ReviewWorld::new();
    given_the_repos_as_they_were(&world);
    let mut dmitri = given_pending_suggestions(&world, Persona::Dmitri);
    assert!(
        pending_on_queue(&mut dmitri).contains(&dmitri::FERRITE_DEPENDENCY_PINNING.phrase()),
        "the scenario needs Dmitri's suggestion waiting"
    );
    let mut priya = given_published(
        &world,
        Persona::Priya,
        &[priya::TIDEPOOL_MEMORY_SAFETY, priya::TIDEPOOL_TYPE_SAFETY],
    );
    when_opens_retract_preview(&mut priya, Persona::Priya, priya::TIDEPOOL_TYPE_SAFETY);
    priya.press("Confirm retraction");
    when_declines(&mut priya, priya::TIDEPOOL_TEST_DRIVEN);
    let before = pending_on_queue(&mut priya);
    assert_eq!(
        before,
        phrases(&[
            priya::TIDEPOOL_DEPENDENCY_PINNING,
            priya::QUILL_DOCS_DEPENDENCY_PINNING,
        ]),
        "the scenario needs exactly those two waiting"
    );
    let claims_before = claims_in_pds(&world, Persona::Priya).len();

    when_the_lockfiles_are_deleted(&world);
    let status = when_scan_finishes(&mut priya);

    assert_eq!(status, "completed", "{}", priya.page.text());
    let summary = priya.page.text();
    assert_eq!(
        pending_on_queue(&mut priya),
        phrases(&[priya::QUILL_DOCS_DEPENDENCY_PINNING]),
        "WHAT: the rescan left the wrong suggestions waiting.\n\
         WHY: after a COMPLETE scan, a pending suggestion no rule supports is \
         withdrawn; a published, retracted or declined one never changes, and \
         another repo's is untouched (ADR-015 D4).\n\
         HOW: withdraw the unsupported pending keys of the repo just read.\n\
         Before:\n{before:?}"
    );
    assert_eq!(
        claims_in_pds(&world, Persona::Priya).len(),
        claims_before,
        "WHAT: a scan changed what she published.\n\
         WHY: published claims are signed records of their author; a scan never \
         touches them (ADR-015 D4).\n\
         HOW: withdraw pending suggestions only."
    );
    for settled in [
        priya::TIDEPOOL_MEMORY_SAFETY,
        priya::TIDEPOOL_TYPE_SAFETY,
        priya::TIDEPOOL_TEST_DRIVEN,
    ] {
        assert!(
            !pending_on_queue(&mut priya).contains(&settled.phrase()),
            "WHAT: {} was offered again after she had settled it.\n\
             WHY: a key she published, retracted or declined is never \
             re-offered (ADR-015 D4).\n\
             HOW: keep reconcile's existing states.",
            settled.phrase()
        );
    }
    assert!(
        summary.contains("1 withdrawn"),
        "WHAT: the scan summary did not say how many suggestions it withdrew.\n\
         WHY: ADR-015 D4 says the summary shows how many were withdrawn.\n\
         HOW: count the withdrawals into the scan's summary.\nQueue:\n{summary}"
    );
    assert!(
        pending_on_queue(&mut dmitri).contains(&dmitri::FERRITE_DEPENDENCY_PINNING.phrase()),
        "WHAT: Priya's scan withdrew Dmitri's suggestion.\n\
         WHY: a withdrawal is scoped to one owner and one repo (ADR-015, \
         reuse table: `openlore-review-app/src/scan.rs`).\n\
         HOW: scope the withdrawal by owner and repo."
    );
}

/// ```gherkin
/// Scenario: A cut-short file list withdraws nothing
///   Given Priya has tidepool's dependency-pinning waiting
///   When the lockfile is deleted, GitHub lists only part of the files, and
///     she scans again
///   Then her suggestion is still waiting, and nothing was withdrawn
/// ```
///
/// ADR-015 D3/D4: `Partial` stands for every coverage except `Complete`; a
/// file GitHub did not list may still be there.
#[test]
fn a_rescan_over_a_cut_short_file_list_withdraws_nothing() {
    let world = ReviewWorld::new();
    given_the_repos_as_they_were(&world);
    let mut priya = given_pending_suggestions(&world, Persona::Priya);
    let waiting = priya::TIDEPOOL_DEPENDENCY_PINNING.phrase();
    assert!(
        pending_on_queue(&mut priya).contains(&waiting),
        "the scenario needs her suggestion waiting"
    );

    world.github.put_repo(
        "priyaraman",
        GithubRepo::owned("tidepool")
            .language("Rust")
            .stars(120)
            .language_bytes(&[("Rust", 60_000), ("C", 40_000)])
            .topics(&["test-driven"])
            .files_cut_short(&["src/main.rs"]),
    );
    let status = when_scan_finishes(&mut priya);

    assert_eq!(status, "completed", "{}", priya.page.text());
    assert!(
        pending_on_queue(&mut priya).contains(&waiting),
        "WHAT: a cut-short file list withdrew a suggestion.\n\
         WHY: GitHub listed only part of the repo, so a missing file proves \
         nothing (ADR-015 D3/D4).\n\
         HOW: withdraw only after a COMPLETE scan.\nQueue:\n{}",
        priya.page.text()
    );
    assert!(
        !priya.page.text().contains("withdrawn"),
        "WHAT: the summary counted a withdrawal that did not happen.\n\
         WHY: any coverage but Complete withdraws nothing (ADR-015 D4).\n\
         HOW: count nothing for a partial scan.\nQueue:\n{}",
        priya.page.text()
    );
}

/// ```gherkin
/// Scenario: A rescan before GitHub has counted the languages withdraws nothing
///   Given Priya has pending suggestions that rest on tidepool's languages
///   And GitHub lists every file but gives no languages
///   When she scans again
///   Then those suggestions are still waiting and nothing was withdrawn
/// ```
#[test]
fn a_rescan_before_github_counted_the_languages_withdraws_nothing() {
    let world = ReviewWorld::new();
    given_the_repos_as_they_were(&world);
    let mut priya = given_pending_suggestions(&world, Persona::Priya);
    let before = pending_on_queue(&mut priya);
    assert!(
        before.contains(&priya::TIDEPOOL_MEMORY_SAFETY.phrase()),
        "the scenario needs a language suggestion waiting"
    );

    world.github.put_repo(
        "priyaraman",
        tidepool_with_a_root_lockfile().language_bytes(&[]),
    );
    assert_eq!(when_scan_finishes(&mut priya), "completed");

    let summary = priya.page.text();
    assert_eq!(
        pending_on_queue(&mut priya),
        before,
        "WHAT: a scan that read no languages withdrew a suggestion.\n\
         WHY: no languages can mean GitHub has not counted them yet (ADR-015 D3/D4).\n\
         HOW: withdraw only on complete coverage."
    );
    assert!(!summary.contains("withdrawn"), "{summary}");
}

/// ```gherkin
/// Scenario: A rescan of a repo GitHub lists no files for withdraws nothing
///   Given Priya has a pending suggestion for a repo whose lockfile is gone
///   And GitHub serves no file list for it
///   When she scans again
///   Then the suggestion is still waiting and nothing was withdrawn
/// ```
///
/// ADR-015 D4: only a COMPLETE scan withdraws. `FileListUnavailable` is every
/// bit as partial as a cut-short list — the root probes may simply not reach
/// the evidence a rule needs.
#[test]
fn a_rescan_over_a_repo_with_no_file_list_withdraws_nothing() {
    let world = ReviewWorld::new();
    world
        .github
        .put_repo("priyaraman", tidepool_with_a_root_lockfile());
    let mut priya = given_github_verified(&world, Persona::Priya);
    assert_eq!(when_scan_finishes(&mut priya), "completed");

    // The lockfile is gone, and GitHub lists no files for the repo at all.
    world.github.put_repo(
        "priyaraman",
        GithubRepo::owned("tidepool")
            .language("Rust")
            .stars(120)
            .language_bytes(&[("Rust", 60_000), ("C", 40_000)])
            .topics(&["test-driven"]),
    );

    assert_eq!(when_scan_finishes(&mut priya), "completed");

    assert!(
        pending_on_queue(&mut priya)
            .iter()
            .any(|phrase| phrase == &priya::TIDEPOOL_DEPENDENCY_PINNING.phrase()),
        "WHAT: a scan GitHub listed no files for withdrew a suggestion.\n\
         WHY: only a complete scan withdraws; every other coverage withdraws \
         nothing (ADR-015 D4).\n\
         HOW: withdraw only on complete coverage.\n{}",
        priya.page.text()
    );
    assert!(
        !priya.page.text().contains("withdrawn"),
        "WHAT: the summary counted a withdrawal.\n\
         WHY: nothing was withdrawn (ADR-015 D4).\n\
         HOW: count withdrawals only when there are some.\n{}",
        priya.page.text()
    );
}

/// ```gherkin
/// Scenario: A rescan whose file contents could not be read withdraws nothing
///   Given Priya has tidepool's dependency-pinning waiting
///   When the lockfile is deleted, GitHub cannot serve the file contents, and
///     she scans again
///   Then her suggestion is still waiting, and nothing was withdrawn
/// ```
///
/// evidence-based-philosophy-inference, slice I2. ADR-015 D3/D4:
/// `ContentsNotRead` is the model's `Partial` like every coverage but
/// `Complete`, so a scan that could not read the contents withdraws nothing —
/// even the suggestions that rest on paths it DID read.
#[test]
fn a_rescan_that_could_not_read_the_contents_withdraws_nothing() {
    let world = ReviewWorld::new();
    given_the_repos_as_they_were(&world);
    let mut priya = given_pending_suggestions(&world, Persona::Priya);
    let waiting = priya::TIDEPOOL_DEPENDENCY_PINNING.phrase();
    assert!(
        pending_on_queue(&mut priya).contains(&waiting),
        "the scenario needs her suggestion waiting"
    );

    // The README is a file the scan wants to read (ADR-015 D3): without one,
    // no contents are asked for and nothing can fail to be read.
    world.github.put_repo(
        "priyaraman",
        tidepool_without_a_lockfile().files(&["README.md", "src/main.rs"]),
    );
    world
        .github
        .set_graphql_trouble(Some(GraphqlTrouble::Unavailable));
    let reads_before = world.github.graphql_queries().len();
    let status = when_scan_finishes(&mut priya);
    assert!(
        world.github.graphql_queries().len() > reads_before,
        "the scenario needs a contents read that fails"
    );

    assert_eq!(status, "completed", "{}", priya.page.text());
    assert!(
        pending_on_queue(&mut priya).contains(&waiting),
        "WHAT: a scan that could not read the file contents withdrew a \
         suggestion.\n\
         WHY: ContentsNotRead is Partial like every coverage but Complete, and \
         a partial scan withdraws nothing (ADR-015 D3/D4).\n\
         HOW: withdraw only after a COMPLETE scan.\nQueue:\n{}",
        priya.page.text()
    );
    assert!(
        !priya.page.text().contains("withdrawn"),
        "WHAT: the summary counted a withdrawal that did not happen.\n\
         WHY: any coverage but Complete withdraws nothing (ADR-015 D4).\n\
         HOW: count nothing for a partial scan.\nQueue:\n{}",
        priya.page.text()
    );
}

/// ```gherkin
/// Scenario: A cut-short file list AND unread contents withdraw nothing
///   Given Priya has tidepool's dependency-pinning waiting
///   When the lockfile is deleted, GitHub lists only part of the files AND
///     cannot serve their contents, and she scans again
///   Then her suggestion is still waiting, and nothing was withdrawn
/// ```
///
/// evidence-based-philosophy-inference, slice I2. ADR-015 D3/D4: two partial
/// coverages at once are still partial. Which NOTICE the page shows when both
/// apply is pinned by `review_app_contents_prove_claims.rs`; here the law is
/// that neither coverage, nor the two together, takes anything out of a queue.
#[test]
fn a_rescan_that_is_partial_twice_over_withdraws_nothing() {
    let world = ReviewWorld::new();
    given_the_repos_as_they_were(&world);
    let mut priya = given_pending_suggestions(&world, Persona::Priya);
    let waiting = priya::TIDEPOOL_DEPENDENCY_PINNING.phrase();
    assert!(
        pending_on_queue(&mut priya).contains(&waiting),
        "the scenario needs her suggestion waiting"
    );

    world.github.put_repo(
        "priyaraman",
        GithubRepo::owned("tidepool")
            .language("Rust")
            .stars(120)
            .language_bytes(&[("Rust", 60_000), ("C", 40_000)])
            .topics(&["test-driven"])
            .files_cut_short(&["README.md", "src/main.rs"]),
    );
    world
        .github
        .set_graphql_trouble(Some(GraphqlTrouble::PartialErrors));
    let status = when_scan_finishes(&mut priya);

    assert_eq!(status, "completed", "{}", priya.page.text());
    assert!(
        pending_on_queue(&mut priya).contains(&waiting),
        "WHAT: a scan that was partial twice over withdrew a suggestion.\n\
         WHY: a cut-short list and unread contents are each Partial, and \
         nothing about holding both makes a scan complete (ADR-015 D3/D4).\n\
         HOW: withdraw only after a COMPLETE scan.\nQueue:\n{}",
        priya.page.text()
    );
    assert!(
        !priya.page.text().contains("withdrawn"),
        "WHAT: the summary counted a withdrawal that did not happen.\n\
         WHY: any coverage but Complete withdraws nothing (ADR-015 D4).\n\
         HOW: count nothing for a partial scan.\nQueue:\n{}",
        priya.page.text()
    );
}

/// ```gherkin
/// Scenario: A rescan whose workflow grew too large to read withdraws nothing
///   Given Priya has tidepool's dependency-pinning waiting
///   When the lockfile is deleted, its workflow grows past the size a contents
///     read takes, and she scans again
///   Then her suggestion is still waiting, and nothing was withdrawn
/// ```
///
/// evidence-based-philosophy-inference, slice I2. ADR-015 D3/D4:
/// `ContentsCutShort` withdraws nothing, "the evidence may be in the part that
/// was not read". Evidence that was not read must never delete a suggestion —
/// a file the scan could not open is not a file that says no.
#[test]
fn a_rescan_whose_files_were_too_large_to_read_withdraws_nothing() {
    let world = ReviewWorld::new();
    given_the_repos_as_they_were(&world);
    let mut priya = given_pending_suggestions(&world, Persona::Priya);
    let waiting = priya::TIDEPOOL_DEPENDENCY_PINNING.phrase();
    assert!(
        pending_on_queue(&mut priya).contains(&waiting),
        "the scenario needs her suggestion waiting"
    );

    let mut workflow = "name: ci\non:\n  push:\njobs:\n  verify:\n    \
                        runs-on: ubuntu-latest\n    steps:\n      \
                        - run: cargo test --locked\n"
        .to_string();
    while workflow.len() < 501_000 {
        workflow.push_str("# padding that pushes this workflow past the limit\n");
    }
    world.github.put_repo(
        "priyaraman",
        tidepool_without_a_lockfile().file(".github/workflows/ci.yml", &workflow),
    );
    let status = when_scan_finishes(&mut priya);

    assert_eq!(status, "completed", "{}", priya.page.text());
    assert!(
        pending_on_queue(&mut priya).contains(&waiting),
        "WHAT: a scan that could not read a file because it was too large \
         withdrew a suggestion.\n\
         WHY: ContentsCutShort withdraws nothing — the evidence may be in the \
         part that was not read, and a file the scan could not open never says \
         no (ADR-015 D3/D4).\n\
         HOW: withdraw only after a COMPLETE scan.\nQueue:\n{}",
        priya.page.text()
    );
    assert!(
        !priya.page.text().contains("withdrawn"),
        "WHAT: the summary counted a withdrawal that did not happen.\n\
         WHY: any coverage but Complete withdraws nothing (ADR-015 D4).\n\
         HOW: count nothing for a partial scan.\nQueue:\n{}",
        priya.page.text()
    );
}

/// ```gherkin
/// Scenario: A commit between the two reads withdraws nothing
///   Given Priya has beacon's continuous-integration waiting, from a workflow
///     that runs tests
///   When a commit deletes that workflow the instant GitHub has listed the
///     files, and she scans again
///   Then the suggestion is still waiting, and nothing was withdrawn
/// ```
///
/// evidence-based-philosophy-inference, slice I2. ADR-015 D3: "Contents are
/// read from the exact version that the tree answer names (its `sha`), so a
/// commit between the two reads cannot make a file look deleted." Read at
/// `HEAD` instead, this scan would find the workflow gone and take a true
/// suggestion out of her queue.
#[test]
fn a_commit_between_the_two_reads_withdraws_nothing() {
    let world = ReviewWorld::new();
    let with_a_workflow = || {
        GithubRepo::owned("beacon")
            .stars(20)
            .files(&["src/main.rs"])
            .file(
                ".github/workflows/ci.yml",
                "name: ci\non:\n  push:\njobs:\n  verify:\n    runs-on: ubuntu-latest\n    \
                 steps:\n      - run: cargo test --locked\n",
            )
    };
    world.github.put_repo("priyaraman", with_a_workflow());
    let mut priya = given_github_verified(&world, Persona::Priya);
    assert_eq!(when_scan_finishes(&mut priya), "completed");
    let waiting: Vec<String> = pending_on_queue(&mut priya);
    assert!(
        waiting.iter().any(|p| p.contains("continuous-integration")),
        "WHAT: a repo whose workflow runs tests on every push left no \
         continuous-integration suggestion in her queue.\n\
         WHY: that is the I2 rule this scenario rests on (ADR-015 D2).\n\
         HOW: fire continuous-integration for a workflow that runs tests.\n\
         Queue:\n{waiting:?}"
    );

    // The workflow is deleted the instant GitHub has listed the files.
    world.github.commit_after_tree_read(
        "priyaraman",
        GithubRepo::owned("beacon")
            .stars(20)
            .files(&["src/main.rs"]),
    );
    let status = when_scan_finishes(&mut priya);

    assert_eq!(status, "completed", "{}", priya.page.text());
    assert!(
        pending_on_queue(&mut priya)
            .iter()
            .any(|p| p.contains("continuous-integration")),
        "WHAT: a commit that landed between the file list and the contents \
         read withdrew a true suggestion.\n\
         WHY: the contents are read from the exact version the file list named, \
         so a later commit cannot make a file look deleted (ADR-015 D3/D4).\n\
         HOW: read the contents at the tree's sha.\nQueue:\n{}",
        priya.page.text()
    );
    assert!(
        !priya.page.text().contains("withdrawn"),
        "WHAT: the summary counted a withdrawal that did not happen.\n\
         WHY: the evidence is still there, in the version that was read \
         (ADR-015 D3/D4).\n\
         HOW: count nothing when nothing was withdrawn.\nQueue:\n{}",
        priya.page.text()
    );
}

/// A workflow that runs the tests, which is what `continuous-integration`
/// rests on (ADR-015 D3).
const WORKFLOW_THAT_RUNS_THE_TESTS: &str = "name: ci\non:\n  push:\njobs:\n  \
    verify:\n    runs-on: ubuntu-latest\n    steps:\n      - run: cargo test \
    --locked\n";

/// A workflow that IS read and spends the set's allowance: one long value, and
/// the same value again by alias, so the text the reader holds is many times
/// the bytes GitHub served (ADR-015 D3, I2c). Each file stays under what ONE
/// document may hold, so none of them is refused.
fn a_workflow_that_repeats_a_long_value(copies: usize) -> String {
    let long = "y".repeat(60_000);
    let mut yaml = format!("name: lint\non:\n  push:\nenv:\n  LONG: &long \"{long}\"\n");
    for copy in 1..=copies {
        yaml.push_str(&format!("  COPY_{copy}: *long\n"));
    }
    yaml.push_str(
        "jobs:\n  lint:\n    runs-on: ubuntu-latest\n    steps:\n      \
         - run: echo lint\n",
    );
    yaml
}

/// A workflow no reader will take at all: each level repeats the level below
/// it ten times, so its replayed text runs away and the document is refused.
fn a_workflow_that_grows_by_aliases(levels: usize) -> String {
    let mut yaml = String::from("name: lint\non:\n  push:\nx-0: &a0 \"step\"\n");
    for level in 1..=levels {
        let below = level - 1;
        yaml.push_str(&format!("x-{level}: &a{level}\n"));
        for _ in 0..10 {
            yaml.push_str(&format!("  - *a{below}\n"));
        }
    }
    yaml.push_str(
        "jobs:\n  lint:\n    runs-on: ubuntu-latest\n    steps:\n      \
         - run: echo lint\n",
    );
    yaml
}

/// Tidepool with one workflow, the last in path order, that runs the tests.
fn tidepool_whose_last_workflow_runs_the_tests() -> GithubRepo {
    tidepool_with_a_root_lockfile()
        .file(".github/workflows/99-ci.yml", WORKFLOW_THAT_RUNS_THE_TESTS)
}

/// ```gherkin
/// Scenario Outline: A rescan whose allowance ran out before the last workflow
///   withdraws nothing
///   Given Priya's first scan read tidepool's only workflow, which runs the
///     tests, and continuous-integration is waiting on her queue
///   When four earlier workflows are added, <shape>, and she scans again
///   Then the repo's page says some files are too large to read
///   And, where the allowance was spent, continuous-integration is still
///     waiting and nothing was withdrawn
///
///   Examples:
///     | shape                                                           |
///     | each read in full and together past the set's text allowance     |
///     | each growing by aliases until the reader refuses it              |
/// ```
///
/// evidence-based-philosophy-inference, slice I2c. ADR-015 D3/D4: a file the
/// scan could not read is not evidence of absence. The allowance is spent in
/// PATH order, so a repository can push the file that carries the evidence out
/// of reach with earlier ones; the coverage is then `ContentsCutShort`, which
/// withdraws nothing and says so on the page.
///
/// The first row is the one that can catch a wrong withdrawal: each early file
/// holds one 60,000-byte value and eight aliases of it, which is under what ONE
/// document may hold (`MAX_DOCUMENT_TEXT_BYTES`), so every one of them is read
/// and spends about 540,000 bytes of `WORKFLOW_SET_TEXT_BYTES`; four of them
/// pass 2,000,000 and leave nothing for `99-ci.yml`. The second row is refused
/// outright, spends nothing, and therefore checks the notice alone.
#[test]
fn a_rescan_whose_allowance_ran_out_before_the_last_workflow_withdraws_nothing() {
    /// The shape, the text of one early workflow, and whether it is read and
    /// so spends the allowance.
    type Row = (&'static str, fn() -> String, bool);
    let rows: [Row; 2] = [
        (
            "each read in full and together past the set's text allowance",
            || a_workflow_that_repeats_a_long_value(8),
            true,
        ),
        (
            "each growing by aliases until the reader refuses it",
            || a_workflow_that_grows_by_aliases(9),
            false,
        ),
    ];
    let waiting = "continuous-integration";
    let mut failures: Vec<String> = Vec::new();

    for (shape, early, spends_the_allowance) in rows {
        let world = ReviewWorld::new();
        given_the_repos_as_they_were(&world);
        world
            .github
            .put_repo("priyaraman", tidepool_whose_last_workflow_runs_the_tests());
        let mut priya = given_pending_suggestions(&world, Persona::Priya);
        let found = pending_on_queue(&mut priya);
        assert!(
            found
                .iter()
                .any(|card| card.contains(waiting) && card.contains("tidepool")),
            "the scenario needs her continuous-integration waiting, from the \
             workflow that runs the tests ({shape}).\nQueue: {found:?}"
        );

        let mut greedy = tidepool_whose_last_workflow_runs_the_tests();
        for n in 0..4 {
            greedy = greedy.file(&format!(".github/workflows/{n:02}-lint.yml"), &early());
        }
        world.github.put_repo("priyaraman", greedy);
        let status = when_scan_finishes(&mut priya);
        assert_eq!(status, "completed", "{shape}: {}", priya.page.text());

        let page = when_opens(&world, "/repo/priyaraman/tidepool");
        if !page.shows(CONTENTS_CUT_SHORT) {
            failures.push(format!(
                "WHAT: the page did not say that some files are too large to \
                 read ({shape}).\n\
                 WHY: a wanted file was left unread, so the page is partial and \
                 the reader must be told (ADR-015 D3, ContentsCutShort).\n\
                 HOW: show that notice whenever a wanted file was left \
                 unread.\n{}",
                page.text()
            ));
        }
        if !spends_the_allowance {
            continue;
        }

        let after = pending_on_queue(&mut priya);
        if !after
            .iter()
            .any(|card| card.contains(waiting) && card.contains("tidepool"))
        {
            failures.push(format!(
                "WHAT: a scan whose allowance ran out before the workflow that \
                 runs the tests withdrew that suggestion ({shape}).\n\
                 WHY: the evidence is in the file the scan never read; a file \
                 it could not open never says no (ADR-015 D3/D4, \
                 ContentsCutShort).\n\
                 HOW: withdraw only after a COMPLETE scan.\nQueue: {after:?}"
            ));
        }
        if priya.page.text().contains("withdrawn") {
            failures.push(format!(
                "WHAT: the summary counted a withdrawal that did not happen \
                 ({shape}).\n\
                 WHY: any coverage but Complete withdraws nothing (ADR-015 \
                 D4).\n\
                 HOW: count nothing for a partial scan.\nQueue:\n{}",
                priya.page.text()
            ));
        }
    }

    assert!(
        failures.is_empty(),
        "{} of the rescan's observations failed:\n\n{}",
        failures.len(),
        failures.join("\n\n")
    );
}
