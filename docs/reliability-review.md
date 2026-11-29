# Reliability Fitness Review

**Target:** `/Users/jeffbailey/Projects/foss/leading/openlore` (mixed: Rust + TypeScript application code, Dockerfiles/Compose, OpenTofu IaC, systemd/Caddy host config, GitHub Actions CI/CD)
Config: fitness-config.toml
Effective weights: architecture=14 security=14 algorithms=10 data=10 performance=10 reliability=10 testing=10 accessibility=8 process=8 maintainability=6

## Summary

Overall fitness score: 6.7 / 10 -- Needs Attention (mean of Observability, Availability Design, Timeout/Retry Hygiene, CI/CD Maturity, Incident Readiness, Capacity Planning, Container/Deploy Hygiene; no CRITICAL cap applied)

| Dimension | Score | Key Finding |
|-----------|-------|-------------|
| Observability | 6/10 | Strong structured JSON logs, CloudWatch filters, and Logs Insights queries; no request/trace IDs or HTTP latency histograms, and `openlore-labeler` emits `tracing` logs with no subscriber |
| Availability Design | 6/10 | `/healthz`/`/readyz`, `restart: unless-stopped`, OOM priority ordering, and Lambda blue-green aliases; no SIGTERM graceful shutdown/drain in any Rust HTTP server, single EC2 host, and no `/healthz` on `openlore-labeler` |
| Timeout/Retry Hygiene | 5/10 | Explicit timeouts on AWS SDK, GitHub, index-query, and publish-http clients; 27 of 28 CI jobs omit `timeout-minutes` (360-min default), and ATProto DID/PDS HTTP clients lack read/overall timeouts |
| CI/CD Maturity | 7/10 | Strong test/arch/probe gates, Trivy scans, cosign signing, SBOM/SLSA provenance, and auto-rollback deploys; unpinned actions in non-image jobs, missing job timeouts, and gitignored `Cargo.lock` |
| Incident Readiness | 8/10 | CloudWatch alarms with embedded runbook pointers, response playbooks, alarm test-fire verbs, synthetic probes, and documented backup/restore; `review-app` health timer lacks CLI/unit timeouts |
| Capacity Planning | 7/10 | Tight container CPU/memory/swap/PID/DuckDB limits, Lambda reserved concurrency + kill switch, and indexer/review-app rate limiters; `openlore-review-app` HTTP accept loop lacks connection cap and header read timeout |
| Container/Deploy Hygiene | 8/10 | Distroless nonroot images pinned by digest, read-only rootfs, `cap_drop: [ALL]`, `init: true`, Trivy scanning, cosign/SLSA attestations, and IMDS isolation; no native Compose/Dockerfile healthcheck |

## Detailed Findings

### Finding 1: 27 of 28 GitHub Actions jobs omit `timeout-minutes`
- **Severity:** HIGH
- **Confidence:** 10/10
- **Dimension:** Timeout/Retry Hygiene
- **Location:** .github/workflows/ci.yml:36
- **Description:** Across the repository's 6 GitHub Actions workflow files (28 jobs total), 27 jobs omit `timeout-minutes` and inherit the 360-minute (6-hour) GitHub Actions default. Only `.github/workflows/publish-contract.yml:60` sets a job-level `timeout-minutes: 45` (and `.github/workflows/ci.yml:664` sets step-level `timeout-minutes: 15` on one step). Additionally, several `curl` calls in CI smoke/wait steps (`.github/workflows/ci.yml:207`, `.github/workflows/ci.yml:604`, `.github/workflows/ci.yml:656`, `atproto/scripts/contract-roundtrip.sh:60`) omit `--max-time`.
- **Evidence:** All 13 jobs in `.github/workflows/ci.yml` (`fmt` at `:36`, `clippy` at `:47`, `deny` at `:59`, `check-arch` at `:71`, `check-probes` at `:87`, `msrv` at `:104`, `test` at `:129`, `rio-object-store` at `:185`, `release-guard` at `:259`, `review-app-build` at `:281`, `review-app-image` at `:320`, `indexer-build` at `:434`, `indexer-image` at `:501`), all 7 jobs in `.github/workflows/deploy-pds-check.yml`, all 4 jobs in `.github/workflows/release.yml`, both jobs in `.github/workflows/nightly.yml`, and `smoke` in `.github/workflows/formula-smoke.yml:31` have no `timeout-minutes`.
- **Impact:** A hung network fetch, stalled test, or stuck Docker daemon in a PR-gating or release job blocks merges and burns runner minutes for up to 6 hours before failing.
- **Remediation:** Add an explicit `timeout-minutes` to every job sized to 2-3x normal runtime (e.g., `15` for lint/check jobs, `30` for `test`/`build`, `45` for `mutants`/`release`), and pass `--max-time 15` to all CI `curl` calls:
```yaml
jobs:
  test:
    name: test (acceptance stage)
    runs-on: ubuntu-latest
    timeout-minutes: 30
```

