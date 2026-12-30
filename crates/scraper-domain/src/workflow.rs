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

use crate::shell_run;
use crate::yaml_node::Node;

/// The events that mean "on every change" (ADR-015 D2,
/// continuous-integration): a workflow run by a nightly schedule or by hand is
/// not run on every change.
pub const EVERY_CHANGE_TRIGGERS: [&str; 3] = ["push", "pull_request", "merge_group"];

/// Jobs read from one workflow. A file with more is still read; what is past
/// the bound is not, and no rule claims anything about it.
const MAX_JOBS: usize = 64;

/// Steps read from one job, on the same terms as [`MAX_JOBS`].
const MAX_STEPS: usize = 256;

/// One workflow, holding only what a run of it would do.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Workflow {
    /// The events it runs on, lowercased, as the file wrote them — a word, a
    /// list or the keys of a mapping are the same triggers.
    pub triggers: Vec<String>,
    /// The environment variables the workflow itself sets.
    pub env: Vec<String>,
    /// Its jobs that are NOT skipped.
    pub jobs: Vec<Job>,
}

/// One job that runs, holding only the steps that run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Job {
    pub env: Vec<String>,
    pub steps: Vec<Step>,
}

/// One step that runs: the action it uses, and the commands it starts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    /// The `uses:` reference, as written (`owner/repo/path@ref`).
    pub uses: Option<String>,
    /// What its `run:` script really executes
    /// ([`shell_run::commands_of`]) — comments and echoed text are gone.
    pub commands: Vec<String>,
    pub env: Vec<String>,
}

impl Workflow {
    /// Read one workflow file, or `None` when it is not a workflow this reader
    /// can hold (malformed YAML, too deeply nested, or not a mapping).
    /// PURE + total.
    pub fn parse(text: &str) -> Option<Workflow> {
        let document = Node::parse(text)?;
        let triggers = triggers_of(&document);
        let jobs = document.at("jobs").map(jobs_of).unwrap_or_default();
        // A document that names neither a trigger nor a job is not a
        // workflow; reading it as an empty one would let a rule say "this
        // workflow runs nothing" about a file that is not one.
        if triggers.is_empty() && jobs.is_empty() {
            return None;
        }
        Some(Workflow {
            triggers,
            env: env_names(document.at("env")),
            jobs,
        })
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
        let named = |keys: &[String]| keys.iter().any(|key| key.eq_ignore_ascii_case(name));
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
            env: env_names(job.at("env")),
            steps: steps_of(job.at("steps")),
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
            env: env_names(step.at("env")),
        })
        .collect()
}

/// Whether a job or step is one `if: false` skips (ADR-015 D3).
fn is_skipped(node: &Node) -> bool {
    node.at("if").is_some_and(Node::is_literal_false)
}

/// The environment variable names an `env:` mapping sets.
fn env_names(env: Option<&Node>) -> Vec<String> {
    env.map(Node::keys).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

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
        ] {
            let workflow = Workflow::parse(&format!("name: ci\n{on}{jobs}"))
                .unwrap_or_else(|| panic!("{on:?} is a workflow"));
            assert!(workflow.runs_on_every_change(), "{on:?}");
        }
        for on in [
            "on:\n  schedule:\n    - cron: '0 3 * * *'\n  workflow_dispatch:\n",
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
