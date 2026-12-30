//! `content_rules` — the rules that read what a file HOLDS (ADR-015 D2, I2).
//!
//! The path rules in [`detect`](crate::detect) read the file LIST: where a
//! file is, and what it is called. These rules read the file's CONTENTS, which
//! is what lets them meet a definition a name cannot: a workflow that RUNS
//! tests, a step that RUNS a scanner, a compiler that really is strict, a
//! promise the project really made.
//!
//! Every rule here obeys the three general conditions, Silence above all: a
//! file that was not read says NOTHING (ADR-015 D2). The contents are a
//! [`FileContents`](crate::FileContents), so "not read" is a different fact
//! from "read and empty", and no rule can confuse them.
//!
//! PURE + total: `RepoFacts` in, at most one `Signal` per rule out.

use ports::{Signal, SignalKind};

use crate::repo_facts::RepoFacts;
use crate::tsconfig;
use crate::version_tag;
use crate::wanted_files::RELEASE_TOOL_CONFIGS;
use crate::workflow::Workflow;

/// The root file whose compiler settings decide whether TypeScript counts
/// (ADR-015 D2). A package's own `tsconfig` configures that package.
const ROOT_TSCONFIG: &str = "tsconfig.json";

/// Test commands a workflow step may run (ADR-015 §8: "Test commands are
/// known" is an assumption that fails — a repo with its own script is MISSED,
/// which costs a philosophy, not a false claim).
///
/// Matched as whole words inside one command, so `cargo build && cargo test`
/// runs tests while `cargo testimonial` does not.
pub const TEST_COMMANDS: [&str; 40] = [
    "cargo test",
    "cargo nextest",
    "cargo llvm-cov",
    "npm test",
    "npm run test",
    "yarn test",
    "pnpm test",
    "pnpm run test",
    "bun test",
    "deno test",
    "go test",
    "gotestsum",
    "pytest",
    "py.test",
    "unittest",
    "tox",
    "nox",
    "mvn test",
    "mvn verify",
    "gradle test",
    "gradlew test",
    "gradle check",
    "gradlew check",
    "dotnet test",
    "rspec",
    "rake test",
    "mix test",
    "swift test",
    "ctest",
    "bazel test",
    "make test",
    "make check",
    "jest",
    "vitest",
    "phpunit",
    "cabal test",
    "stack test",
    "sbt test",
    "meson test",
    "flutter test",
];

/// Security scanners a workflow step may RUN by name (ADR-015 D2, devsecops).
pub const SCANNER_COMMANDS: [&str; 20] = [
    "cargo deny",
    "cargo-deny",
    "cargo audit",
    "cargo-audit",
    "trivy",
    "zizmor",
    "semgrep",
    "snyk",
    "gitleaks",
    "trufflehog",
    "osv-scanner",
    "grype",
    "bandit",
    "checkov",
    "tfsec",
    "npm audit",
    "pip-audit",
    "govulncheck",
    "codeql",
    "sonar-scanner",
];

/// Security scanners a workflow step may run as an ACTION, by the
/// `owner/repo` it uses — so a SHA-pinned action is the same scanner
/// (ADR-015 D2, devsecops).
pub const SCANNER_ACTIONS: [&str; 16] = [
    "github/codeql-action",
    "aquasecurity/trivy-action",
    "aquasecurity/tfsec-action",
    "ossf/scorecard-action",
    "zizmorcore/zizmor-action",
    "semgrep/semgrep-action",
    "returntocorp/semgrep-action",
    "snyk/actions",
    "gitleaks/gitleaks-action",
    "trufflesecurity/trufflehog",
    "embarkstudios/cargo-deny-action",
    "google/osv-scanner-action",
    "actions/dependency-review-action",
    "anchore/scan-action",
    "bridgecrewio/checkov-action",
    "rustsec/audit-check",
];

/// Release tools that apply semantic versioning for a repo, as an action
/// (ADR-015 D2, semantic-versioning).
const RELEASE_TOOL_ACTIONS: [&str; 5] = [
    "googleapis/release-please-action",
    "google-github-actions/release-please-action",
    "cycjimmy/semantic-release-action",
    "changesets/action",
    "google-github-actions/release-please",
];

/// The same tools, run as a command.
const RELEASE_TOOL_COMMANDS: [&str; 4] = [
    "semantic-release",
    "release-please",
    "changeset publish",
    "changeset version",
];

/// The root documents a project states its versioning policy in, in the order
/// a reader would look (ADR-015 D2).
const PROMISE_STEMS: [&str; 3] = ["readme", "contributing", "changelog"];

/// Words that make a sentence about SemVer a DENIAL (ADR-015 D2: "a sentence
/// that denies it does not count").
const DENIALS: [&str; 11] = [
    "does not",
    "do not",
    "doesn't",
    "don't",
    "not follow",
    "no semver",
    "instead of",
    "rather than",
    // The library of that name, not the policy.
    "semver crate",
    "semver package",
    "semver library",
];

/// How a project names the policy semantic-versioning asks for.
const SEMVER_MENTIONS: [&str; 2] = ["semantic versioning", "semver"];

/// How a project SAYS the policy is its own (ADR-015 D2). A link, a badge or
/// a package name names SemVer without promising anything, so the promise is
/// a sentence that states the project keeps it (found in review, 2026-12-29).
const POLICY_WORDS: [&str; 9] = [
    "follows",
    "follow",
    "following",
    "adheres",
    "adhere",
    "adhering",
    "complies",
    "comply",
    "compliant",
];

