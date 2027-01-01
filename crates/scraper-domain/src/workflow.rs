//! `workflow` — a GitHub Actions workflow as a RUNNER reads it (ADR-015 D3).
//!
//! The model holds only what a run would really do. A job or a step with
//! `if: false` is not "a step that is skipped": it is NOT IN THE MODEL, so no
//! rule can read it by mistake, and the same holds for a shell comment and for
//! the arguments of a command that only prints
//! ([`shell_run`](crate::shell_run)). That is the ADR's "a comment or a string
//! that mentions a test command does not count" as a property of the type, not
//! a check every rule has to remember.
//!
//! PURE + total: any text in, `Some(Workflow)` or `None` out — never a panic,
//! never a trigger or a command the file does not hold.

use std::collections::BTreeMap;

use crate::shell_run;
use crate::yaml_node::{HeldByANode, Node, Unread};

/// The events that count for continuous integration (ADR-015 D2, I2c):
/// `push`, `pull_request`, `merge_group`, or `schedule`. A workflow run only
/// by hand (`workflow_dispatch`) does not count.
pub const EVERY_CHANGE_TRIGGERS: [&str; 4] = ["push", "pull_request", "merge_group", "schedule"];

/// Jobs read from one workflow. A file with more is still read; what is past
/// the bound is not, and no rule claims anything about it.
const MAX_JOBS: usize = 64;

/// Steps read from one job, on the same terms as [`MAX_JOBS`].
const MAX_STEPS: usize = 256;

/// Bytes one command may hold and still be read (ADR-015 D3). File text is
/// hostile input: a `run:` block, or an `env:` value expanded into one, can be
/// as long as the repo likes, and a command past this length is ignored.
pub const MAX_COMMAND_BYTES: usize = 10_000;

/// Bytes the `${{ env.X }}` replacements of ONE workflow may add in total
/// (ADR-015 D3, I2c): as much again as the largest file that is read.
const MAX_EXPANSION_BYTES: usize = 500_000;

/// What the WHOLE set of one repository's workflows may hold (ADR-015 D3,
/// I2c). A scan downloads at most 2,000,000 bytes, so a set that holds more
/// than that grew by repeating itself through aliases, and a reader keeps
/// every workflow of a repository at once.
///
/// The text allowance is the download limit itself, so an honest repository
/// at that limit is read in full; the expansion allowance is more than three
/// times one workflow's, because an honest repository may have many workflows
/// that share one long `env:` value and each expands it (found in review,
/// 2027-01-01), while ONE workflow may still add no more than
/// [`MAX_EXPANSION_BYTES`]; the node allowance is two nodes for every ten
/// bytes of text, which no hand-written YAML reaches.
pub const WORKFLOW_SET_TEXT_BYTES: usize = 2_000_000;
pub const WORKFLOW_SET_EXPANSION_BYTES: usize = 1_600_000;
pub const WORKFLOW_SET_NODES: usize = 400_000;

/// Everything one repository's workflows may hold together: what a set may
/// hold is [`WORKFLOW_SET_TEXT_BYTES`] of replayed text and
/// [`WORKFLOW_SET_EXPANSION_BYTES`] of expansion.
pub const WORKFLOW_SET_BYTES: usize = WORKFLOW_SET_TEXT_BYTES + WORKFLOW_SET_EXPANSION_BYTES;

/// One workflow, holding only what a run of it would do.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Workflow {
    /// The events it runs on, lowercased, as the file wrote them — a word, a
    /// list or the keys of a mapping are the same triggers.
    pub triggers: Vec<String>,
    /// The environment variables the workflow itself sets, with their values.
    pub env: Vec<(String, String)>,
    /// Its jobs that are NOT skipped.
    pub jobs: Vec<Job>,
}

/// One job that runs, holding only the steps that run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Job {
    pub env: Vec<(String, String)>,
    pub steps: Vec<Step>,
    /// The workflow this job IS, when it calls a reusable one
    /// (`jobs.<id>.uses: ./.github/workflows/x.yml`). A job like this has no
    /// steps of its own: what it runs is written in the called file.
    pub calls: Option<String>,
}

/// One step that runs: the action it uses, and the commands it starts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    /// The `uses:` reference, as written (`owner/repo/path@ref`).
    pub uses: Option<String>,
    /// What its `run:` script really executes
    /// ([`shell_run::commands_of`]) — comments and echoed text are gone.
    pub commands: Vec<String>,
    pub env: Vec<(String, String)>,
}