### Finding 2: Outbound ATProto DID and PDS HTTP clients omit read/overall timeouts
- **Severity:** HIGH
- **Confidence:** 9/10
- **Dimension:** Timeout/Retry Hygiene
- **Location:** crates/adapter-atproto-did/src/peer_resolve.rs:269
- **Description:** Multiple outbound HTTP clients in the ATProto DID and PDS adapters rely on `reqwest` defaults instead of setting explicit connect and total request timeouts. In `reqwest` 0.12, the async `reqwest::Client` has **no** default request or connect timeout (infinite).
- **Evidence:**
  - `crates/adapter-atproto-did/src/peer_resolve.rs:269-271` (`fetch_plc_did_document`): `reqwest::Client::builder().build()` sets neither `.connect_timeout()` nor `.timeout()`. In `crates/openlore-indexer/src/ingest_pass.rs:850-852`, this call is only bounded by `self.deadline` (the 25-minute pass deadline).
  - `crates/adapter-atproto-pds/src/lib.rs:362-364` and `crates/adapter-atproto-pds/src/peer_read.rs:145-147`: both set `.connect_timeout(Duration::from_secs(10))` with no `.timeout(...)`, leaving an accept-but-never-respond PDS able to hang indefinitely.
  - `crates/adapter-atproto-did/src/peer_resolve.rs:446-448` and `crates/adapter-atproto-did/src/peer_resolve.rs:482-484`: `reqwest::blocking::Client::builder().build()` relies on the blocking client default rather than explicit connect and request timeouts.
- **Impact:** A slow or black-holed PLC directory response during `openlore-indexer` verification stalls the verification loop until the 25-minute pass deadline expires, failing the entire pass (`exit 2`, alarm A2). A hung PDS response during CLI publish or peer pull hangs the command indefinitely.
- **Remediation:** Reuse a shared client configured with explicit connect and total request timeouts (matching `crates/adapter-index-query/src/lib.rs:82-84` and `crates/adapter-github/src/client.rs:553-558`):
```rust
let client = reqwest::Client::builder()
    .connect_timeout(Duration::from_secs(5))
    .timeout(Duration::from_secs(15))
    .build()?;
```

### Finding 3: `openlore-review-app` HTTP server accepts unbounded connections without a header read timeout
- **Severity:** HIGH
- **Confidence:** 9/10
- **Dimension:** Capacity Planning
- **Location:** crates/openlore-review-app/src/http.rs:323
- **Description:** `openlore-review-app`'s `accept_loop` spawns a new Tokio task for every accepted TCP socket with no concurrency semaphore and configures `hyper`'s `http1::Builder::new()` without `.header_read_timeout(...)` or a timer. By contrast, both `crates/adapter-xrpc-query-server/src/lib.rs:331-364` and `crates/openlore-labeler/src/http.rs:297-369` bound concurrent connections with `Semaphore::new(64)` and enforce a 10-second `header_read_timeout`.
- **Evidence:** `crates/openlore-review-app/src/http.rs:323-338` runs `loop { let (stream, _) = listener.accept().await?; tokio::spawn(async move { ... http1::Builder::new().serve_connection(TokioIo::new(stream), service).await; }); }`. The container is constrained to `mem_limit: 192m`, `memswap_limit: 192m`, and `pids_limit: 128` (`deploy/review-app/host/compose.yaml:23-25`).
- **Impact:** A burst of traffic or slow-header clients (slowloris) can accumulate unbounded tasks and open sockets in the 192 MB container, exhausting memory or file descriptors and triggering an OOM kill (alarm A-3).
- **Remediation:** Mirror `adapter-xrpc-query-server`: gate `accept_loop` with a `tokio::sync::Semaphore` (e.g., 64 slots) and set `.timer(TokioTimer::new()).header_read_timeout(Duration::from_secs(10))` on `http1::Builder::new()`.