/// The environment variable that fixes a build's timestamps
/// (ADR-015 D2, reproducible-builds).
const SOURCE_DATE_EPOCH: &str = "SOURCE_DATE_EPOCH";

/// The tool that COMPARES two builds, which is how a repo shows the output is
/// reproducible rather than the inputs pinned (ADR-015 D2).
const DIFFOSCOPE: &str = "diffoscope";

/// continuous-integration (ADR-015 D2, I2): a workflow that runs on `push`,
/// `pull_request` or `merge_group` has a step that RUNS a known test command.
///
/// `TestRatioOrCiMatrix` is this signal from I2 on: tests in CI show
/// continuous integration, which is what they show (ADR-015 D2).
pub fn detect_continuous_integration(facts: &RepoFacts, read: &ReadWorkflows) -> Option<Signal> {
    let runs_tests = |workflow: &Workflow| workflow.runs_a_command(runs_a_test);
    let path = read.find(|workflow| {
        workflow.runs_on_every_change()
            && (runs_tests(workflow)
                // A job may BE a call to a reusable workflow of this same
                // repo: the caller carries the trigger, the called file
                // carries the commands, and both were read (ADR-015 D3). One
                // level only — a call this scan did not read stays silent.
                || workflow
                    .calls_in_this_repo()
                    .any(|called| read.at(called).is_some_and(runs_tests)))
    })?;
    Some(Signal {
        kind: SignalKind::TestRatioOrCiMatrix,
        value: format!("workflow runs tests on every change ({path})"),
        source_url: crate::detect::repo_blob_url(facts, path),
    })
}

/// devsecops (ADR-015 D2, I2): a workflow STEP runs a known scanner. From I2 a
/// workflow merely NAMED for a scanner proves nothing — a file name is not a
/// check in the pipeline.
pub fn detect_security_supply_chain(facts: &RepoFacts, read: &ReadWorkflows) -> Option<Signal> {
    let path = read.find(|workflow| {
        workflow.uses_an_action(|action| SCANNER_ACTIONS.contains(&action))
            || workflow.runs_a_command(runs_a_scanner)
    })?;
    Some(Signal {
        kind: SignalKind::SecuritySupplyChainConfig,
        value: format!("workflow step runs a security scanner ({path})"),
        source_url: crate::detect::repo_blob_url(facts, path),
    })
}

/// reproducible-builds (ADR-015 D2, I2): a workflow sets `SOURCE_DATE_EPOCH`
/// or runs `diffoscope`. A Nix flake fixes the inputs, not the output, and a
/// comment fixes nothing.
pub fn detect_reproducible_builds(facts: &RepoFacts, read: &ReadWorkflows) -> Option<Signal> {
    let path = read.find(|workflow| {
        workflow.sets_env(SOURCE_DATE_EPOCH)
            || workflow.runs_a_command(|command| runs(command, DIFFOSCOPE))
    })?;
    Some(Signal {
        kind: SignalKind::ReproducibleBuildConfig,
        value: format!("workflow fixes the build output ({path})"),
        source_url: crate::detect::repo_blob_url(facts, path),
    })
}

/// semantic-versioning (ADR-015 D2, I2): three or more released version tags,
/// AND either the root README, CONTRIBUTING or CHANGELOG saying the project
/// follows SemVer, or a release tool that applies it. Either half alone
/// promises nothing — `v3.12.1` tags are just numbers, and a promise with one
/// release is a plan.
pub fn detect_semantic_versioning(facts: &RepoFacts, read: &ReadWorkflows) -> Option<Signal> {
    if !version_tag::releases_are_versioned(&facts.tags) {
        return None;
    }
    let path = semver_promise(facts, read)?;
    Some(Signal {
        kind: SignalKind::SemverAndChangelog,
        value: format!("version tags and a stated SemVer policy ({path})"),
        source_url: crate::detect::repo_blob_url(facts, &path),
    })
}

/// The root `tsconfig` that earns TypeScript its place among the statically
/// typed languages, when the repo commits one and its compiler is strict
/// (ADR-015 D2, I2). `None` means TypeScript does not count — including when
/// the file was never read, which is silence, not laxity.
pub fn strict_typescript_config(facts: &RepoFacts) -> Option<&'static str> {
    let text = facts.contents.text_at(ROOT_TSCONFIG)?;
    tsconfig::is_strict(text).then_some(ROOT_TSCONFIG)
}

/// The file that carries the repo's SemVer promise: a root document that says
/// so, a release tool's configuration, or a workflow step that runs one.
fn semver_promise(facts: &RepoFacts, read: &ReadWorkflows) -> Option<String> {
    for stem in PROMISE_STEMS {
        let promised = facts
            .contents
            .paths()
            .filter(|path| !path.contains('/') && crate::repo_path::file_stem(path) == stem)
            .find(|path| {
                facts
                    .contents
                    .text_at(path)
                    .is_some_and(promises_semantic_versioning)
            });
        if let Some(path) = promised {
            return Some(path.to_string());
        }
    }
    if let Some(path) = facts
        .contents
        .paths()
        .find(|path| RELEASE_TOOL_CONFIGS.contains(&path.to_lowercase().as_str()))
    {
        return Some(path.to_string());
    }
    let path = read.find(|workflow| {
        workflow.uses_an_action(|action| RELEASE_TOOL_ACTIONS.contains(&action))
            || workflow.runs_a_command(runs_a_release_tool)
    })?;
    Some(path.to_string())
}