/// What is LEFT of one repository's workflow allowance (ADR-015 D3, I2c).
/// It is spent in path order: an early file that holds a great deal leaves
/// less for the files after it, and a file that does not fit is not read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorkflowAllowance {
    text_bytes: usize,
    nodes: usize,
    expansion_bytes: usize,
    /// Whether a limit left evidence the rules wanted UNREAD: a document it
    /// refused, or an expansion it did not do. A reader of the page is told,
    /// because a scan that read less than the rules wanted may not withdraw a
    /// waiting suggestion (ADR-015 D3/D4).
    evidence_unread: bool,
}

impl WorkflowAllowance {
    /// Everything one repository's workflows may hold together.
    #[must_use]
    pub const fn for_one_repo() -> Self {
        Self {
            text_bytes: WORKFLOW_SET_TEXT_BYTES,
            nodes: WORKFLOW_SET_NODES,
            expansion_bytes: WORKFLOW_SET_EXPANSION_BYTES,
            evidence_unread: false,
        }
    }

    /// What ONE workflow read by itself may hold: the same limits as before
    /// the set allowance, so a reader of a single file is unchanged.
    #[must_use]
    pub const fn for_one_workflow() -> Self {
        Self {
            text_bytes: WORKFLOW_SET_TEXT_BYTES,
            nodes: WORKFLOW_SET_NODES,
            expansion_bytes: MAX_EXPANSION_BYTES,
            evidence_unread: false,
        }
    }

    /// Whether a limit left evidence the rules wanted unread.
    #[must_use]
    pub const fn evidence_unread(&self) -> bool {
        self.evidence_unread
    }

    /// Take what a parsed document holds out of the allowance.
    fn spend(&mut self, held: HeldByANode) {
        self.text_bytes = self.text_bytes.saturating_sub(held.bytes);
        self.nodes = self.nodes.saturating_sub(held.nodes);
    }
}

impl Workflow {
    /// How many bytes of file text this workflow HOLDS: every trigger, every
    /// environment name and value, and every step's `uses`, commands and own
    /// environment (ADR-015 D3, I2c).
    ///
    /// The reader keeps a whole repo's workflows at once, so this is what a
    /// rule of the allowance is stated in, and what a test can count.
    #[must_use]
    pub fn retained_bytes(&self) -> usize {
        let pairs = |env: &[(String, String)]| -> usize {
            env.iter().map(|(n, v)| n.len() + v.len()).sum()
        };
        self.triggers.iter().map(String::len).sum::<usize>()
            + pairs(&self.env)
            + self
                .jobs
                .iter()
                .map(|job| {
                    pairs(&job.env)
                        + job.calls.as_ref().map_or(0, String::len)
                        + job
                            .steps
                            .iter()
                            .map(|step| {
                                step.uses.as_ref().map_or(0, String::len)
                                    + step.commands.iter().map(String::len).sum::<usize>()
                                    + pairs(&step.env)
                            })
                            .sum::<usize>()
                })
                .sum::<usize>()
    }

    /// Read one workflow file, or `None` when it is not a workflow this reader
    /// can hold (malformed YAML, too deeply nested, or not a mapping).
    /// PURE + total.
    pub fn parse(text: &str) -> Option<Workflow> {
        Self::parse_within(text, &mut WorkflowAllowance::for_one_workflow())
    }

    /// [`parse`](Self::parse) out of what is LEFT of one repository's
    /// allowance, which it then spends (ADR-015 D3, I2c). A workflow that
    /// does not fit is not read, and is therefore not evidence: no rule says
    /// anything about it, and nothing of it is held.
    pub fn parse_within(text: &str, allowance: &mut WorkflowAllowance) -> Option<Workflow> {
        let document = match Node::read_within(text, allowance.text_bytes, allowance.nodes) {
            Ok(document) => document,
            // A limit refused it: the rules wanted this file and did not get
            // it, so the page says the scan read less than they wanted.
            Err(Unread::PastALimit) => {
                allowance.evidence_unread = true;
                return None;
            }
            // A file that is not a YAML document told the scan all it has.
            Err(Unread::NotADocument) => return None,
        };
        let held = document.held();
        let triggers = triggers_of(&document);
        let jobs = document.at("jobs").map(jobs_of).unwrap_or_default();
        // A document that names neither a trigger nor a job is not a
        // workflow; reading it as an empty one would let a rule say "this
        // workflow runs nothing" about a file that is not one.
        if triggers.is_empty() && jobs.is_empty() {
            return None;
        }
        let mut workflow = Workflow {
            triggers,
            env: env_entries(document.at("env")),
            jobs,
        };
        // ONE workflow may add no more than `MAX_EXPANSION_BYTES`, however
        // much of the set's allowance is left (ADR-015 D3, I2c).
        let budget = allowance.expansion_bytes.min(MAX_EXPANSION_BYTES);
        let mut left = budget;
        if workflow.expand_env(&mut left) {
            allowance.evidence_unread = true;
        }
        allowance.expansion_bytes -= budget - left;
        allowance.spend(held);
        Some(workflow)
    }

