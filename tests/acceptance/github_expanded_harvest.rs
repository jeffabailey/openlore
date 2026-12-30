//! github-public-info-and-profile-card — Slice G1 executable oracle (ADR-093).
//!
//! Driving port: the REAL `openlore` binary over a REAL DuckDB store, pointed
//! at an in-process public GitHub REST stub via `OPENLORE_GITHUB_API_BASE`.
//!
//! Covers:
//! - Consolidated repo harvesting (`git/trees/HEAD?recursive=1`, `languages`,
//!   `community/profile`, and already-fetched `topics`) staying within `<= 7`
//!   HTTP requests per repo.
//! - Expanded seeded-philosophy detection (polyglot lockfiles, IaC,
//!   reproducible builds, DevSecOps, API-first, BDD, static type safety,
//!   resolved repo topics) with zero unseeded topic leaks (`KPI-PV-6`) and
//!   zero auto-persisted claims (`I-SCR-1`).
//! - Expanded `scrape person` rendering of `social_accounts`, public `orgs`,
//!   and bounded 90-day `events/public` external activity.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};
use std::thread;

use crate::support;

#[allow(unused_imports)]
use support::*;

struct MiniGithub {
    base_url: String,
    paths: Arc<Mutex<Vec<String>>>,
    stop: Arc<AtomicBool>,
}

impl MiniGithub {
    fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind ephemeral port");
        let addr = listener.local_addr().expect("local addr");
        listener.set_nonblocking(true).expect("nonblocking");
        let paths = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));

        let paths_bg = Arc::clone(&paths);
        let stop_bg = Arc::clone(&stop);
        thread::spawn(move || {
            while !stop_bg.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let _ = stream.set_nonblocking(false);
                        let mut buf = [0u8; 4096];
                        let n = stream.read(&mut buf).unwrap_or(0);
                        let req = String::from_utf8_lossy(&buf[..n]);
                        let path = req
                            .lines()
                            .next()
                            .and_then(|l| l.split_whitespace().nth(1))
                            .unwrap_or("/")
                            .to_string();
                        paths_bg.lock().unwrap().push(path.clone());
                        let (status, body) = route(&path);
                        let resp = format!(
                            "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                            body.len()
                        );
                        let _ = stream.write_all(resp.as_bytes());
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(std::time::Duration::from_millis(5));
                    }
                    Err(_) => break,
                }
            }
        });

        Self {
            base_url: format!("http://{addr}"),
            paths,
            stop,
        }
    }

    fn harvest_request_count(&self) -> usize {
        let paths = self.paths.lock().unwrap();
        let mut seen_repo_meta = false;
        paths
            .iter()
            .filter(|p| {
                let base = p.split('?').next().unwrap_or(p.as_str());
                if base.ends_with("/contents/.github/openlore-authority") {
                    return false;
                }
                if base == "/repos/acme/polyglot" {
                    if seen_repo_meta {
                        return false; // second read is ADR-087 observe_repo
                    }
                    seen_repo_meta = true;
                }
                true
            })
            .count()
    }
}

impl Drop for MiniGithub {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

fn route(path: &str) -> (&'static str, &'static str) {
    let base = path.split('?').next().unwrap_or(path);
    match base {
        "/repos/acme/polyglot" => (
            "200 OK",
            r#"{
                "id": 9001,
                "full_name": "acme/polyglot",
                "html_url": "https://github.com/acme/polyglot",
                "private": false,
                "fork": false,
                "archived": false,
                "default_branch": "main",
                "language": "TypeScript",
                "topics": ["local-first", "unknown-meme"],
                "license": {"spdx_id": "MIT"},
                "owner": {"id": 42, "login": "acme", "type": "Organization"}
            }"#,
        ),
        "/repos/acme/polyglot/git/trees/HEAD" | "/repos/acme/polyglot/git/trees/main" => (
            "200 OK",
            r#"{
                "sha": "abc123",
                "truncated": false,
                "tree": [
                    {"path": "pnpm-lock.yaml", "type": "blob"},
                    {"path": "flake.nix", "type": "blob"},
                    {"path": "flake.lock", "type": "blob"},
                    {"path": "SECURITY.md", "type": "blob"},
                    {"path": "openapi.yaml", "type": "blob"},
                    {"path": "features/checkout.feature", "type": "blob"},
                    {"path": "features/step_definitions/checkout.ts", "type": "blob"},
                    {"path": "docs/adrs/001-init.md", "type": "blob"}
                ]
            }"#,
        ),
        "/repos/acme/polyglot/languages" => ("200 OK", r#"{"TypeScript": 40000, "Rust": 10000}"#),
        "/repos/acme/polyglot/community/profile" => (
            "200 OK",
            r#"{
                "health_percentage": 85,
                "files": {
                    "contributing": {"html_url": "https://github.com/acme/polyglot/blob/main/CONTRIBUTING.md"}
                }
            }"#,
        ),
        "/repos/acme/polyglot/readme" => (
            "200 OK",
            r#"{"size": 4200, "html_url": "https://github.com/acme/polyglot/blob/main/README.md"}"#,
        ),
        "/repos/acme/polyglot/tags" => ("200 OK", r#"[{"name": "v1.2.0"}]"#),
        "/repos/acme/polyglot/contributors" => (
            "200 OK",
            r#"[{"login": "priya", "id": 7, "type": "User", "contributions": 50}]"#,
        ),
        "/users/priya" => (
            "200 OK",
            r#"{
                "login": "priya",
                "id": 7,
                "name": "Priya Raman",
                "bio": "Local-first systems engineer",
                "company": "OpenLore Labs",
                "location": "Seattle, WA",
                "blog": "https://priya.dev",
                "avatar_url": "https://avatars.githubusercontent.com/u/7",
                "twitter_username": "priyadev",
                "public_gists": 4,
                "followers": 120,
                "following": 15,
                "public_repos": 2,
                "created_at": "2018-03-10T00:00:00Z",
                "html_url": "https://github.com/priya"
            }"#,
        ),
        "/users/priya/social_accounts" => (
            "200 OK",
            r#"[{"provider": "bluesky", "url": "https://bsky.app/profile/priya.bsky.social"}]"#,
        ),
        "/users/priya/orgs" => (
            "200 OK",
            r#"[{"login": "openlore-org", "avatar_url": "https://avatars.githubusercontent.com/u/99"}]"#,
        ),
        "/users/priya/events/public" => (
            "200 OK",
            r#"[
                {"type": "PushEvent", "repo": {"name": "external/lib"}},
                {"type": "PullRequestReviewEvent", "repo": {"name": "external/tool"}}
            ]"#,
        ),
        "/users/priya/repos" => ("200 OK", "[]"),
        _ => ("404 Not Found", r#"{"message": "Not Found"}"#),
    }
}

