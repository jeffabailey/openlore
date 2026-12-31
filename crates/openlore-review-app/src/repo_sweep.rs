//! The repo sweep's effect shell (ADR-016 D8, I-PUB-2): ask GitHub about
//! every repo the store names, then carry out the pure verdicts of
//! `review_domain::repo_sweep`.
//!
//! Deleting cannot be undone, so this module holds one rule of its own: a
//! sweep GitHub did not fully answer deletes NOTHING. One failed batch fails
//! the whole answer, the control repo of ADR-016 D8 guards every batch inside
//! the GitHub adapter, and a sweep with no actions writes nothing and says
//! nothing.
//!
//! The sweep asks GitHub DIRECTLY, not out of the gate's five-minute memory:
//! a repo made private four minutes ago must not wait for the memory to run
//! out. What it learns it then gives the gate, so every page agrees with the
//! store at once, and it drops the held card of a repo page whose name is
//! gone (ADR-014 D5).

use std::sync::Arc;
use std::time::Duration;

use ports::{PublicRepos, RepoName};
use review_domain::repo_page::scan_key;
use review_domain::repo_sweep::{name_of_path, sweep, SweepVerdict};
use review_ports::{RepoSweepAction, SweptCounts};

use crate::http::App;
use crate::wiring::{emit, LogEvent};

/// How long the app waits for a sweep at start before it serves its first
/// page (ADR-016 D8). After it the sweep goes on in the background.
pub(crate) const START_BUDGET: Duration = Duration::from_secs(5);

/// Sweep once, now. `Some` when the store was swept (even if nothing
/// changed), `None` when nothing was touched at all.
pub(crate) async fn sweep_once(app: &App) -> Option<SweptCounts> {
    sweep_with(
        app.repo_gate.as_ref(),
        app.repo_sweep.as_ref(),
        &app.public_repos,
        &app.public_scans,
        app.public_repos.now(),
    )
    .await
}

/// One sweep over the two ports it needs, the gate it tells and the moment
/// it started (ADR-016 D8). `now` is taken BEFORE the first GitHub request,
/// so a slow answer cannot stretch the gate's five minutes (I-PUB-1).
///
/// `Some` when the store was swept (even if nothing changed), `None` when
/// nothing was touched at all.
pub(crate) async fn sweep_with(
    asked_of: &dyn ports::PublicRepoGatePort,
    store: &dyn review_ports::RepoSweepPort,
    gate: &crate::public_repo_gate::PublicRepoGate,
    cards: &crate::public_scans::PublicRepoScans,
    asked_at: u64,
) -> Option<SweptCounts> {
    let held = match store.named_repos() {
        Ok(held) => held,
        Err(_) => {
            emit(LogEvent::SweepGithubFailed(STORE_REFUSED));
            return None;
        }
    };
    let names = asked_names(&held);
    if names.is_empty() {
        return Some(SweptCounts::default());
    }
    let answer = ask_github(asked_of, &names).await?;
    // The pages learn what the sweep learnt BEFORE the store is changed, so
    // a store write that fails still leaves every name GitHub stopped
    // calling public hidden at once.
    gate.hold_answer(&answer, asked_at);
    let actions = actions_of(&names, &answer);
    let counts = match store.apply_sweep(&actions) {
        Ok(counts) => counts,
        Err(_) => {
            // Never the error's own text: it carries the statement, and the
            // statement carries the name.
            emit(LogEvent::SweepGithubFailed(STORE_REFUSED));
            return None;
        }
    };
    // A held card of a repo whose name is gone may not be shown again. A
    // name that still serves a public repo keeps its card until the card
    // expires, even when another repo took the name: both are public, and
    // dropping every public card at each sweep would spend the scan budget.
    for action in &actions {
        if !matches!(action, RepoSweepAction::DeleteOtherThan { .. }) {
            cards.forget(&card_key(action.full_name()));
        }
    }
    Some(counts)
}

/// The fixed label a store the sweep could not read or write is reported
/// under. One label, so a refused read and a refused write are one kind of
/// trouble and neither carries a statement or a name.
pub(crate) const STORE_REFUSED: &str = "store_refused";

/// The key the repo page's held card is kept under (ADR-014 D5).
fn card_key(full_name: &str) -> String {
    match full_name.split_once('/') {
        Some((owner, name)) => scan_key(owner, name),
        None => full_name.to_ascii_lowercase(),
    }
}

/// The names to ask GitHub about. A stored text that is no repo name cannot
/// be asked about, and so is never swept.
fn asked_names(held: &[String]) -> std::collections::BTreeSet<RepoName> {
    held.iter().filter_map(|full| name_of_path(full)).collect()
}