### Finding 4: No SIGTERM graceful shutdown or in-flight request draining in Rust HTTP servers
- **Severity:** HIGH
- **Confidence:** 9/10
- **Dimension:** Availability Design
- **Location:** crates/openlore-review-app/src/http.rs:306
- **Description:** None of the three long-running Rust HTTP servers (`openlore-review-app`, `openlore-indexer`, `openlore-labeler`) installs a `SIGTERM` handler to stop accepting new connections, drain in-flight HTTP requests, and close DuckDB handles cleanly before exiting.
- **Evidence:** `crates/openlore-review-app/src/http.rs:306-315`, `crates/adapter-xrpc-query-server/src/lib.rs:330-369`, and `crates/openlore-labeler/src/http.rs:291-373` run infinite accept loops with no shutdown future; `tokio::signal::unix` is not used anywhere under `crates/`. Although `deploy/review-app/host/compose.yaml:17,29` sets `init: true` and `stop_grace_period: 20s` and `deploy/indexer/host/compose.yaml:23,25` sets `init: true` and `stop_grace_period: 5s`, `SIGTERM` terminates the process immediately via default OS signal disposition.
- **Impact:** During every Recreate deploy or host reboot, active user requests (such as OAuth callbacks, claim approvals, or search queries) are aborted mid-flight and DuckDB connections exit without a clean shutdown flush.
- **Remediation:** Add `signal` to `tokio` features, listen for `SignalKind::terminate()` (and `ctrl_c`), break out of the accept loop, call `hyper_util::server::graceful::GracefulShutdown` with a bounded drain timeout (e.g., 15s for review-app, 3s for indexer), and let DuckDB handles drop cleanly.

### Finding 5: Unpinned third-party GitHub Actions in commit, acceptance, nightly, and release workflows
- **Severity:** MEDIUM
- **Confidence:** 10/10
- **Dimension:** CI/CD Maturity
- **Location:** .github/workflows/ci.yml:41
- **Description:** While the image-publishing jobs (`review-app-build`, `review-app-image`, `indexer-build`, `indexer-image`) and `deploy-pds-check.yml:50,75` pin actions to full commit SHAs, 63 `uses:` references across the other jobs use mutable branch or major-version tags. In addition, `.github/workflows/nightly.yml` has no `concurrency:` group and its `mutants` job (`.github/workflows/nightly.yml:28`) omits a `permissions:` block.
- **Evidence:** `.github/workflows/ci.yml:41,52,55,64,65,145,154,155`, `.github/workflows/nightly.yml:33-35,73-74`, `.github/workflows/publish-contract.yml:80-81`, and `.github/workflows/release.yml:76,86,87,241,264,296` reference `dtolnay/rust-toolchain@stable`, `Swatinem/rust-cache@v2`, `taiki-e/install-action@v2`, `sigstore/cosign-installer@v3`, `docker/login-action@v3`, and `softprops/action-gh-release@v2`.
- **Impact:** An upstream breaking change or compromised tag on a third-party action (especially in `release.yml`, which holds `contents: write` and `id-token: write`) can break CI/releases or alter build behavior unexpectedly.
- **Remediation:** Pin every third-party and first-party action across all workflows to a full 40-character commit SHA with a version comment (matching `review-app-image`), and add `concurrency:` and explicit `permissions: { contents: read }` to `.github/workflows/nightly.yml`.

