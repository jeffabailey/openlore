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
use crate::workflow::{Workflow, WorkflowAllowance};

/// The root file whose compiler settings decide whether TypeScript counts
/// (ADR-015 D2). A package's own `tsconfig` configures that package.
const ROOT_TSCONFIG: &str = "tsconfig.json";

/// Test commands a workflow step may run (ADR-015 §8: "Test commands are
/// known" is an assumption that fails — a repo with its own script is MISSED,
/// which costs a philosophy, not a false claim).
///
/// Matched as whole words inside one command, so `cargo build && cargo test`
/// runs tests while `cargo testimonial` does not.
///
/// Maven is NOT here: its test phase runs under several goals and is turned
/// off by a flag, so [`runs_the_maven_test_phase`] owns it alone (ADR-015 D2,
/// I2b).
pub const TEST_COMMANDS: [&str; 40] = [
    "blood test",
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
    "playwright test",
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
/// a reader would look (ADR-015 D2, I2b). A project that keeps the policy out
/// of its README writes it where a releaser reads.
const PROMISE_STEMS: [&str; 7] = [
    "readme",
    "contributing",
    "changelog",
    "versioning",
    "releasing",
    "release",
    "releases",
];

/// Words that make a sentence about SemVer a DENIAL (ADR-015 D2: "a sentence
/// that denies it does not count").
const DENIALS: [&str; 18] = [
    "no longer",
    "stopped",
    "stop following",
    "not adhere",
    "not comply",
    "not semver",
    "not semantic",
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

/// Words that make a sentence a REPORT, a PLAN or an OPTION rather than the
/// policy the project keeps today: a policy document that says what people
/// assume, or what a future major version will do, has not promised it
/// (ADR-015 D2, found on the labelled corpus 2026-12-30).
const HEDGES: [&str; 19] = [
    "assume",
    "assumes",
    "assumed",
    "assuming",
    "will",
    "would",
    "should",
    "may",
    "might",
    "propose",
    "proposed",
    "plan",
    "plans",
    "if",
    "recommend",
    "recommends",
    "recommended",
    "suggest",
    "encourage",
];

/// The policy words whose BARE form is also an instruction (`follow semver`),
/// which states nothing about this project unless a subject stands before it.
const BARE_POLICY_WORDS: [&str; 4] = ["follow", "adhere", "comply", "respect"];

/// How a project SAYS the policy is its own (ADR-015 D2). A link, a badge or
/// a package name names SemVer without promising anything, so the promise is
/// a sentence that states the project keeps it (found in review, 2026-12-29).
/// "Respects" says the same as "follows" (I2b).
const POLICY_WORDS: [&str; 12] = [
    "follows",
    "follow",
    "following",
    "adheres",
    "adhere",
    "adhering",
    "complies",
    "comply",
    "compliant",
    "respects",
    "respect",
    "respecting",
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
    let holds_tests = holds_tests(facts);
    // Asked ONCE per workflow: many jobs may call the same one, and each file
    // is up to 100,000 bytes a stranger wrote (found in review, 2026-12-30).
    let testing: Vec<&str> = read
        .read
        .iter()
        .filter(|(_, workflow)| {
            workflow.runs_a_command(|command| {
                runs_a_test(command) && (holds_tests || !only_builds_through_the_tests(command))
            })
        })
        .map(|(path, _)| *path)
        .collect();
    let path = read.find_at(|path, workflow| {
        workflow.runs_on_every_change()
            && (testing.contains(&path)
                // A job may BE a call to a reusable workflow of this same
                // repo: the caller carries the trigger, the called file
                // carries the commands, and both were read (ADR-015 D3). One
                // level only — a call this scan did not read stays silent.
                || workflow
                    .calls_in_this_repo()
                    .any(|called| testing.contains(&called)))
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

/// The `tsconfig` that earns TypeScript its place among the statically typed
/// languages, when the repo commits one and its compiler is strict (ADR-015
/// D2, I2 + I2b). The path is the file that SETS `strict` — the root
/// `tsconfig` itself, or the shared base it extends, which is the file a
/// reader must open to check the rule.
///
/// `None` means TypeScript does not count — including when the file, or a base
/// that could decide the setting, was never read: that is silence, not laxity.
pub fn strict_typescript_config(facts: &RepoFacts) -> Option<String> {
    match tsconfig::strictness(&facts.contents, ROOT_TSCONFIG) {
        tsconfig::Strictness::On(path) => Some(path),
        tsconfig::Strictness::Off | tsconfig::Strictness::Unset | tsconfig::Strictness::Unknown => {
            None
        }
    }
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
    blocks(&text.to_lowercase()).iter().any(|block| {
        stated(block)
            .split_inclusive(['.', '!', '?', ';'])
            // A question promises nothing, whatever its answer is.
            .filter(|sentence| !sentence.ends_with('?'))
            .any(is_a_promise)
    })
}

/// Whether one lowercased sentence promises SemVer: it names the policy, says
/// that the project keeps it NOW, and does not deny it (ADR-015 D2). PURE.
fn is_a_promise(sentence: &str) -> bool {
    SEMVER_MENTIONS
        .iter()
        .any(|mention| sentence.contains(mention))
        && (states_the_policy(sentence) || uses_the_policy(sentence))
        && !DENIALS.iter().any(|denial| sentence.contains(denial))
        && !is_hedged(sentence)
}

/// Whether a sentence hedges the policy it names: a hedge counts up to the end
/// of the clause that names it. What comes after ("follows semver, so a minor
/// release may add features") explains the promise and does not weaken it. PURE.
fn is_hedged(sentence: &str) -> bool {
    let named_at = SEMVER_MENTIONS
        .iter()
        .filter_map(|mention| sentence.find(mention))
        .min()
        .unwrap_or(0);
    let clause_end = [",", " and ", " but ", " so ", ":"]
        .iter()
        .filter_map(|mark| sentence[named_at..].find(mark))
        .min()
        .map_or(sentence.len(), |end| named_at + end);
    // A clause with a subject of its own stands alone; "we plan, eventually,
    // to follow semver" does not.
    let clause_start = sentence[..named_at]
        .rfind(',')
        .map(|comma| comma + 1)
        .filter(|start| names_a_subject(&words_of(&sentence[*start..named_at])))
        .unwrap_or(0);
    words_of(&sentence[clause_start..clause_end])
        .iter()
        .any(|word| HEDGES.contains(word))
}

/// Who may keep a project's policy: the people of it, or the project itself.
const SUBJECTS: [&str; 16] = [
    "we",
    "i",
    "project",
    "library",
    "package",
    "packages",
    "crate",
    "crates",
    "module",
    "modules",
    "release",
    "releases",
    "version",
    "versions",
    "tags",
    "maintainers",
];

/// Whether any of `words` names who keeps the policy. PURE.
fn names_a_subject(words: &[&str]) -> bool {
    words.iter().any(|word| SUBJECTS.contains(word))
}

/// Whether a sentence STATES that the project keeps the policy (ADR-015 D2).
/// PURE.
///
/// A bare `follow semver` with nobody named before it is an INSTRUCTION or an option under
/// discussion, not a statement about this project: a release policy that
/// weighs "Follow semver. Bump major versions frequently" against other
/// options promises nothing (found on the labelled corpus, 2026-12-30). An
/// inflected form (`follows`, `adheres`) states something wherever it stands.
fn states_the_policy(sentence: &str) -> bool {
    let words = words_of(sentence);
    words.iter().enumerate().any(|(at, word)| {
        POLICY_WORDS.contains(word)
            && (!BARE_POLICY_WORDS.contains(word) || names_a_subject(&words[..at]))
    })
}

/// The words of a sentence, as whole words.
fn words_of(sentence: &str) -> Vec<&str> {
    sentence
        .split(|letter: char| !letter.is_ascii_alphanumeric())
        .filter(|word| !word.is_empty())
        .collect()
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
pub struct ReadWorkflows<'a> {
    read: Vec<(&'a str, Workflow)>,
    /// Whether a limit left some workflow evidence unread (ADR-015 D3, I2c).
    evidence_unread: bool,
}

impl<'a> ReadWorkflows<'a> {
    /// Parse the workflows whose contents were READ, in path order, each as a
    /// runner reads it. A workflow that was not read is not here, and a file
    /// that is not a workflow does not become one (ADR-015 D2, Silence).
    pub fn of(facts: &'a RepoFacts) -> ReadWorkflows<'a> {
        // ADR-015 D3, I2c: ONE allowance for the whole set, spent in path
        // order. A repository may send 32 workflow files, and the reader
        // keeps them all at once, so a per-file limit would let the set hold
        // 32 times a file's limit. What is held is now a small constant,
        // whatever the files hold, while an honest repository at the
        // download limit is still read in full.
        let mut allowance = WorkflowAllowance::for_one_repo();
        let read: Vec<(&str, Workflow)> = facts
            .contents
            .paths()
            .filter(|path| crate::is_a_workflow_path(path))
            .filter_map(|path| {
                let text = facts.contents.text_at(path)?;
                Some((path, Workflow::parse_within(text, &mut allowance)?))
            })
            .collect();
        ReadWorkflows {
            evidence_unread: allowance.evidence_unread(),
            read,
        }
    }

    /// Whether a limit left some workflow evidence unread: a file the
    /// allowance or the parser's own budget refused, or an expansion that was
    /// not done (ADR-015 D3, I2c).
    ///
    /// The scan then read less than the rules wanted, so the harvest is
    /// `ContentsCutShort` and no waiting suggestion is withdrawn (ADR-015 D4).
    #[must_use]
    pub fn evidence_unread(&self) -> bool {
        self.evidence_unread
    }

    /// How many workflows of this repository were read.
    #[must_use]
    pub fn len(&self) -> usize {
        self.read.len()
    }

    /// Whether none was read at all.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.read.is_empty()
    }

    /// How many bytes of file text this whole SET holds (ADR-015 D3, I2c):
    /// the figure one repo's allowance is spent in.
    #[must_use]
    pub fn retained_bytes(&self) -> usize {
        self.read
            .iter()
            .map(|(path, workflow)| path.len() + workflow.retained_bytes())
            .sum()
    }

    /// The first workflow `admits`, with the path a reader can open.
    fn find(&self, admits: impl Fn(&Workflow) -> bool) -> Option<&'a str> {
        self.find_at(|_, workflow| admits(workflow))
    }

    /// [`find`](Self::find), for a rule that also asks WHICH workflow it is.
    fn find_at(&self, admits: impl Fn(&str, &Workflow) -> bool) -> Option<&'a str> {
        self.read
            .iter()
            .find(|(path, workflow)| admits(path, workflow))
            .map(|(path, _)| *path)
    }
}

/// Package runners and build tools that run a repo's OWN named script or
/// target (ADR-015 D2, I2b). What they run is the name that follows them, so
/// `pnpm test:ci`, `npm run test-ci`, `nub run test` and `make test-e2e` run
/// tests while `npm run validate` and `make ci` may run anything and stay
/// silent.
const SCRIPT_RUNNERS: [&str; 17] = [
    "npm", "pnpm", "yarn", "bun", "deno", "turbo", "nx", "make", "gradle", "gradlew", "just",
    "task", "mise", "nub", "composer", "hatch", "pdm",
];

/// Maven, and the wrapper a repo commits beside it (ADR-015 D2, I2b).
const MAVEN: [&str; 2] = ["mvn", "mvnw"];

/// Gradle, and the wrapper a repo commits beside it.
const GRADLE: [&str; 2] = ["gradle", "gradlew"];

/// Maven goals that RUN the tests: `test` and `verify` run the test phase,
/// and `package`, `install` and `deploy` each run every phase before them,
/// `test` among them (ADR-015 D2, I2b).
const MAVEN_TEST_GOALS: [&str; 5] = ["test", "verify", "package", "install", "deploy"];

/// How a build is told to SKIP its tests (ADR-015 D2, I2b). A command that
/// carries one of these runs the build without the suite, so it proves no
/// continuous integration at all.
const SKIP_FLAGS: [&str; 2] = ["-dskiptests", "-dmaven.test.skip"];

/// Long options that take their value as the NEXT word (`uv run --with
/// pytest …`). That value is an argument of the WRAPPER, never the program it
/// starts: `uv run --with pytest python app.py` runs `python`, and a rule that
/// read `pytest` there would claim a test run nobody started (ADR-015 D2,
/// I2b). Any other `--flag` carries its own value or none, so the word after
/// it may well be the program.
const VALUE_OPTIONS: [&str; 11] = [
    "--with",
    "--group",
    "--only-group",
    "--no-group",
    "--extra",
    "--python",
    "--directory",
    "--project",
    "--package",
    "--env-file",
    "--index",
];

/// File extensions a repo's own script is committed with, for a script run
/// without a path (`python runtests.py`).
const SCRIPT_EXTENSIONS: [&str; 7] = ["sh", "bash", "zsh", "py", "rb", "pl", "ps1"];

/// WHOLE names of a repo's own script that say the script runs the tests
/// (ADR-015 D2, I2b). A closed, short list matched against the whole stem,
/// never "contains test": `multissltests.py` tests SSL versions of something,
/// `test-container.rb` builds one, `setup-tests.sh` and `install_test_deps.sh`
/// PREPARE a run, and `test-cov.sh` may measure anything — none of them says,
/// by its name alone, that running it runs the suite.
const TEST_SCRIPT_NAMES: [&str; 10] = [
    "test",
    "tests",
    "runtest",
    "runtests",
    "run-test",
    "run-tests",
    "run_test",
    "run_tests",
    "test-all",
    "test_all",
];

/// Words that make a target PREPARE a test run rather than run it: `make
/// test-fixtures` builds what the tests read, and building inputs is not
/// running a suite (found in review, 2026-12-29).
const PREPARATION_WORDS: [&str; 6] = ["fixture", "data", "deps", "setup", "build", "clean"];

/// Runners whose plain `check` runs the suite, by their own convention. For
/// everyone else it checks types or style (`deno check`, `npm run check`).
const CHECK_RUNS_THE_TESTS: [&str; 3] = ["make", "gradle", "gradlew"];

/// Package manager commands whose arguments name PACKAGES, so none of them
/// names a task: `npm install testcafe` runs no tests (ADR-015 D2).
const PACKAGE_COMMANDS: [&str; 18] = [
    "install",
    "i",
    "ci",
    "add",
    "remove",
    "rm",
    "uninstall",
    "update",
    "upgrade",
    "up",
    "require",
    "link",
    "dlx",
    "create",
    "init",
    "global",
    "why",
    "publish",
];

/// Options of a runner that take a folder, a module, a profile or a file as
/// the NEXT word, which names no task: `make -C tests all` works in `tests`.
const RUNNER_VALUE_OPTIONS: [&str; 20] = [
    "-c",
    "-f",
    "-w",
    "-p",
    "-pl",
    "-rf",
    "--prefix",
    "--dir",
    "--cwd",
    "--filter",
    "--workspace",
    "--directory",
    "--file",
    "--projects",
    "--project",
    "--project-dir",
    "--activate-profiles",
    "--settings",
    "--scope",
    "--env",
];

/// The words after the program at `program` that may name a task or a goal:
/// no option, and no value of one. PURE.
fn tasks_after(words: &[String], program: usize) -> impl Iterator<Item = &str> {
    (program + 1..words.len())
        .filter(|at| !words[*at].starts_with('-'))
        .filter(|at| !RUNNER_VALUE_OPTIONS.contains(&words[*at - 1].as_str()))
        .map(|at| words[at].as_str())
}

/// Script or target names that RUN tests: `test`, `tests`, `test:ci`,
/// `test-unit`. A longer word (`testimonials`) is another word.
fn names_a_test_task(word: &str) -> bool {
    word.strip_prefix("test")
        .map(|rest| rest.strip_prefix('s').unwrap_or(rest))
        // `test.ts` and `tests.html` are files.
        .is_some_and(|rest| !rest.starts_with(|c: char| c.is_alphanumeric() || c == '.'))
        && !PREPARATION_WORDS
            .iter()
            .any(|preparation| word.contains(preparation))
}

/// Whether a command runs one of the known test commands, a runner's own test
/// target, Maven's test phase, or a script of the repo whose whole name says
/// it runs the tests (ADR-015 D2, I2b).
///
/// A build told to SKIP its tests runs none of them, whatever else it names.
fn runs_a_test(command: &str) -> bool {
    if skips_the_tests(command) {
        return false;
    }
    let words = program_words(command);
    runs_one_of(&words, &TEST_COMMANDS)
        || runs_a_test_task(command)
        || runs_the_maven_test_phase(command)
        || runs_a_test_script(command)
}

/// Options that make a test command build, list or explain, and run nothing.
const RUNS_NOTHING: [&str; 4] = ["--no-run", "--collect-only", "--version", "--help"];

/// Whether a command tells its program to skip the tests (ADR-015 D2, I2b):
/// Maven's `-DskipTests` or `-Dmaven.test.skip`, or Gradle's `-x test` for the
/// whole build or one project of it. Each flag is read only for the program
/// that has it: pytest's `-x` stops at the first failure. A flag in quotes is
/// the same flag. PURE.
fn skips_the_tests(command: &str) -> bool {
    let words = program_words(command);
    if words
        .iter()
        .any(|word| RUNS_NOTHING.contains(&word.as_str()))
    {
        return true;
    }
    let Some(program) = program_at(&words) else {
        return false;
    };
    let unquoted = |word: &str| word.replace(['"', '\''], "");
    let options = words[program + 1..].iter().map(|word| unquoted(word));
    if MAVEN.contains(&words[program].as_str()) {
        return options
            .into_iter()
            .any(|word| SKIP_FLAGS.iter().any(|flag| word.starts_with(flag)));
    }
    if !GRADLE.contains(&words[program].as_str()) {
        return false;
    }
    let is_the_suite = |task: &str| {
        let task = task.rsplit(':').next().unwrap_or(task);
        names_a_test_task(task) || task == "check"
    };
    let options: Vec<String> = options.collect();
    options.iter().enumerate().any(|(at, word)| {
        let excluded = match word.as_str() {
            "-x" | "--exclude-task" => options.get(at + 1).map(String::as_str),
            _ => word.strip_prefix("--exclude-task="),
        };
        excluded.is_some_and(is_the_suite)
    })
}

/// Whether `command` runs the tests only ON ITS WAY: a Maven or Gradle build
/// whose tasks do not name them. It proves a test run only in a repo that
/// holds tests (ADR-015 D2, I2b). PURE.
fn only_builds_through_the_tests(command: &str) -> bool {
    let words = program_words(command);
    program_at(&words).is_some_and(|program| {
        let runner = words[program].as_str();
        (MAVEN.contains(&runner) || GRADLE.contains(&runner))
            && !tasks_after(&words, program)
                .any(|task| names_a_test_task(task.rsplit(':').next().unwrap_or(task)))
    })
}

/// Whether the file list holds a folder of tests: `src/test`, `commonTest`,
/// `integration-tests`. `latest` is not one. PURE.
fn holds_tests(facts: &RepoFacts) -> bool {
    facts.tree_paths.iter().any(|path| {
        crate::repo_path::directories(path).iter().any(|folder| {
            let lowercase = folder.to_lowercase();
            matches!(lowercase.as_str(), "test" | "tests")
                || folder.ends_with("Test")
                || folder.ends_with("Tests")
                || lowercase.ends_with("-test")
                || lowercase.ends_with("-tests")
                || lowercase.ends_with("_test")
                || lowercase.ends_with("_tests")
        })
    })
}

/// Whether `command` runs Maven on a goal that RUNS the test phase (ADR-015
/// D2, I2b). PURE.
fn runs_the_maven_test_phase(command: &str) -> bool {
    let words = program_words(command);
    let Some(at) = program_at(&words) else {
        return false;
    };
    MAVEN.contains(&words[at].as_str())
        && tasks_after(&words, at).any(|goal| MAVEN_TEST_GOALS.contains(&goal))
}

/// Whether `command` runs a script OF THIS REPO whose whole name says it runs
/// the tests (ADR-015 D2, I2b). PURE.
///
/// The script must be the PROGRAM the command starts: `shellcheck
/// scripts/test.sh` and `chmod +x scripts/test.sh` read and change the script,
/// they do not run it. And it must be a file of the repo — written with a path
/// (`./runtest`, `scripts/test.sh`) or with a script's extension (`python
/// runtests.py`) — so the shell's own `test` builtin, which compares two
/// strings, is not a suite.
fn runs_a_test_script(command: &str) -> bool {
    let words = program_words(command);
    let Some(at) = program_at(&words) else {
        return false;
    };
    let written = command.split_whitespace().nth(at).unwrap_or_default();
    let name = &words[at];
    let (stem, extension) = name
        .rsplit_once('.')
        .map_or((name.as_str(), ""), |(stem, extension)| (stem, extension));
    TEST_SCRIPT_NAMES.contains(&stem)
        && (written.contains('/') || SCRIPT_EXTENSIONS.contains(&extension))
}

/// Where the program a command starts stands among its words: the first word
/// that is not a wrapper, an assignment, a flag or a long option's value.
/// PURE.
fn program_at(words: &[String]) -> Option<usize> {
    (0..words.len()).find(|at| !stands_before_a_program(&words[..=*at]))
}

/// Whether `command` is a known runner running a task that names tests
/// (ADR-015 D2). PURE.
///
/// Gradle's `build` counts too, and only Gradle's: its `build` task depends on
/// `check`, which runs the test tasks. Nobody else's `build` does.
fn runs_a_test_task(command: &str) -> bool {
    let words = program_words(command);
    let Some(program) = program_at(&words) else {
        return false;
    };
    let runner = words[program].as_str();
    if !SCRIPT_RUNNERS.contains(&runner) {
        return false;
    }
    let builds_through_check = GRADLE.contains(&runner);
    let checks_the_suite = CHECK_RUNS_THE_TESTS.contains(&runner);
    if tasks_after(&words, program)
        .next()
        .is_some_and(|first| PACKAGE_COMMANDS.contains(&first))
        && !checks_the_suite
    {
        return false;
    }
    let runs = tasks_after(&words, program).any(|word| {
        // Gradle names the task of one project `:app:test`.
        let word = match builds_through_check {
            true => word.rsplit(':').next().unwrap_or(word),
            false => word,
        };
        names_a_test_task(word)
            || (checks_the_suite && word == "check")
            || (builds_through_check && word == "build")
    });
    runs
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
            words[at..at + wanted.len()] == wanted[..]
                && stands_before_a_program(&words[..at])
                && !is_a_value_of_an_option(words, at)
        })
    })
}

