//! ADR-016 D1 / D8: more names than one request may carry travel as several
//! requests, and the ANSWER of a sweep is all of them or none.
//!
//! A hand-rolled GitHub on localhost, so one request of two can fail while
//! the other answers — what no shared double can do. It answers the gate's
//! GraphQL question from the variables it was sent, the way GitHub does: a
//! renamed repo answers under its NEW `nameWithOwner`, a private one with
//! `isPrivate: true`, and `rust-lang/rust` is the control of ADR-016 D8.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

use adapter_github_visibility::{GithubVisibilityGate, SecretToken};
use ports::{PublicRepoGatePort, RepoName};

/// The repo whose owner renamed it, and the name GitHub serves it under now.
const RENAMED_FROM: &str = "tidal-labs/streamline";
const RENAMED_TO: &str = "tidal-labs/current-rs";
/// A repo GitHub serves as private.
const PRIVATE: &str = "acme/secret";
const CONTROL: &str = "rust-lang/rust";

/// What the double does with one request.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Answer {
    /// Answer the question from its variables.
    Serve,
    /// Answer a server status: GitHub is there and cannot serve.
    Unavailable,
}

/// A localhost GitHub answering `plan[i]` to request `i`, and the variables
/// of every request it was sent.
fn github(plan: Vec<Answer>) -> (String, Arc<Mutex<Vec<serde_json::Value>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let base = format!("http://{}", listener.local_addr().expect("addr"));
    let asked: Arc<Mutex<Vec<serde_json::Value>>> = Arc::new(Mutex::new(Vec::new()));
    let seen = asked.clone();
    std::thread::spawn(move || {
        for (index, stream) in listener.incoming().flatten().enumerate() {
            let mut stream = stream;
            let body = read_request(&mut stream);
            let variables = body["variables"].clone();
            seen.lock().expect("lock").push(variables.clone());
            let reply = match plan.get(index).copied().unwrap_or(Answer::Serve) {
                Answer::Unavailable => "HTTP/1.1 503 Service Unavailable\r\n\
                     content-length: 0\r\nconnection: close\r\n\r\n"
                    .to_string(),
                Answer::Serve => {
                    let body = served(&variables).to_string();
                    format!(
                        "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\n\
                         content-length: {}\r\nconnection: close\r\n\r\n{body}",
                        body.len()
                    )
                }
            };
            let _ = stream.write_all(reply.as_bytes());
            let _ = stream.flush();
        }
    });
    (base, asked)
}

/// The request's JSON body, read by its `content-length`.
fn read_request(stream: &mut std::net::TcpStream) -> serde_json::Value {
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
    serde_json::from_slice(&body).expect("a JSON body")
}

/// What GitHub serves for the names in `variables`, alias by alias.
fn served(variables: &serde_json::Value) -> serde_json::Value {
    let mut data = serde_json::Map::new();
    let mut index = 0usize;
    while let (Some(owner), Some(name)) = (
        variables.get(format!("o{index}")).and_then(|v| v.as_str()),
        variables.get(format!("n{index}")).and_then(|v| v.as_str()),
    ) {
        let full_name = format!("{owner}/{name}");
        let repo = match full_name.as_str() {
            CONTROL => serde_json::json!({"databaseId": 724_712, "nameWithOwner": CONTROL,
                                          "visibility": "PUBLIC", "isPrivate": false}),
            // GitHub follows a rename: the old name answers with the new one.
            RENAMED_FROM => serde_json::json!({"databaseId": 55, "nameWithOwner": RENAMED_TO,
                                               "visibility": "PUBLIC", "isPrivate": false}),
            PRIVATE => serde_json::json!({"databaseId": 66, "nameWithOwner": PRIVATE,
                                          "visibility": "PRIVATE", "isPrivate": true}),
            _ => serde_json::json!({"databaseId": 1000 + index, "nameWithOwner": full_name,
                                    "visibility": "PUBLIC", "isPrivate": false}),
        };
        data.insert(format!("r{index}"), repo);
        index += 1;
    }
    serde_json::json!({ "data": data })
}

fn name(full: &str) -> RepoName {
    RepoName::parse_path(full).expect("a repo name")
}

/// 102 names: the renamed repo and the private one are in the SECOND
/// request (101 names would leave it one name only). Both facts come back,
/// and the control repo is asked in BOTH requests — not only in the first.
#[tokio::test]
async fn more_names_than_one_request_carries_come_back_whole_with_the_control_in_each() {
    let (base, asked) = github(vec![Answer::Serve, Answer::Serve]);
    let adapter =
        GithubVisibilityGate::connect(&base, SecretToken::of("gate-token")).expect("the gate");
    let mut names: Vec<RepoName> = (0..100)
        .map(|i| name(&format!("filler/repo-{i}")))
        .collect();
    names.push(name(RENAMED_FROM));
    names.push(name(PRIVATE));

    let answer = adapter.public_repos(&names).await.expect("one answer");

    assert_eq!(
        answer
            .elsewhere
            .get(&name(RENAMED_FROM))
            .map(|r| &r.full_name),
        Some(&RENAMED_TO.to_string()),
        "the renamed repo of the second request is public under its new name"
    );
    assert!(
        answer.answered.contains(&name(PRIVATE)) && !answer.public.contains_key(&name(PRIVATE)),
        "the private repo of the second request is answered and not public"
    );
    assert_eq!(answer.public.len(), 100, "every filler is public");
    assert_eq!(answer.answered.len(), 102, "every name was answered");

    let asked = asked.lock().expect("lock");
    assert_eq!(asked.len(), 2, "102 names are two requests");
    for (which, variables) in asked.iter().enumerate() {
        let text = variables.to_string();
        assert!(
            text.contains("rust-lang") && text.contains("\"rust\""),
            "request {which} asks about the control repo too: {text}"
        );
    }
}

/// One request of two that fails is not a partial answer: the whole read
/// fails, so a sweep that saw half of GitHub deletes nothing (ADR-016 D8).
#[tokio::test]
async fn one_failed_request_of_two_is_an_error_and_not_a_partial_answer() {
    let (base, asked) = github(vec![Answer::Serve, Answer::Unavailable]);
    let adapter =
        GithubVisibilityGate::connect(&base, SecretToken::of("gate-token")).expect("the gate");
    let mut names: Vec<RepoName> = (0..100)
        .map(|i| name(&format!("filler/repo-{i}")))
        .collect();
    names.push(name(RENAMED_FROM));

    let read = adapter.public_repos(&names).await;

    assert!(read.is_err(), "a failed request is no answer: {read:?}");
    assert_eq!(asked.lock().expect("lock").len(), 2, "both were asked");
}
