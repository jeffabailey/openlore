use super::*;

// -----------------------------------------------------------------------------
// Subprocess helpers — invoke the real `openlore` binary
// -----------------------------------------------------------------------------

/// Captured outcome of one `openlore` invocation.
#[derive(Debug)]
pub struct CliOutcome {
    pub status: i32,
    pub stdout: String,
    pub stderr: String,
}

/// Resolve a workspace binary's path robustly.
///
/// Prefers `CARGO_BIN_EXE_<name>` (cargo sets it for SAME-package bins; nextest
/// sets it for workspace bins), and falls back to deriving `target/<profile>/
/// <name>` from THIS test binary's own location. The fallback is what makes a
/// CROSS-package bin like `openlore-indexer` (a different package, wired as a
/// dev-dependency so it gets built) resolve under plain `cargo test` and under
/// any nextest version — not only when the env var happens to be set. Without
/// it, `assert_cmd::cargo::cargo_bin("openlore-indexer")` panics
/// "CARGO_BIN_EXE_openlore-indexer is unset" in CI (I-AV subprocess ATs).
pub fn resolve_workspace_bin(name: &str) -> std::path::PathBuf {
    if let Some(p) = std::env::var_os(format!("CARGO_BIN_EXE_{name}")) {
        return p.into();
    }
    // current_exe() for an integration test is target/<profile>/deps/<test>-<hash>
    // under cargo's classic layout, and deeper under the newer build-dir layout
    // (target/<profile>/build/<pkg>/<hash>/...). Walk up from the test binary to
    // the first directory that holds the bin, which is target/<profile> in both.
    let file = format!("{name}{}", std::env::consts::EXE_SUFFIX);
    let exe = std::env::current_exe().expect("current_exe for the test binary");
    let start = exe
        .parent()
        .expect("the test binary has a parent directory");
    if let Some(found) = start
        .ancestors()
        .map(|dir| dir.join(&file))
        .find(|candidate| candidate.is_file())
    {
        return found;
    }
    // Not built: keep the classic expectation so the spawn error names it.
    let mut dir = start.to_path_buf();
    if dir.ends_with("deps") {
        dir.pop(); // deps -> target/<profile>
    }
    dir.push(file);
    dir
}

/// Run `openlore <args>` with `OPENLORE_HOME` set to `env.home`, plus
/// the slice-01 stub env vars (`OPENLORE_DID`, `OPENLORE_KEY_SEED_HEX`)
/// that drive the in-binary IdentityPort adapter against the same
/// keypair `env.identity` advertises.
///
/// Provides no stdin; for scenarios that need to send `<Enter>` / `<Y>`
/// at the chained prompts use `run_openlore_with_stdin`.
pub fn run_openlore(env: &TestEnv, args: &[&str]) -> CliOutcome {
    run_openlore_with_stdin(env, args, "")
}

/// Run `openlore <args>` feeding `stdin_lines` (newline-joined) on
/// stdin. Used for the two-prompt chained flow: pass "\n" to confirm
/// the sign prompt, "Y\n" to confirm publish.
pub fn run_openlore_with_stdin(env: &TestEnv, args: &[&str], stdin_lines: &str) -> CliOutcome {
    use std::io::Write;

    let bin = assert_cmd::cargo::cargo_bin("openlore");
    let mut cmd = Command::new(&bin);
    cmd.args(args)
        .env_clear()
        .env("OPENLORE_HOME", &env.home)
        .env("OPENLORE_DID", env.identity.author_did())
        .env("OPENLORE_KEY_SEED_HEX", &env.identity.seed_hex)
        // Step 05-08: point the in-binary `AtProtoPdsAdapter` at the
        // in-process FakePds HTTP server so the subprocess can publish
        // claims without leaving the test process. The fake's URL is
        // dynamic (random port) so it must be threaded explicitly.
        .env("OPENLORE_PDS_ENDPOINT", env.pds.endpoint_url())
        // PATH is required for libc / dynamic linker resolution on
        // some hosts; pass through the parent's PATH so `cargo bin`
        // can launch.
        .env("PATH", std::env::var("PATH").unwrap_or_default())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let mut child = cmd
        .spawn()
        .unwrap_or_else(|e| panic!("spawn openlore at {:?}: {e}", bin));

    if !stdin_lines.is_empty() {
        let stdin = child.stdin.as_mut().expect("stdin pipe");
        stdin
            .write_all(stdin_lines.as_bytes())
            .expect("write stdin");
    }
    // Close stdin so the child observes EOF if it's waiting on a prompt.
    drop(child.stdin.take());

    let output = child.wait_with_output().expect("wait_with_output");
    CliOutcome {
        status: output.status.code().unwrap_or(-1),
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
    }
}