/// Whether every word of `before` may stand between the shell and the program
/// it runs: a wrapper, an assignment, a flag, or the VALUE a long option takes
/// (`uv run --group dev tox run`).
fn stands_before_a_program(before: &[String]) -> bool {
    before
        .iter()
        .enumerate()
        .all(|(at, word)| is_a_wrapper(word) || is_a_value_of_an_option(before, at))
}

/// Whether the word at `at` is the VALUE a long option before it takes, and so
/// an argument rather than the program the command starts (ADR-015 D2, I2b).
/// PURE.
fn is_a_value_of_an_option(words: &[String], at: usize) -> bool {
    at.checked_sub(1)
        .and_then(|previous| words.get(previous))
        .is_some_and(|previous| VALUE_OPTIONS.contains(&previous.as_str()))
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
        || word == "bash"
        || word == "sh"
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
    use crate::workflow::WORKFLOW_SET_BYTES;

    /// The size of one repo's whole workflow set, for the tests below and for
    /// the measurement of I2c: a file of `scalar_bytes` of text, repeated
    /// through aliases into `references` environment entries, which is what a
    /// crafted repository sends.
    pub(super) fn aliased_workflow(scalar_bytes: usize, references: usize) -> String {
        let mut text = String::from("on: push\nenv:\n  BIG: &big \"");
        text.push_str(&"A".repeat(scalar_bytes));
        text.push_str("\"\n");
        for i in 0..references {
            text.push_str(&format!("  E{i}: *big\n"));
        }
        text.push_str("jobs:\n  build:\n    steps:\n      - run: cargo test\n");
        text
    }

    /// ADR-015 D3 / I2c: the limits are the WHOLE SET's, not each file's. A
    /// repository may send 32 workflow files; each one of them may replay its
    /// aliases up to a document's limit, so a per-file limit lets the set hold
    /// 32 times that — tens of megabytes in a 192 MB container. One allowance
    /// for the set keeps the retained size a small constant, whatever the
    /// files hold.
    #[test]
    fn the_workflows_of_one_repo_are_held_within_one_allowance() {
        // The worst case of the review: 60 KB of source, replayed by its
        // aliases into about 1.9 MB of environment text, in every file.
        let crafted = aliased_workflow(60_000, 30);
        let paths: Vec<String> = (0..32)
            .map(|i| format!(".github/workflows/w{i:02}.yml"))
            .collect();
        let files: Vec<(&str, &str)> = paths
            .iter()
            .map(|path| (path.as_str(), crafted.as_str()))
            .collect();
        let facts = facts_with(&files, &[]);

        let held = ReadWorkflows::of(&facts).retained_bytes();

        assert!(
            held <= WORKFLOW_SET_BYTES,
            "32 crafted workflow files hold {held} bytes, past the {WORKFLOW_SET_BYTES} \
             bytes one repository's workflows may hold (ADR-015 D3, I2c)"
        );
    }

    /// The figure the memory tests compare with the allowance counts every
    /// text a workflow keeps, once. A count that left one out would let those
    /// tests pass while the set holds more.
    #[test]
    fn what_a_set_holds_is_every_text_it_keeps() {
        let text = "on: push\nenv: {A: bb}\njobs:\n  one:\n    env: {C: ddd}\n    steps:\n      \
                    - uses: a/b@v1\n        env: {E: ffff}\n      - run: cargo test\n  two:\n    \
                    uses: ./.github/workflows/w.yml\n";
        let path = ".github/workflows/ci.yml";
        let facts = facts_with(&[(path, text)], &[]);
        let read = ReadWorkflows::of(&facts);

        assert!(!read.is_empty());
        let kept = [
            path,
            "push",
            "A",
            "bb",
            "C",
            "ddd",
            "a/b@v1",
            "E",
            "ffff",
            "cargo test",
            "./.github/workflows/w.yml",
        ];
        assert_eq!(
            read.retained_bytes(),
            kept.iter().map(|text| text.len()).sum::<usize>()
        );

        assert!(ReadWorkflows::of(&facts_with(&[], &[])).is_empty());
        assert_eq!(WORKFLOW_SET_BYTES, 3_600_000, "ADR-015 D3");
    }

    /// ADR-015 D3/D4, I2c: a workflow a LIMIT left out is not silence — the
    /// rules wanted that file and did not get it, so the set says so and the
    /// harvest is cut short. A file that is malformed, or that is no workflow
    /// at all, said everything it has to say, and the set stays quiet (found
    /// in review, 2027-01-01).
    #[test]
    fn the_set_says_when_a_limit_left_workflow_evidence_unread() {
        let crafted = aliased_workflow(60_000, 30);
        let paths: Vec<String> = (0..32)
            .map(|i| format!(".github/workflows/w{i:02}.yml"))
            .collect();
        let crafted_files: Vec<(&str, &str)> = paths
            .iter()
            .map(|path| (path.as_str(), crafted.as_str()))
            .collect();
        let crafted_facts = facts_with(&crafted_files, &[]);
        let read = ReadWorkflows::of(&crafted_facts);
        assert!(read.len() < 32, "{} of 32 files fit", read.len());
        assert!(
            read.evidence_unread(),
            "the files the allowance refused are evidence the rules wanted"
        );

        let honest = "on: push\njobs:\n  b:\n    steps:\n      - run: cargo test\n";
        let quiet_facts = facts_with(
            &[
                (".github/workflows/ci.yml", honest),
                (".github/workflows/notes.yml", "title: release notes\n"),
                (".github/workflows/typo.yml", "on: \"push\njobs: [\n"),
            ],
            &[],
        );
        let quiet = ReadWorkflows::of(&quiet_facts);
        assert_eq!(quiet.len(), 1, "only the workflow is a workflow");
        assert!(
            !quiet.evidence_unread(),
            "a file that is malformed, or no workflow at all, is silence"
        );
    }

    /// The same allowance does not turn an HONEST repository away: a set of
    /// plain files at the download limit (2 MB, no aliases) is read in full,
    /// every file of it.
    #[test]
    fn an_honest_repository_at_the_download_limit_is_read_in_full() {
        let plain = |n: usize| {
            format!(
                "on: push\njobs:\n  build:\n    steps:\n{}",
                (0..n)
                    .map(|i| format!("      - run: cargo test --test t{i}\n"))
                    .collect::<String>()
            )
        };
        // 32 files of about 62 KB: 2 MB of text, the whole download limit.
        let text = plain(1_600);
        let paths: Vec<String> = (0..32)
            .map(|i| format!(".github/workflows/w{i:02}.yml"))
            .collect();
        let files: Vec<(&str, &str)> = paths
            .iter()
            .map(|path| (path.as_str(), text.as_str()))
            .collect();
        let facts = facts_with(&files, &[]);

        let read = ReadWorkflows::of(&facts);

        assert_eq!(
            read.len(),
            32,
            "every honest workflow of a repository at the download limit is read"
        );
        assert!(
            read.read
                .iter()
                .all(|(_, workflow)| workflow.jobs.iter().all(|job| job.steps.len() == 256)),
            "and each is read as far as a workflow is read at all"
        );
    }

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
        assert!(
            detect_continuous_integration_for(&facts_with(
                &[(
                    ".github/workflows/ci.yml",
                    &workflow("schedule", "blood test")
                )],
                &[]
            ))
            .is_some(),
            "a scheduled workflow that runs tests counts (ADR-015 D2, I2c)"
        );
        assert_eq!(
            detect_continuous_integration_for(&facts_with(
                &[(
                    ".github/workflows/manual.yml",
                    &workflow("workflow_dispatch", "cargo test")
                )],
                &[]
            )),
            None,
            "a workflow run only by hand does not prove continuous integration"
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

    /// ADR-015 D2 I2b: the promise may stand in the document a releaser
    /// reads, and "respects" says what "follows" says. A heading that merely
    /// NAMES the policy promises nothing, and neither does a document that
    /// reports what people assume or what a later version will do.
    #[test]
    fn a_release_document_may_carry_the_promise() {
        let three = ["v1.0.0", "v1.1.0", "v1.2.0"];
        for named in ["VERSIONING.md", "RELEASING.md", "RELEASE.md", "RELEASES"] {
            let facts = facts_with(
                &[(
                    named,
                    "# Versioning\n\nThis project respects Semantic Versioning.\n",
                )],
                &three,
            );
            let signal = detect_semantic_versioning_for(&facts)
                .unwrap_or_else(|| panic!("{named} states the policy"));
            assert!(
                signal.source_url.ends_with(&format!("/{named}")),
                "the evidence names {named}, not {}",
                signal.source_url
            );
        }
        for silent in [
            // A heading alone names the policy and states nothing.
            "# Semantic Versioning\n",
            "## Versioning\n\nReleases are dated.\n",
            // What people ASSUME, what a later version WILL do, and an option
            // a policy weighs are not the policy this project keeps.
            "Many folks assume that the CLI follows semantic versioning.\n",
            "At a future major version, the library will follow semantic versioning.\n",
            "- Follow semver. Bump major versions frequently.\n",
            "The CLI should follow semver one day.\n",
        ] {
            assert_eq!(
                detect_semantic_versioning_for(&facts_with(&[("VERSIONING.md", silent)], &three)),
                None,
                "{silent:?}"
            );
        }
    }

    /// ADR-015 D2: the promise is read in the sentence it stands in.
    #[test]
    fn a_sentence_that_denies_semver_is_not_a_promise() {
        for promised in [
            "This project follows [Semantic Versioning](https://semver.org).",
            "We adhere to semantic versioning for all public APIs.",
            "Releases comply with SemVer 2.0.0.",
            "This library uses semver.",
            // What follows the promise does not take it back.
            "This project follows Semantic Versioning and will continue to do so.",
            "We follow semver, so a minor release may add features.",
            "We always follow semver.",
            // A hedge in another clause is about something else.
            "If you depend on this crate, we follow semantic versioning.",
            "Because the API may change, this project follows Semantic Versioning.",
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
            // It stopped, it asks, or it tells somebody else what to do.
            "We no longer follow semantic versioning.",
            "We stopped following semver in 2024.",
            "This project is not semver compliant.",
            "### Does this project follow SemVer?\n\nNo.",
            "We recommend following Semantic Versioning for your plugins.",
            "If you follow semver, pin the major version.",
            "1. Follow semantic versioning when choosing the version.",
            "Please follow semver.",
            "Step 1: Follow semantic versioning when choosing the version.",
            "First, follow semver.",
            "If you cut a release, follow semver.",
            "We plan, eventually, to follow semver.",
            "Always follow semver.",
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
            "npx playwright test",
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

    /// ADR-015 D2 I2b: the root `tsconfig` may inherit `strict` from a shared
    /// base of the same repo that this scan READ, and the evidence names the
    /// file that SETS it. A base nobody read decides nothing.
    #[test]
    fn typescript_counts_on_a_strict_base_the_root_extends() {
        let extends = "{\n  \"extends\": \"./.configs/tsconfig.base.json\"\n}\n";
        let strict = "{\n  \"compilerOptions\": {\n    \"strict\": true\n  }\n}\n";
        assert_eq!(
            strict_typescript_config(&facts_with(
                &[
                    ("tsconfig.json", extends),
                    (".configs/tsconfig.base.json", strict),
                ],
                &[]
            )),
            Some(".configs/tsconfig.base.json".to_string()),
            "the link opens the file that sets strict"
        );
        // A base that was not read, and a base from a package, each leave the
        // setting undecided — which is silence (ADR-015 D2, Silence).
        for unread in [
            extends,
            "{\n  \"extends\": \"@tsconfig/strictest/tsconfig.json\"\n}\n",
        ] {
            assert_eq!(
                strict_typescript_config(&facts_with(&[("tsconfig.json", unread)], &[])),
                None,
                "{unread}"
            );
        }
        // The root's OWN setting is nearer than the base's.
        assert_eq!(
            strict_typescript_config(&facts_with(
                &[
                    (
                        "tsconfig.json",
                        "{\"extends\": \"./tsconfig.base.json\", \
                         \"compilerOptions\": {\"strict\": false}}"
                    ),
                    ("tsconfig.base.json", strict),
                ],
                &[]
            )),
            None
        );
    }

    /// ADR-015 D2 I2b: more task runners run a repo's own test task, and
    /// Maven's `package`, `install` and `deploy` run the test phase — unless
    /// the command tells the build to skip the tests.
    #[test]
    fn more_runners_and_mavens_phases_run_the_tests_unless_they_are_skipped() {
        for runs_tests in [
            "nub run test",
            "just test",
            "task test",
            "mise run test",
            "composer test",
            "hatch run test",
            "pdm run test",
            "mvn test",
            "mvn verify",
            "mvn -B package",
            "mvn install",
            "./mvnw deploy",
            "mvn -pl core verify",
            // `-x` is Gradle's word for a skip, and nobody else's.
            "pytest -x tests",
            "pytest -x -k foo tests",
        ] {
            assert!(runs_a_test(runs_tests), "{runs_tests}");
        }
        for runs_no_tests in [
            // A build told to skip its tests runs none of them.
            "mvn -DskipTests package",
            "mvn package -DskipTests=true",
            "mvn install -Dmaven.test.skip=true",
            "./gradlew build -x test",
            "./gradlew -x test check",
            // A goal that runs no test phase, and a task that names no tests.
            "mvn clean",
            "mvn -B compile",
            "just build",
            "task lint",
            "composer install",
            // A quoted flag is the same flag, and Gradle has a long form.
            "mvn install \"-DskipTests\"",
            "mvn install '-Dmaven.test.skip=true'",
            "./gradlew build --exclude-task test",
            "./gradlew build --exclude-task=test",
            "./gradlew build -x check",
            "./gradlew --no-daemon build -x test",
            "./gradlew build -x :app:test",
            "./gradlew build -x ':server:test' -x :client:test",
            // The value of an option names a module, a profile or a file.
            "mvn compile -pl test",
            "mvn -P deploy site",
        ] {
            assert!(!runs_a_test(runs_no_tests), "{runs_no_tests}");
        }
    }

    /// ADR-015 D2 I2b: a build that runs the tests on its way proves nothing
    /// in a repo that holds none; a command that names the tests does.
    #[test]
    fn a_build_runs_the_tests_only_where_the_repo_holds_some() {
        let fires = |command: &str, paths: &[&str]| {
            let workflow = CI.replace("cargo test --locked", command);
            let facts = RepoFacts {
                tree_paths: paths.iter().map(|p| (*p).to_string()).collect(),
                ..facts_with(&[(".github/workflows/ci.yml", &workflow)], &[])
            };
            detect_continuous_integration_for(&facts).is_some()
        };
        for build in [
            "mvn -B package",
            "mvn verify",
            "./gradlew build",
            "gradle check",
        ] {
            assert!(!fires(build, &["src/main/java/App.java"]), "{build}");
            assert!(
                !fires(
                    build,
                    &[
                        "docs/testing/test.md",
                        "testdata/a.json",
                        "src/latest/App.java"
                    ]
                ),
                "{build}"
            );
            assert!(
                fires(build, &["core/src/test/java/AppTest.java"]),
                "{build}"
            );
            assert!(fires(build, &["src/commonTest/kotlin/A.kt"]), "{build}");
        }
        for folder in [
            "tests",
            "jvmTests",
            "integration-test",
            "integration-tests",
            "it_test",
            "it_tests",
        ] {
            assert!(
                fires("mvn verify", &[&format!("{folder}/A.java")]),
                "{folder}"
            );
        }
        for named in ["mvn test", "./gradlew test", "make check", "cargo test"] {
            assert!(fires(named, &["src/main/java/App.java"]), "{named}");
        }
    }

    /// ADR-015 D2: what a package manager INSTALLS, the folder a runner works
    /// in and a check that is not the suite run no tests.
    #[test]
    fn an_argument_that_starts_with_test_is_not_a_test_task() {
        for runs_no_tests in [
            "npm install -g testcafe",
            "npm i test-utils",
            "npm install -D @playwright/test@latest",
            "pnpm add testcontainers",
            "yarn add --dev test-lib",
            "yarn global add test-lib",
            "npm ci --prefix tests",
            "pnpm --dir test build",
            "pnpm --filter test-app build",
            "make -C tests all",
            "composer require test/lib",
            // The name goes on: it is another word, not a test task.
            "npm run testimonials",
            // A file, not a task; and a command that only builds or lists.
            "deno run test.ts",
            "make tests.html",
            "cargo test --no-run",
            "pytest --collect-only",
            "npx jest --version",
            // Types or style, not the suite.
            "deno check main.ts",
            "npm run check",
            "just check",
        ] {
            assert!(!runs_a_test(runs_no_tests), "{runs_no_tests}");
        }
        for runs_tests in [
            "npm --prefix web test",
            "make -C src test",
            "pnpm --filter app test",
            "yarn workspace app test:unit",
            "make build tests",
            "./gradlew :app:test",
            "make -s test",
            "make -j4 check",
            "./gradlew clean check",
            "npm run test_all",
        ] {
            assert!(runs_a_test(runs_tests), "{runs_tests}");
        }
    }

    /// ADR-015 D2 I2b: a repo's OWN script runs the tests when its WHOLE name
    /// says so, and only when the command really starts it. A name that merely
    /// holds "test" says nothing: a closed list, never "contains test".
    #[test]
    fn a_repos_own_script_runs_the_tests_when_its_whole_name_says_so() {
        for runs_tests in [
            "./runtest --verbose",
            "scripts/test.sh",
            "python runtests.py",
            "./run-tests.sh",
            "ci/test.sh --all",
            "bash scripts/test.sh",
            "sh ./runtests",
            "python3 tests.py",
        ] {
            assert!(runs_a_test(runs_tests), "{runs_tests}");
        }
        for runs_no_suite in [
            // The shell's own `test` compares two strings.
            "test -f Cargo.toml",
            "test",
            // A name that holds "test" but does not SAY the suite.
            "python multissltests.py",
            "./test-container.rb",
            "./setup-tests.sh",
            "./install_test_deps.sh",
            "uv run --no-sync bash scripts/test-cov.sh",
            // The script is an ARGUMENT of another program, not what runs.
            "shellcheck scripts/test.sh",
            "chmod +x scripts/test.sh",
            "cat scripts/test.sh",
            "cp scripts/test.sh /tmp",
            // A long option's value is an argument of the wrapper, and the
            // program after it is what really runs.
            "uv run --with pytest python app.py",
            "uv run --group test python app.py",
        ] {
            assert!(!runs_a_test(runs_no_suite), "{runs_no_suite}");
        }
        // The option values a wrapper takes still do not hide a test run
        // behind them.
        assert!(runs_a_test("uv run --no-sync pytest"));
        assert!(runs_a_test("uv run --locked --group dev tox run"));
    }

    /// ADR-015 D2: TypeScript counts only with a strict ROOT tsconfig, and
    /// never from a package's own.
    #[test]
    fn typescript_counts_only_on_a_strict_root_tsconfig() {
        let strict = "{\n  \"compilerOptions\": {\n    \"strict\": true\n  }\n}\n";
        assert_eq!(
            strict_typescript_config(&facts_with(&[("tsconfig.json", strict)], &[])),
            Some("tsconfig.json".to_string())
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
    use crate::workflow::WORKFLOW_SET_BYTES;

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
        #![proptest_config(ProptestConfig::with_cases(16))]

        /// ADR-015 D3, I2c: WHATEVER a repository's workflow files hold —
        /// how many they are, how large each scalar is, how often its
        /// aliases replay it — the reader keeps them within ONE allowance.
        /// The bound does not follow from the number of files.
        #[test]
        fn any_set_of_workflows_is_held_within_one_allowance(
            scalar in 1_000usize..60_000,
            references in 0usize..40,
            files in 1usize..33,
        ) {
            let crafted = crate::content_rules::tests::aliased_workflow(scalar, references);
            let paths: Vec<String> = (0..files)
                .map(|i| format!(".github/workflows/w{i:02}.yml"))
                .collect();
            let read = RepoFacts {
                source_url: "https://github.com/acme/widget".to_string(),
                contents: FileContents::Read(
                    paths
                        .iter()
                        .map(|path| (path.clone(), crafted.clone()))
                        .collect(),
                ),
                ..Default::default()
            };

            let held = ReadWorkflows::of(&read).retained_bytes();

            prop_assert!(
                held <= WORKFLOW_SET_BYTES,
                "{files} files of {scalar} bytes with {references} aliases hold {held} bytes, \
                 past the {WORKFLOW_SET_BYTES} bytes one repository's workflows may hold"
            );
        }
    }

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