/// Every verdict that changes something, as the store's port takes it. A
/// `Keep` is not an action: a sweep sends nothing it does not mean to change.
fn actions_of(
    names: &std::collections::BTreeSet<RepoName>,
    answer: &PublicRepos,
) -> Vec<RepoSweepAction> {
    sweep(names, answer)
        .into_iter()
        .filter_map(|(name, verdict)| {
            let full_name = name.full_name();
            match verdict {
                SweepVerdict::Keep => None,
                SweepVerdict::DeleteEverything => {
                    Some(RepoSweepAction::DeleteEverything { full_name })
                }
                SweepVerdict::DeleteOtherThan(keeps) => {
                    Some(RepoSweepAction::DeleteOtherThan { full_name, keeps })
                }
                SweepVerdict::Renamed {
                    repo_id,
                    new_full_name,
                } => Some(RepoSweepAction::Renamed {
                    full_name,
                    repo_id,
                    new_full_name,
                }),
            }
        })
        .collect()
}

/// GitHub's answer about every stored name. The adapter asks 100 at a time
/// and joins the answers; ONE failed request fails the whole answer, so a
/// sweep that saw half of GitHub deletes nothing (ADR-016 D8).
async fn ask_github(
    asked_of: &dyn ports::PublicRepoGatePort,
    names: &std::collections::BTreeSet<RepoName>,
) -> Option<PublicRepos> {
    let names: Vec<RepoName> = names.iter().cloned().collect();
    match asked_of.public_repos(&names).await {
        Ok(answer) => Some(answer),
        Err(e) => {
            // The fixed label of the failure's kind only: never the error's
            // own text, which names the repo it was reading.
            emit(LogEvent::SweepGithubFailed(e.label()));
            None
        }
    }
}

/// Sweep once and say so when something went, never panicking out of the
/// caller: a sweep is never the reason the app stops serving.
pub(crate) async fn sweep_and_report(app: Arc<App>) {
    let swept = tokio::spawn(async move {
        if let Some(counts) = sweep_once(&app).await.filter(SweptCounts::touched_anything) {
            emit(LogEvent::ReposSwept(counts));
        }
    })
    .await;
    if swept.is_err() {
        emit(LogEvent::SweepGithubFailed("sweep_panicked"));
    }
}