### Finding 6: Unbounded AWS CLI calls and missing `TimeoutStartSec` in review-app health timer
- **Severity:** MEDIUM
- **Confidence:** 9/10
- **Dimension:** Timeout/Retry Hygiene
- **Location:** deploy/review-app/host/health-timer.sh:28
- **Description:** The `review-app-health.service` oneshot unit generated by `deploy/review-app/host/health-timer.sh:28-37` specifies no `TimeoutStartSec`, and `emit()` (`deploy/review-app/host/health-timer.sh:64-70`) invokes `aws logs put-log-events` and `create-log-stream` with no `timeout` wrapper or `--cli-connect-timeout`/`--cli-read-timeout`. By contrast, `deploy/indexer/host/health-timer.sh:32-34,62-64` wraps every `aws` call in `timeout 15` and sets `TimeoutStartSec=90s` on its unit.
- **Evidence:** `deploy/review-app/host/health-timer.sh:34-37` defines `[Service]` with only `Type=oneshot` and `ExecStart=...`, and lines `64-70` run bare `aws logs ...`. Meanwhile, `deploy/tofu/environments/prod/review-app.tf:92` configures alarm `A-3` (`openlore-review-app-down-or-restarted`) with `treat_missing_data = "notBreaching"`.
- **Impact:** A stalled CloudWatch Logs API call hangs the oneshot service indefinitely; systemd will not start subsequent 1-minute timer runs while the unit remains active, silently disabling the hung-container auto-restart guard and OOM/restart alerting (`A-3`).
- **Remediation:** Add `TimeoutStartSec=50s` to `review-app-health.service` and wrap every `aws` invocation in `timeout 15 aws ... --cli-connect-timeout 5 --cli-read-timeout 10` (matching `deploy/indexer/host/health-timer.sh:62-64`).

### Finding 7: Gitignored `Cargo.lock` prevents deterministic binary and container builds
- **Severity:** MEDIUM
- **Confidence:** 9/10
- **Dimension:** CI/CD Maturity
- **Location:** .gitignore:4
- **Description:** `Cargo.lock` is ignored at `.gitignore:4`, so neither CI image builds (`.github/workflows/ci.yml:298`, `.github/workflows/ci.yml:451`) nor release binary builds (`.github/workflows/release.yml:183`) can pass `--locked`. (Note that `.github/workflows/release.yml:239` still comments "from the committed Cargo.lock".)
- **Evidence:** `.gitignore:4` contains `Cargo.lock`, and `.github/workflows/ci.yml:298-299` explicitly notes `# No --locked: Cargo.lock is gitignored in this workspace (same as release.yml).`
- **Impact:** Rebuilding the same git commit at a later time (e.g., during a security hotfix or rollback rebuild) resolves different transitive crate versions, risking unexpected regressions or build failures from upstream releases.
- **Remediation:** Remove `Cargo.lock` from `.gitignore`, commit it (standard Rust guidance for workspaces shipping binaries and services), and pass `--locked` to `cargo build --release` in `ci.yml` and `release.yml`.

### Finding 8: `openlore-labeler` discards `tracing` logs and exposes no health endpoint
- **Severity:** MEDIUM
- **Confidence:** 9/10
- **Dimension:** Observability
- **Location:** crates/openlore-labeler/src/main.rs:61
- **Description:** `openlore-labeler` emits `tracing::info!` at startup (`crates/openlore-labeler/src/main.rs:61`), but neither depends on `tracing-subscriber` (`crates/openlore-labeler/Cargo.toml`) nor installs any subscriber, so all `tracing` output is silently dropped. In addition, `crates/openlore-labeler/src/http.rs:43-54` only serves `/.well-known/did.json` and `/xrpc/com.atproto.label.queryLabels`, with no `/healthz` or `/readyz` endpoint.
- **Evidence:** `crates/openlore-labeler/src/main.rs:44-69` calls `tracing::info!(%bound, did = %labeler_did, "openlore-labeler listening")` with zero `tracing_subscriber` initialization anywhere in the crate; `crates/openlore-labeler/src/http.rs:43-54` returns `404` for `/healthz`.
- **Impact:** Operators running `openlore-labeler` receive no structured startup/error logs and have no dedicated health probe endpoint for container orchestrators or reverse proxies.
- **Remediation:** Initialize a JSON `tracing_subscriber` (or emit structured JSON lines matching `openlore-indexer` and `openlore-review-app`) in `crates/openlore-labeler/src/main.rs`, and add a lightweight `GET /healthz` route in `crates/openlore-labeler/src/http.rs`.