/// Whether `text` states that the project follows SemVer (ADR-015 D2). A
/// sentence that DENIES it does not count, so each mention is read in the
/// sentence it stands in.
fn promises_semantic_versioning(text: &str) -> bool {
    blocks(&text.to_lowercase())
        .iter()
        .any(|block| stated(block).split(['.', '!', '?', ';']).any(is_a_promise))
}

/// Whether one lowercased sentence promises SemVer: it names the policy, says
/// that the project keeps it, and does not deny it (ADR-015 D2). PURE.
fn is_a_promise(sentence: &str) -> bool {
    SEMVER_MENTIONS
        .iter()
        .any(|mention| sentence.contains(mention))
        && (sentence
            .split(|letter: char| !letter.is_ascii_alphanumeric())
            .any(|word| POLICY_WORDS.contains(&word))
            || uses_the_policy(sentence))
        && !DENIALS.iter().any(|denial| sentence.contains(denial))
}

/// Whether a sentence says the project USES the policy. "Use" is an everyday
/// word, so it counts only right before the policy's name, and not when a
/// version number or code follows: "we use semver 7" and `use semver::Version`
/// name the library. PURE.
fn uses_the_policy(sentence: &str) -> bool {
    let words: Vec<&str> = sentence.split_whitespace().collect();
    (0..words.len()).any(|at| {
        // The policy's name is two words at most, and one more may follow it.
        let after = words[at + 1..]
            .iter()
            .take(3)
            .copied()
            .collect::<Vec<_>>()
            .join(" ");
        matches!(words[at], "use" | "uses" | "using")
            && SEMVER_MENTIONS.iter().any(|mention| {
                after
                    .trim_start_matches(['*', '_', '`'])
                    .strip_prefix(mention)
                    .is_some_and(|rest| {
                        !rest.starts_with([':', '-', '@', '/'])
                            && !rest.trim_start().starts_with(|c: char| c.is_ascii_digit())
                    })
            })
    })
}

/// The paragraphs, headings, list items and table rows of a document, each on
/// its own. A sentence may wrap over the lines of one of them and never runs
/// from one into the next, so "use the new parser" and "bump semver" in two
/// entries of a changelog are not one promise (ADR-015 D2). PURE + total.
fn blocks(text: &str) -> Vec<String> {
    let mut blocks = vec![String::new()];
    let mut in_code = false;
    for line in text.lines().map(str::trim) {
        // A fenced example shows code; it states nothing about the project.
        if line.starts_with("```") || line.starts_with("~~~") {
            in_code = !in_code;
            blocks.push(String::new());
            continue;
        }
        if in_code {
            continue;
        }
        let starts_one = line.starts_with(['#', '|', '>'])
            || ["- ", "* ", "+ "].iter().any(|mark| line.starts_with(mark))
            || is_a_numbered_item(line);
        // A blank line, a rule or the line under a heading holds no words.
        let holds_words = line.contains(|c: char| c.is_alphanumeric());
        if starts_one || !holds_words {
            blocks.push(String::new());
        }
        if holds_words {
            if let Some(block) = blocks.last_mut() {
                block.push_str(line);
                block.push(' ');
            }
        }
        if line.starts_with('#') {
            blocks.push(String::new());
        }
    }
    blocks
}

/// Whether a line opens an item of a numbered list (`1. ` or `1) `).
fn is_a_numbered_item(line: &str) -> bool {
    let after = line.trim_start_matches(|c: char| c.is_ascii_digit());
    after.len() < line.len() && (after.starts_with(". ") || after.starts_with(") "))
}

/// `text` with what it SHOWS a reader and nothing a reader only follows: the
/// address of a link, a badge, an autolink and a tag are dropped, while the
/// words a link is written around stay (ADR-015 D2). PURE + total.
fn stated(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find(['[', '<', '(']) {
        let (before, from_marker) = rest.split_at(at);
        out.push_str(before);
        let marker = from_marker.as_bytes()[0] as char;
        // A badge is an image: it is a picture of a word, not a sentence.
        let is_image = marker == '[' && before.ends_with('!');
        if is_image {
            out.pop();
        }
        let closing = match marker {
            '[' => ']',
            '<' => '>',
            _ => ')',
        };
        let Some(end) = from_marker.find(closing) else {
            // Nothing closes it: the rest is ordinary text.
            out.push_str(from_marker);
            return out;
        };
        let inside = &from_marker[1..end];
        rest = &from_marker[end + 1..];
        // `[what a reader sees](where it goes)`: the words stay, the address
        // does not. `<https://…>` and `<img src="…">` are an address and a
        // tag, never a sentence, so nothing of them stays.
        if marker == '[' {
            if !is_image {
                out.push_str(inside);
            }
            if let Some(target) = rest.strip_prefix('(') {
                rest = target.find(')').map_or("", |end| &target[end + 1..]);
            }
        }
    }
    out.push_str(rest);
    // A bare address is read by nobody as a promise either.
    out.split_whitespace()
        .filter(|word| !word.contains("://") && !word.starts_with("www."))
        .collect::<Vec<_>>()
        .join(" ")
}

/// The workflows of one repo, parsed ONCE and read by every rule that needs
/// them (ADR-015 D3). Parsing is the most expensive thing a scan does to a
/// file, and four rules ask the same question of the same files; the scan
/// pays for it once (found in review, 2026-12-29).
pub struct ReadWorkflows<'a>(Vec<(&'a str, Workflow)>);

