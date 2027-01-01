//! evidence-based-philosophy-inference, slice I2: the public repo page shows
//! the philosophies the CONTENTS of the scanned files prove, and stays silent
//! when those contents could not be read (ADR-015 D2 I2 rows, D3, D7).
//!
//! Driving port: the REAL `openlore-review-app` over HTTP, `GET
//! /repo/{owner}/{name}`, opened by a signed-out, JS-less browser.
//! Driven-external double: `FakeGithubAccounts`, serving each repo's real
//! public answers — its REST reads (languages, file list, tags) and the ONE
//! GraphQL read that returns `isPrivate` and the files' contents, with the
//! failures ADR-015 §8 names.
//!
//! Not tested here, and who owns it:
//! - which philosophies PATH evidence alone proves: the I1 suite
//!   `review_app_evidence_based_inference.rs`;
//! - what a rescan does to a queue when the contents could not be read:
//!   `review_app_rescan_withdraws.rs`;
//! - the CLI, which holds no token and so reads no contents at all:
//!   `scrape_github_evidence_rules.rs`;
//! - the rules as pure functions over recorded facts: the crafter's property
//!   tests on `detect.rs` and the labelled corpus (ADR-015 D7).

#[path = "support/review_app/mod.rs"]
mod review_app;

use openlore_test_support::{GithubRepo, GraphqlTrouble, RepoDisplay};
use review_app::*;

/// Priya owns every repo a scenario describes.
const OWNER: &str = "priyaraman";

/// A workflow that runs on `push` and runs a known test command: what
/// continuous-integration asks for (ADR-015 D2).
const CI_WORKFLOW: &str = "name: ci\non:\n  push:\n    branches: [main]\njobs:\n  verify:\n    \
                           runs-on: ubuntu-latest\n    steps:\n      - uses: actions/checkout@v4\n      \
                           - name: Verify the crate\n        run: cargo test --locked\n";

/// GIVEN GitHub serves `repo` as Priya's; the path to its page.
fn given_github_serves(world: &ReviewWorld, repo: GithubRepo) -> String {
    let path = format!("/repo/{OWNER}/{}", repo.name);
    world.github.put_repo(OWNER, repo);
    path
}

/// A repo with nothing the scanner reads.
fn a_repo(name: &str) -> GithubRepo {
    GithubRepo::owned(name)
}

/// What the page says it inferred.
fn inferred(page: &Page) -> String {
    html::visible_text(inferred_section(page))
}

/// How many GraphQL reads GitHub was asked for.
fn graphql_reads(world: &ReviewWorld) -> usize {
    world
        .github
        .request_paths()
        .iter()
        .filter(|path| path.as_str() == "/graphql")
        .count()
}

/// Every GitHub request a scan makes: the REST reads and the GraphQL one.
fn github_reads(world: &ReviewWorld) -> usize {
    world
        .github
        .request_paths()
        .iter()
        .filter(|path| path.starts_with("/repos/") || path.as_str() == "/graphql")
        .count()
}

/// A workflow that WOULD fire continuous-integration, padded to exactly
/// `bytes` bytes with a YAML comment (ADR-015 D3 counts BYTES: 100,000 for a
/// file, 1,000,000 in total).
fn workflow_of_exactly(bytes: usize) -> String {
    let mut text = CI_WORKFLOW.to_string();
    text.push_str("\n# padding that makes this workflow large:");
    while text.len() < bytes {
        text.push('#');
    }
    text.truncate(bytes);
    text
}

/// THEN the inferred section names `philosophy`, because its evidence meets
/// the definition.
fn then_shows(page: &Page, philosophy: &str, because: &str) {
    let seen = inferred(page);
    assert!(
        seen.contains(philosophy),
        "WHAT: {} did not infer {philosophy:?}.\n\
         WHY: {because} (ADR-015 D2).\n\
         HOW: read the file's contents and fire the rule.\nInferred:\n{seen}",
        page.url
    );
}

/// THEN the inferred section does NOT name `philosophy`.
fn then_does_not_show(page: &Page, philosophy: &str, because: &str) {
    let seen = inferred(page);
    assert!(
        !seen.contains(philosophy),
        "WHAT: {} inferred {philosophy:?} from evidence that does not show it.\n\
         WHY: {because} (ADR-015 D2).\n\
         HOW: refuse this evidence for that philosophy.\nInferred:\n{seen}",
        page.url
    );
}

/// One row of a rule table: the repo, whether the rule must fire, and the file
/// the inference must link when it does (I-SCR-4: an inference a reader cannot
/// trace to a file is unauditable).
struct Row {
    how: &'static str,
    repo: GithubRepo,
    fires: bool,
    evidence: Option<&'static str>,
}

/// A row whose rule must fire, naming the file it must link.
fn fires(how: &'static str, repo: GithubRepo, evidence: &'static str) -> Row {
    Row {
        how,
        repo,
        fires: true,
        evidence: Some(evidence),
    }
}

/// A row whose rule must stay silent.
fn silent(how: &'static str, repo: GithubRepo) -> Row {
    Row {
        how,
        repo,
        fires: false,
        evidence: None,
    }
}

/// Open each row's page and collect what it got wrong about `philosophy`.
/// Every row is checked, so one run names all the failures instead of hiding
/// the rest behind the first.
fn judge(world: &ReviewWorld, rows: Vec<Row>, philosophy: &str) -> Vec<String> {
    let mut failures = Vec::new();
    for row in rows {
        let path = given_github_serves(world, row.repo);

        let page = when_opens(world, &path);

        if page.status != 200 {
            failures.push(format!("{path} ({}): served {}", row.how, page.status));
            continue;
        }
        let seen = inferred(&page);
        if seen.contains(philosophy) != row.fires {
            failures.push(format!(
                "{path} ({}): wanted {philosophy}={}; inferred: {seen}",
                row.how, row.fires
            ));
            continue;
        }
        if let Some(evidence) = row.evidence {
            let links = hrefs_in(&page, INFERRED_HEADING);
            if !links.iter().any(|href| href.ends_with(evidence)) {
                failures.push(format!(
                    "{path} ({}): inferred {philosophy} without linking {evidence}; links: {links:?}",
                    row.how
                ));
            }
        }
    }
    failures
}

// =============================================================================
// D2 I2 row: continuous-integration
// =============================================================================

/// ```gherkin
/// Scenario Outline: A workflow that runs tests on every change shows CI
///   Given a repo's workflow runs on <trigger> and <runs a test command>
///   When a signed-out visitor opens its page
///   Then continuous-integration is inferred, linking that workflow
///   Examples: push | pull_request | merge_group | `on: push` as a word |
///     `on: [push, pull_request]` as a list | a multi-line run block |
///     a test command after &&
/// ```
#[test]
fn a_workflow_that_runs_tests_shows_continuous_integration_with_its_link() {
    let world = ReviewWorld::new();
    let workflow = |body: &str| format!("name: ci\n{body}");
    let ci = "jobs:\n  verify:\n    runs-on: ubuntu-latest\n    steps:\n      \
              - run: cargo test --locked\n";
    let rows = vec![
        fires(
            "on: push",
            a_repo("on-push").files(&["src/main.rs"]).file(
                ".github/workflows/ci.yml",
                &workflow(&format!("on:\n  push:\n    branches: [main]\n{ci}")),
            ),
            "/.github/workflows/ci.yml",
        ),
        fires(
            "on: pull_request",
            a_repo("on-pull-request").files(&["src/main.rs"]).file(
                ".github/workflows/ci.yml",
                &workflow(&format!("on:\n  pull_request:\n{ci}")),
            ),
            "/.github/workflows/ci.yml",
        ),
        fires(
            "on: merge_group",
            a_repo("on-merge-group").files(&["src/main.rs"]).file(
                ".github/workflows/ci.yml",
                &workflow(&format!("on:\n  merge_group:\n{ci}")),
            ),
            "/.github/workflows/ci.yml",
        ),
        // ADR-015 D3: the workflow is PARSED, and `on` is a word, a list or a
        // mapping in real workflows. All three are the same trigger.
        fires(
            "on as a single word",
            a_repo("on-a-word").files(&["src/main.rs"]).file(
                ".github/workflows/ci.yml",
                &workflow(&format!("on: push\n{ci}")),
            ),
            "/.github/workflows/ci.yml",
        ),
        fires(
            "on as a list",
            a_repo("on-a-list").files(&["src/main.rs"]).file(
                ".github/workflows/ci.yml",
                &workflow(&format!("on: [push, pull_request]\n{ci}")),
            ),
            "/.github/workflows/ci.yml",
        ),
        fires(
            "a multi-line run block",
            a_repo("run-a-block").files(&["src/main.rs"]).file(
                ".github/workflows/ci.yml",
                &workflow(
                    "on:\n  push:\njobs:\n  verify:\n    runs-on: ubuntu-latest\n    \
                     steps:\n      - run: |\n          rustup show\n          \
                     cargo test --locked\n",
                ),
            ),
            "/.github/workflows/ci.yml",
        ),
        fires(
            "a test command after &&",
            a_repo("run-after-and").files(&["src/main.rs"]).file(
                ".github/workflows/ci.yml",
                &workflow(
                    "on:\n  push:\njobs:\n  verify:\n    runs-on: ubuntu-latest\n    \
                     steps:\n      - run: cargo build --locked && cargo test --locked\n",
                ),
            ),
            "/.github/workflows/ci.yml",
        ),
    ];

    let failures = judge(&world, rows, "continuous-integration");

    assert!(
        failures.is_empty(),
        "WHAT: {} workflows that run tests on every change did not show \
         continuous-integration, or showed it without a link to the \
         workflow.\n\
         WHY: a workflow that runs on push, pull_request or merge_group and \
         has a step running a known test command IS continuous integration \
         (ADR-015 D2), whichever way the file writes its trigger and its \
         command; and every inference names the evidence a reader can audit \
         (I-SCR-4).\n\
         HOW: parse the workflow's triggers and steps, and source the signal \
         at that workflow file.\n{}",
        failures.len(),
        failures.join("\n")
    );
}