/// Sweep every `interval` for as long as the app runs (ADR-016 D8). A sweep
/// that fails or panics is one sweep: the next one still happens.
pub(crate) fn sweep_every(app: Arc<App>, interval: Duration) {
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(interval).await;
            sweep_and_report(app.clone()).await;
        }
    });
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;
    use std::sync::Mutex;

    use adapter_github_visibility::{GithubVisibilityGate, SecretToken};
    use ports::PublicRepo;
    use review_ports::{RepoSweepPort, ReviewStoreError};

    use super::*;
    use crate::public_repo_gate::PublicRepoGate;
    use crate::public_scans::PublicRepoScans;

    /// A fixed moment, far from any real clock, so a timestamp the sweep
    /// took itself cannot pass for the one it was given.
    const STARTED_AT: u64 = 1_700_000_000;

    /// A localhost GitHub that answers the gate's question: the control repo
    /// of ADR-016 D8 is public, every other name asked about is answered and
    /// not public. `held_ms` holds each answer back, as a slow GitHub does.
    fn github_that_calls_nothing_public(held_ms: u64) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let base = format!("http://{}", listener.local_addr().expect("addr"));
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let mut stream = stream;
                let variables = read_variables(&mut stream);
                std::thread::sleep(Duration::from_millis(held_ms));
                let mut data = serde_json::Map::new();
                let mut index = 0usize;
                while let (Some(owner), Some(name)) = (
                    variables.get(format!("o{index}")).and_then(|v| v.as_str()),
                    variables.get(format!("n{index}")).and_then(|v| v.as_str()),
                ) {
                    let full_name = format!("{owner}/{name}");
                    let public = full_name == "rust-lang/rust";
                    data.insert(
                        format!("r{index}"),
                        serde_json::json!({
                            "databaseId": 100 + index,
                            "nameWithOwner": full_name,
                            "visibility": if public { "PUBLIC" } else { "PRIVATE" },
                            "isPrivate": !public,
                        }),
                    );
                    index += 1;
                }
                let body = serde_json::json!({ "data": data }).to_string();
                let reply = format!(
                    "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\n\
                     content-length: {}\r\nconnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(reply.as_bytes());
            }
        });
        base
    }

    fn read_variables(stream: &mut std::net::TcpStream) -> serde_json::Value {
        let mut reader = BufReader::new(stream.try_clone().expect("clone"));
        let mut length = 0usize;
        loop {
            let mut line = String::new();
            if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                break;
            }
            if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                length = value.trim().parse().unwrap_or(0);
            }
        }
        let mut body = vec![0u8; length];
        reader.read_exact(&mut body).expect("the request body");
        let body: serde_json::Value = serde_json::from_slice(&body).expect("a JSON body");
        body["variables"].clone()
    }

    /// A store that names one repo and records what it was asked to do, or
    /// refuses the read or the write.
    struct RecordingStore {
        names: Vec<String>,
        refuse_read: bool,
        refuse_write: bool,
        applied: Mutex<Vec<Vec<RepoSweepAction>>>,
    }

    impl RecordingStore {
        fn naming(full_name: &str) -> Self {
            Self {
                names: vec![full_name.to_string()],
                refuse_read: false,
                refuse_write: false,
                applied: Mutex::new(Vec::new()),
            }
        }

        fn applied(&self) -> Vec<Vec<RepoSweepAction>> {
            self.applied.lock().expect("lock").clone()
        }
    }

    impl RepoSweepPort for RecordingStore {
        fn named_repos(&self) -> Result<Vec<String>, ReviewStoreError> {
            if self.refuse_read {
                return Err(ReviewStoreError("the store refused the read".into()));
            }
            Ok(self.names.clone())
        }

        fn apply_sweep(
            &self,
            actions: &[RepoSweepAction],
        ) -> Result<SweptCounts, ReviewStoreError> {
            self.applied.lock().expect("lock").push(actions.to_vec());
            if self.refuse_write {
                return Err(ReviewStoreError("the store refused the write".into()));
            }
            Ok(SweptCounts {
                suggestions_deleted: 1,
                ..SweptCounts::default()
            })
        }
    }

    const WATCHED: &str = "tidal-labs/streamline";

    /// ADR-016 D1: the answer is held under the moment the ASKING started.
    /// GitHub is held back here, so a sweep that stamped its own clock at
    /// the end would hold the answer under a later moment, and the gate
    /// would name the repo for longer than GitHub's five minutes allow.
    #[tokio::test]
    async fn the_answer_is_held_under_the_moment_the_asking_started() {
        let store = RecordingStore::naming(WATCHED);
        let github = GithubVisibilityGate::connect(
            &github_that_calls_nothing_public(700),
            SecretToken::of("t"),
        )
        .expect("a gate");
        let gate = PublicRepoGate::default();

        let swept = sweep_with(
            &github,
            &store,
            &gate,
            &PublicRepoScans::default(),
            STARTED_AT,
        )
        .await;

        assert!(swept.is_some(), "the store was swept");
        let name = RepoName::parse_path(WATCHED).expect("a repo name");
        assert!(
            gate.held(std::slice::from_ref(&name), STARTED_AT + 299)
                .verdict(&name)
                .is_definitely_not_public(),
            "the answer is held from the moment the sweep began"
        );
        assert!(
            !gate
                .held(std::slice::from_ref(&name), STARTED_AT + 301)
                .verdict(&name)
                .is_definitely_not_public(),
            "and runs out five minutes after THAT moment, not after the answer came"
        );
    }

    /// ADR-016 D8: the held card of a repo that is gone goes with its rows,
    /// so its page cannot be served from memory when the name is public
    /// again. The card of a repo nobody swept stays.
    #[tokio::test]
    async fn the_held_card_of_a_repo_that_is_gone_goes_too() {
        use crate::public_scans::{tests::card, ScanAdmission};
        use review_domain::repo_page::{CompleteScan, PUBLIC_SCAN_LIFETIME_SECS};
        let cards = PublicRepoScans::default();
        for full in [WATCHED, "priyaraman/tidepool"] {
            cards.store(
                card_key(full),
                CompleteScan::of(card(full)).expect("a finished scan"),
                PUBLIC_SCAN_LIFETIME_SECS,
            );
        }
        let is_held =
            |full: &str| matches!(cards.admit(&card_key(full), None), ScanAdmission::Cached(_));
        assert!(is_held(WATCHED), "setup");

        let store = RecordingStore::naming(WATCHED);
        let github = GithubVisibilityGate::connect(
            &github_that_calls_nothing_public(0),
            SecretToken::of("t"),
        )
        .expect("a gate");
        sweep_with(
            &github,
            &store,
            &PublicRepoGate::default(),
            &cards,
            STARTED_AT,
        )
        .await
        .expect("swept");

        assert!(!is_held(WATCHED));
        assert!(is_held("priyaraman/tidepool"));
    }

    /// ADR-016 D8: the pages learn it before the store is changed, so a
    /// store that refuses the write still hides the repo at once.
    #[tokio::test]
    async fn the_gate_hides_the_repo_even_when_the_store_refuses_the_write() {
        let mut store = RecordingStore::naming(WATCHED);
        store.refuse_write = true;
        let github = GithubVisibilityGate::connect(
            &github_that_calls_nothing_public(0),
            SecretToken::of("t"),
        )
        .expect("a gate");
        let gate = PublicRepoGate::default();

        let swept = sweep_with(
            &github,
            &store,
            &gate,
            &PublicRepoScans::default(),
            STARTED_AT,
        )
        .await;

        assert_eq!(swept, None, "nothing was swept");
        let name = RepoName::parse_path(WATCHED).expect("a repo name");
        assert!(
            gate.held(std::slice::from_ref(&name), STARTED_AT)
                .verdict(&name)
                .is_definitely_not_public(),
            "the name is hidden all the same"
        );
        assert_eq!(store.applied().len(), 1, "the write was tried once");
    }

    /// A store the sweep cannot read is one failure, reported under the one
    /// fixed label, and GitHub is not even asked.
    #[tokio::test]
    async fn a_store_that_refuses_the_read_sweeps_nothing() {
        let mut store = RecordingStore::naming(WATCHED);
        store.refuse_read = true;
        let github = GithubVisibilityGate::connect(
            &github_that_calls_nothing_public(0),
            SecretToken::of("t"),
        )
        .expect("a gate");

        let swept = sweep_with(
            &github,
            &store,
            &PublicRepoGate::default(),
            &PublicRepoScans::default(),
            STARTED_AT,
        )
        .await;

        assert_eq!(swept, None);
        assert!(store.applied().is_empty(), "nothing was applied");
        // One line, one fixed label, nothing else: no name and no text.
        let (event, fields) = crate::wiring::line_of(LogEvent::SweepGithubFailed(STORE_REFUSED));
        assert_eq!(event, "repos.sweep.failed");
        assert_eq!(fields.len(), 1);
        assert_eq!(fields[0].0, "github_error");
        assert_eq!(fields[0].1, serde_json::json!(STORE_REFUSED));
    }

    /// A GitHub that does not answer never reaches the store: nothing may
    /// be deleted for an answer nobody got (ADR-016 D8).
    #[tokio::test]
    async fn a_github_error_never_reaches_the_store() {
        let store = RecordingStore::naming(WATCHED);
        // No token: GraphQL answers 401, which is a refused token.
        let github = GithubVisibilityGate::connect(&github_that_calls_nothing_public(0), None)
            .expect("a gate with no token");

        let swept = sweep_with(
            &github,
            &store,
            &PublicRepoGate::default(),
            &PublicRepoScans::default(),
            STARTED_AT,
        )
        .await;

        assert_eq!(swept, None);
        assert!(
            store.applied().is_empty(),
            "a sweep with no answer applies nothing"
        );
    }

    fn name(full: &str) -> RepoName {
        RepoName::parse_path(full).expect("a repo name")
    }

    /// A stored text that is no repo name is never asked about, so it is
    /// never swept either.
    #[test]
    fn only_a_real_repo_name_is_asked_about() {
        let held = [
            "tidal-labs/streamline".to_string(),
            "not a repo".to_string(),
            "a/b/c".to_string(),
        ];
        assert_eq!(asked_names(&held), [name("tidal-labs/streamline")].into());
    }

    /// Only what changes becomes an action, and each action carries the
    /// name GitHub was asked about.
    #[test]
    fn a_kept_name_is_no_action_and_a_card_key_is_its_lower_case_path() {
        let watched = name("tidal-labs/streamline");
        let kept = name("priyaraman/cargo");
        let names = [watched.clone(), kept.clone()].into();
        let answer = PublicRepos {
            answered: [watched.clone(), kept.clone()].into(),
            public: [(
                kept,
                PublicRepo {
                    repo_id: 9,
                    full_name: "priyaraman/cargo".to_string(),
                },
            )]
            .into(),
            ..Default::default()
        };
        assert_eq!(
            actions_of(&names, &answer),
            vec![
                RepoSweepAction::DeleteOtherThan {
                    full_name: "priyaraman/cargo".to_string(),
                    keeps: 9,
                },
                RepoSweepAction::DeleteEverything {
                    full_name: "tidal-labs/streamline".to_string(),
                },
            ]
        );
        // Nothing is answered: nothing is an action.
        assert!(actions_of(&names, &PublicRepos::default()).is_empty());
        assert_eq!(card_key("Tidal-Labs/Streamline"), "tidal-labs/streamline");
    }
}