/// G1-1: `scrape github` uses consolidated endpoints (<= 7 requests), emits
/// expanded seeded philosophies, drops unseeded topics (KPI-PV-6), and
/// persists zero claims without signing (I-SCR-1).
///
/// @driving_port @real-io @happy
#[test]
fn scrape_github_detects_expanded_seeded_signals_and_ignores_unseeded_topics() {
    let env = TestEnv::initialized();
    let github = MiniGithub::start();

    let outcome = run_openlore_scrape(
        &env,
        &["scrape", "github", "acme/polyglot"],
        &github.base_url,
    );
    assert_eq!(
        outcome.status, 0,
        "scrape github must succeed;\nstdout:\n{}\nstderr:\n{}",
        outcome.stdout, outcome.stderr
    );
    let out = &outcome.stdout;
    for expected in [
        // A root `pnpm-lock.yaml` pins the dependencies (ADR-015 D2).
        "org.openlore.philosophy.dependency-pinning",
        // A root OpenAPI file is a published contract (ADR-015 D2).
        "org.openlore.philosophy.api-first",
        // Feature files WITH step definitions (ADR-015 D2).
        "org.openlore.philosophy.behavior-driven-development",
        // The owner declared the topic (unchanged).
        "org.openlore.philosophy.local-first",
    ] {
        assert!(
            out.contains(expected),
            "expected expanded philosophy {expected} in scrape output:\n{out}"
        );
    }
    // ADR-015 D2 refuses what acme/polyglot's evidence does not show:
    // TypeScript at 80% counts for type-safety only from I2 and only with a
    // strict root tsconfig, and Rust is 20% of the code; a Nix flake fixes the
    // inputs, not the output, and provisions nothing; `SECURITY.md` is not a
    // scanner in the pipeline; `docs/adrs/` is none of the folders the
    // documentation-first rule names; and version tags promise nothing.
    for refused in [
        "org.openlore.philosophy.type-safety",
        "org.openlore.philosophy.memory-safety",
        "org.openlore.philosophy.infrastructure-as-code",
        "org.openlore.philosophy.reproducible-builds",
        "org.openlore.philosophy.devsecops",
        "org.openlore.philosophy.documentation-first",
        "org.openlore.philosophy.test-driven",
        "org.openlore.philosophy.semantic-versioning",
    ] {
        assert!(
            !out.contains(refused),
            "WHAT: {refused} was inferred from evidence that does not show it.\n\
             WHY: a rule fires only when its evidence meets the philosophy's own \
             definition (ADR-015 D2).\n\
             HOW: refuse this evidence for that philosophy.\nstdout:\n{out}"
        );
    }
    assert!(
        !out.contains("unknown-meme"),
        "unseeded repo topic must never produce a candidate (KPI-PV-6):\n{out}"
    );
    assert!(
        github.harvest_request_count() <= 7,
        "consolidated repo harvest must stay <= 7 requests, made {}",
        github.harvest_request_count()
    );
    assert_no_claim_persisted(&env);
}

/// G1-2: `scrape person` displays social links, public organizations, and
/// recent external contribution/review activity (90-day window).
///
/// @driving_port @real-io @happy
#[test]
fn scrape_person_displays_social_links_orgs_and_recent_external_activity() {
    let env = TestEnv::initialized();
    let github = MiniGithub::start();

    let outcome = run_openlore_scrape(
        &env,
        &["scrape", "person", "priya", "--repos", "0"],
        &github.base_url,
    );
    assert_eq!(
        outcome.status, 0,
        "scrape person must succeed;\nstdout:\n{}\nstderr:\n{}",
        outcome.stdout, outcome.stderr
    );
    let out = &outcome.stdout;
    for expected in [
        "Priya Raman (@priya)",
        "Local-first systems engineer",
        "https://bsky.app/profile/priya.bsky.social",
        "openlore-org",
        "external/lib",
        "external/tool",
    ] {
        assert!(
            out.contains(expected),
            "expected {expected:?} in scrape person output:\n{out}"
        );
    }
    assert_no_claim_persisted(&env);
}