    /// Replace every `${{ env.NAME }}` in a command with the value the file
    /// ITSELF sets for it, innermost scope first (ADR-015 D3).
    ///
    /// A workflow that writes `run: ${{ env.CARGO }} test` runs whatever its
    /// own `env:` says, and that is written in the same file: reading it is
    /// not a guess. A name the file does not set is left as it stands, so
    /// nothing is invented.
    ///
    /// What the replacements ADD is bounded for the whole file, not only for
    /// one command: thousands of short steps that each name one long value
    /// would otherwise hold hundreds of times the text the repo wrote (found
    /// in review, 2026-12-30). Past the bound a command stays as written.
    /// Returns whether a replacement was NOT done because the allowance was
    /// spent: the command a rule reads is then not the command a run would
    /// start, which is evidence left unread.
    fn expand_env(&mut self, may_add: &mut usize) -> bool {
        let mut left_unexpanded = false;
        let workflow_env = by_name(&self.env);
        for job in &mut self.jobs {
            let job_env = by_name(&job.env);
            for step in &mut job.steps {
                let step_env = by_name(&step.env);
                let scopes = [&step_env, &job_env, &workflow_env];
                for command in &mut step.commands {
                    let replaced = expanded(command, &scopes);
                    let added = replaced.len().saturating_sub(command.len());
                    if added <= *may_add {
                        *may_add -= added;
                        *command = replaced;
                    } else {
                        left_unexpanded = true;
                    }
                }
                // An expansion that grew past its limit leaves nothing, and
                // a command nobody can read is not a command.
                step.commands.retain(|command| !command.is_empty());
            }
        }
        left_unexpanded
    }

    /// Whether the workflow runs on every change — `push`, `pull_request` or
    /// `merge_group` (ADR-015 D2).
    pub fn runs_on_every_change(&self) -> bool {
        self.triggers
            .iter()
            .any(|trigger| EVERY_CHANGE_TRIGGERS.contains(&trigger.as_str()))
    }

    /// Every step that runs, across every job that runs.
    pub fn steps(&self) -> impl Iterator<Item = &Step> {
        self.jobs.iter().flat_map(|job| job.steps.iter())
    }

    /// Whether a run of this workflow sets the environment variable `name`:
    /// in the workflow's, a job's or a step's `env:`, or by a command that
    /// assigns or exports it (ADR-015 D2, reproducible-builds).
    pub fn sets_env(&self, name: &str) -> bool {
        let named =
            |set: &[(String, String)]| set.iter().any(|(key, _)| key.eq_ignore_ascii_case(name));
        named(&self.env)
            || self.jobs.iter().any(|job| named(&job.env))
            || self.steps().any(|step| {
                named(&step.env)
                    || step
                        .commands
                        .iter()
                        .any(|command| assigns_env(command, name))
            })
    }

    /// Whether any step that runs starts a command `admits` accepts.
    pub fn runs_a_command(&self, admits: impl Fn(&str) -> bool) -> bool {
        self.steps()
            .flat_map(|step| step.commands.iter())
            .any(|command| admits(command))
    }

    /// The workflows this one CALLS that live in the same repo, as the
    /// repo-relative paths they were written with (ADR-015 D3). A call to
    /// another repo's workflow names a file this scan never read, so it is not
    /// here: what it runs is unknown, and unknown stays silent.
    pub fn calls_in_this_repo(&self) -> impl Iterator<Item = &str> {
        self.jobs
            .iter()
            .filter_map(|job| job.calls.as_deref())
            .filter_map(called_in_this_repo)
    }

    /// Whether any step that runs `uses:` an action `admits` accepts, by the
    /// `owner/repo` it names — so a SHA-pinned action is the same action
    /// (ADR-015 D2).
    pub fn uses_an_action(&self, admits: impl Fn(&str) -> bool) -> bool {
        self.steps()
            .filter_map(|step| step.uses.as_deref())
            .any(|uses| admits(&action_name(uses)))
    }
}