impl<'a> ReadWorkflows<'a> {
    /// Parse the workflows whose contents were READ, in path order, each as a
    /// runner reads it. A workflow that was not read is not here, and a file
    /// that is not a workflow does not become one (ADR-015 D2, Silence).
    pub fn of(facts: &'a RepoFacts) -> ReadWorkflows<'a> {
        ReadWorkflows(
            facts
                .contents
                .paths()
                .filter(|path| crate::is_a_workflow_path(path))
                .filter_map(|path| {
                    let text = facts.contents.text_at(path)?;
                    Some((path, Workflow::parse(text)?))
                })
                .collect(),
        )
    }

    /// The first workflow `admits`, with the path a reader can open.
    fn find(&self, admits: impl Fn(&Workflow) -> bool) -> Option<&'a str> {
        self.0
            .iter()
            .find(|(_, workflow)| admits(workflow))
            .map(|(path, _)| *path)
    }

    /// The workflow read at `path`, if this scan read one there.
    fn at(&self, path: &str) -> Option<&Workflow> {
        self.0
            .iter()
            .find(|(read, _)| *read == path)
            .map(|(_, workflow)| workflow)
    }
}

/// Package runners and build tools that run a repo's OWN named script or
/// target (ADR-015 D2). What they run is the name that follows them, so
/// `pnpm test:ci`, `npm run test-ci` and `make test-e2e` run tests while
/// `npm run validate` and `make ci` may run anything and stay silent.
const SCRIPT_RUNNERS: [&str; 10] = [
    "npm", "pnpm", "yarn", "bun", "deno", "turbo", "nx", "make", "gradle", "gradlew",
];

/// Words that make a target PREPARE a test run rather than run it: `make
/// test-fixtures` builds what the tests read, and building inputs is not
/// running a suite (found in review, 2026-12-29).
const PREPARATION_WORDS: [&str; 6] = ["fixture", "data", "deps", "setup", "build", "clean"];

/// Script or target names that RUN tests: `test`, `test:ci`, `test-unit`,
/// `tests`, and a plain `check` (a named check such as
/// `check-limited-abi` checks that one thing, which is not the suite).
fn names_a_test_task(word: &str) -> bool {
    (word.starts_with("test") || word == "check")
        && !PREPARATION_WORDS
            .iter()
            .any(|preparation| word.contains(preparation))
}

/// Whether a command runs one of the known test commands, or a runner's own
/// test script or target.
fn runs_a_test(command: &str) -> bool {
    let words = program_words(command);
    runs_one_of(&words, &TEST_COMMANDS) || runs_a_test_task(command)
}

/// Whether `command` is a known runner running a task that names tests
/// (ADR-015 D2). PURE.
///
/// Gradle's `build` counts too, and only Gradle's: its `build` task depends on
/// `check`, which runs the test tasks. Nobody else's `build` does.
fn runs_a_test_task(command: &str) -> bool {
    let words: Vec<String> = command
        .split_whitespace()
        .map(|word| base_name(word).to_lowercase())
        .collect();
    let Some(program) = (0..words.len()).find(|at| !stands_before_a_program(&words[..=*at])) else {
        return false;
    };
    let runner = words[program].as_str();
    if !SCRIPT_RUNNERS.contains(&runner) {
        return false;
    }
    let builds_through_check = matches!(runner, "gradle" | "gradlew");
    words[program + 1..].iter().any(|word| {
        !word.starts_with('-')
            && (names_a_test_task(word) || (builds_through_check && word == "build"))
    })
}

/// Whether a command runs one of the known scanners.
fn runs_a_scanner(command: &str) -> bool {
    runs_one_of(&program_words(command), &SCANNER_COMMANDS)
}

/// Whether a command runs one of the known release tools.
fn runs_a_release_tool(command: &str) -> bool {
    runs_one_of(&program_words(command), &RELEASE_TOOL_COMMANDS)
}

/// Wrapper words a command may be started THROUGH, which do not change what
/// it runs (`uv run pytest`, `bundle exec rspec`, `nix develop -c cargo
/// test`). Anything else before a phrase means the phrase is an ARGUMENT, not
/// the program: `rmz -f /opt/hostedtoolcache/CodeQL` deletes a directory, it
/// does not run CodeQL (ADR-015 D2, found on the labelled corpus 2026-12-29).
const WRAPPERS: [&str; 18] = [
    "sudo", "env", "time", "nice", "timeout", "retry", "xvfb-run", "npx", "bunx", "pnpx", "uv",
    "poetry", "pipenv", "bundle", "exec", "run", "nix", "develop",
];

/// Whether `command` really RUNS `phrase` — as the program it starts, not as
/// one of its arguments. PURE.
///
/// The words are compared by their base name, so `./gradlew test` and
/// `/usr/bin/pytest` run what they look like; everything before the phrase
/// must be a wrapper, a `VAR=value` assignment or a flag, so a path that
/// merely NAMES a tool is not that tool running.
fn runs(command: &str, phrase: &str) -> bool {
    runs_one_of(&program_words(command), std::slice::from_ref(&phrase))
}

/// The words of `command`, each as the program it names. One command is
/// split ONCE and asked about every known phrase, instead of being split
/// again for each of forty (found in review, 2026-12-29). PURE.
fn program_words(command: &str) -> Vec<String> {
    command
        .split_whitespace()
        .map(|word| base_name(word).to_lowercase())
        .collect()
}