### Finding 9: No request/trace ID correlation or HTTP golden-signal latency/error metrics
- **Severity:** MEDIUM
- **Confidence:** 8/10
- **Dimension:** Observability
- **Location:** crates/openlore-review-app/src/wiring.rs:229
- **Description:** Both `openlore-review-app` and `openlore-indexer` emit disciplined, privacy-safe structured JSON event logs and wire CloudWatch log metric filters for liveness and KPIs, but neither service attaches a request/trace ID (`x-request-id` / W3C `traceparent`) to logs or outbound calls, and neither emits HTTP latency histograms (P50/P95/P99) or per-route traffic/error-rate metrics.
- **Evidence:** `crates/openlore-review-app/src/wiring.rs:229-236` logs domain events without request/trace IDs and `crates/openlore-indexer/src/run.rs:656-672` logs only truncation/store-error events; a workspace-wide search found no `traceparent`, `request_id`, `metrics::`, `prometheus`, or `opentelemetry` usage in `crates/`.
- **Impact:** Diagnosing tail-latency regressions or correlating a user-facing 5xx across Caddy, the app, and downstream GitHub/PDS/PLC calls requires manual timestamp correlation across separate log streams.
- **Remediation:** Generate or propagate a per-request correlation ID on inbound HTTP requests (logging it on error/slow-request lines without PII) and emit periodic or per-request route status + latency bucket summaries (or a loopback `/metrics` scrape endpoint) for golden-signal visibility.

### Finding 10: No native `HEALTHCHECK` in Dockerfiles or Compose files
- **Severity:** LOW
- **Confidence:** 8/10
- **Dimension:** Container/Deploy Hygiene
- **Location:** deploy/indexer/host/compose.yaml:19
- **Description:** Neither `deploy/indexer/host/compose.yaml:19` nor `deploy/review-app/host/compose.yaml:14` defines a Compose `healthcheck:`, and neither `crates/openlore-indexer/Dockerfile` nor `crates/openlore-review-app/Dockerfile` defines a `HEALTHCHECK` instruction. Because both images use shell-less `distroless`, host-side systemd timers (`health-timer.sh`) probe `/healthz` through Caddy and restart hung containers after 3 failures, mitigating runtime risk.
- **Evidence:** `deploy/indexer/host/compose.yaml:19-66` and `deploy/review-app/host/compose.yaml:14-51` have no `healthcheck:` block.
- **Impact:** `docker ps` and Compose cannot natively report container health (`healthy`/`unhealthy`) or gate `depends_on: condition: service_healthy` if additional services are added later.
- **Remediation:** Consider adding a lightweight built-in HTTP loopback healthcheck subcommand (e.g., `openlore-review-app healthcheck`) callable directly by Compose `healthcheck:` without adding a shell to the distroless image.

## Dimension Breakdown

### Observability (6/10)
- **Evidence:** `deploy/review-app/host/compose.yaml:44-51`, `deploy/indexer/host/compose.yaml:58-65`, `deploy/tofu/environments/prod/indexer.tf:44-216`, `deploy/tofu/environments/prod/review-app.tf:30-156`, `deploy/tofu/environments/prod-indexer/monitoring.tf:20-388`, `crates/openlore-labeler/src/main.rs:61`.
- **Issues found:** No request/trace ID propagation or HTTP golden-signal latency/traffic/error histograms; `openlore-labeler` calls `tracing::info!` with no subscriber installed.
- **Recommendations:** Initialize logging in `openlore-labeler`; add correlation IDs and HTTP latency/status summaries to `openlore-review-app` and `openlore-indexer`.