/// The `owner/repo` an action reference names, lowercased: the `@ref` and any
/// sub-path are dropped, so `github/codeql-action/analyze@v3` and
/// `github/codeql-action@<sha>` are one action.
pub fn action_name(uses: &str) -> String {
    let without_ref = uses.split('@').next().unwrap_or(uses).trim();
    let mut segments = without_ref.split('/');
    match (segments.next(), segments.next()) {
        (Some(owner), Some(repo)) => format!("{owner}/{repo}").to_lowercase(),
        _ => without_ref.to_lowercase(),
    }
}

/// Whether `command` sets the environment variable `name` for what follows
/// (`NAME=1 make`, `export NAME=1`).
fn assigns_env(command: &str, name: &str) -> bool {
    let prefix = format!("{}=", name.to_lowercase());
    command
        .split_whitespace()
        .any(|word| word.to_lowercase().starts_with(&prefix))
}

/// The triggers a workflow names, however its `on:` wrote them (ADR-015 D3: a
/// word, a list or a mapping).
fn triggers_of(document: &Node) -> Vec<String> {
    let Some(on) = document.at("on") else {
        return Vec::new();
    };
    let mut named: Vec<String> = match on {
        Node::Seq(_) => on
            .items()
            .iter()
            .filter_map(Node::as_text)
            .map(str::to_lowercase)
            .collect(),
        Node::Map(_) => on.keys().iter().map(|key| key.to_lowercase()).collect(),
        _ => on
            .as_text()
            .map(|word| vec![word.to_lowercase()])
            .unwrap_or_default(),
    };
    named.retain(|trigger| !trigger.is_empty());
    named
}

/// The jobs that RUN: a job with `if: false` is left out of the model.
fn jobs_of(jobs: &Node) -> Vec<Job> {
    let Node::Map(entries) = jobs else {
        return Vec::new();
    };
    entries
        .values()
        .take(MAX_JOBS)
        .filter(|job| !is_skipped(job))
        .map(|job| Job {
            env: env_entries(job.at("env")),
            steps: steps_of(job.at("steps")),
            calls: job
                .at("uses")
                .and_then(Node::as_text)
                .map(str::trim)
                .filter(|uses| !uses.is_empty())
                .map(str::to_string),
        })
        .collect()
}

/// The steps that RUN, in order: a step with `if: false` is left out.
fn steps_of(steps: Option<&Node>) -> Vec<Step> {
    let Some(steps) = steps else {
        return Vec::new();
    };
    steps
        .items()
        .iter()
        .take(MAX_STEPS)
        .filter(|step| !is_skipped(step))
        .map(|step| Step {
            uses: step
                .at("uses")
                .and_then(Node::as_text)
                .map(str::trim)
                .filter(|uses| !uses.is_empty())
                .map(str::to_string),
            commands: step
                .at("run")
                .and_then(Node::as_text)
                .map(shell_run::commands_of)
                .unwrap_or_default(),
            env: env_entries(step.at("env")),
        })
        .collect()
}

/// The repo-relative path a `uses:` names, when it names a workflow of THIS
/// repo (ADR-015 D3). PURE.
///
/// `./.github/workflows/x.yml` is this repo's. So is one written with a single
/// leading segment, which is how an expression that stands for this repo is
/// recorded. `owner/repo/.github/workflows/x.yml@ref` is ANOTHER repo's file,
/// which this scan never read: two segments stand before `.github`, and what
/// it runs is unknown.
fn called_in_this_repo(uses: &str) -> Option<&str> {
    let reference = uses.split('@').next().unwrap_or(uses).trim();
    let path = reference
        .strip_prefix("./")
        .or_else(|| reference.split_once('/').map(|(_, rest)| rest))
        .unwrap_or(reference);
    path.starts_with(".github/workflows/").then_some(path)
}

/// Whether a job or step is one `if: false` skips (ADR-015 D3).
fn is_skipped(node: &Node) -> bool {
    node.at("if").is_some_and(Node::is_literal_false)
}

/// The environment variables an `env:` mapping sets, with the text of each
/// value (a value that is not a scalar reads as empty).
fn env_entries(env: Option<&Node>) -> Vec<(String, String)> {
    let Some(env) = env else {
        return Vec::new();
    };
    env.keys()
        .into_iter()
        .map(|key| {
            let value = env
                .at(&key)
                .and_then(Node::as_text)
                .unwrap_or_default()
                .to_string();
            (key, value)
        })
        .collect()
}

/// The values of one `env:` scope by lowercased name, so that a lookup costs
/// the same however many names a hostile file sets. PURE.
fn by_name(env: &[(String, String)]) -> BTreeMap<String, &str> {
    env.iter()
        .map(|(name, value)| (name.to_ascii_lowercase(), value.as_str()))
        .collect()
}

