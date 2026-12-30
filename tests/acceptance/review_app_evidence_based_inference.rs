//! evidence-based-philosophy-inference, slice I1: the public repo page shows
//! only the philosophies the scanned evidence supports (ADR-015 D2, D3).
//!
//! Driving port: the REAL `openlore-review-app` over HTTP, `GET
//! /repo/{owner}/{name}`, opened by a signed-out, JS-less browser.
//! Driven-external double: `FakeGithubAccounts`, serving each repo's real
//! public answers — its language byte counts (`/languages`) and its file list
//! (`/git/trees/{ref}?recursive=1`, cut short or whole).
//!
//! Not tested here, and who owns it:
//! - the rules as pure functions over recorded facts: the crafter's property
//!   tests on `detect.rs` and the labelled corpus (ADR-015 D7);
//! - what a rescan does to a queue: `review_app_rescan_withdraws.rs`;
//! - the CLI's reading of the same rules: `scrape_github_evidence_rules.rs`.

#[path = "support/review_app/mod.rs"]
mod review_app;

use openlore_test_support::GithubRepo;
use review_app::*;

/// Priya owns every repo a scenario describes.
const OWNER: &str = "priyaraman";

/// The philosophies the OLD rules inferred from evidence that does not show
/// them (ADR-015 §1). None of these may reach the page from weak signs.
const FALSE_PHILOSOPHIES: [&str; 8] = [
    "api-first",
    "test-driven",
    "documentation-first",
    "infrastructure-as-code",
    "devsecops",
    "memory-safety",
    "type-safety",
    "dependency-pinning",
];

/// GIVEN GitHub serves `repo` as Priya's.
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

/// THEN the inferred section names `philosophy`.
fn then_shows(page: &Page, philosophy: &str) {
    let seen = inferred(page);
    assert!(
        seen.contains(philosophy),
        "WHAT: {} did not infer {philosophy:?}.\n\
         WHY: its evidence meets that philosophy's definition (ADR-015 D2).\n\
         HOW: fire the rule for this evidence.\nInferred:\n{seen}",
        page.url
    );
}

/// THEN the inferred section does NOT name `philosophy`.
fn then_does_not_show(page: &Page, philosophy: &str) {
    let seen = inferred(page);
    assert!(
        !seen.contains(philosophy),
        "WHAT: {} inferred {philosophy:?} from evidence that does not show it.\n\
         WHY: a rule fires only when its evidence meets the philosophy's own \
         definition (ADR-015 D2); 66% of today's inferences do not \
         (ADR-015 §1).\n\
         HOW: refuse this evidence for that philosophy.\nInferred:\n{seen}",
        page.url
    );
}

/// ```gherkin
/// Scenario: Files that only look the part prove nothing
///   Given a repo is a tenth Rust, with a long README, a docs folder, a
///     Dockerfile, a CI folder, a SECURITY.md, a lockfile in an example, a
///     spec folder, and Terraform, OpenAPI, feature and proto files in places
///     that do not count
///   When a signed-out visitor opens its page
///   Then the page says no philosophy was inferred from public signals
/// ```
#[test]
fn files_that_only_look_the_part_infer_nothing() {
    let world = ReviewWorld::new();
    let path = given_github_serves(
        &world,
        a_repo("harbour")
            .language("C")
            .language_bytes(&[("C", 90_000), ("Rust", 10_000)])
            .files(&[
                "README.md",
                "docs/guide.md",
                "Dockerfile",
                ".github/workflows/ci.yml",
                "SECURITY.md",
                "examples/demo/Cargo.lock",
                "tests/smoke.rs",
                "features/legacy.feature",
                "spec/wire_format.md",
                // ADR-015 D2, Place: the same file names, in places that do
                // not count.
                "tests/infra/main.tf",
                "examples/openapi.yaml",
                "docs/features/legacy.feature",
                "vendored/proto/wire.proto",
                "src/main.c",
            ]),
    );

    let page = when_opens(&world, &path);

    then_served(&page, 200, NONE_INFERRED);
    for false_philosophy in FALSE_PHILOSOPHIES
        .iter()
        .chain(["behavior-driven-development"].iter())
    {
        then_does_not_show(&page, false_philosophy);
    }
    assert!(
        !page.shows(SCAN_UNAVAILABLE),
        "the scan finished; it found nothing:\n{}",
        page.text()
    );
}