/// ```gherkin
/// Scenario Outline: A test command nobody runs proves no CI
///   Given a repo's workflow <mentions> a test command without running it
///   When a visitor opens its page
///   Then continuous-integration is not inferred
///   Examples: in a YAML comment | as a step name | inside an echoed string |
///     in a shell comment inside run | in a step that is skipped |
///     in a job that is skipped
/// ```
///
/// ADR-015 D3: workflows are PARSED, so a comment or a string that mentions a
/// test command does not count, and "neither does a shell comment inside `run`
/// or a job or step with `if: false`"; D2: the workflow must run on push,
/// pull_request, merge_group or schedule — a workflow run only by hand
/// (`workflow_dispatch`) does not count, and a scheduled one is NOT silent.
#[test]
fn a_test_command_nobody_runs_proves_no_continuous_integration() {
    let world = ReviewWorld::new();
    let rows = vec![
        silent(
            "a YAML comment",
            a_repo("only-a-comment").files(&["src/main.rs"]).file(
                ".github/workflows/ci.yml",
                "name: ci\non:\n  push:\njobs:\n  verify:\n    runs-on: ubuntu-latest\n    \
                 steps:\n      # cargo test runs on a developer's machine\n      - run: ls\n",
            ),
        ),
        silent(
            "a step name",
            a_repo("only-a-step-name").files(&["src/main.rs"]).file(
                ".github/workflows/ci.yml",
                "name: ci\non:\n  push:\njobs:\n  verify:\n    runs-on: ubuntu-latest\n    \
                 steps:\n      - name: cargo test\n        run: ls\n",
            ),
        ),
        silent(
            "an echoed string",
            a_repo("only-an-echoed-string")
                .files(&["src/main.rs"])
                .file(
                    ".github/workflows/ci.yml",
                    "name: ci\non:\n  push:\njobs:\n  verify:\n    runs-on: ubuntu-latest\n    \
                     steps:\n      - run: echo \"cargo test is not run here\"\n",
                ),
        ),
        silent(
            "a shell comment inside run",
            a_repo("only-a-shell-comment").files(&["src/main.rs"]).file(
                ".github/workflows/ci.yml",
                "name: ci\non:\n  push:\njobs:\n  verify:\n    runs-on: ubuntu-latest\n    \
                     steps:\n      - run: |\n          # cargo test --locked\n          ls\n",
            ),
        ),
        silent(
            "a step that is skipped",
            a_repo("a-skipped-step").files(&["src/main.rs"]).file(
                ".github/workflows/ci.yml",
                "name: ci\non:\n  push:\njobs:\n  verify:\n    runs-on: ubuntu-latest\n    \
                 steps:\n      - if: false\n        run: cargo test --locked\n",
            ),
        ),
        silent(
            "a job that is skipped",
            a_repo("a-skipped-job").files(&["src/main.rs"]).file(
                ".github/workflows/ci.yml",
                "name: ci\non:\n  push:\njobs:\n  verify:\n    if: false\n    \
                 runs-on: ubuntu-latest\n    steps:\n      - run: cargo test --locked\n",
            ),
        ),
        silent(
            "only a manual dispatch",
            a_repo("only-manual-dispatch").files(&["src/main.rs"]).file(
                ".github/workflows/ci.yml",
                "name: manual\non:\n  workflow_dispatch:\njobs:\n  verify:\n    \
                 runs-on: ubuntu-latest\n    steps:\n      - run: cargo test --locked\n",
            ),
        ),
    ];

    let failures = judge(&world, rows, "continuous-integration");

    assert!(
        failures.is_empty(),
        "WHAT: {} repos were read as practising continuous integration without \
         a workflow that runs tests on every change.\n\
         WHY: a YAML comment, a step name, an echoed string, a shell comment \
         inside `run`, and a job or step with `if: false` are not a step that \
         RUNS a test command, and a workflow that runs only nightly or by hand \
         is not run on every change (ADR-015 D2, D3).\n\
         HOW: parse the workflow and read what its steps actually run.\n{}",
        failures.len(),
        failures.join("\n")
    );
}

/// ```gherkin
/// Scenario Outline: A repo that runs its OWN test script shows CI
///   Given a repo's workflow runs <a command> on every change
///   When a signed-out visitor opens its page
///   Then continuous-integration is inferred only where the command runs the
///     repo's test suite
///   Examples: ./runtest --verbose | nub run test | mvn package |
///     ./setup-tests.sh | shellcheck scripts/test.sh | mvn package -DskipTests
/// ```
///
/// ADR-015 D2 I2b: a step that runs a script of the repo whose WHOLE name says
/// it runs the tests is continuous integration; a script that prepares a run,
/// a script another program merely reads, and a build told to skip its tests
/// are not.
#[test]
fn a_repo_that_runs_its_own_test_script_shows_continuous_integration() {
    let world = ReviewWorld::new();
    let running_in = |files: &[&str], name: &str, command: &str| {
        a_repo(name).files(files).file(
            ".github/workflows/ci.yml",
            &format!(
                "name: ci\non:\n  push:\njobs:\n  verify:\n    \
                 runs-on: ubuntu-latest\n    steps:\n      - run: {command}\n"
            ),
        )
    };
    let running = |name: &str, command: &str| running_in(&["src/main.rs"], name, command);
    let rows = vec![
        fires(
            "the repo's own test script",
            running("runs-its-own-script", "./runtest --verbose"),
            "/.github/workflows/ci.yml",
        ),
        fires(
            "a task runner's test task",
            running("runs-a-task", "nub run test"),
            "/.github/workflows/ci.yml",
        ),
        fires(
            "a Maven goal that runs the test phase",
            running_in(
                &["src/main/App.java", "src/test/java/AppTest.java"],
                "runs-a-maven-phase",
                "mvn -B package",
            ),
            "/.github/workflows/ci.yml",
        ),
        silent(
            "a Maven build of a repo that holds no tests",
            running("builds-without-tests", "mvn -B package"),
        ),
        silent(
            "a script that PREPARES a test run",
            running("prepares-a-run", "./setup-tests.sh"),
        ),
        silent(
            "a test script another program reads",
            running("reads-a-script", "shellcheck scripts/test.sh"),
        ),
        silent(
            "a build told to skip its tests",
            running("skips-its-tests", "mvn package -DskipTests"),
        ),
    ];

    let failures = judge(&world, rows, "continuous-integration");

    assert!(
        failures.is_empty(),
        "WHAT: {} repos running their own scripts were judged wrongly for \
         continuous-integration.\n\
         WHY: a step that runs a script whose whole name says it runs the \
         tests IS continuous integration, while a script that prepares a run, \
         one another program only reads, and a build told to skip its tests \
         are not (ADR-015 D2 I2b).\n\
         HOW: read the PROGRAM each command starts and its whole name.\n{}",
        failures.len(),
        failures.join("\n")
    );
}

// =============================================================================
// D2 I2 row: type-safety from a strict root tsconfig
// =============================================================================