### Availability Design (6/10)
- **Evidence:** `crates/openlore-review-app/src/http.rs:136-137,306-315`, `crates/adapter-xrpc-query-server/src/lib.rs:78,330-369`, `crates/openlore-labeler/src/http.rs:43-54,291-373`, `deploy/indexer/host/compose.yaml:23-34`, `deploy/review-app/host/compose.yaml:16-29`, `deploy/indexer/host/index.caddy:44-48`, `deploy/review-app/host/app.caddy:17-19`, `deploy/tofu/environments/prod-indexer/lambda.tf:157-195`.
- **Issues found:** No `SIGTERM` graceful shutdown/drain in any of the three Rust HTTP servers; single EC2 host for PDS + review-app + host indexer (single replica, Recreate deploys cause brief 503s); `openlore-labeler` has no `/healthz` route; no formal SLO dashboard or error-budget policy.
- **Recommendations:** Implement `SIGTERM` graceful shutdown with bounded connection draining in all three HTTP servers; add `/healthz` to `openlore-labeler`.

### Timeout/Retry Hygiene (5/10)
- **Evidence:** `.github/workflows/ci.yml:36-501`, `.github/workflows/publish-contract.yml:60`, `crates/adapter-atproto-did/src/peer_resolve.rs:269,446,482`, `crates/adapter-atproto-pds/src/lib.rs:362`, `crates/adapter-atproto-pds/src/peer_read.rs:145`, `crates/adapter-s3-index-object/src/client_settings.rs:46-56`, `crates/adapter-github/src/client.rs:553-558`, `crates/adapter-index-query/src/lib.rs:82-84`, `crates/adapter-publish-http/src/lib.rs:88-90`, `deploy/review-app/host/health-timer.sh:28-37,64-70`, `deploy/tofu/environments/prod-indexer/schedule.tf:24-26,48-50`.
- **Issues found:** 27 of 28 CI jobs lack `timeout-minutes`; `peer_resolve.rs:269` has no connect/read timeout; `adapter-atproto-pds` sets connect timeout only with no read/overall timeout; `review-app/host/health-timer.sh` lacks `TimeoutStartSec` and `aws` timeouts; no circuit breakers or jittered retry backoff on external HTTP calls.
- **Recommendations:** Add `timeout-minutes` to every CI job; add explicit connect+request timeouts to `adapter-atproto-did::peer_resolve` and `adapter-atproto-pds`; bound `aws` CLI calls and add `TimeoutStartSec` in `deploy/review-app/host/health-timer.sh`.

### CI/CD Maturity (7/10)
- **Evidence:** `.github/workflows/ci.yml:1-751`, `.github/workflows/deploy-pds-check.yml:1-344`, `.github/workflows/release.yml:1-368`, `.github/workflows/nightly.yml:1-139`, `.github/workflows/publish-contract.yml:1-89`, `.github/workflows/formula-smoke.yml:1-43`, `.gitignore:4`, `deploy/review-app/deploy.sh:1-120`, `deploy/indexer/deploy.sh:1-120`, `deploy/indexer/lambda.sh:1-120`.
- **Issues found:** 63 unpinned action references across non-image jobs; 27/28 jobs missing `timeout-minutes`; `nightly.yml` missing `concurrency` and `mutants` missing `permissions`; `Cargo.lock` gitignored, preventing `--locked` deterministic builds.
- **Recommendations:** Pin all actions by SHA; add `timeout-minutes` everywhere; commit `Cargo.lock` and build with `--locked`.