/// ```gherkin
/// Scenario: A garbage-collected language is not static memory safety
///   Given a repo is nine tenths Go
///   When a visitor opens its page
///   Then memory-safety is not inferred, though type-safety is
/// ```
///
/// ADR-015 §4: the seeded definition asks for STATIC safety with no data
/// races. Go, Python and Ruby do not give that; Go is still statically typed.
#[test]
fn a_garbage_collected_language_shows_type_safety_and_not_memory_safety() {
    let world = ReviewWorld::new();
    let path = given_github_serves(
        &world,
        a_repo("gosling")
            .language("Go")
            .language_bytes(&[("Go", 90_000), ("Shell", 10_000)]),
    );

    let page = when_opens(&world, &path);

    assert_eq!(page.status, 200, "{}", page.text());
    then_does_not_show(&page, "memory-safety");
    then_shows(&page, "type-safety");
}

/// ```gherkin
/// Scenario Outline: Each rule fires on the evidence its definition names
///   Given a repo holds exactly <evidence>
///   When a visitor opens its page
///   Then <philosophy> is inferred and names that evidence
/// ```
#[test]
fn each_rule_fires_on_the_evidence_its_definition_names() {
    let world = ReviewWorld::new();
    let rules: Vec<(GithubRepo, &str, Option<&str>)> = vec![
        (
            a_repo("rustmost")
                .language("Rust")
                .language_bytes(&[("Rust", 60_000), ("C", 40_000)]),
            "memory-safety",
            None,
        ),
        (
            a_repo("kotlinmost").language_bytes(&[("Kotlin", 80_000), ("Shell", 20_000)]),
            "type-safety",
            None,
        ),
        (
            a_repo("pinned").files(&["Cargo.lock", "src/main.rs"]),
            "dependency-pinning",
            Some("/Cargo.lock"),
        ),
        // ADR-015 D2 names five provisioning tools; each one is a rule.
        (
            a_repo("terraformed").files(&["infra/main.tf", "src/main.rs"]),
            "infrastructure-as-code",
            Some("/infra/main.tf"),
        ),
        (
            a_repo("biceped").files(&["infra/main.bicep", "src/main.rs"]),
            "infrastructure-as-code",
            Some("/infra/main.bicep"),
        ),
        (
            a_repo("pulumied").files(&["Pulumi.yaml", "src/main.rs"]),
            "infrastructure-as-code",
            Some("/Pulumi.yaml"),
        ),
        (
            a_repo("kustomized").files(&["k8s/kustomization.yaml", "src/main.rs"]),
            "infrastructure-as-code",
            Some("/k8s/kustomization.yaml"),
        ),
        (
            a_repo("helmed").files(&["charts/app/Chart.yaml", "src/main.rs"]),
            "infrastructure-as-code",
            Some("/charts/app/Chart.yaml"),
        ),
        (
            a_repo("contracted").files(&["openapi.yaml", "src/main.rs"]),
            "api-first",
            Some("/openapi.yaml"),
        ),
        // ADR-015 D2: `.proto` files count with a root `buf.yaml`, or in a
        // root `proto/` or `api/` folder (B2).
        (
            a_repo("buffed").files(&["buf.yaml", "rpc/wire.proto", "src/main.rs"]),
            "api-first",
            Some("/rpc/wire.proto"),
        ),
        (
            a_repo("proto-rooted").files(&["proto/wire.proto", "src/main.rs"]),
            "api-first",
            Some("/proto/wire.proto"),
        ),
        (
            a_repo("api-rooted").files(&["api/wire.proto", "src/main.rs"]),
            "api-first",
            Some("/api/wire.proto"),
        ),
        // ADR-015 D2: step definitions are a file in a `steps` or
        // `step_definitions` folder, or a file whose stem ends in step/steps.
        (
            a_repo("specified").files(&["features/checkout.feature", "features/steps/checkout.rs"]),
            "behavior-driven-development",
            Some("/features/checkout.feature"),
        ),
        (
            a_repo("specified-by-folder")
                .files(&["features/checkout.feature", "step_definitions/checkout.ts"]),
            "behavior-driven-development",
            Some("/features/checkout.feature"),
        ),
        (
            a_repo("specified-by-stem")
                .files(&["features/checkout.feature", "src/checkout_steps.rs"]),
            "behavior-driven-development",
            Some("/features/checkout.feature"),
        ),
        // ADR-015 D2 names five folders, at the root or in `docs/`.
        (
            a_repo("written").files(&["specifications/0001-wire-format.md"]),
            "documentation-first",
            Some("/specifications/0001-wire-format.md"),
        ),
        (
            a_repo("written-in-docs").files(&["docs/rfcs/0001-wire-format.rst"]),
            "documentation-first",
            Some("/docs/rfcs/0001-wire-format.rst"),
        ),
        (
            a_repo("proposed").files(&["proposals/0001-wire-format.adoc"]),
            "documentation-first",
            Some("/proposals/0001-wire-format.adoc"),
        ),
        (
            a_repo("open-spec").files(&["openspec/0001-wire-format.md"]),
            "documentation-first",
            Some("/openspec/0001-wire-format.md"),
        ),
        (
            a_repo("declared").topics(&["test-driven"]),
            "test-driven",
            None,
        ),
        // ADR-015 D2, last row: a topic counts by name OR alias.
        (
            a_repo("declared-by-alias").topics(&["tdd"]),
            "test-driven",
            None,
        ),
        (
            a_repo("owner-says-reproducible").topics(&["reproducible-builds"]),
            "reproducible-builds",
            None,
        ),
        (
            a_repo("owner-says-semver").topics(&["semantic-versioning"]),
            "semantic-versioning",
            None,
        ),
    ];

    // Every row is checked; the failures are collected so one run names all of
    // them, instead of hiding the rest behind the first.
    let mut failures: Vec<String> = Vec::new();
    for (repo, philosophy, evidence) in rules {
        let path = given_github_serves(&world, repo);

        let page = when_opens(&world, &path);

        if page.status != 200 {
            failures.push(format!("{path}: served {} not 200", page.status));
            continue;
        }
        let seen = inferred(&page);
        if !seen.contains(philosophy) {
            failures.push(format!(
                "{path}: did not infer {philosophy:?}; inferred: {seen}"
            ));
        }
        if let Some(evidence) = evidence {
            let links = hrefs_in(&page, INFERRED_HEADING);
            if !links.iter().any(|href| href.ends_with(evidence)) {
                failures.push(format!(
                    "{path}: inferred {philosophy} without linking {evidence}; links: {links:?}"
                ));
            }
        }
    }
    assert!(
        failures.is_empty(),
        "WHAT: {} of the rules did not fire on the evidence its definition \
         names, or named it without a link.\n\
         WHY: every I1 rule fires on the evidence ADR-015 D2 names for it, and \
         every inference names the evidence a reader can audit (I-SCR-4).\n\
         HOW: fire each rule for its evidence and source the signal at that \
         file.\n{}",
        failures.len(),
        failures.join("\n")
    );
}

