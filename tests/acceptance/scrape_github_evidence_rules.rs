//! evidence-based-philosophy-inference, slice I1: `openlore scrape github`
//! proposes only the philosophies the scanned evidence supports (ADR-015 D2).
//!
//! Driving port: the REAL `openlore` binary, pointed at an in-process public
//! GitHub REST stub via `OPENLORE_GITHUB_API_BASE`. The CLI holds no token, so
//! it reads the same public endpoints the review app's scan does.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{
    atomic::{AtomicBool, AtomicUsize, Ordering},
    Arc,
};
use std::thread;

use crate::support;

#[allow(unused_imports)]
use support::*;

/// A public GitHub serving exactly the two repos these scenarios describe.
struct PublicGithub {
    base_url: String,
    stop: Arc<AtomicBool>,
    /// Requests whose method is not GET — the contents read of ADR-015 D3 is
    /// a POST, so a scrape that made one is visible here.
    non_get: Arc<AtomicUsize>,
}

impl PublicGithub {
    fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind ephemeral port");
        let addr = listener.local_addr().expect("local addr");
        listener.set_nonblocking(true).expect("nonblocking");
        let stop = Arc::new(AtomicBool::new(false));
        let stop_bg = Arc::clone(&stop);
        let non_get = Arc::new(AtomicUsize::new(0));
        let non_get_bg = Arc::clone(&non_get);
        thread::spawn(move || {
            while !stop_bg.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let _ = stream.set_nonblocking(false);
                        let mut buf = [0u8; 4096];
                        let n = stream.read(&mut buf).unwrap_or(0);
                        let req = String::from_utf8_lossy(&buf[..n]);
                        let start = req.lines().next().unwrap_or_default().to_string();
                        let mut words = start.split_whitespace();
                        let method = words.next().unwrap_or("GET").to_string();
                        let path = words.next().unwrap_or("/").to_string();
                        if method != "GET" {
                            non_get_bg.fetch_add(1, Ordering::Relaxed);
                        }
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
            stop,
            non_get,
        }
    }

    /// How many requests arrived with a method other than GET.
    fn non_get_requests(&self) -> usize {
        self.non_get.load(Ordering::Relaxed)
    }
}

impl Drop for PublicGithub {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

fn repo_body(name: &str, language: &str, topics: &str) -> String {
    format!(
        r#"{{"id": 9100, "full_name": "acme/{name}", "html_url": "https://github.com/acme/{name}",
            "private": false, "fork": false, "archived": false, "default_branch": "main",
            "language": "{language}", "topics": [{topics}], "license": {{"spdx_id": "MIT"}},
            "owner": {{"id": 42, "login": "acme", "type": "Organization"}}}}"#
    )
}