/// `command` with every `${{ env.NAME }}` the file itself sets replaced by its
/// value, and the whitespace that leaves behind collapsed. PURE.
fn expanded(command: &str, scopes: &[&BTreeMap<String, &str>]) -> String {
    let mut out = String::with_capacity(command.len());
    let mut rest = command;
    // ONE pass, left to right: what a value puts into the command is never
    // scanned again, so `A: ${{ env.B }}` chained thirty deep cannot double
    // the command thirty times (found in review, 2026-12-29).
    while let Some(at) = rest.find("${{") {
        let (before, from_marker) = rest.split_at(at);
        out.push_str(before);
        let Some(end) = from_marker.find("}}") else {
            // An unterminated marker is text; nothing else can be expanded.
            out.push_str(from_marker);
            return collapsed(out);
        };
        let (marker, after) = from_marker.split_at(end + "}}".len());
        let name = marker
            .trim_start_matches("${{")
            .trim_end_matches("}}")
            .trim()
            .strip_prefix("env.")
            .map(str::trim);
        // The scopes come innermost first: a step's or a job's `env:` wins
        // over the workflow's.
        let value = name.and_then(|name| {
            let name = name.to_ascii_lowercase();
            scopes.iter().find_map(|scope| scope.get(&name))
        });
        match value {
            // A name the file does not set is left exactly as it stands.
            None => out.push_str(marker),
            Some(value) => out.push_str(value),
        }
        if out.len() > MAX_COMMAND_BYTES {
            // A command this long is nothing a reader can audit and nothing a
            // rule should spend its time on (ADR-015 D3).
            return String::new();
        }
        rest = after;
    }
    out.push_str(rest);
    collapsed(out)
}