/// ```gherkin
/// Scenario: A share rule says how much of the code it measured
///   Given a repo is 60% Rust and 40% C
///   When a visitor opens its page
///   Then the evidence says "Rust is 60% of the code"
/// ```
///
/// ADR-015 D2 + I-SCR-4: a share names what was measured — the languages and
/// their whole percentage, rounded down. "primary language: Rust" does not
/// say how much of the code is Rust, so a reader cannot check it.
#[test]
fn a_share_rule_names_the_language_and_its_percentage() {
    let world = ReviewWorld::new();
    let path = given_github_serves(
        &world,
        a_repo("measured")
            .language("Rust")
            .language_bytes(&[("Rust", 60_000), ("C", 40_000)]),
    );

    let page = when_opens(&world, &path);

    let seen = inferred(&page);
    assert!(
        seen.contains("Rust is 60% of the code"),
        "WHAT: {} inferred a share rule without saying how much of the code it \
         measured.\n\
         WHY: a share names the languages and their whole percentage, rounded \
         down, so a reader can check it (ADR-015 D2, I-SCR-4).\n\
         HOW: write the evidence as \"Rust is 60% of the code\".\n\
         Inferred:\n{seen}",
        page.url
    );
}

/// ```gherkin
/// Scenario Outline: Evidence just outside a rule's definition proves nothing
///   Given a repo holds <evidence>
///   When a visitor opens its page
///   Then <philosophy> is not inferred
/// ```
///
/// ADR-015 D2: `.proto` files alone, a specification folder nested deeper than
/// `docs/`, a folder of pictures, and a feature file with no step definitions
/// are each one step short of what the definition asks for.
#[test]
fn evidence_just_outside_a_rules_definition_infers_nothing() {
    let world = ReviewWorld::new();
    let rules: Vec<(GithubRepo, &str)> = vec![
        (
            a_repo("proto-only").files(&[
                "tests/rpc/wire.proto",
                "src/transport/internal.proto",
                "src/main.rs",
            ]),
            "api-first",
        ),
        (
            a_repo("deeply-specified").files(&["docs/design/specifications/0001-wire.md"]),
            "documentation-first",
        ),
        (
            a_repo("pictured").files(&["specifications/diagram.png", "specifications/logo.svg"]),
            "documentation-first",
        ),
        (
            a_repo("stepless").files(&["features/checkout.feature", "src/main.rs"]),
            "behavior-driven-development",
        ),
    ];

    let mut failures: Vec<String> = Vec::new();
    for (repo, philosophy) in rules {
        let path = given_github_serves(&world, repo);

        let page = when_opens(&world, &path);

        let seen = inferred(&page);
        if seen.contains(philosophy) {
            failures.push(format!("{path}: inferred {philosophy:?}; inferred: {seen}"));
        }
    }
    assert!(
        failures.is_empty(),
        "WHAT: {} repos were read as embodying a philosophy their evidence is \
         one step short of.\n\
         WHY: a rule fires only when its evidence meets the definition: \
         `.proto` needs a root buf.yaml or a root proto/ or api/ folder, a \
         specification folder counts at the root or in docs/ only, it must hold \
         documents, and a feature file needs step definitions (ADR-015 D2).\n\
         HOW: refuse this evidence for that philosophy.\n{}",
        failures.len(),
        failures.join("\n")
    );
}