### Incident Readiness (8/10)
- **Evidence:** `deploy/tofu/environments/prod/indexer.tf:110-169`, `deploy/tofu/environments/prod/review-app.tf:37-156`, `deploy/tofu/environments/prod-indexer/monitoring.tf:101-330`, `docs/feature/bluesky-claim-review-app/devops/monitoring-alerting.md:1-141`, `docs/feature/indexer-deployment/devops/monitoring-alerting.md:1-137`, `deploy/README.md:182-208,434-599`, `deploy/indexer/README.md:1-120`, `docs/feature/fix-go-live-runbook-gaps/rca.md`.
- **Issues found:** `review-app` health timer can hang silently without firing `A-3` (`treat_missing_data = "notBreaching"`); no formal postmortem template or status page (reasonable for a single-operator project).
- **Recommendations:** Harden `deploy/review-app/host/health-timer.sh` with unit/CLI timeouts so `A-3` cannot go silently blind.

### Capacity Planning (7/10)
- **Evidence:** `deploy/indexer/host/compose.yaml:31-46`, `deploy/review-app/host/compose.yaml:23-37`, `deploy/tofu/environments/prod-indexer/lambda.tf:28-32,68-71,109-112`, `deploy/tofu/environments/prod-indexer/monitoring.tf:167-285`, `crates/adapter-xrpc-query-server/src/lib.rs:331-340`, `crates/openlore-review-app/src/http.rs:323-338`, `crates/openlore-review-app/src/limiter.rs:34-111`, `deploy/README.md:440-520`.
- **Issues found:** `openlore-review-app` HTTP server has no connection concurrency cap or `header_read_timeout`; no automated recurring load test in CI.
- **Recommendations:** Add a connection semaphore and `header_read_timeout` to `crates/openlore-review-app/src/http.rs`.

### Container/Deploy Hygiene (8/10)
- **Evidence:** `crates/openlore-indexer/Dockerfile:14-31`, `crates/openlore-review-app/Dockerfile:10-22`, `deploy/indexer/host/compose.yaml:19-66`, `deploy/review-app/host/compose.yaml:14-51`, `.github/workflows/ci.yml:357-413,670-738`, `.github/workflows/deploy-pds-check.yml:141-344`.
- **Issues found:** No native `HEALTHCHECK` in Dockerfiles or `healthcheck:` in Compose files (compensated by host systemd timers); no `.dockerignore` (mitigated by CI staging directories).
- **Recommendations:** Optionally add a built-in loopback healthcheck subcommand for native Compose `healthcheck:` reporting.

## Action Items (up to 5, by impact)

1. [HIGH] Add explicit `timeout-minutes` to all 27 uncovered GitHub Actions jobs and `--max-time` to CI `curl` calls -- .github/workflows/ci.yml:36
2. [HIGH] Add explicit connect and total request timeouts to ATProto DID and PDS HTTP clients -- crates/adapter-atproto-did/src/peer_resolve.rs:269
3. [HIGH] Cap concurrent connections with a `Semaphore` and set `header_read_timeout` in `openlore-review-app` -- crates/openlore-review-app/src/http.rs:323
4. [HIGH] Implement `SIGTERM` graceful shutdown and in-flight request draining in `openlore-review-app`, `openlore-indexer`, and `openlore-labeler` -- crates/openlore-review-app/src/http.rs:306
5. [MEDIUM] Add `TimeoutStartSec` and `timeout`-wrapped `aws` CLI calls to `review-app` health timer, and commit `Cargo.lock` for `--locked` builds -- deploy/review-app/host/health-timer.sh:28

## Reference

Based on [Fundamentals of Reliability Engineering](https://jeffbailey.us/blog/2025/11/17/fundamentals-of-reliability-engineering/), [Fundamentals of Monitoring and Observability](https://jeffbailey.us/blog/2025/11/16/fundamentals-of-monitoring-and-observability/), [Fundamentals of Software Availability](https://jeffbailey.us/blog/2025/12/23/fundamentals-of-software-availability/), [Fundamentals of Timeouts](https://jeffbailey.us/blog/2026/02/01/fundamentals-of-timeouts/) and guidance from https://jeffbailey.us/categories/fundamentals/