/// `acme/lures` holds every file the OLD rules read and the NEW ones refuse;
/// `acme/proved` holds what the definitions actually name (ADR-015 D2).
fn route(path: &str) -> (&'static str, String) {
    let base = path.split('?').next().unwrap_or(path);
    let ok = |body: String| ("200 OK", body);
    match base {
        "/repos/acme/lures" => ok(repo_body("lures", "C", "")),
        "/repos/acme/lures/git/trees/HEAD" | "/repos/acme/lures/git/trees/main" => ok(r#"{
            "sha": "lures", "truncated": false,
            "tree": [
                {"path": "README.md", "type": "blob"},
                {"path": "docs/guide.md", "type": "blob"},
                {"path": "Dockerfile", "type": "blob"},
                {"path": ".github/workflows/ci.yml", "type": "blob"},
                {"path": "SECURITY.md", "type": "blob"},
                {"path": "examples/demo/Cargo.lock", "type": "blob"},
                {"path": "tests/smoke.rs", "type": "blob"},
                {"path": "features/legacy.feature", "type": "blob"},
                {"path": "spec/wire_format.md", "type": "blob"},
                {"path": "flake.nix", "type": "blob"},
                {"path": "flake.lock", "type": "blob"},
                {"path": "rust-toolchain.toml", "type": "blob"},
                {"path": "src/main.c", "type": "blob"}
            ]}"#
        .to_string()),
        "/repos/acme/lures/languages" => ok(r#"{"C": 90000, "Rust": 10000}"#.to_string()),
        "/repos/acme/lures/readme" => ok(
            r#"{"size": 20000, "html_url": "https://github.com/acme/lures/blob/main/README.md"}"#
                .to_string(),
        ),
        "/repos/acme/proved" => ok(repo_body("proved", "Rust", r#""test-driven""#)),
        "/repos/acme/proved/git/trees/HEAD" | "/repos/acme/proved/git/trees/main" => ok(r#"{
            "sha": "proved", "truncated": false,
            "tree": [
                {"path": "Cargo.lock", "type": "blob"},
                {"path": ".github/workflows/ci.yml", "type": "blob"},
                {"path": "flake.nix", "type": "blob"},
                {"path": "flake.lock", "type": "blob"},
                {"path": "openapi.yaml", "type": "blob"},
                {"path": "infra/main.tf", "type": "blob"},
                {"path": "features/checkout.feature", "type": "blob"},
                {"path": "features/steps/checkout.rs", "type": "blob"},
                {"path": "specifications/0001-wire-format.md", "type": "blob"},
                {"path": "src/main.rs", "type": "blob"}
            ]}"#
        .to_string()),
        "/repos/acme/proved/languages" => ok(r#"{"Rust": 60000, "C": 40000}"#.to_string()),
        _ if base.ends_with("/tags") => ok("[]".to_string()),
        _ if base.ends_with("/contributors") => ok("[]".to_string()),
        _ => ("404 Not Found", r#"{"message": "Not Found"}"#.to_string()),
    }
}

/// The philosophy object ids the old rules over-fired (ADR-015 §1).
fn object_of(philosophy: &str) -> String {
    format!("org.openlore.philosophy.{philosophy}")
}

/// ```gherkin
/// Scenario: The CLI proposes nothing for files that only look the part
///   Given acme/lures is a tenth Rust, with a long README, a docs folder, a
///     Dockerfile, a CI folder, a SECURITY.md and a lockfile in an example
///   When someone runs `openlore scrape github acme/lures`
///   Then it exits 0, proposes none of those philosophies, and signs nothing
/// ```
#[test]
fn scrape_github_proposes_no_philosophy_the_evidence_does_not_support() {
    let env = TestEnv::initialized();
    let github = PublicGithub::start();

    let outcome = run_openlore_scrape(&env, &["scrape", "github", "acme/lures"], &github.base_url);

    assert_eq!(
        outcome.status, 0,
        "scrape github must succeed;\nstdout:\n{}\nstderr:\n{}",
        outcome.stdout, outcome.stderr
    );
    for philosophy in [
        "test-driven",
        "documentation-first",
        "infrastructure-as-code",
        "devsecops",
        "memory-safety",
        "type-safety",
        "dependency-pinning",
        "behavior-driven-development",
        "reproducible-builds",
        "semantic-versioning",
    ] {
        assert!(
            !outcome.stdout.contains(&object_of(philosophy)),
            "WHAT: `scrape github` proposed {philosophy} from evidence that does \
             not show it.\n\
             WHY: a rule fires only when its evidence meets the philosophy's own \
             definition (ADR-015 D2); a Dockerfile, a long README, a CI folder, a \
             SECURITY.md, a nested example lockfile, a `spec/` folder, a Nix \
             flake and a toolchain pin do not (ADR-015 §1, D2).\n\
             HOW: refuse this evidence for that philosophy.\nstdout:\n{}",
            outcome.stdout
        );
    }
    assert_no_claim_persisted(&env);
}

/// ```gherkin
/// Scenario: The CLI proposes each philosophy its evidence supports
///   Given acme/proved is mostly Rust, pins a root lockfile, pairs flake.nix
///     with flake.lock, publishes an OpenAPI file and Terraform, writes
///     feature files with step definitions and a specification folder, and
///     declares test-driven as a topic
///   When someone runs `openlore scrape github acme/proved`
///   Then each of those philosophies is proposed, and nothing is signed
/// ```
#[test]
fn scrape_github_proposes_each_philosophy_its_evidence_supports() {
    let env = TestEnv::initialized();
    let github = PublicGithub::start();

    let outcome = run_openlore_scrape(&env, &["scrape", "github", "acme/proved"], &github.base_url);

    assert_eq!(
        outcome.status, 0,
        "scrape github must succeed;\nstdout:\n{}\nstderr:\n{}",
        outcome.stdout, outcome.stderr
    );
    for philosophy in [
        "memory-safety",
        "type-safety",
        "dependency-pinning",
        "api-first",
        "infrastructure-as-code",
        "behavior-driven-development",
        "documentation-first",
        "test-driven",
    ] {
        assert!(
            outcome.stdout.contains(&object_of(philosophy)),
            "WHAT: `scrape github` did not propose {philosophy}.\n\
             WHY: acme/proved holds exactly the evidence that philosophy's \
             definition names (ADR-015 D2).\n\
             HOW: fire the rule for this evidence.\nstdout:\n{}",
            outcome.stdout
        );
    }
    // ADR-015 D2 + I-SCR-4: a share names what it measured.
    assert!(
        outcome.stdout.contains("Rust is 60% of the code"),
        "WHAT: `scrape github` proposed a share rule without saying how much of \
         the code it measured.\n\
         WHY: a share names the languages and their whole percentage, rounded \
         down, so a reader can check it (ADR-015 D2, I-SCR-4).\n\
         HOW: write the evidence as \"Rust is 60% of the code\".\nstdout:\n{}",
        outcome.stdout
    );
    assert!(
        !outcome.stdout.contains(&object_of("reproducible-builds")),
        "WHAT: a Nix flake was read as a reproducible build.\n\
         WHY: a flake fixes the inputs, not the output, so reproducible-builds \
         has no I1 rule (ADR-015 D2).\n\
         HOW: refuse the flake pair.\nstdout:\n{}",
        outcome.stdout
    );
    assert_no_claim_persisted(&env);
}

/// ```gherkin
/// Scenario: Without a token the CLI reads no file contents and says so by
///   staying silent
///   Given acme/proved's workflow runs `cargo test` on every push
///   When someone with no token runs `openlore scrape github acme/proved`
///   Then it exits 0, proposes what the paths prove, proposes no
///     continuous-integration, and never asks GitHub's GraphQL endpoint
/// ```
///
/// evidence-based-philosophy-inference, slice I2. ADR-015 D3: with no token
/// (the CLI), content rules are silent and path rules still work. The stub
/// answers only the public REST reads, so a scrape that tried to read the
/// contents would have to POST, which is counted here.
#[test]
fn scrape_github_without_a_token_stays_silent_on_the_content_rules() {
    let env = TestEnv::initialized();
    let github = PublicGithub::start();

    let outcome = run_openlore_scrape(&env, &["scrape", "github", "acme/proved"], &github.base_url);

    assert_eq!(
        outcome.status, 0,
        "scrape github must succeed with no token;\nstdout:\n{}\nstderr:\n{}",
        outcome.stdout, outcome.stderr
    );
    // The path rules still work: this is the same repo the scenario above
    // reads, so its path-proved philosophies must not go missing.
    assert!(
        outcome.stdout.contains(&object_of("dependency-pinning")),
        "WHAT: a scrape with no token lost a philosophy the file PATHS prove.\n\
         WHY: with no token the content rules are silent and the path rules \
         still work (ADR-015 D3).\n\
         HOW: keep the path rules running without a token.\nstdout:\n{}",
        outcome.stdout
    );
    for content_proved in [
        "continuous-integration",
        "devsecops",
        "reproducible-builds",
        "semantic-versioning",
    ] {
        assert!(
            !outcome.stdout.contains(&object_of(content_proved)),
            "WHAT: `scrape github` proposed {content_proved} without reading any \
             file contents.\n\
             WHY: with no token the contents cannot be read, and a rule that \
             cannot read its evidence says nothing (ADR-015 D2 Silence, D3).\n\
             HOW: fire the content rules only on contents that were read.\n\
             stdout:\n{}",
            outcome.stdout
        );
    }
    assert_eq!(
        github.non_get_requests(),
        0,
        "WHAT: a scrape with no token asked GitHub to run a query anyway.\n\
         WHY: the contents read needs a token; without one it is never made \
         (ADR-015 D3).\n\
         HOW: skip the contents read when there is no token."
    );
    assert_no_claim_persisted(&env);
}