/// ```gherkin
/// Scenario: A Nix flake and a toolchain pin prove nothing
///   Given a repo pairs flake.nix with flake.lock and pins its toolchain
///   When a visitor opens its page
///   Then no philosophy is inferred
/// ```
///
/// ADR-015 D2: a Nix flake fixes the inputs, not the output, so
/// reproducible-builds has no I1 rule; `flake.lock` can cover only the Nix
/// shell, so it is no lockfile for dependency-pinning; and a flake is not
/// infrastructure provisioning.
#[test]
fn a_nix_flake_and_a_toolchain_pin_infer_nothing() {
    let world = ReviewWorld::new();
    let path = given_github_serves(
        &world,
        a_repo("flaked").files(&[
            "flake.nix",
            "flake.lock",
            "rust-toolchain.toml",
            "mise.toml",
            "src/main.rs",
        ]),
    );

    let page = when_opens(&world, &path);

    then_served(&page, 200, NONE_INFERRED);
    for false_philosophy in [
        "reproducible-builds",
        "dependency-pinning",
        "infrastructure-as-code",
    ] {
        then_does_not_show(&page, false_philosophy);
    }
}

/// ```gherkin
/// Scenario: Version tags and a changelog prove nothing
///   Given a repo publishes v1.0.0, v1.1.0 and v1.2.0 and commits a CHANGELOG
///   When a visitor opens its page
///   Then semantic-versioning is not inferred
/// ```
///
/// ADR-015 D2: `v3.12.1` tags do not promise compatibility, and the rule that
/// reads them is I2's; until then only a declared topic shows it. The old rule
/// was wrong for Kotlin, Ruff and Cosign, which publish other policies.
#[test]
fn version_tags_and_a_changelog_infer_nothing() {
    let world = ReviewWorld::new();
    // The shared fixture also declares the topic, which IS an I1 rule; this
    // scenario is about the tags and the CHANGELOG alone.
    let path = given_github_serves(
        &world,
        a_repo("tagged").with_semver_and_changelog().topics(&[]),
    );

    let page = when_opens(&world, &path);

    assert_eq!(page.status, 200, "{}", page.text());
    then_does_not_show(&page, "semantic-versioning");
}