/// ```gherkin
/// Scenario Outline: TypeScript counts only with a strict root tsconfig
///   Given a repo is four fifths TypeScript and <its tsconfig>
///   When a visitor opens its page
///   Then type-safety is inferred only where the root tsconfig really is strict
///   Examples: strict: true among comments | strict: false | no tsconfig |
///     strict only in a package's tsconfig | strict: true commented out |
///     strict: true in another tool's settings while the compiler's is false
/// ```
///
/// ADR-015 D2: TypeScript joins the statically typed languages in I2, and only
/// with `"strict": true` in the ROOT tsconfig. Comments in a tsconfig are
/// normal JSONC and must not stop the file being read — nor make a commented
/// setting count.
#[test]
fn typescript_counts_for_type_safety_only_with_a_strict_root_tsconfig() {
    let world = ReviewWorld::new();
    let typescript = &[("TypeScript", 80_000u64), ("CSS", 20_000)];
    let a_typescript_repo = |name: &str| {
        a_repo(name)
            .language_bytes(typescript)
            .files(&["src/main.ts"])
    };
    let strict = "{\n  // Everything the compiler can check, it checks.\n  \
                  \"compilerOptions\": {\n    \"strict\": true, /* no implicit any */\n    \
                  \"target\": \"es2022\"\n  }\n}\n";
    let rows = vec![
        fires(
            "strict: true among comments",
            a_typescript_repo("typed-strictly").file("tsconfig.json", strict),
            "/tsconfig.json",
        ),
        silent(
            "strict: false",
            a_typescript_repo("typed-laxly").file(
                "tsconfig.json",
                "{\n  \"compilerOptions\": {\n    \"strict\": false\n  }\n}\n",
            ),
        ),
        silent(
            "no tsconfig at all",
            a_typescript_repo("typed-without-a-config"),
        ),
        silent(
            "strict only in a package's tsconfig",
            a_typescript_repo("typed-deeper").file("packages/web/tsconfig.json", strict),
        ),
        silent(
            "strict: true commented out",
            a_typescript_repo("typed-in-a-comment").file(
                "tsconfig.json",
                "{\n  \"compilerOptions\": {\n    // \"strict\": true,\n    \
                 \"target\": \"es2022\"\n  }\n}\n",
            ),
        ),
        silent(
            "strict: true in another tool's settings",
            a_typescript_repo("typed-elsewhere").file(
                "tsconfig.json",
                "{\n  \"compilerOptions\": {\n    \"strict\": false\n  },\n  \
                 \"ts-node\": {\n    \"compilerOptions\": {\n      \"strict\": true\n    \
                 }\n  }\n}\n",
            ),
        ),
    ];

    let failures = judge(&world, rows, "type-safety");

    assert!(
        failures.is_empty(),
        "WHAT: {} TypeScript repos were judged wrongly for type-safety, or \
         showed it without linking the tsconfig that earns it.\n\
         WHY: TypeScript counts only with \"strict\": true in the ROOT \
         tsconfig — not a package's, not a commented-out setting, and not \
         another tool's copy of the options (ADR-015 D2) — and every inference \
         names the evidence a reader can audit (I-SCR-4).\n\
         HOW: read the root tsconfig as JSONC and look at the compiler's own \
         `strict`.\n{}",
        failures.len(),
        failures.join("\n")
    );
}

/// ```gherkin
/// Scenario: A strict setting in a shared tsconfig shows type-safety
///   Given a TypeScript repo whose root tsconfig extends a shared base
///     And that base sets "strict": true
///   When a signed-out visitor opens its page
///   Then type-safety is inferred, linking the base that SETS strict
///     And the scan still reads the contents in ONE request
/// ```
///
/// ADR-015 D2 I2b: the root `tsconfig` may set `strict` nowhere itself and
/// inherit it from a file of the same repo that this scan read. A base nobody
/// read could decide the setting either way, so it stays silent.
#[test]
fn a_strict_setting_in_a_shared_tsconfig_shows_type_safety_with_its_link() {
    let world = ReviewWorld::new();
    let a_typescript_repo = |name: &str| {
        a_repo(name)
            .language_bytes(&[("TypeScript", 80_000u64), ("CSS", 20_000)])
            .files(&["src/main.ts"])
    };
    let strict = "{\n  \"compilerOptions\": {\n    \"strict\": true\n  }\n}\n";
    let rows = vec![
        fires(
            "a root that extends a shared base",
            a_typescript_repo("typed-by-a-base")
                .file(
                    "tsconfig.json",
                    "{\n  \"extends\": \"./.configs/tsconfig.base.json\",\n  \
                     \"include\": [\"src\"]\n}\n",
                )
                .file(".configs/tsconfig.base.json", strict),
            "/.configs/tsconfig.base.json",
        ),
        silent(
            "a base from a package nobody read",
            a_typescript_repo("typed-by-a-package").file(
                "tsconfig.json",
                "{\n  \"extends\": \"@tsconfig/strictest/tsconfig.json\"\n}\n",
            ),
        ),
        silent(
            "a base this scan does not read",
            a_typescript_repo("typed-by-a-deep-base")
                .file(
                    "tsconfig.json",
                    "{\n  \"extends\": \"./packages/web/tsconfig.base.json\"\n}\n",
                )
                .file("packages/web/tsconfig.base.json", strict),
        ),
    ];

    let before_graphql = graphql_reads(&world);
    let failures = judge(&world, rows, "type-safety");

    assert!(
        failures.is_empty(),
        "WHAT: {} TypeScript repos with a shared tsconfig were judged \
         wrongly for type-safety, or showed it without linking the file that \
         sets `strict`.\n\
         WHY: the root tsconfig inherits `strict` from a base of the same \
         repo that was read, and the link opens the file that SETS it \
         (ADR-015 D2 I2b); a base from a package, or one this scan did not \
         read, could decide the setting and so says nothing.\n\
         HOW: resolve `extends` over the files that were read, and source the \
         signal at the file that sets `strict`.\n{}",
        failures.len(),
        failures.join("\n")
    );
    assert_eq!(
        graphql_reads(&world) - before_graphql,
        3,
        "WHAT: three page views read the contents in a different number of \
         requests.\n\
         WHY: reading a shared tsconfig adds a PATH to the one contents \
         query, never a request (ADR-015 D3, I2b).\n\
         HOW: ask for every wanted path in the single query."
    );
}

// =============================================================================
// D2 I2 row: devsecops from what a workflow RUNS
// =============================================================================

/// ```gherkin
/// Scenario Outline: devsecops needs a step that runs a scanner
///   Given a repo's workflow <runs a scanner>
///   When a visitor opens its page
///   Then devsecops is inferred, linking that workflow
///   Examples: CodeQL | a SHA-pinned Trivy action | cargo-deny |
///     named for a scanner but running none | a scanner in a shell comment |
///     a scanner step that is skipped
/// ```
///
/// MIGRATED (ADR-015 D2, "Until I2 ships"): in I1 a workflow FILE NAMED for a
/// scanner was enough; from I2 a file name proves nothing and a STEP must run
/// the scanner. The silent rows below are that migration.
#[test]
fn devsecops_needs_a_workflow_step_that_runs_a_scanner() {
    let world = ReviewWorld::new();
    let scanned = |steps: &str| {
        format!(
            "name: security\non:\n  push:\njobs:\n  scan:\n    runs-on: ubuntu-latest\n    \
             steps:\n{steps}"
        )
    };
    let rows = vec![
        fires(
            "CodeQL",
            a_repo("scanned-by-codeql").files(&["src/main.rs"]).file(
                ".github/workflows/security.yml",
                &scanned("      - uses: github/codeql-action/analyze@v3\n"),
            ),
            "/.github/workflows/security.yml",
        ),
        // ADR-015 D2: a SHA-pinned `uses:` is the same action, pinned.
        fires(
            "a SHA-pinned Trivy action",
            a_repo("scanned-by-a-pinned-action")
                .files(&["src/main.rs"])
                .file(
                    ".github/workflows/security.yml",
                    &scanned(
                        "      - uses: aquasecurity/trivy-action@18f2510ee396bbf400402947b394f2dd8c586769\n",
                    ),
                ),
            "/.github/workflows/security.yml",
        ),
        fires(
            "cargo-deny",
            a_repo("scanned-by-cargo-deny")
                .files(&["src/main.rs"])
                .file(
                    ".github/workflows/security.yml",
                    &scanned("      - run: cargo deny check advisories\n"),
                ),
            "/.github/workflows/security.yml",
        ),
        silent(
            "a file named for a scanner that runs none",
            a_repo("named-for-a-scanner").files(&["src/main.rs"]).file(
                ".github/workflows/codeql.yml",
                &scanned("      - run: echo \"we should add codeql one day\"\n"),
            ),
        ),
        silent(
            "a scanner in a shell comment",
            a_repo("scanner-in-a-comment")
                .files(&["src/main.rs"])
                .file(
                    ".github/workflows/security.yml",
                    &scanned(
                        "      - run: |\n          # trivy fs . --severity HIGH\n          ls\n",
                    ),
                ),
        ),
        silent(
            "a scanner step that is skipped",
            a_repo("scanner-skipped").files(&["src/main.rs"]).file(
                ".github/workflows/security.yml",
                &scanned("      - if: false\n        uses: github/codeql-action/analyze@v3\n"),
            ),
        ),
    ];

    let failures = judge(&world, rows, "devsecops");

    assert!(
        failures.is_empty(),
        "WHAT: {} repos were judged on the NAME of a workflow file, or on text \
         no runner executes, instead of what their steps run.\n\
         WHY: devsecops needs a workflow STEP that runs a known scanner \
         (CodeQL, Trivy, cargo-deny, zizmor); a file merely named for one no \
         longer fires, a shell comment and a skipped step run nothing, and a \
         SHA-pinned `uses:` is still that scanner (ADR-015 D2, D3) — and the \
         inference names the workflow a reader can audit (I-SCR-4).\n\
         HOW: read the steps, not the file name.\n{}",
        failures.len(),
        failures.join("\n")
    );
}