/// Whether the command these `words` are of runs any of `phrases`, each
/// matched as whole words standing where a program stands. PURE.
fn runs_one_of(words: &[String], phrases: &[&str]) -> bool {
    phrases.iter().any(|phrase| {
        let wanted: Vec<String> = phrase.split_whitespace().map(str::to_lowercase).collect();
        if wanted.is_empty() || words.len() < wanted.len() {
            return false;
        }
        (0..=words.len() - wanted.len()).any(|at| {
            words[at..at + wanted.len()] == wanted[..] && stands_before_a_program(&words[..at])
        })
    })
}

/// Whether every word of `before` may stand between the shell and the program
/// it runs: a wrapper, an assignment, a flag, or the VALUE a long option takes
/// (`uv run --group dev tox run`).
fn stands_before_a_program(before: &[String]) -> bool {
    before.iter().enumerate().all(|(at, word)| {
        is_a_wrapper(word)
            || at
                .checked_sub(1)
                .and_then(|previous| before.get(previous))
                .is_some_and(|previous| previous.starts_with("--"))
    })
}

/// A word without the path it was written with.
fn base_name(word: &str) -> &str {
    word.rsplit('/').next().unwrap_or(word)
}

/// Whether a word before a command's program may stand there: a wrapper, an
/// environment assignment, or a flag of one of those.
fn is_a_wrapper(word: &str) -> bool {
    WRAPPERS.contains(&word)
        || word.starts_with('-')
        || word.contains('=')
        || word == "nix-shell"
        || word == "pipefail"
        || word == "python"
        || word == "python3"
        || word == "set"
}