/// ```gherkin
/// Scenario: A language counts at exactly half the code, and not below
///   Given one repo is exactly half Rust and another is one byte short
///   When a visitor opens each page
///   Then the first infers memory-safety and the second does not
/// ```
#[test]
fn a_language_counts_at_exactly_half_the_code_and_not_below() {
    let world = ReviewWorld::new();
    let half = given_github_serves(
        &world,
        a_repo("even-split").language_bytes(&[("Rust", 50_000), ("C", 50_000)]),
    );
    let under = given_github_serves(
        &world,
        a_repo("one-byte-short").language_bytes(&[("Rust", 49_999), ("C", 50_001)]),
    );

    let at_half = when_opens(&world, &half);
    let below = when_opens(&world, &under);

    assert_eq!(at_half.status, 200, "{}", at_half.text());
    assert_eq!(below.status, 200, "{}", below.text());
    then_shows(&at_half, "memory-safety");
    then_does_not_show(&below, "memory-safety");
}

/// ```gherkin
/// Scenario: GitHub lists only part of a repo's files
///   Given GitHub lists part of a repo's files and marks the list cut short
///   When a visitor opens its page, and another visitor follows
///   Then both read that some philosophies may be missing
///   And the second visit asks GitHub nothing: a cut-short list is remembered
/// ```
///
/// ADR-015 D3: GitHub gives the same answer next time, so the scan is cached;
/// what it withdraws is nothing, which `review_app_rescan_withdraws.rs` pins.
#[test]
fn a_cut_short_file_list_is_named_on_the_page_and_still_remembered() {
    let world = ReviewWorld::new();
    let path = given_github_serves(
        &world,
        a_repo("leviathan").files_cut_short(&["Cargo.lock", "src/main.rs"]),
    );

    let first = when_opens(&world, &path);
    let asked = repo_reads(&world);
    let second = when_opens(&world, &path);

    for page in [&first, &second] {
        then_served(page, 200, FILE_LIST_CUT_SHORT);
        then_shows(page, "dependency-pinning");
        assert!(
            !page.shows(NONE_INFERRED),
            "a cut-short list is not \"none inferred\":\n{}",
            page.text()
        );
    }
    assert_eq!(
        repo_reads(&world),
        asked,
        "WHAT: the second visit asked GitHub again.\n\
         WHY: a cut-short list is GitHub's own answer and is cached \
         (ADR-015 D3).\n\
         HOW: cache the scan of a cut-short file list."
    );
}

/// ```gherkin
/// Scenario: A repo GitHub lists no files for is read by its root probes
///   Given GitHub serves no file list for a repo that pins a root lockfile
///   When a visitor opens its page twice
///   Then dependency-pinning is inferred, no notice is shown, and the second
///     visit asks GitHub nothing
/// ```
///
/// ADR-015 D3 `FileListUnavailable`: no tree at all (an empty repo). The few
/// single-file probes ran instead, so what they prove still shows; there is
/// nothing to warn about, and the scan is cached.
#[test]
fn a_repo_with_no_file_list_is_read_by_its_root_probes_and_remembered() {
    let world = ReviewWorld::new();
    let path = given_github_serves(&world, a_repo("unlisted").with_cargo_lock());

    let first = when_opens(&world, &path);
    let asked = repo_reads(&world);
    let second = when_opens(&world, &path);

    for page in [&first, &second] {
        assert_eq!(page.status, 200, "{}", page.text());
        then_shows(page, "dependency-pinning");
        assert!(
            !page.shows(FILE_LIST_CUT_SHORT),
            "WHAT: {} warned that GitHub listed only part of the files.\n\
             WHY: GitHub listed no files at all, which is a different answer \
             and carries no notice (ADR-015 D3).\n\
             HOW: show the notice only for a cut-short list.\n{}",
            page.url,
            page.text()
        );
    }
    assert_eq!(
        repo_reads(&world),
        asked,
        "WHAT: the second visit asked GitHub again.\n\
         WHY: a repo with no file list is cached like any other (ADR-015 D3).\n\
         HOW: cache the scan of a repo GitHub lists no files for."
    );
}