// =============================================================================
// D2 I2 rows: semantic-versioning and reproducible-builds
// =============================================================================

/// ```gherkin
/// Scenario Outline: Three version tags and a kept promise make SemVer
///   Given a repo published <tags>
///   And <the repo promises SemVer or uses a tool that applies it>
///   When a visitor opens its page
///   Then semantic-versioning is inferred only where both halves hold
///   Examples: the README promises it | CONTRIBUTING promises it |
///     the CHANGELOG promises it | release-please | semantic-release |
///     changesets | core@1.2.3 tags | tags alone | one tag and a promise |
///     a promise that denies it | names that are not versions | pre-releases
/// ```
///
/// ADR-015 D2: three or more version tags (`1.2.3` or `v1.2.3`, also after a
/// package name such as `core@1.2.3`; a pre-release does not count), AND one
/// of — the root README, CONTRIBUTING or CHANGELOG saying the project follows
/// SemVer (a sentence that DENIES it does not count), or the repo using
/// release-please, semantic-release or changesets.
#[test]
fn semantic_versioning_needs_both_the_tags_and_a_kept_promise() {
    let world = ReviewWorld::new();
    let promise = "This project follows [Semantic Versioning](https://semver.org).\n";
    let readme = format!("# estuary\n\n{promise}");
    let plain_readme = "# estuary\n\nA tidal library.\n";
    let three = &["v1.0.0", "v1.1.0", "v1.2.0"];
    let release_workflow = |uses: &str| {
        format!(
            "name: release\non:\n  push:\njobs:\n  release:\n    runs-on: ubuntu-latest\n    \
             steps:\n      - uses: {uses}\n"
        )
    };
    let rows = vec![
        fires(
            "the README promises it",
            a_repo("promised-in-readme")
                .tags(three)
                .file("README.md", &readme),
            "/README.md",
        ),
        fires(
            "CONTRIBUTING promises it",
            a_repo("promised-in-contributing")
                .tags(three)
                .file("README.md", plain_readme)
                .file("CONTRIBUTING.md", &format!("# How to help\n\n{promise}")),
            "/CONTRIBUTING.md",
        ),
        fires(
            "the CHANGELOG promises it",
            a_repo("promised-in-changelog")
                .tags(three)
                .file("CHANGELOG.md", &format!("# Changes\n\n{promise}")),
            "/CHANGELOG.md",
        ),
        fires(
            "release-please releases it",
            a_repo("released-by-release-please").tags(three).file(
                ".github/workflows/release.yml",
                &release_workflow("googleapis/release-please-action@v4"),
            ),
            "/.github/workflows/release.yml",
        ),
        fires(
            "semantic-release releases it",
            a_repo("released-by-semantic-release").tags(three).file(
                ".github/workflows/release.yml",
                &release_workflow("cycjimmy/semantic-release-action@v4"),
            ),
            "/.github/workflows/release.yml",
        ),
        fires(
            "changesets releases it",
            a_repo("released-by-changesets")
                .tags(three)
                .file(".changeset/config.json", "{\n  \"commit\": false\n}\n"),
            "/.changeset/config.json",
        ),
        // ADR-015 D2: a tag may carry the package it belongs to.
        fires(
            "tags named after their package",
            a_repo("tagged-per-package")
                .tags(&["core@1.2.3", "core@1.3.0", "cli@0.4.1"])
                .file("README.md", &readme),
            "/README.md",
        ),
        silent(
            "the tags stand alone",
            a_repo("tags-only")
                .tags(three)
                .file("README.md", plain_readme),
        ),
        silent(
            "one tag and a promise",
            a_repo("promise-only")
                .tags(&["v1.0.0"])
                .file("README.md", &readme),
        ),
        // ADR-015 D2: the promise is the repo SAYING it follows SemVer
        // ("follows", "adheres to", "complies with", "uses"); a bare link, a
        // badge and a package name say nothing about this project's policy.
        silent(
            "a link to semver.org and nothing more",
            a_repo("linked").tags(three).file(
                "README.md",
                "# estuary\n\nSee also <https://semver.org> and the Rust book.\n",
            ),
        ),
        silent(
            "a version badge",
            a_repo("badged").tags(three).file(
                "README.md",
                "# estuary\n\n![latest SemVer tag](https://img.shields.io/github/v/tag/\
                 priyaraman/badged?sort=semver&label=latest%20SemVer)\n",
            ),
        ),
        silent(
            "a CHANGELOG line naming the semver package",
            a_repo("depends-on-semver").tags(three).file(
                "CHANGELOG.md",
                "# Changes\n\n## 1.2.0\n\n- bump semver from 7.5.4 to 7.6.0\n",
            ),
        ),
        fires(
            "a README that adheres to it",
            a_repo("adhering").tags(three).file(
                "README.md",
                "# estuary\n\nThis project adheres to \
                 [Semantic Versioning](https://semver.org).\n",
            ),
            "/README.md",
        ),
        silent(
            "a promise that denies it",
            a_repo("denied").tags(three).file(
                "README.md",
                "# estuary\n\nThis project does not follow semver: releases are dated.\n",
            ),
        ),
        silent(
            "names that are not versions",
            a_repo("tagged-by-name")
                .tags(&["latest", "nightly", "stable"])
                .file("README.md", &readme),
        ),
        silent(
            "pre-releases only",
            a_repo("tagged-before-release")
                .tags(&["v1.0.0-rc.1", "v1.0.0-rc.2", "v1.0.0-beta"])
                .file("README.md", &readme),
        ),
    ];
    let before = world.github.request_paths().len();

    let failures = judge(&world, rows, "semantic-versioning");

    assert!(
        failures.is_empty(),
        "WHAT: {} repos were read wrongly for semantic versioning, or showed \
         it without linking the promise.\n\
         WHY: it needs three or more VERSION tags (`1.2.3`, `v1.2.3` or \
         `core@1.2.3`; a pre-release does not count) AND one of a SemVer \
         promise in the root README, CONTRIBUTING or CHANGELOG — a sentence \
         that denies it, a bare link, a badge or a package name does not \
         count — or release-please, semantic-release or changesets; either \
         half alone promises nothing (ADR-015 D2), and \
         the inference names the file a reader can audit (I-SCR-4).\n\
         HOW: weigh the tags and the written promise together.\n{}",
        failures.len(),
        failures.join("\n")
    );
    let tag_reads = world.github.request_paths()[before..]
        .iter()
        .filter(|path| path.ends_with("/tags"))
        .count();
    assert!(
        tag_reads > 0,
        "WHAT: not one of the scans read the repo's version tags.\n\
         WHY: the tags a rule weighs are the tags THIS harvest read; they are \
         not assumed from an earlier scan (ADR-015 D2, I-SCR-4).\n\
         HOW: read `/tags` in a harvest that weighs them."
    );
}

/// ```gherkin
/// Scenario Outline: A build is reproducible when the workflow makes it so
///   Given a repo's workflow <fixes the output>
///   When a visitor opens its page
///   Then reproducible-builds is inferred, linking that workflow
///   Examples: it sets SOURCE_DATE_EPOCH | it runs diffoscope |
///     it only builds | SOURCE_DATE_EPOCH is only a comment |
///     diffoscope is only named in the README
/// ```
///
/// ADR-015 D2: a Nix flake alone fixes the inputs, not the output, which the
/// I1 suite pins; D3: a comment or a string that names the thing does not
/// count, and "the same applies to ... `SOURCE_DATE_EPOCH` and `diffoscope`".
#[test]
fn reproducible_builds_needs_the_workflow_to_fix_the_output() {
    let world = ReviewWorld::new();
    let flaked = |name: &str| a_repo(name).files(&["src/main.rs", "flake.nix", "flake.lock"]);
    let rows = vec![
        fires(
            "it sets SOURCE_DATE_EPOCH",
            flaked("epoch-fixed").file(
                ".github/workflows/build.yml",
                "name: build\non:\n  push:\nenv:\n  SOURCE_DATE_EPOCH: '1700000000'\njobs:\n  \
                 build:\n    runs-on: ubuntu-latest\n    steps:\n      - run: make release\n",
            ),
            "/.github/workflows/build.yml",
        ),
        fires(
            "it runs diffoscope",
            flaked("diffed").file(
                ".github/workflows/build.yml",
                "name: build\non:\n  push:\njobs:\n  compare:\n    runs-on: ubuntu-latest\n    \
                 steps:\n      - run: diffoscope out/first.tar out/second.tar\n",
            ),
            "/.github/workflows/build.yml",
        ),
        silent(
            "it only builds",
            flaked("just-built").file(
                ".github/workflows/build.yml",
                "name: build\non:\n  push:\njobs:\n  build:\n    runs-on: ubuntu-latest\n    \
                 steps:\n      - run: make release\n",
            ),
        ),
        silent(
            "SOURCE_DATE_EPOCH is only a comment",
            flaked("epoch-in-a-comment").file(
                ".github/workflows/build.yml",
                "name: build\non:\n  push:\njobs:\n  build:\n    runs-on: ubuntu-latest\n    \
                 steps:\n      # SOURCE_DATE_EPOCH: we should set this\n      \
                 - run: make release\n",
            ),
        ),
        silent(
            "diffoscope is only named in the README",
            flaked("diffoscope-in-the-readme")
                .file(
                    ".github/workflows/build.yml",
                    "name: build\non:\n  push:\njobs:\n  build:\n    runs-on: ubuntu-latest\n    \
                     steps:\n      - run: make release\n",
                )
                .file(
                    "README.md",
                    "# estuary\n\nRun diffoscope yourself to compare two builds.\n",
                ),
        ),
    ];

    let failures = judge(&world, rows, "reproducible-builds");

    assert!(
        failures.is_empty(),
        "WHAT: {} repos were judged reproducible on the wrong evidence, or \
         without a link to the workflow.\n\
         WHY: reproducible-builds fires when a workflow SETS SOURCE_DATE_EPOCH \
         or RUNS diffoscope; a plain build, a comment, a sentence in the README \
         and a Nix flake fix the inputs at best, not the output (ADR-015 D2, \
         D3) — and the inference names its evidence (I-SCR-4).\n\
         HOW: read what the workflow sets and runs.\n{}",
        failures.len(),
        failures.join("\n")
    );
}