/// Call a rule in a test with the workflows of the same facts, so a test
/// reads exactly what a scan reads.
#[cfg(test)]
macro_rules! rule_of {
    ($in_test:ident, $rule:ident) => {
        fn $in_test(facts: &RepoFacts) -> Option<Signal> {
            super::$rule(facts, &ReadWorkflows::of(facts))
        }
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ADR-015 D2: a promise is one sentence. Two entries of a list, a heading
    /// and the text under it, or two paragraphs are not one sentence, while a
    /// sentence that the author wrapped over two lines still is.
    #[test]
    fn a_promise_is_one_sentence_however_the_lines_break() {
        for promise in [
            "This project adheres to\nSemantic Versioning",
            "- We follow [Semantic\n  Versioning](https://semver.org)",
            "# Versions\n\nWe follow SemVer (since 1.0)",
            "<b>We follow</b> semver",
            "We follow\n2 rules and semver",
            "We follow\n(mostly) semver",
            "This crate uses **semantic versioning**",
            "We are using semver for all releases",
            "```\nuse x;\n```\nWe follow semver",
        ] {
            assert!(promises_semantic_versioning(promise), "{promise:?}");
        }
        for no_promise in [
            "- use the new parser\n- bump semver to 7",
            "* follow redirects\n* semver 7",
            "1) follow redirects\n2) semver 7",
            "We follow 3 rules\n2. semver",
            "Use yarn\n\nsemver 7",
            "## Use yarn\nsemver 7",
            "| use yarn |\n| semver 7 |",
            "Dependencies we use\nsemver 7, chalk 5",
            "```rust\nuse semver::Version;\n```",
            "Call use semver::Version to parse",
            "Tools that use tags represented by the semver spec",
            "~~~\nwe follow semver\n~~~",
            "We follow the news\n> semver",
            "We follow the news <https://semver.org> daily",
            "We follow ![semver](https://x/semver.svg)",
        ] {
            assert!(!promises_semantic_versioning(no_promise), "{no_promise:?}");
        }
    }

    rule_of!(
        detect_continuous_integration_for,
        detect_continuous_integration
    );
    rule_of!(
        detect_security_supply_chain_for,
        detect_security_supply_chain
    );
    rule_of!(detect_reproducible_builds_for, detect_reproducible_builds);
    rule_of!(detect_semantic_versioning_for, detect_semantic_versioning);
    /// ADR-015 D2: continuous-integration needs BOTH halves — a trigger that
    /// fires on every change AND a step that runs tests. Either half alone
    /// says nothing.
    #[test]
    fn continuous_integration_needs_the_trigger_and_the_test_command() {
        let workflow = |triggers: &str, run: &str| {
            format!("on: {triggers}\njobs:\n  a:\n    steps:\n      - run: {run}\n")
        };
        assert!(detect_continuous_integration_for(&facts_with(
            &[(".github/workflows/ci.yml", &workflow("push", "cargo test"))],
            &[]
        ))
        .is_some());
        assert_eq!(
            detect_continuous_integration_for(&facts_with(
                &[(".github/workflows/ci.yml", &workflow("push", "cargo build"))],
                &[]
            )),
            None,
            "a workflow on every change that runs no test proves nothing"
        );
        assert_eq!(
            detect_continuous_integration_for(&facts_with(
                &[(
                    ".github/workflows/nightly.yml",
                    &workflow("schedule", "cargo test")
                )],
                &[]
            )),
            None,
            "tests run nightly are not tests run on every change"
        );
        // A job that IS a call to a reusable workflow of this same repo
        // counts; a call to a workflow this scan did not read does not.
        let caller = "on: push\njobs:\n  a:\n    uses: ./.github/workflows/tests.yml\n";
        assert!(detect_continuous_integration_for(&facts_with(
            &[
                (".github/workflows/ci.yml", caller),
                (
                    ".github/workflows/tests.yml",
                    &workflow("workflow_call", "cargo test")
                ),
            ],
            &[]
        ))
        .is_some());
        assert_eq!(
            detect_continuous_integration_for(&facts_with(
                &[(".github/workflows/ci.yml", caller)],
                &[]
            )),
            None,
            "a called workflow nobody read may run anything"
        );
    }

    /// ADR-015 D2 (reproducible-builds): the build must fix its timestamps or
    /// COMPARE two builds. A workflow that does neither is silent.
    #[test]
    fn reproducible_builds_needs_the_timestamp_or_the_comparison() {
        assert_eq!(
            detect_reproducible_builds_for(&facts_with(
                &[(
                    ".github/workflows/ci.yml",
                    "on: push\njobs:\n  a:\n    steps:\n      - run: cargo build --locked\n"
                )],
                &[]
            )),
            None,
            "a locked build is a pinned input, not a reproduced output"
        );
        for proof in [
            "on: push\nenv:\n  SOURCE_DATE_EPOCH: '0'\njobs:\n  a:\n    steps:\n      - run: make\n",
            "on: push\njobs:\n  a:\n    steps:\n      - run: diffoscope a b\n",
        ] {
            assert!(
                detect_reproducible_builds_for(&facts_with(
                    &[(".github/workflows/ci.yml", proof)],
                    &[]
                ))
                .is_some(),
                "{proof}"
            );
        }
    }

    /// ADR-015 D2: a release tool must RUN; a file that merely names one does
    /// not release anything.
    #[test]
    fn a_release_tool_counts_only_where_it_runs() {
        for releases in [
            "npx semantic-release",
            "changeset publish",
            "release-please",
        ] {
            assert!(runs_a_release_tool(releases), "{releases}");
        }
        for names_one in [
            "cat release-please-config.json",
            "echo semantic-release",
            "ls changeset",
        ] {
            assert!(!runs_a_release_tool(names_one), "{names_one}");
        }
    }

    /// ADR-015 D2: with the tags in hand the promise may be a sentence, a
    /// release tool's own configuration, or the tool running in a workflow —
    /// and the inference names the file a reader can open (I-SCR-4).
    #[test]
    fn the_promise_may_be_written_configured_or_run() {
        let three = ["v1.0.0", "v1.1.0", "v1.2.0"];
        let promise = "# estuary\n\nThis project follows Semantic Versioning.\n";
        for (files, named) in [
            (vec![("README.md", promise)], "README.md"),
            (
                vec![(".releaserc.yaml", "branches: [main]\n")],
                ".releaserc.yaml",
            ),
            (
                vec![(
                    ".github/workflows/release.yml",
                    "on: push\njobs:\n  a:\n    steps:\n      - uses: googleapis/release-please-action@v4\n",
                )],
                ".github/workflows/release.yml",
            ),
        ] {
            let signal = detect_semantic_versioning_for(&facts_with(&files, &three))
                .unwrap_or_else(|| panic!("{named} promises the policy"));
            assert!(
                signal.source_url.contains(named),
                "the evidence names {named}, not {}",
                signal.source_url
            );
        }
    }

    use crate::file_contents::FileContents;
    use std::collections::BTreeMap;

    fn facts_with(files: &[(&str, &str)], tags: &[&str]) -> RepoFacts {
        RepoFacts {
            source_url: "https://github.com/acme/widget".to_string(),
            default_branch: Some("main".to_string()),
            tags: tags.iter().map(|t| (*t).to_string()).collect(),
            contents: FileContents::Read(
                files
                    .iter()
                    .map(|(path, text)| ((*path).to_string(), (*text).to_string()))
                    .collect::<BTreeMap<_, _>>(),
            ),
            ..Default::default()
        }
    }

    const CI: &str = "name: ci\non:\n  push:\njobs:\n  verify:\n    \
                      runs-on: ubuntu-latest\n    steps:\n      - run: cargo test --locked\n";

    /// ADR-015 D2, Silence: contents that were NOT READ fire no content rule,
    /// whatever the paths say. This is the §7 law `pageIsProved` at the unit
    /// the rules are written in.
    #[test]
    fn contents_that_were_not_read_fire_no_content_rule() {
        let unread = RepoFacts {
            source_url: "https://github.com/acme/widget".to_string(),
            tags: ["v1.0.0", "v1.1.0", "v1.2.0"].map(String::from).to_vec(),
            tree_paths: vec![".github/workflows/ci.yml".to_string()],
            contents: FileContents::NotRead,
            ..Default::default()
        };
        assert_eq!(detect_continuous_integration_for(&unread), None);
        assert_eq!(detect_security_supply_chain_for(&unread), None);
        assert_eq!(detect_reproducible_builds_for(&unread), None);
        assert_eq!(detect_semantic_versioning_for(&unread), None);
        assert_eq!(strict_typescript_config(&unread), None);
    }

    /// ADR-015 D2: the workflow must run on every change AND run a test
    /// command; the signal names the workflow a reader can open.
    #[test]
    fn continuous_integration_names_the_workflow_that_runs_the_tests() {
        let facts = facts_with(&[(".github/workflows/ci.yml", CI)], &[]);
        let signal = detect_continuous_integration_for(&facts).expect("the rule fires");
        assert_eq!(signal.kind, SignalKind::TestRatioOrCiMatrix);
        assert_eq!(
            signal.source_url,
            "https://github.com/acme/widget/blob/main/.github/workflows/ci.yml"
        );
        assert!(signal.value.contains(".github/workflows/ci.yml"));
        // A file outside the workflow folder is not a workflow, whatever it
        // holds.
        let elsewhere = facts_with(&[("ci.yml", CI)], &[]);
        assert_eq!(detect_continuous_integration_for(&elsewhere), None);
    }

    /// ADR-015 D2: devsecops reads what a step RUNS. The I1 rule — a workflow
    /// FILE NAMED for a scanner — is migrated away here: the name alone no
    /// longer fires.
    #[test]
    fn devsecops_reads_the_step_not_the_file_name() {
        let named_only = facts_with(
            &[(
                ".github/workflows/codeql.yml",
                "on: push\njobs:\n  scan:\n    steps:\n      \
                 - run: echo \"we should add codeql one day\"\n",
            )],
            &[],
        );
        assert_eq!(detect_security_supply_chain_for(&named_only), None);
        for runs in [
            "      - uses: github/codeql-action/analyze@v3\n",
            "      - uses: aquasecurity/trivy-action@18f2510ee396bbf400402947b394f2dd8c586769\n",
            "      - run: cargo deny check advisories\n",
        ] {
            let facts = facts_with(
                &[(
                    ".github/workflows/security.yml",
                    &format!("on: push\njobs:\n  scan:\n    steps:\n{runs}"),
                )],
                &[],
            );
            let signal = detect_security_supply_chain_for(&facts)
                .unwrap_or_else(|| panic!("{runs} is a scanner step"));
            assert!(signal
                .source_url
                .ends_with("/.github/workflows/security.yml"));
        }
    }

    /// ADR-015 D2: either half of semantic-versioning alone promises nothing,
    /// and the inference names the file that carries the promise.
    #[test]
    fn semantic_versioning_needs_the_tags_and_the_promise_together() {
        let promise =
            "# estuary\n\nThis project follows [Semantic Versioning](https://semver.org).\n";
        let three = ["v1.0.0", "v1.1.0", "v1.2.0"];
        let both = facts_with(&[("README.md", promise)], &three);
        let signal = detect_semantic_versioning_for(&both).expect("the rule fires");
        assert!(signal.source_url.ends_with("/README.md"), "{signal:?}");
        // Tags alone, promise alone, and a denial.
        assert_eq!(
            detect_semantic_versioning_for(&facts_with(&[("README.md", "# estuary\n")], &three)),
            None
        );
        assert_eq!(
            detect_semantic_versioning_for(&facts_with(&[("README.md", promise)], &["v1.0.0"])),
            None
        );
        assert_eq!(
            detect_semantic_versioning_for(&facts_with(
                &[(
                    "README.md",
                    "# estuary\n\nThis project does not follow semver: releases are dated.\n"
                )],
                &three
            )),
            None
        );
        // A release tool applies the policy without a sentence about it.
        let tooled = facts_with(
            &[(".changeset/config.json", "{\n  \"commit\": false\n}\n")],
            &three,
        );
        assert!(detect_semantic_versioning_for(&tooled)
            .is_some_and(|signal| signal.source_url.ends_with("/.changeset/config.json")));
    }

    /// ADR-015 D2: the promise is read in the sentence it stands in.
    #[test]
    fn a_sentence_that_denies_semver_is_not_a_promise() {
        for promised in [
            "This project follows [Semantic Versioning](https://semver.org).",
            "We adhere to semantic versioning for all public APIs.",
            "Releases comply with SemVer 2.0.0.",
            "This library uses semver.",
        ] {
            assert!(promises_semantic_versioning(promised), "{promised}");
        }
        for denied in [
            "This project does not follow semver: releases are dated.",
            "We don't use semantic versioning; we ship weekly.",
            "Dates instead of semver.",
            "A changelog, but no versions at all.",
            // ADR-015 D2: a reader is told where to read ABOUT SemVer, shown
            // a picture of the word, or told which package was bumped —
            // none of which says what this project's own policy is.
            "See also <https://semver.org> and the Rust book.",
            "![latest SemVer tag](https://img.shields.io/github/v/tag/x?sort=semver)",
            "- bump semver from 7.5.4 to 7.6.0",
            "[semantic versioning]: https://semver.org",
            // A statement that names no policy of this project at all.
            "Versioning: semver. Dates: ISO 8601.",
            "",
        ] {
            assert!(!promises_semantic_versioning(denied), "{denied}");
        }
    }

    /// A known command is matched as whole words, and a target that prepares
    /// a test run is not one that runs it.
    #[test]
    fn a_known_command_is_matched_as_whole_words() {
        for runs_tests in [
            "pnpm test:ci",
            "npm run test-ci",
            "pnpm run test-unit",
            "pnpm -r test",
            "turbo run test",
            "make test-e2e",
            "make check",
            "./gradlew build",
            "./gradlew check --no-daemon",
            "pnpm bazel test //adev/...",
            "cargo test --locked",
            "CARGO TEST",
            "uv run pytest -q",
            "bundle exec rspec spec/",
            "./gradlew test --no-daemon",
            "nix develop -c cargo nextest run",
            // A long option's value stands between the shell and the program.
            "uv run --locked --no-default-groups --group dev tox run",
        ] {
            assert!(runs_a_test(runs_tests), "{runs_tests}");
        }
        assert!(!runs_a_scanner("rmz -f /opt/hostedtoolcache/CodeQL"));
        // A target that PREPARES a test run does not run it: `make
        // test-fixtures` builds what the tests read (ADR-015 D2).
        for prepares in [
            "make test-fixtures",
            "make test-data",
            "make test-deps",
            "make test-setup",
            "npm run test-build",
            "make test-clean",
        ] {
            assert!(!runs_a_test(prepares), "{prepares}");
        }
        for runs_nothing in [
            "cargo build --tests",
            "cp pytest.ini /tmp",
            "ls",
            "cargo testimonial",
            // A path that NAMES a tool is not that tool running (found on the
            // labelled corpus 2026-12-29).
            "rm -rf /opt/hostedtoolcache/go/test",
            // A repo's own script may run anything (ADR-015 §8: own scripts
            // are MISSED, which costs a philosophy, not a false claim).
            "npm run validate",
            "make ci",
            "bash scripts/ci.sh",
            "uv run --no-sync bash scripts/test-cov.sh",
            "make check-limited-abi",
            "npm install",
            "pnpm i --frozen-lockfile",
        ] {
            assert!(!runs_a_test(runs_nothing), "{runs_nothing}");
        }
    }

    /// ADR-015 D2: TypeScript counts only with a strict ROOT tsconfig, and
    /// never from a package's own.
    #[test]
    fn typescript_counts_only_on_a_strict_root_tsconfig() {
        let strict = "{\n  \"compilerOptions\": {\n    \"strict\": true\n  }\n}\n";
        assert_eq!(
            strict_typescript_config(&facts_with(&[("tsconfig.json", strict)], &[])),
            Some("tsconfig.json")
        );
        assert_eq!(
            strict_typescript_config(&facts_with(&[("packages/web/tsconfig.json", strict)], &[])),
            None
        );
        assert_eq!(
            strict_typescript_config(&facts_with(
                &[("tsconfig.json", "{\"compilerOptions\":{\"strict\":false}}")],
                &[]
            )),
            None
        );
    }
}

#[cfg(test)]
mod laws {
    use super::*;

    rule_of!(
        detect_continuous_integration_for,
        detect_continuous_integration
    );
    rule_of!(
        detect_security_supply_chain_for,
        detect_security_supply_chain
    );
    rule_of!(detect_reproducible_builds_for, detect_reproducible_builds);
    rule_of!(detect_semantic_versioning_for, detect_semantic_versioning);
    use crate::file_contents::FileContents;
    use proptest::prelude::*;

    proptest! {
        /// ADR-015 §7 `pageIsProved`: `NotRead` fires no content rule. Over
        /// ARBITRARY paths, tags and topics — the facts a path rule reads —
        /// a scan that read no contents says nothing about what files hold.
        #[test]
        fn not_read_fires_no_content_rule(
            tree_paths in proptest::collection::vec("[A-Za-z0-9_./-]{1,32}", 0..16),
            tags in proptest::collection::vec("[v0-9A-Za-z.@-]{1,16}", 0..8),
            topics in proptest::collection::vec("[a-z-]{1,24}", 0..4),
            branch in proptest::option::of("[a-z]{1,8}"),
        ) {
            let facts = RepoFacts {
                source_url: "https://github.com/acme/widget".to_string(),
                default_branch: branch,
                topics,
                tags,
                tree_paths,
                contents: FileContents::NotRead,
                ..Default::default()
            };
            prop_assert_eq!(detect_continuous_integration_for(&facts), None);
            prop_assert_eq!(detect_security_supply_chain_for(&facts), None);
            prop_assert_eq!(detect_reproducible_builds_for(&facts), None);
            prop_assert_eq!(detect_semantic_versioning_for(&facts), None);
            prop_assert_eq!(strict_typescript_config(&facts), None);
        }

        /// ADR-015 §7: the parsers never panic on arbitrary text. A repo may
        /// commit anything at all, hostile text included, and a file nobody
        /// can read is silence — never a crash, and never a claim.
        #[test]
        fn no_text_a_repo_can_commit_makes_a_parser_panic(text in ".{0,512}") {
            let _ = crate::workflow::Workflow::parse(&text);
            let _ = crate::shell_run::commands_of(&text);
            let _ = crate::tsconfig::is_strict(&text);
            let _ = crate::tsconfig::without_comments(&text);
            let _ = crate::version_tag::is_released_version(&text);
            let _ = crate::version_tag::releases_are_versioned(std::slice::from_ref(&text));
            let _ = crate::yaml_node::Node::parse(&text);
            // A file that holds the text is read by every content rule, and
            // none of them may panic on it either.
            let facts = RepoFacts {
                source_url: "https://github.com/acme/widget".to_string(),
                tags: vec![text.clone()],
                contents: FileContents::Read(std::collections::BTreeMap::from([
                    (".github/workflows/ci.yml".to_string(), text.clone()),
                    ("tsconfig.json".to_string(), text.clone()),
                    ("README.md".to_string(), text.clone()),
                ])),
                ..Default::default()
            };
            let _ = crate::detect_signals(&facts);
        }

        /// The same, over text shaped LIKE a workflow: arbitrary bytes rarely
        /// reach the parser's own structure, and a generator that never
        /// builds a mapping never tests one.
        #[test]
        fn no_workflow_shaped_text_makes_a_parser_panic(
            trigger in "(on|'on'|\"on\"|true|On)",
            value in "(push|\\[push, pull_request\\]|\n  push:\n    branches: \\[main\\]|)",
            body in "(jobs:\n  a:\n    steps:\n      - run: .{0,24}\n|jobs: \\[\\]\n|jobs:\n  a:\n    uses: ./.github/workflows/b.yml\n|)",
        ) {
            let _ = crate::workflow::Workflow::parse(&format!("{trigger}: {value}\n{body}"));
        }
    }
}