/// `text` with its whitespace collapsed, or nothing at all when it has grown
/// past what a command may be (ADR-015 D3).
fn collapsed(text: String) -> String {
    if text.len() > MAX_COMMAND_BYTES {
        return String::new();
    }
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ADR-015 D3, I2c: an expansion the allowance could not pay for leaves
    /// the command as the file wrote it, and that is evidence the rules
    /// wanted and did not get — the page says the read was cut short (found
    /// in review, 2027-01-01). A command merely longer than
    /// `MAX_COMMAND_BYTES` keeps today's behaviour: it is dropped, silently,
    /// because the file was read in full and a command that long is nothing a
    /// reader can audit.
    #[test]
    fn an_expansion_a_limit_did_not_do_leaves_evidence_unread() {
        let value = "v".repeat(1_000);
        let text =
            format!("on: push\nenv:\n  BIG: {value}\njobs:\n  b:\n    steps:\n      - run: cargo ${{{{ env.BIG }}}} test\n");
        let mut whole = WorkflowAllowance::for_one_repo();
        let read = Workflow::parse_within(&text, &mut whole).expect("a workflow");
        assert!(!whole.evidence_unread(), "the expansion was paid for");
        assert!(read.runs_a_command(|command| command.contains(&value)));

        let mut spent = WorkflowAllowance {
            expansion_bytes: 10,
            ..WorkflowAllowance::for_one_repo()
        };
        let left = Workflow::parse_within(&text, &mut spent).expect("a workflow");
        assert!(spent.evidence_unread(), "an expansion that was not done");
        assert!(
            left.runs_a_command(|command| command == "cargo ${{ env.BIG }} test"),
            "the command stays as the file wrote it: {:?}",
            left.jobs
        );
    }

    /// The set's allowance pays for the bytes a replacement adds, no more.
    #[test]
    fn a_replacement_spends_what_it_adds() {
        let value = "v".repeat(100);
        let text = format!(
            "on: push\nenv: {{A: {value}}}\njobs:\n  b:\n    steps:\n      - run: ${{{{ env.A }}}}\n"
        );
        let mut allowance = WorkflowAllowance::for_one_repo();
        Workflow::parse_within(&text, &mut allowance).expect("a workflow");

        let added = value.len() - "${{ env.A }}".len();
        assert_eq!(
            WORKFLOW_SET_EXPANSION_BYTES - allowance.expansion_bytes,
            added
        );
    }

    /// ADR-015 D3, I2c: ONE workflow may add no more than
    /// `MAX_EXPANSION_BYTES`, however much of the set's allowance is left, so
    /// the files after it still have theirs (found in review, 2027-01-01).
    #[test]
    fn one_workflow_spends_no_more_than_its_own_share_of_the_expansion() {
        // Under `MAX_COMMAND_BYTES`, so each replacement really happens.
        let value = "v".repeat(9_000);
        let steps: String = (0..60)
            .map(|_| "      - run: cargo ${{ env.BIG }} test\n".to_string())
            .collect();
        let text = format!("on: push\nenv:\n  BIG: {value}\njobs:\n  b:\n    steps:\n{steps}");
        let mut allowance = WorkflowAllowance::for_one_repo();
        let read = Workflow::parse_within(&text, &mut allowance).expect("a workflow");
        let expanded = read
            .steps()
            .filter(|step| step.commands.iter().any(|command| command.contains(&value)))
            .count();
        let spent = WORKFLOW_SET_EXPANSION_BYTES - allowance.expansion_bytes;
        assert!((1..60).contains(&expanded), "{expanded} of 60 steps");
        assert!(spent <= MAX_EXPANSION_BYTES, "{spent} bytes of expansion");
        assert!(
            allowance.expansion_bytes >= WORKFLOW_SET_EXPANSION_BYTES - MAX_EXPANSION_BYTES,
            "the files after it keep their share"
        );
        assert!(allowance.evidence_unread(), "the steps left as written");
    }

    /// ADR-015 D3: a workflow's trigger is a word, a list or a mapping, and
    /// all three name the same events. A workflow run only nightly or by hand
    /// is not run on every change (ADR-015 D2).
    #[test]
    fn a_trigger_reads_the_same_as_a_word_a_list_or_a_mapping() {
        let jobs = "jobs:\n  verify:\n    steps:\n      - run: cargo test\n";
        for on in [
            "on: push\n",
            "on: [push, pull_request]\n",
            "on:\n  push:\n    branches: [main]\n",
            "on:\n  merge_group:\n",
            "on:\n  pull_request:\n",
            "on: PUSH\n",
            "on:\n  schedule:\n    - cron: '0 3 * * *'\n  workflow_dispatch:\n",
        ] {
            let workflow = Workflow::parse(&format!("name: ci\n{on}{jobs}"))
                .unwrap_or_else(|| panic!("{on:?} is a workflow"));
            assert!(workflow.runs_on_every_change(), "{on:?}");
        }
        for on in [
            "on: workflow_dispatch\n",
            "on:\n  release:\n    types: [published]\n",
        ] {
            let workflow = Workflow::parse(&format!("name: ci\n{on}{jobs}"))
                .unwrap_or_else(|| panic!("{on:?} is a workflow"));
            assert!(!workflow.runs_on_every_change(), "{on:?}");
        }
    }

    /// ADR-015 D3: what a step is SKIPPED by never enters the model, so no
    /// rule can read it — neither a skipped step nor a skipped job's steps.
    #[test]
    fn a_skipped_job_or_step_is_not_in_the_model_at_all() {
        let skipped_step = Workflow::parse(
            "on: push\njobs:\n  verify:\n    steps:\n      - if: false\n        \
             run: cargo test --locked\n      - run: ls\n",
        )
        .expect("a workflow");
        assert_eq!(
            skipped_step
                .steps()
                .flat_map(|step| step.commands.clone())
                .collect::<Vec<_>>(),
            vec!["ls".to_string()]
        );

        let skipped_job = Workflow::parse(
            "on: push\njobs:\n  verify:\n    if: false\n    steps:\n      \
             - run: cargo test --locked\n",
        )
        .expect("a workflow");
        assert!(skipped_job.jobs.is_empty());
        assert!(skipped_job.steps().next().is_none());

        // A job or step with a real condition still runs.
        let conditional = Workflow::parse(
            "on: push\njobs:\n  verify:\n    if: github.event_name == 'push'\n    \
             steps:\n      - if: success()\n        run: cargo test\n",
        )
        .expect("a workflow");
        assert_eq!(conditional.steps().count(), 1);
    }

    /// ADR-015 D3: a command written with the file's OWN variable runs what
    /// the file says it runs — reading it is not a guess — and a name the
    /// file does not set is left exactly as it stands.
    #[test]
    fn a_command_written_with_the_files_own_variable_is_read_as_it_runs() {
        let workflow = Workflow::parse(
            "on: push\nenv:\n  CARGO: cargo\njobs:\n  test:\n    env:\n      \
             CARGO: cross\n    steps:\n      - run: ${{ env.CARGO }} test --verbose\n      \
             - run: ${{ env.UNKNOWN }} test\n",
        )
        .expect("a workflow");
        let commands: Vec<String> = workflow
            .steps()
            .flat_map(|step| step.commands.clone())
            .collect();
        assert_eq!(
            commands,
            vec![
                "cross test --verbose".to_string(),
                "${{ env.UNKNOWN }} test".to_string(),
            ],
            "the job's own value wins over the workflow's, and an unknown \
             name is left alone"
        );
    }

    /// ADR-015 D3: a chain of names is substituted in ONE pass, so what a
    /// value puts into the command is never expanded again. Thirty names
    /// chained, each written with the one before it: a reader of the file
    /// sees `${{ env.B }}` in A's value, and so must the rule.
    #[test]
    fn a_chain_of_thirty_names_is_substituted_once_and_does_not_double() {
        let mut env = String::new();
        for n in 0..30 {
            env.push_str(&format!("  N{n}: 'x ${{{{ env.N{} }}}}'\n", n + 1));
        }
        let workflow = Workflow::parse(&format!(
            "on: push\nenv:\n{env}jobs:\n  a:\n    steps:\n      \
             - run: ${{{{ env.N0 }}}} test\n"
        ))
        .expect("a workflow");
        let command = workflow
            .steps()
            .flat_map(|step| step.commands.clone())
            .next()
            .expect("the step runs one command");
        assert_eq!(
            command, "x ${{ env.N1 }} test",
            "N0's value is put in once; the marker inside it is left as the \
             file wrote it"
        );
    }

    /// ADR-015 D3: a command that grows past what a command may be is ignored
    /// — a 99 KB value referenced a thousand times is not a command a rule
    /// spends its time on, and nothing it holds becomes evidence.
    #[test]
    fn a_command_grown_past_its_limit_is_ignored() {
        let value = "cargo test ".repeat(9_100);
        assert!(value.len() > 99_000, "the fixture must be large");
        let references = "${{ env.BIG }} ".repeat(1_000);
        let workflow = Workflow::parse(&format!(
            "on: push\nenv:\n  BIG: '{value}'\njobs:\n  a:\n    steps:\n      \
             - run: {references}\n"
        ))
        .expect("a workflow");
        assert_eq!(
            workflow
                .steps()
                .flat_map(|step| step.commands.clone())
                .collect::<Vec<_>>(),
            Vec::<String>::new(),
            "the grown command is dropped, so no rule reads the test command \
             it would have held"
        );
    }

    /// ADR-015 D3: many commands that each stay under the command limit still
    /// may not hold more than the file's own text and one bounded addition.
    #[test]
    fn many_commands_naming_one_long_value_stay_bounded_together() {
        let value = "x".repeat(9_000);
        let step = "      - run: ${{ env.B }} cargo test\n";
        let text = format!(
            "on: push\nenv:\n  B: '{value}'\njobs:\n{}",
            (0..12)
                .map(|n| format!("  j{n}:\n    steps:\n{}", step.repeat(200)))
                .collect::<String>()
        );
        let workflow = Workflow::parse(&text).expect("a workflow");
        let held: usize = workflow
            .steps()
            .flat_map(|step| step.commands.iter().map(String::len))
            .sum();
        assert!(
            held <= text.len() + MAX_EXPANSION_BYTES,
            "{} bytes of text became {held} bytes of commands",
            text.len()
        );
        let first = workflow.steps().next().expect("a step");
        assert_eq!(first.commands, vec![format!("{value} cargo test")]);
        assert_eq!(
            workflow.steps().last().expect("a step").commands,
            vec!["${{ env.B }} cargo test"],
            "past the bound a command stays as the file wrote it"
        );
    }

    /// ADR-015 D3: thousands of names beside thousands of markers that name
    /// none of them do not multiply into millions of comparisons.
    #[test]
    fn thousands_of_names_and_markers_are_read_quickly() {
        let names: String = (0..5_000).map(|n| format!("  N{n}: a\n")).collect();
        let step = format!("      - run: make {}\n", "${{env.Z}} ".repeat(16));
        let text = format!(
            "on: push\nenv:\n{names}jobs:\n  j:\n    steps:\n{}",
            step.repeat(250)
        );
        let started = std::time::Instant::now();
        let workflow = Workflow::parse(&text).expect("a workflow");
        assert_eq!(workflow.steps().count(), 250);
        assert!(started.elapsed().as_secs() < 2, "{:?}", started.elapsed());
    }

    /// ADR-015 D3: the innermost `env:` wins — the step's over the job's over
    /// the workflow's — whatever letter case the command names it in.
    #[test]
    fn the_innermost_value_of_a_name_wins() {
        let workflow = Workflow::parse(
            "on: push\nenv:\n  TOOL: outer\n  ONLY: top\njobs:\n  a:\n    \
             env:\n      TOOL: middle\n    steps:\n      \
             - run: ${{ env.tool }} test\n        env:\n          TOOL: inner\n      \
             - run: ${{ env.TOOL }} ${{ env.only }}\n",
        )
        .expect("a workflow");
        let commands: Vec<&str> = workflow
            .steps()
            .flat_map(|step| step.commands.iter().map(String::as_str))
            .collect();
        assert_eq!(commands, ["inner test", "middle top"]);
    }

    /// ADR-015 D2 (reproducible-builds): a variable is set at the workflow's,
    /// the job's or the step's level, or by the command itself — and a
    /// workflow that only mentions it in a comment sets nothing.
    #[test]
    fn an_environment_variable_is_set_at_any_level_or_by_the_command() {
        let steps = "jobs:\n  build:\n    steps:\n      - run: make release\n";
        for sets in [
            format!("on: push\nenv:\n  SOURCE_DATE_EPOCH: '1700000000'\n{steps}"),
            "on: push\njobs:\n  build:\n    env:\n      SOURCE_DATE_EPOCH: '0'\n    \
             steps:\n      - run: make release\n"
                .to_string(),
            "on: push\njobs:\n  build:\n    steps:\n      - env:\n          \
             SOURCE_DATE_EPOCH: '0'\n        run: make release\n"
                .to_string(),
            "on: push\njobs:\n  build:\n    steps:\n      - run: SOURCE_DATE_EPOCH=0 \
             make release\n"
                .to_string(),
        ] {
            let workflow = Workflow::parse(&sets).expect("a workflow");
            assert!(workflow.sets_env("SOURCE_DATE_EPOCH"), "{sets}");
        }
        let only_mentioned = Workflow::parse(&format!(
            "on: push\n# SOURCE_DATE_EPOCH: we should set this\n{steps}"
        ))
        .expect("a workflow");
        assert!(!only_mentioned.sets_env("SOURCE_DATE_EPOCH"));
        let in_a_shell_comment = Workflow::parse(
            "on: push\njobs:\n  build:\n    steps:\n      - run: |\n          \
             # SOURCE_DATE_EPOCH=0\n          make release\n",
        )
        .expect("a workflow");
        assert!(!in_a_shell_comment.sets_env("SOURCE_DATE_EPOCH"));
    }

    /// ADR-015 D3: a job may BE a call to a reusable workflow. One in the
    /// SAME repo is a file this scan read; one in another repo is not, and
    /// what it runs is unknown.
    #[test]
    fn a_job_that_calls_a_reusable_workflow_names_the_file_it_calls() {
        let caller = Workflow::parse(
            "on:\n  pull_request:\njobs:\n  unit:\n    uses: ./.github/workflows/test.yml\n  \
             shared:\n    uses: other/repo/.github/workflows/test.yml@v1\n  skipped:\n    \
             if: false\n    uses: ./.github/workflows/never.yml\n",
        )
        .expect("a workflow");
        assert_eq!(
            caller.calls_in_this_repo().collect::<Vec<_>>(),
            vec![".github/workflows/test.yml"],
            "only a call this scan could have read counts, and a skipped job \
             calls nothing"
        );
    }

    /// ADR-015 D2: a SHA-pinned action is the same action, pinned, and a
    /// sub-path names the same repo.
    #[test]
    fn an_action_is_named_by_its_repo_whatever_it_is_pinned_to() {
        for (uses, expected) in [
            ("github/codeql-action/analyze@v3", "github/codeql-action"),
            (
                "aquasecurity/trivy-action@18f2510ee396bbf400402947b394f2dd8c586769",
                "aquasecurity/trivy-action",
            ),
            ("GitHub/CodeQL-Action@main", "github/codeql-action"),
            ("./.github/actions/local", "./.github"),
            ("docker://alpine:3", "docker:/"),
        ] {
            assert_eq!(action_name(uses), expected, "{uses}");
        }
    }

    /// TOTAL (ADR-015 D3): nothing a repo commits as a workflow makes the
    /// reader panic, and nothing that is not a workflow becomes one.
    #[test]
    fn nothing_malformed_becomes_a_workflow() {
        for refused in [
            "",
            "\t- not a workflow",
            "name: ci\n",
            "[]",
            "null\n",
            "on:\n",
            "just a sentence",
            "a: *undefined\n",
        ] {
            assert_eq!(Workflow::parse(refused), None, "{refused:?}");
        }
    }
}