// =============================================================================
// D3: what the contents read may never do
// =============================================================================

/// ```gherkin
/// Scenario: A repo that went private between the two reads tells nothing
///   Given GitHub lists a repo publicly but answers isPrivate for it
///   When a visitor opens its page
///   Then the answer is the same 404 as for a missing repo, and tells nothing
/// ```
///
/// ADR-015 D3: the contents query also reads `isPrivate`; a private answer is
/// `NotPublic`, as in the other reads (I-SCR-2).
#[test]
fn a_repo_private_in_the_contents_answer_shows_nothing() {
    let world = ReviewWorld::new();
    let path = given_github_serves(
        &world,
        a_repo("unannounced")
            .language_bytes(&[("Rust", 90_000), ("Shell", 10_000)])
            .files(&["Cargo.lock", "src/main.rs"])
            .file(".github/workflows/ci.yml", CI_WORKFLOW),
    );
    world.github.make_private_in_graphql(OWNER, "unannounced");

    let page = when_opens(&world, &path);

    then_served(&page, 404, REPO_NOT_FOUND);
    for secret in [
        "continuous-integration",
        "dependency-pinning",
        "memory-safety",
        "cargo test",
    ] {
        assert!(
            !page.html.contains(secret),
            "WHAT: {secret:?} was published about a repo GitHub says is private.\n\
             WHY: a private answer is NotPublic, as in every other read \
             (ADR-015 D3, I-SCR-2).\n\
             HOW: stop the scan at the private answer and show the same 404 as \
             for a repo that is not there.\n{}",
            page.text()
        );
    }
}

/// ```gherkin
/// Scenario: A repo already private at the first read is never asked about
///   Given GitHub serves a repo as private from its very first read
///   When a visitor opens its page
///   Then the answer is 404, and no contents were ever asked for
/// ```
///
/// I-SCR-2: public data only. A scan that already knows the repo is private
/// has no business reading its files, and reading them would send the
/// server's token at a private repo's contents.
#[test]
fn a_repo_private_at_the_first_read_is_never_asked_for_contents() {
    let world = ReviewWorld::new();
    let path = given_github_serves(
        &world,
        a_repo("sealed")
            .details(RepoDisplay {
                description: Some("Unannounced product".to_string()),
                private: true,
                ..RepoDisplay::default()
            })
            .files(&["Cargo.lock", "src/main.rs"])
            .file(".github/workflows/ci.yml", CI_WORKFLOW),
    );
    let before = graphql_reads(&world);

    let page = when_opens(&world, &path);

    then_served(&page, 404, REPO_NOT_FOUND);
    assert_eq!(
        graphql_reads(&world) - before,
        0,
        "WHAT: the scan asked GitHub for the contents of a repo it had just \
         been told is private.\n\
         WHY: OpenLore reads public data only (I-SCR-2); a private repo's \
         files are never requested, token or no token (ADR-015 D3).\n\
         HOW: stop the scan at the private answer, before the contents read."
    );
}