/// Convenience: run with the scripting-mode `--no-tty` flag and the
/// implied `Enter` then `Y`. Used by scenarios that don't care about
/// the interactive prompt itself — only the observable result.
pub fn run_openlore_no_tty(env: &TestEnv, args: &[&str]) -> CliOutcome {
    todo!("DELIVER: invoke run_openlore_with_stdin with the standard scripting confirmations")
}

/// Run the `openlore` binary with the per-peer resolver endpoint wired so
/// the in-binary `IdentityPort::resolve_peer` resolves `peer_did` against
/// the supplied `PeerPds` base URL instead of the real PLC directory.
///
/// Mirrors [`run_openlore`] (clean env + the slice-01 stub seams) and adds
/// the `OPENLORE_PEER_PDS_ENDPOINT_<encoded_did>` env var the production
/// resolver reads. Promoted to shared support (step 03-02) so the
/// `peer_subscribe`, `peer_pull`, `counter_claim`, and `federated_query`
/// scaffolds reuse one slice-03 peer-resolver seam.
pub fn run_openlore_with_peer_resolver(
    env: &TestEnv,
    args: &[&str],
    peer_did: &str,
    peer_endpoint: &str,
) -> CliOutcome {
    let bin = assert_cmd::cargo::cargo_bin("openlore");
    let output = Command::new(&bin)
        .args(args)
        .env_clear()
        .env("OPENLORE_HOME", &env.home)
        .env("OPENLORE_DID", env.identity.author_did())
        .env("OPENLORE_KEY_SEED_HEX", &env.identity.seed_hex)
        .env("OPENLORE_PDS_ENDPOINT", env.pds.endpoint_url())
        .env(peer_resolver_env_var(peer_did), peer_endpoint)
        .env("PATH", std::env::var("PATH").unwrap_or_default())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .unwrap_or_else(|e| panic!("spawn openlore at {bin:?}: {e}"));

    CliOutcome {
        status: output.status.code().unwrap_or(-1),
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
    }
}

/// Like [`run_openlore_with_peer_resolver`] but feeds `stdin_lines` on
/// stdin so the two-prompt counter-claim flow (sign + publish) can be
/// confirmed. The peer-resolver seam lets the counter verb resolve the
/// target peer's DID for the `counters: <cid> (by <peer_did>)` preview
/// line. Used by CC-1: pass "\nY\n" to confirm Enter (sign) then Y (publish).
pub fn run_openlore_with_peer_resolver_stdin(
    env: &TestEnv,
    args: &[&str],
    peer_did: &str,
    peer_endpoint: &str,
    stdin_lines: &str,
) -> CliOutcome {
    use std::io::Write;

    let bin = assert_cmd::cargo::cargo_bin("openlore");
    let mut cmd = Command::new(&bin);
    cmd.args(args)
        .env_clear()
        .env("OPENLORE_HOME", &env.home)
        .env("OPENLORE_DID", env.identity.author_did())
        .env("OPENLORE_KEY_SEED_HEX", &env.identity.seed_hex)
        .env("OPENLORE_PDS_ENDPOINT", env.pds.endpoint_url())
        .env(peer_resolver_env_var(peer_did), peer_endpoint)
        .env("PATH", std::env::var("PATH").unwrap_or_default())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let mut child = cmd
        .spawn()
        .unwrap_or_else(|e| panic!("spawn openlore at {bin:?}: {e}"));
    if !stdin_lines.is_empty() {
        let stdin = child.stdin.as_mut().expect("stdin pipe");
        stdin
            .write_all(stdin_lines.as_bytes())
            .expect("write stdin");
    }
    drop(child.stdin.take());

    let output = child.wait_with_output().expect("wait_with_output");
    CliOutcome {
        status: output.status.code().unwrap_or(-1),
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
    }
}

/// The per-peer resolver env-var NAME for a DID. Encoding: uppercase the
/// DID and replace every non-`[A-Z0-9]` character with `_` so the result
/// is a legal POSIX environment-variable name. This MUST agree with the
/// production resolver's lookup (adapter-atproto-did `peer_resolve`).
///
/// `did:plc:rachel-test` → `OPENLORE_PEER_PDS_ENDPOINT_DID_PLC_RACHEL_TEST`.
pub fn peer_resolver_env_var(did: &str) -> String {
    let encoded: String = did
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_uppercase()
            } else {
                '_'
            }
        })
        .collect();
    format!("OPENLORE_PEER_PDS_ENDPOINT_{encoded}")
}