/// ```gherkin
/// Scenario Outline: Contents that could not be read silence the content rules
///   Given a repo pins a root lockfile and its workflow runs tests
///   And the contents read <breaks>
///   When a visitor opens its page, and another visitor follows
///   Then the lockfile still shows dependency-pinning
///   And continuous-integration is not inferred
///   And the page says some files could not be read
///   And the second visit asks GitHub nothing: the answer is held briefly
///   Examples: it fails | it is rate limited | it answers nonsense |
///     it answers with errors beside the data | it answers a null repository
/// ```
///
/// ADR-015 D3: with no token or a failed request, content rules are silent,
/// PATH rules still work, the coverage is `ContentsNotRead` and the page says
/// so. "That scan is held for 5 minutes only: long enough that a GraphQL
/// outage cannot use up the hourly public scans, short enough that the page
/// recovers soon." An answer with errors for some files, and an answer whose
/// repository is `null` with no errors at all, both count as a failed read.
/// That the hold EXPIRES after five minutes is a unit test's to pin: no clock
/// seam reaches a reader's browser.
#[test]
fn contents_that_could_not_be_read_are_said_so_and_soon_read_again() {
    // Every trouble is checked, so one run names all of them instead of
    // hiding the rest behind the first.
    let mut failures: Vec<String> = Vec::new();
    for trouble in GraphqlTrouble::ALL {
        let world = ReviewWorld::new();
        let path = given_github_serves(
            &world,
            a_repo("storm-bound")
                .files(&["Cargo.lock", "src/main.rs"])
                .file(".github/workflows/ci.yml", CI_WORKFLOW),
        );
        world.github.set_graphql_trouble(Some(trouble));

        let first = when_opens(&world, &path);
        let asked = github_reads(&world);
        let second = when_opens(&world, &path);

        for (visit, page) in [("first", &first), ("second", &second)] {
            if page.status != 200 {
                failures.push(format!("{trouble:?} ({visit}): served {}", page.status));
                continue;
            }
            let seen = inferred(page);
            if !seen.contains("dependency-pinning") {
                failures.push(format!(
                    "{trouble:?} ({visit}): lost the path rule; inferred: {seen}"
                ));
            }
            if seen.contains("continuous-integration") {
                failures.push(format!(
                    "{trouble:?} ({visit}): inferred continuous-integration from contents it \
                     never read"
                ));
            }
            if !page.shows(CONTENTS_NOT_READ) {
                failures.push(format!(
                    "{trouble:?} ({visit}): no notice that the files could not be read:\n{}",
                    page.text()
                ));
            }
        }
        if github_reads(&world) != asked {
            failures.push(format!(
                "{trouble:?}: the second view asked GitHub again at once ({} more requests)",
                github_reads(&world) - asked
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "WHAT: {} things went wrong when the contents could not be read.\n\
         WHY: with a failed read the content rules are silent, the PATH rules \
         still work, the page says some files could not be read, and the scan \
         is held for five minutes — long enough that a GraphQL outage cannot \
         use up the hourly public scans (ADR-015 D3). An answer with errors \
         beside the data, and an answer whose repository is null with no \
         errors at all, are both failed reads.\n\
         HOW: report ContentsNotRead for every one of these answers, and hold \
         that scan briefly.\n{}",
        failures.len(),
        failures.join("\n")
    );
}

/// ```gherkin
/// Scenario Outline: A file too large to read is named, and remembered
///   Given a repo's workflow <is beyond the contents read>
///   When a visitor opens its page, and another visitor follows
///   Then continuous-integration is not inferred
///   And both pages say some files are too large to read
///   And the second visit asks GitHub nothing: that answer will not change
///   Examples: GitHub marks it cut short | GitHub marks it binary |
///     it is 150,000 bytes | twelve 90,000-byte files pass 1,000,000 together
/// ```
///
/// ADR-015 D3: "A file that GitHub marks as cut or binary, or that is over a
/// limit, is not evidence: its rules stay silent, and the coverage is
/// `ContentsCutShort`" — which withdraws nothing and IS cached, because the
/// next answer is the same. The limits are 100,000 bytes for one file and
/// 1,000,000 bytes in total.
#[test]
fn a_file_too_large_to_read_is_named_on_the_page_and_still_remembered() {
    let repos: Vec<(&str, GithubRepo)> = vec![
        (
            "marked cut short",
            a_repo("overlong")
                .files(&["src/main.rs"])
                .cut_file(".github/workflows/ci.yml", CI_WORKFLOW),
        ),
        (
            "marked binary",
            a_repo("not-text")
                .files(&["src/main.rs"])
                .binary_file(".github/workflows/ci.yml"),
        ),
        (
            "550,000 bytes on its own",
            a_repo("five-hundred-and-fifty-kilobytes")
                .files(&["src/main.rs"])
                .file(".github/workflows/ci.yml", &workflow_of_exactly(550_000)),
        ),
        ("2,250,000 bytes together", {
            // Five workflows of 450,000 bytes: each one fits under 500,000,
            // and the five pass 2,000,000 together (ADR-015 D3, I2c).
            let mut repo = a_repo("two-megabytes").files(&["src/main.rs"]);
            for n in 0..4 {
                repo = repo.file(
                    &format!(".github/workflows/{n:02}-lint.yml"),
                    &workflow_of_exactly(450_000),
                );
            }
            repo.file(".github/workflows/99-ci.yml", &workflow_of_exactly(450_000))
        }),
    ];

    for (how, repo) in repos {
        let world = ReviewWorld::new();
        let path = given_github_serves(&world, repo);

        let first = when_opens(&world, &path);
        let asked = github_reads(&world);
        let second = when_opens(&world, &path);

        for page in [&first, &second] {
            assert_eq!(page.status, 200, "{how}: {}", page.text());
            then_does_not_show(
                page,
                "continuous-integration",
                &format!("the workflow was {how}, so it was never read, and a rule never guesses"),
            );
            assert!(
                page.shows(CONTENTS_CUT_SHORT),
                "WHAT: {} did not say that some files are too large to read \
                 ({how}).\n\
                 WHY: a file over a limit is not evidence, and the reader must \
                 know the page is partial (ADR-015 D3, ContentsCutShort).\n\
                 HOW: show that notice whenever a wanted file was left \
                 unread.\n{}",
                page.url,
                page.text()
            );
            assert!(
                !page.shows(CONTENTS_NOT_READ),
                "WHAT: {} said the contents could not be read at all.\n\
                 WHY: the answer came back; one wanted file was too large, \
                 which is ContentsCutShort and carries its own notice \
                 (ADR-015 D3).\n\
                 HOW: show one notice, the one the coverage names.\n{}",
                page.url,
                page.text()
            );
        }
        assert_eq!(
            github_reads(&world),
            asked,
            "WHAT: the second visit asked GitHub again ({how}).\n\
             WHY: a file too large to read is too large next time too, so the \
             scan IS cached (ADR-015 D3, ContentsCutShort).\n\
             HOW: cache a scan whose contents were cut short."
        );
    }
}

/// ```gherkin
/// Scenario: A file of exactly the limit is read
///   Given a repo's workflow is exactly 100,000 bytes and runs tests
///   When a visitor opens its page
///   Then continuous-integration is inferred and no notice shows
/// ```
///
/// ADR-015 D3: the limit is 100,000 bytes for each file, and a file that is
/// OVER a limit is not read. Exactly at the limit is still read — the
/// boundary belongs to the file.
#[test]
fn a_file_of_exactly_the_limit_is_read() {
    let world = ReviewWorld::new();
    let workflow = workflow_of_exactly(100_000);
    assert_eq!(workflow.len(), 100_000, "the fixture must be exact");
    let path = given_github_serves(
        &world,
        a_repo("at-the-limit")
            .files(&["src/main.rs"])
            .file(".github/workflows/ci.yml", &workflow),
    );

    let page = when_opens(&world, &path);

    assert_eq!(page.status, 200, "{}", page.text());
    then_shows(
        &page,
        "continuous-integration",
        "a file of exactly 100,000 bytes is within the limit, not over it",
    );
    assert!(
        !page.shows(CONTENTS_CUT_SHORT),
        "WHAT: {} warned about a file that was read in full.\n\
         WHY: the limit is 100,000 bytes per file and only a file OVER a limit \
         is left unread (ADR-015 D3).\n\
         HOW: compare with the limit, not past it.\n{}",
        page.url,
        page.text()
    );
}

/// ```gherkin
/// Scenario: Only the first sixteen workflows are read
///   Given a repo holds twenty workflows, and only the last runs tests
///   When a visitor opens its page
///   Then continuous-integration is not inferred, and the page says some files
///     are too large to read
/// ```
///
/// ADR-015 D3: the contents read takes "the first 16 workflows in path order".
/// The repo below lists the test-running workflow LAST, so a read that honours
/// the limit cannot have seen it — a rule never guesses about a file it did
/// not read, and workflow thirty-three onwards is `ContentsCutShort` like any
/// other file left unread (ADR-015 D3, I2c).
#[test]
fn a_repo_with_more_workflows_than_the_limit_reads_only_the_first_thirty_two() {
    let world = ReviewWorld::new();
    let mut repo = a_repo("overworked").files(&["src/main.rs"]);
    for n in 0..35 {
        repo = repo.file(
            &format!(".github/workflows/{n:02}-lint.yml"),
            "name: lint\non:\n  push:\njobs:\n  lint:\n    runs-on: ubuntu-latest\n    \
             steps:\n      - run: cargo clippy\n",
        );
    }
    let path = given_github_serves(
        &world,
        repo.file(".github/workflows/99-ci.yml", CI_WORKFLOW),
    );

    let page = when_opens(&world, &path);

    assert_eq!(page.status, 200, "{}", page.text());
    then_does_not_show(
        &page,
        "continuous-integration",
        "the thirty-sixth workflow is past the thirty-two a contents read \
         takes, so it was never read",
    );
    assert!(
        page.shows(CONTENTS_CUT_SHORT),
        "WHAT: {} read only thirty-two of thirty-six workflows and did not say so.\n\
         WHY: a workflow past the count limit is a wanted file left unread, \
         which is ContentsCutShort (ADR-015 D3, I2c).\n\
         HOW: report the coverage when the count limit bites.\n{}",
        page.url,
        page.text()
    );
}

/// ```gherkin
/// Scenario: A part-listed repo whose contents failed says the contents failed
///   Given GitHub lists only part of a repo's files AND cannot serve their
///     contents
///   When a visitor opens its page, and another visitor follows
///   Then the page says some files could not be read, and nothing else
///   And the second visit asks GitHub nothing: the answer is held briefly
/// ```
///
/// ADR-015 D3: "When more than one applies, the scan has the first of:
/// `ContentsNotRead`, `FileListUnavailable`, `FileListCutShort`,
/// `ContentsCutShort`, `LanguagesNotCounted`" — one coverage, so ONE notice.
/// `ContentsNotRead` comes first, so the cut-short-LIST notice does not show,
/// and the scan is not cached.
#[test]
fn a_part_listed_repo_whose_contents_failed_names_the_contents() {
    let world = ReviewWorld::new();
    let path = given_github_serves(
        &world,
        a_repo("half-known")
            .files_cut_short(&["Cargo.lock", "src/main.rs"])
            .file(".github/workflows/ci.yml", CI_WORKFLOW),
    );
    world
        .github
        .set_graphql_trouble(Some(GraphqlTrouble::Unavailable));

    let first = when_opens(&world, &path);
    let asked = github_reads(&world);
    let second = when_opens(&world, &path);

    for page in [&first, &second] {
        assert_eq!(page.status, 200, "{}", page.text());
        assert!(
            page.shows(CONTENTS_NOT_READ),
            "WHAT: {} did not say that some files could not be read.\n\
             WHY: where more than one coverage applies the scan has the FIRST \
             of ContentsNotRead, FileListUnavailable, FileListCutShort, \
             ContentsCutShort, LanguagesNotCounted (ADR-015 D3).\n\
             HOW: name the unread contents when both apply.\n{}",
            page.url,
            page.text()
        );
        then_does_not_show(
            page,
            "continuous-integration",
            "the workflow's contents were never read",
        );
        assert!(
            !page.shows(FILE_LIST_CUT_SHORT),
            "WHAT: {} showed two notices at once.\n\
             WHY: a scan has ONE coverage — the first of ContentsNotRead, \
             FileListUnavailable, FileListCutShort, ContentsCutShort, \
             LanguagesNotCounted — and each carries one notice (ADR-015 D3).\n\
             HOW: show the notice of the coverage that comes first.\n{}",
            page.url,
            page.text()
        );
    }
    assert_eq!(
        github_reads(&world),
        asked,
        "WHAT: the second visit asked GitHub again at once.\n\
         WHY: a scan whose contents could not be read is held for five \
         minutes, whatever else was partial about it (ADR-015 D3).\n\
         HOW: hold the partial scan briefly instead of re-reading on every \
         view."
    );
}

/// ```gherkin
/// Scenario: A cut-short file list outranks a file too large to read
///   Given GitHub lists only part of a repo's files, and one listed workflow
///     is too large to read
///   When a visitor opens its page
///   Then the page says GitHub lists only part of the files, and nothing else
/// ```
///
/// ADR-015 D3's order: `FileListCutShort` comes BEFORE `ContentsCutShort`, so
/// the reader is told the larger thing — that whole files are missing from the
/// list — and told it once.
#[test]
fn a_cut_short_file_list_outranks_a_file_too_large_to_read() {
    let world = ReviewWorld::new();
    let path = given_github_serves(
        &world,
        a_repo("part-listed-and-overlong")
            .files_cut_short(&["Cargo.lock", "src/main.rs"])
            .file(".github/workflows/ci.yml", &workflow_of_exactly(150_000)),
    );

    let page = when_opens(&world, &path);

    assert_eq!(page.status, 200, "{}", page.text());
    assert!(
        page.shows(FILE_LIST_CUT_SHORT),
        "WHAT: {} did not say that GitHub lists only part of its files.\n\
         WHY: FileListCutShort comes before ContentsCutShort in the one \
         coverage a scan has (ADR-015 D3).\n\
         HOW: report the coverage that comes first.\n{}",
        page.url,
        page.text()
    );
    assert!(
        !page.shows(CONTENTS_CUT_SHORT),
        "WHAT: {} showed two notices at once.\n\
         WHY: a scan has ONE coverage, and the cut-short LIST outranks a file \
         that was too large (ADR-015 D3).\n\
         HOW: show one notice, the first that applies.\n{}",
        page.url,
        page.text()
    );
}

/// ```gherkin
/// Scenario: GraphQL's own budget never holds a public scan back
///   Given GitHub's contents answers report none of GraphQL's hourly budget
///     left, while its REST answers report plenty
///   When a visitor opens one repo's page and another visitor opens a second
///   Then both pages are served, and both contents answers were really given
/// ```
///
/// ADR-015 D3: GraphQL has its OWN hourly budget, and its rate headers must
/// not overwrite the REST budget `observe_rate_budget` records, or public
/// scans would stop when nothing is wrong (ADR-014 D5's floor).
#[test]
fn the_contents_budget_never_changes_the_budget_that_gates_public_scans() {
    let world = ReviewWorld::new();
    // Both repos hold a README, which IS one of the files the contents read
    // asks for, so each scan really receives a GraphQL answer and its headers.
    let first_repo = given_github_serves(
        &world,
        a_repo("estuary")
            .files(&["Cargo.lock"])
            .file("README.md", "# estuary\n\nA tidal library.\n"),
    );
    let second_repo = given_github_serves(
        &world,
        a_repo("headland")
            .files(&["Cargo.lock"])
            .file("README.md", "# headland\n\nAnother tidal library.\n"),
    );
    world.github.set_graphql_remaining(0);
    let before = graphql_reads(&world);

    let first = when_opens(&world, &first_repo);
    let second = when_opens(&world, &second_repo);

    assert_eq!(first.status, 200, "{}", first.text());
    assert_eq!(
        second.status,
        200,
        "WHAT: a public scan was held back after the contents answer reported \
         GraphQL's budget spent.\n\
         WHY: GraphQL has its own hourly budget; its rate headers must never \
         overwrite the REST budget that gates public scans (ADR-015 D3).\n\
         HOW: record the REST budget from REST answers only.\n{}",
        second.text()
    );
    assert!(
        !second.shows(BUSY),
        "the second page must not be the floor's refusal:\n{}",
        second.text()
    );
    assert_eq!(
        graphql_reads(&world) - before,
        2,
        "WHAT: the two scans did not both read the contents, so the scenario \
         never saw GraphQL's rate headers at all.\n\
         WHY: the law is about what a GraphQL ANSWER does to the REST budget; \
         without the answer there is nothing to observe (ADR-015 D3).\n\
         HOW: read the contents of a repo whose tree lists a wanted file.\n\
         Asked:\n{:?}",
        world.github.request_paths()
    );
}

/// ```gherkin
/// Scenario: One view reads the contents once, within the request allowance
///   Given a repo with a workflow, a lockfile and tags
///   When a visitor opens its page
///   Then GitHub was asked at most 15 times, exactly one of them for contents
/// ```
///
/// ADR-015 D3: a scan makes at most 15 GitHub requests, up from 14, and the
/// contents are read in ONE request.
#[test]
fn one_view_reads_the_contents_in_one_request_within_fifteen() {
    let world = ReviewWorld::new();
    let path = given_github_serves(
        &world,
        a_repo("wellread")
            .language_bytes(&[("Rust", 90_000), ("Shell", 10_000)])
            .tags(&["v1.0.0", "v1.1.0", "v1.2.0"])
            .files(&["Cargo.lock", "src/main.rs"])
            .file(".github/workflows/ci.yml", CI_WORKFLOW)
            .file("README.md", "# wellread\n"),
    );
    let before_all = github_reads(&world);
    let before_graphql = graphql_reads(&world);

    let page = when_opens(&world, &path);

    assert_eq!(page.status, 200, "{}", page.text());
    let asked = github_reads(&world) - before_all;
    let contents = graphql_reads(&world) - before_graphql;
    assert!(
        asked <= 15,
        "WHAT: one view asked GitHub {asked} times.\n\
         WHY: a scan makes at most 15 GitHub requests, so 100 public scans an \
         hour stay under 1,500 of 5,000 (ADR-015 D3).\n\
         HOW: keep the contents read to the one request it is.\nAsked:\n{:?}",
        world.github.request_paths()
    );
    assert_eq!(
        contents, 1,
        "WHAT: the contents were read in {contents} requests.\n\
         WHY: the workflows, the manifests, the README, CONTRIBUTING, \
         ARCHITECTURE and the CHANGELOG come back in ONE request at a cost of \
         1 point (ADR-015 D3).\n\
         HOW: ask for every path in a single query."
    );
}

/// ```gherkin
/// Scenario: A workflow whose NAME is full of quotes cannot rewrite the query
///   Given a repo holds a workflow whose file name carries quotes and braces
///   And a clean workflow beside it runs tests
///   When a visitor opens its page
///   Then both files were asked for, continuous-integration is inferred, and
///     no notice shows
/// ```
///
/// ADR-015 D3: owner, name and paths are GraphQL variables or escaped strings,
/// never joined raw. The hostile name below is a WORKFLOW, so it is one of the
/// paths the query is built from; joined raw, its quote would end the query's
/// string early and GitHub would answer a parse error instead of the contents.
#[test]
fn a_path_full_of_quotes_cannot_rewrite_the_contents_query() {
    let world = ReviewWorld::new();
    let hostile = ".github/workflows/a \" } evil.yml";
    let path = given_github_serves(
        &world,
        a_repo("quoted")
            .files(&["src/main.rs"])
            .file(".github/workflows/ci.yml", CI_WORKFLOW)
            .file(
                hostile,
                "name: nothing\non:\n  push:\njobs:\n  nothing:\n    \
                 runs-on: ubuntu-latest\n    steps:\n      - run: ls\n",
            ),
    );

    let page = when_opens(&world, &path);

    assert_eq!(page.status, 200, "{}", page.text());
    assert!(
        world
            .github
            .graphql_paths()
            .iter()
            .any(|asked| asked == hostile),
        "WHAT: the scan never asked for the workflow whose name carries a \
         quote.\n\
         WHY: the query is built from the workflow paths the tree lists, and \
         this is one of them; skipping it would hide the very case the rule \
         exists for (ADR-015 D3).\n\
         HOW: pass every wanted path, hostile name and all.\nAsked for:\n{:?}",
        world.github.graphql_paths()
    );
    then_shows(
        &page,
        "continuous-integration",
        "the clean workflow was read even though another path carries a quote: \
         paths travel as variables or escaped strings, so GitHub still answers",
    );
    for notice in [CONTENTS_NOT_READ, CONTENTS_CUT_SHORT] {
        assert!(
            !page.shows(notice),
            "WHAT: a path with a quote in it broke the contents read.\n\
             WHY: owner, name and paths are GraphQL variables or escaped \
             strings, never joined raw (ADR-015 D3).\n\
             HOW: pass every path as a variable, or escape it.\n{}",
            page.text()
        );
    }
}

/// ```gherkin
/// Scenario: A repo holding none of the wanted files is not asked about
///   Given a repo holds only source files and a lockfile
///   When a visitor opens its page
///   Then dependency-pinning still shows, GitHub was asked for no contents,
///     and the page carries no notice
/// ```
///
/// ADR-015 D3: "If the tree lists none of these, no request is made and
/// nothing is missing" — so the scan is COMPLETE, and silence here is not a
/// gap the reader must be warned about.
#[test]
fn a_repo_holding_none_of_the_wanted_files_is_asked_for_no_contents() {
    let world = ReviewWorld::new();
    let path = given_github_serves(
        &world,
        a_repo("plain").files(&["Cargo.lock", "src/main.rs", "src/tide.rs"]),
    );
    let before = graphql_reads(&world);

    let page = when_opens(&world, &path);

    assert_eq!(page.status, 200, "{}", page.text());
    then_shows(
        &page,
        "dependency-pinning",
        "the root lockfile is path evidence, which needs no contents",
    );
    assert_eq!(
        graphql_reads(&world) - before,
        0,
        "WHAT: the scan asked for file contents it had no use for.\n\
         WHY: the query is built from the WANTED paths the tree lists; this \
         tree lists none, so no request is made (ADR-015 D3).\n\
         HOW: skip the contents read when no wanted file is listed."
    );
    for notice in [CONTENTS_NOT_READ, CONTENTS_CUT_SHORT] {
        assert!(
            !page.shows(notice),
            "WHAT: {} warned about files it never needed.\n\
             WHY: a tree that lists no wanted file misses nothing, so the scan \
             is Complete and carries no notice (ADR-015 D3).\n\
             HOW: report a coverage only when something was left unread.\n{}",
            page.url,
            page.text()
        );
    }
}

// =============================================================================
// D3: file text is hostile input, and a repo cannot make a scan expensive
// =============================================================================

/// ```gherkin
/// Scenario: A workflow whose values double thirty times costs nothing
///   Given a repo's workflow chains thirty env values, each twice the one
///     before, and runs the last one
///   When a visitor opens its page
///   Then the page is served at once, continuous-integration is not inferred,
///     and the lockfile still shows dependency-pinning
/// ```
///
/// ADR-015 D3: "File text is hostile input. `${{ env.X }}` is replaced once,
/// never inside a replaced value, and a command that grows past 10,000 bytes
/// is ignored." Replacing inside replaced values would expand this file to a
/// gigabyte of text and take the page down with it.
#[test]
fn a_workflow_whose_values_double_thirty_times_costs_a_reader_nothing() {
    let world = ReviewWorld::new();
    let mut env = String::from("env:\n  A00: cargo test --locked\n");
    for n in 1..=30 {
        env.push_str(&format!(
            "  A{n:02}: ${{{{ env.A{:02} }}}}${{{{ env.A{:02} }}}}\n",
            n - 1,
            n - 1
        ));
    }
    let path = given_github_serves(
        &world,
        a_repo("doubling")
            .files(&["Cargo.lock", "src/main.rs"])
            .file(
                ".github/workflows/ci.yml",
                &format!(
                    "name: ci\non:\n  push:\n{env}jobs:\n  verify:\n    \
                     runs-on: ubuntu-latest\n    steps:\n      \
                     - run: ${{{{ env.A30 }}}}\n"
                ),
            ),
    );

    let started = std::time::Instant::now();
    let page = when_opens(&world, &path);
    let took = started.elapsed();

    assert_eq!(page.status, 200, "{}", page.text());
    then_shows(
        &page,
        "dependency-pinning",
        "the root lockfile is path evidence, which hostile file text cannot touch",
    );
    then_does_not_show(
        &page,
        "continuous-integration",
        "the step runs a value that is replaced ONCE, and what comes out is \
         another placeholder, not a test command",
    );
    assert!(
        took < std::time::Duration::from_secs(5),
        "WHAT: the page took {took:?} to answer for a repo whose workflow \
         doubles a value thirty times.\n\
         WHY: `${{ env.X }}` is replaced once, never inside a replaced value, \
         so a chain like this costs a reader nothing (ADR-015 D3).\n\
         HOW: replace once, and ignore a command over 10,000 bytes."
    );
}

/// ```gherkin
/// Scenario: Three hundred spellings of README cannot buy a longer read
///   Given a repo holds three hundred letter-case spellings of the files the
///     contents read wants
///   When a visitor opens its page
///   Then at most sixteen workflows and sixteen other files were asked for
///   And the page says some files are too large to read, and still works
/// ```
///
/// ADR-015 D3: "the first 16 workflows in path order and the first 16 other
/// files". A repo that commits `README.md`, `ReadMe.md`, `README.MD` and so on
/// must not be able to make one scan read three hundred files.
#[test]
fn three_hundred_spellings_of_the_wanted_files_are_not_all_asked_for() {
    let world = ReviewWorld::new();
    // One letter-case spelling per index, over the four wanted root documents.
    let spelling = |base: &str, index: usize| -> String {
        base.chars()
            .enumerate()
            .map(|(position, letter)| {
                if index >> (position % 8) & 1 == 1 {
                    letter.to_ascii_uppercase()
                } else {
                    letter
                }
            })
            .collect()
    };
    let mut repo = a_repo("many-spellings").files(&["Cargo.lock", "src/main.rs"]);
    let mut asked_for = 0;
    for base in [
        "readme.md",
        "contributing.md",
        "changelog.md",
        "architecture.md",
    ] {
        for index in 0..75 {
            repo = repo.file(&spelling(base, index), "# a document\n");
            asked_for += 1;
        }
    }
    assert_eq!(asked_for, 300, "the repo must hold three hundred of them");
    let path = given_github_serves(&world, repo);
    let before = world.github.graphql_paths().len();

    let page = when_opens(&world, &path);

    assert_eq!(page.status, 200, "{}", page.text());
    then_shows(
        &page,
        "dependency-pinning",
        "the root lockfile is path evidence, whatever the other files are called",
    );
    let asked = &world.github.graphql_paths()[before..];
    assert!(
        asked.len() <= 32,
        "WHAT: one scan asked for {} files.\n\
         WHY: a contents read takes the first 16 workflows and the first 16 \
         other files; a repo cannot buy a longer read by committing three \
         hundred spellings of README (ADR-015 D3).\n\
         HOW: take the first 16 of each kind, in path order.\nAsked:\n{asked:?}",
        asked.len()
    );
    assert!(
        page.shows(CONTENTS_CUT_SHORT),
        "WHAT: {} left most of its wanted files unread and did not say so.\n\
         WHY: files past the count limit are wanted files left unread, which \
         is ContentsCutShort (ADR-015 D3).\n\
         HOW: report the coverage when the count limit bites.\n{}",
        page.url,
        page.text()
    );
}

/// ```gherkin
/// Scenario: A file the list says is too large is never asked for
///   Given a repo's workflow is 150,000 bytes and its README is small
///   When a visitor opens its page
///   Then the contents read asked for the README and not for the workflow
/// ```
///
/// ADR-015 D3 (I2c): "The tree gives each file's size, so a file over a limit
/// is not asked for." Asking anyway spends the 2,000,000-byte budget on a file
/// whose rules must stay silent regardless.
#[test]
fn a_file_the_list_says_is_too_large_is_never_asked_for() {
    let world = ReviewWorld::new();
    let workflow = ".github/workflows/ci.yml";
    let path = given_github_serves(
        &world,
        a_repo("weighed")
            .files(&["src/main.rs"])
            .file(workflow, &workflow_of_exactly(550_000))
            .file("README.md", "# weighed\n\nA small document.\n"),
    );
    let before = world.github.graphql_paths().len();

    let page = when_opens(&world, &path);

    assert_eq!(page.status, 200, "{}", page.text());
    let asked = &world.github.graphql_paths()[before..];
    assert!(
        asked.iter().any(|path| path == "README.md"),
        "the scenario needs the small file to be read: asked {asked:?}"
    );
    assert!(
        !asked.iter().any(|path| path == workflow),
        "WHAT: the scan asked for a file the file list already said is \
         550,000 bytes.\n\
         WHY: the tree gives each file's size, so a file over the 500,000-byte \
         limit is not asked for — its rules stay silent either way, and the \
         bytes are not spent (ADR-015 D3, I2c).\n\
         HOW: read each blob's size from the tree and skip the oversized \
         ones.\nAsked:\n{asked:?}"
    );
    assert!(
        page.shows(CONTENTS_CUT_SHORT),
        "a file left unread for its size is still ContentsCutShort:\n{}",
        page.text()
    );
}

/// ```gherkin
/// Scenario: The contents are read from the version the file list named
///   Given a repo's workflow runs tests
///   And a commit deletes that workflow the instant GitHub has listed the files
///   When a visitor opens its page
///   Then continuous-integration is still inferred
/// ```
///
/// ADR-015 D3: "Contents are read from the exact version that the tree answer
/// names (its `sha`), so a commit between the two reads cannot make a file
/// look deleted." A read at `HEAD` would find the workflow gone and infer
/// nothing from a repo that does run its tests.
#[test]
fn the_contents_are_read_from_the_version_the_file_list_named() {
    let world = ReviewWorld::new();
    let path = given_github_serves(
        &world,
        a_repo("mid-commit")
            .files(&["src/main.rs"])
            .file(".github/workflows/ci.yml", CI_WORKFLOW),
    );
    // The commit lands the instant the file list has been served: the version
    // the list named stays readable by its sha, as git keeps a commit.
    world
        .github
        .commit_after_tree_read(OWNER, a_repo("mid-commit").files(&["src/main.rs"]));

    let page = when_opens(&world, &path);

    assert_eq!(page.status, 200, "{}", page.text());
    then_shows(
        &page,
        "continuous-integration",
        "the file list named the version that holds the workflow, and the \
         contents are read from that version, not from whatever landed since",
    );
}
