# Security Fitness Review

**Target:** Whole repository (`/Users/jeffbailey/Projects/foss/leading/openlore`)
Config: fitness-config.toml
Effective weights: architecture=14 security=14 algorithms=10 data=10 performance=10 reliability=10 testing=10 accessibility=8 process=8 maintainability=6
**Scanners:** `actionlint` (ran on `.github/workflows/*.yml`: 0 findings); `gitleaks`, `zizmor`, `osv-scanner`, `trivy`, and `cargo-audit` not installed locally (manual review; CVE status unverified locally beyond committed `deny.toml` and `.trivyignore` policies).

## Summary

Overall fitness score: 6.8 / 10 (mean of Input Validation, Authentication/Authorization, Data Protection, Dependency Security, Error Handling/Logging, Cryptography)
Status: Needs Attention

| Dimension | Score | Key Finding |
|-----------|-------|-------------|
| Input Validation | 4/10 | Unauthenticated SSRF in `adapter-atproto-oauth` (`RustlsHttpClient` bypasses `net-guard` and follows redirects) |
| Authentication/Authorization | 8/10 | Strong OAuth/DPoP/CSRF/session design; no idle session timeout and `actions/checkout` omits `persist-credentials: false` |
| Data Protection | 9/10 | Closed `LogEvent` catalogue, XChaCha20-Poly1305 at-rest encryption, HSTS, and transactional right-to-erasure |
| Dependency Security | 6/10 | Third-party GitHub Actions pinned to mutable branches/tags in privileged `release.yml` and `nightly.yml` jobs |
| Error Handling/Logging | 6/10 | Internal join/serde error strings returned in XRPC 500/400 responses; CSRF/Origin denials unlogged in `openlore-review-app` |
| Cryptography | 8/10 | Strong AEAD/ES256/OsRng/rustls posture and no committed live secrets; no repo-wide secret scanner in CI or pre-commit |

## Detailed Findings

### Finding 1: Unauthenticated SSRF in `openlore-review-app` OAuth HTTP Client
- **Severity:** HIGH
- **Confidence:** 9/10
- **Dimension:** Input Validation
- **Location:** `crates/adapter-atproto-oauth/src/lib.rs:232-244` (wired at `crates/adapter-atproto-oauth/src/client.rs:199-227` and invoked from `crates/openlore-review-app/src/routes/signin.rs:198`)
- **Description:** While `openlore-review-app` guards its DID resolver (`IdentityLookup::guarded_for_sign_in`) and PDS reader (`AtProtoIngestAdapter::guarded_for_page_loads`) with `net_guard::GuardedResolver` (`TransportPolicy::HttpsPublicOnly`) and disabled redirects, `adapter-atproto-oauth::RustlsHttpClient::with_timeout` builds a plain `reqwest::Client` without `GuardedResolver`, without `https_only(true)`, and with `reqwest`'s default redirect-following policy (up to 10 hops). Because `POST /signin` is unauthenticated and triggers OAuth discovery and Pushed Authorization Requests (PAR) against endpoints declared by the caller's DID document and PDS, an attacker can force the server to issue outbound HTTP/HTTPS requests to loopback (`127.0.0.1`, where the operator admin listener runs) or sibling containers on the `pds_default` Docker bridge network (`openlore-indexer:8080`, `pds`). Host-level IMDS hop limit 1 (`deploy/review-app/host/compose.yaml:8`) prevents AWS instance metadata theft, leaving blind/internal-network SSRF.
- **Evidence:**
  ```rust
  // crates/adapter-atproto-oauth/src/lib.rs:232-243
  pub fn with_timeout(timeout: Duration) -> Self {
      Self {
          client: reqwest::Client::builder()
              .timeout(timeout)
              .pool_max_idle_per_host(0)
              .build()
              .unwrap_or_default(),
      }
  }
  ```
- **Exploit scenario:** An unauthenticated attacker registers a handle whose DID document points `serviceEndpoint` to an attacker-controlled public PDS. Submitting that handle to `POST /signin` (with header `Origin: https://app.openlore.jeffbailey.us`) passes `IdentityLookup`'s `net-guard` check, then invokes `OAuthClientAdapter::begin_authorization`. The attacker's PDS responds to `/.well-known/oauth-protected-resource` with an authorization server URL that resolves via DNS to `127.0.0.1` or `172.18.0.x`, or returns a `302` redirect to `http://127.0.0.1:<admin-port>/admin/kpi` or `http://openlore-indexer:8080/healthz`. `RustlsHttpClient` follows the redirect or connects directly to the private IP, enabling internal port/service probing and blind GET/POST requests inside the container and `pds_default` network.
- **Remediation:** Construct `RustlsHttpClient` with `net_guard::GuardedResolver` (accepting `TransportPolicy` from `openlore-review-app` config so release builds enforce `TransportPolicy::HttpsPublicOnly`), disable automatic redirects (`.redirect(reqwest::redirect::Policy::none())`), and enforce `.https_only(true)` under `HttpsPublicOnly`:
  ```rust
  let mut builder = reqwest::Client::builder()
      .timeout(timeout)
      .pool_max_idle_per_host(0)
      .redirect(reqwest::redirect::Policy::none())
      .dns_resolver(Arc::new(net_guard::GuardedResolver::new(policy)));
  if matches!(policy, TransportPolicy::HttpsPublicOnly) {
      builder = builder.https_only(true);
  }
  ```

### Finding 2: Third-Party GitHub Actions Pinned to Mutable Branches/Tags in Privileged Workflows
- **Severity:** MEDIUM
- **Confidence:** 9/10
- **Dimension:** Dependency Security
- **Location:** `.github/workflows/release.yml:225-226,241,264,296`, `.github/workflows/nightly.yml:73-74`, `.github/workflows/ci.yml:41,52,55,64-65`
- **Description:** While `ci.yml`'s container image signing jobs pin `aquasecurity/trivy-action`, `sigstore/cosign-installer`, and `actions/attest-build-provenance` to 40-character commit SHAs, the `release` job in `release.yml` — which holds `contents: write`, `id-token: write`, and `attestations: write` — invokes third-party actions using mutable branch and major-tag references (`dtolnay/rust-toolchain@stable`, `Swatinem/rust-cache@v2`, `taiki-e/install-action@v2`, `sigstore/cosign-installer@v3`, `softprops/action-gh-release@v2`). Likewise, `nightly.yml`'s `live-contract-smoke` job (with `issues: write` and `secrets.GITHUB_TOKEN`) uses `sigstore/cosign-installer@v3` and `docker/login-action@v3`.
- **Evidence:**
  ```yaml
  # .github/workflows/release.yml:219-226, 264, 296
  permissions:
    contents: write
    id-token: write
    attestations: write
  steps:
    - uses: actions/checkout@v4
    - uses: dtolnay/rust-toolchain@stable
    - uses: Swatinem/rust-cache@v2
    ...
    - uses: sigstore/cosign-installer@v3
    ...
    - uses: softprops/action-gh-release@v2
  ```
- **Exploit scenario:** If an upstream third-party action tag (e.g., `@v2`, `@v3`) or branch (`@stable`) is hijacked via a compromised maintainer account, malicious code executes inside the `release` job with `id-token: write` and `contents: write`, enabling tampered release tarballs to be signed with the repository's valid OIDC identity and published to GitHub Releases.
- **Remediation:** Pin every third-party `uses:` reference across `.github/workflows/*.yml` (starting with `release.yml` and `nightly.yml`) to its full 40-character commit SHA with a version comment (matching the convention already used in `ci.yml:358,385,409`), and consider enabling Dependabot for `github-actions` updates.

### Finding 3: Internal Error Strings Exposed in Public XRPC Query Responses
- **Severity:** MEDIUM
- **Confidence:** 8/10
- **Dimension:** Error Handling and Logging
- **Location:** `crates/adapter-xrpc-query-server/src/dispatch.rs:98,110,122,135`
- **Description:** Although `IndexUnavailable` returns a sanitized JSON body (`{"error":"index_unavailable"}`), other error branches in `adapter-xrpc-query-server::dispatch` interpolate raw Rust `Display` strings directly into HTTP 500 and 400 response bodies (`search task: {join}`, `serialize response: {err}`, `read body: {reason}`, `parse request: {err}`). A Tokio `JoinError` from a panicked blocking task can include panic messages and internal module/type context, and raw `serde_json` / transport errors expose internal deserialization structure.
- **Evidence:**
  ```rust
  // crates/adapter-xrpc-query-server/src/dispatch.rs:107-112, 132-137
  match timeout_at(deadline, answer).await {
      Ok(Ok(Ok(results))) => results_answer(&results),
      Ok(Ok(Err(IndexUnavailable))) => index_unavailable(),
      Ok(Err(join)) => internal_error(format!("search task: {join}")),
      Err(_too_slow) => index_busy(),
  }
  ...
  Err(err) => internal_error(format!("serialize response: {err}")),
  ```
- **Exploit scenario:** An attacker sending malformed or edge-case payloads to `POST /xrpc/org.openlore.appview.searchClaims` that trigger a serialization error or blocking-task panic receives internal runtime error details in the HTTP 500 response body rather than a generic error envelope.
- **Remediation:** Log the detailed internal error server-side (without logging query values) and return generic, consistent JSON error responses to clients (e.g., `{"error":"internal_error"}` for 500 and `{"error":"invalid_request"}` for 400).

### Finding 4: CSRF and Origin Authorization Denials Are Not Logged in `openlore-review-app`
- **Severity:** MEDIUM
- **Confidence:** 8/10
- **Dimension:** Error Handling and Logging
- **Location:** `crates/openlore-review-app/src/routes/signin.rs:143-165,340-342,400-410`
- **Description:** `openlore-review-app` logs sign-in failures, GitHub verification refusals, and publish refusals through its closed `LogEvent` catalogue, but `Origin` header rejections (`signin.rs:143-165`) and CSRF token mismatches (`signin.rs:405-408`) return `forbidden()` without emitting any `LogEvent`. Repeated cross-origin or forged-POST attempts against authenticated endpoints leave no security audit trail.
- **Evidence:**
  ```rust
  // crates/openlore-review-app/src/routes/signin.rs:340-342, 400-410
  pub(crate) fn forbidden() -> Reply {
      Reply::page(StatusCode::FORBIDDEN, "Forbidden".to_string())
  }
  ...
  pub(crate) fn signed_in_post(
      app: &App,
      request: &PageRequest,
  ) -> Result<(String, ports::WebSession), Reply> {
      let (cookie_value, session) = current_session(app, request).ok_or_else(to_landing)?;
      if csrf_matches(request, &session) {
          Ok((cookie_value, session))
      } else {
          Err(forbidden())
      }
  }
  ```
- **Exploit scenario:** An attacker probing or attempting CSRF attacks against state-changing endpoints (`/review/publish`, `/settings/forget`, `/github`) triggers 403 responses silently; operators monitoring CloudWatch logs and alarms cannot detect the spike in authorization denials.
- **Remediation:** Add PII-free variants (e.g., `LogEvent::OriginRefused` and `LogEvent::CsrfRefused`) to the closed `LogEvent` enum in `crates/openlore-review-app/src/wiring.rs` and call `emit(...)` whenever `forbidden()` is returned on a failed `Origin` or CSRF check.

### Finding 5: Missing Security Headers (`CSP`, `X-Content-Type-Options`) on `adapter-http-viewer`
- **Severity:** LOW
- **Confidence:** 8/10
- **Dimension:** Input Validation
- **Location:** `crates/adapter-http-viewer/src/lib.rs:2117-2123`
- **Description:** Unlike `openlore-review-app` and `atproto/src/card.ts`, `adapter-http-viewer::html_response` sets only `content-type: text/html; charset=utf-8` and omits `Content-Security-Policy` and `X-Content-Type-Options: nosniff`. Although the viewer binds only to `127.0.0.1` and is read-only, it renders untrusted external peer claims and network search results alongside htmx 2.0.4 (which enables `allowEval: true` and `allowScriptTags: true` by default in `crates/adapter-http-viewer/assets/htmx.min.js:1`).
- **Evidence:**
  ```rust
  // crates/adapter-http-viewer/src/lib.rs:2117-2123
  fn html_response(status: StatusCode, body: Full<Bytes>) -> Response<Full<Bytes>> {
      Response::builder()
          .status(status)
          .header("content-type", HTML_CONTENT_TYPE)
          .body(body)
          .expect("static response is well-formed")
  }
  ```
- **Exploit scenario:** If any future template change introduces an unescaped attribute or `hx-on*` injection from peer claim data, the absence of CSP removes browser-enforced script execution and framing restrictions.
- **Remediation:** Add `content-security-policy: default-src 'self'; frame-ancestors 'none'; base-uri 'none'` and `x-content-type-options: nosniff` in `html_response` (and `htmx_asset`).

### Finding 6: No Idle Session Timeout in `openlore-review-app`
- **Severity:** LOW
- **Confidence:** 8/10
- **Dimension:** Authentication and Authorization
- **Location:** `crates/adapter-review-store/src/sessions.rs:18-26,62-79`
- **Description:** Browser sessions enforce a 30-day absolute lifetime (`SESSION_LIFETIME_SECS = 30 * 24 * 60 * 60`) and store a `last_used_at` column on creation, but `resolve_session` checks only `expires_at > to_timestamp(?)` and never updates or enforces an idle timeout on `last_used_at`.
- **Evidence:**
  ```rust
  // crates/adapter-review-store/src/sessions.rs:24-26
  const RESOLVE_WEB_SESSION: &str = "SELECT w.owner_did, a.handle_last_seen, w.csrf_token_hash
      FROM web_sessions w JOIN accounts a ON a.owner_did = w.owner_did
      WHERE w.session_hash = ? AND w.expires_at > to_timestamp(?)";
  ```
- **Exploit scenario:** A stale session cookie left on a shared or lost device remains valid for the full 30 days even if unused for weeks.
- **Remediation:** Enforce a bounded idle timeout against `last_used_at` (e.g., 7 days) alongside the 30-day absolute `expires_at`, updating `last_used_at` periodically on authenticated requests.

### Finding 7: `actions/checkout@v4` Omits `persist-credentials: false` Across Workflows
- **Severity:** LOW
- **Confidence:** 8/10
- **Dimension:** Authentication and Authorization
- **Location:** `.github/workflows/ci.yml:40,51,63,75,91,119,144,197,264`, `.github/workflows/release.yml:75,152,224`
- **Description:** Every `actions/checkout@v4` invocation omits `persist-credentials: false`, leaving the job's `GITHUB_TOKEN` persisted in `.git/config` for all subsequent steps. In `ci.yml` PR jobs this exposes a `contents: read` token to build/test code; in `release.yml:224` (`release` job) it leaves a `contents: write` token in `.git/config` during third-party tool execution even though that job does not push to git.
- **Evidence:**
  ```yaml
  # .github/workflows/release.yml:219-224
  permissions:
    contents: write
    id-token: write
    attestations: write
  steps:
    - uses: actions/checkout@v4
  ```
- **Exploit scenario:** A compromised build script or third-party action step running after checkout can read `.git/config` and reuse the persisted `GITHUB_TOKEN` without needing explicit token env injection.
- **Remediation:** Add `with: { persist-credentials: false }` to all `actions/checkout@v4` steps that do not push commits (keep credentials only on `release.yml:334` `bump-formula`, or pass `GH_TOKEN` explicitly there).

### Finding 8: No Repository-Wide Secret Scanner in CI or Pre-Commit Hook
- **Severity:** LOW
- **Confidence:** 9/10
- **Dimension:** Cryptography
- **Location:** `.github/workflows/ci.yml` (no repo secret-scan job), `.githooks/pre-commit:1-23`
- **Description:** Trivy scans built container images (`ci.yml:358,680`) and IaC configuration (`deploy-pds-check.yml:75`), and `.githooks/pre-commit` runs only `scripts/check-probes.sh`. No secret scanner (`gitleaks`, `trufflehog`, or `trivy fs --scanners secret`) runs on source commits or PRs to block accidentally committed credentials before they enter git history.
- **Evidence:**
  ```bash
  # .githooks/pre-commit:22-23
  REPO_ROOT="$(git rev-parse --show-toplevel)"
  exec "$REPO_ROOT/scripts/check-probes.sh"
  ```
- **Exploit scenario:** A developer accidentally commits an AWS key, GitHub PAT, or JWK private key in a new script or config file; CI passes because only container images (containing compiled binaries) are scanned by Trivy, leaking the credential into git history.
- **Remediation:** Add a `gitleaks` (or `trivy fs --scanners secret --exit-code 1 .`) job to `.github/workflows/ci.yml` (pinned by SHA) and invoke `gitleaks protect --staged` in `.githooks/pre-commit` when installed.

---

### Input Validation (4/10)
- **Evidence:**
  - `crates/adapter-atproto-oauth/src/lib.rs:232-244` (`RustlsHttpClient` lacks `GuardedResolver`, `https_only`, and `redirect::Policy::none()`)
  - `crates/net-guard/src/lib.rs:45-79` (`GuardedResolver` prevents DNS rebinding on `adapter-atproto-did` and `adapter-atproto-ingest`)
  - `crates/adapter-duckdb/src/`, `crates/adapter-index-store/src/`, `crates/adapter-review-store/src/` (parameterized DuckDB queries; dynamic SQL fragments are compile-time constants or test-only)
  - `crates/review-domain/src/views/`, `crates/viewer-domain/src/` (`maud` auto-escaping, zero `PreEscaped` usages)
  - `crates/adapter-http-viewer/src/lib.rs:2117-2123` (missing CSP / `X-Content-Type-Options`)
  - `atproto/src/card.ts:20-34,90-99` (HTML escaping + strict CSP)
  - `.github/workflows/*.yml` (`actionlint` clean, no expression injection)
- **Issues found:** Finding 1 (HIGH — unauthenticated SSRF in `adapter-atproto-oauth`), Finding 5 (LOW — missing CSP / `X-Content-Type-Options` in `adapter-http-viewer`).
- **Recommendations:** Wire `net_guard::GuardedResolver`, `redirect::Policy::none()`, and `https_only(true)` into `adapter-atproto-oauth::RustlsHttpClient`; add CSP and `X-Content-Type-Options: nosniff` to `adapter-http-viewer`.

### Authentication/Authorization (8/10)
- **Evidence:**
  - `crates/openlore-review-app/src/routes/signin.rs:26,110-165,228-234,302-318,400-420` (`__Host-ol_session` with `Secure; HttpOnly; SameSite=Lax`, `Origin` + CSRF token checks on every POST, OAuth subject pinning)
  - `crates/adapter-review-store/src/sessions.rs:18-26,62-84` (SHA-256 hashed session tokens, 30-day absolute expiry, no idle timeout)
  - `crates/openlore-review-app/src/admin.rs:1-4,25-31` (loopback-only operator listener)
  - `atproto/src/index.ts:39-65,76-81` (constant-time SHA-256 + `timingSafeEqual` Bearer token check, fail-closed)
  - `deploy/tofu/environments/prod-indexer/iam.tf:17-165` and `deploy/tofu/bootstrap/review-app-iam.tf:17-29` (least-privilege IAM with `aws:SourceAccount` / `aws:SourceArn` and conditional S3 `PutObject`)
  - `.github/workflows/ci.yml:22-23`, `.github/workflows/release.yml:219-224` (per-job least-privilege `permissions:`, no `pull_request_target`, `persist-credentials: false` omitted)
- **Issues found:** Finding 6 (LOW — no idle session timeout), Finding 7 (LOW — `actions/checkout` omits `persist-credentials: false`).
- **Recommendations:** Enforce an idle timeout on `web_sessions.last_used_at`; add `persist-credentials: false` to `actions/checkout@v4` steps that do not push.

### Data Protection (9/10)
- **Evidence:**
  - `crates/openlore-review-app/src/wiring.rs:91-168` (closed `LogEvent` catalogue prevents logging tokens, DIDs, handles, or post text)
  - `crates/adapter-review-store/src/lib.rs:95-131` (XChaCha20-Poly1305 encryption at rest with owner/slot AAD and `kid` rotation)
  - `crates/openlore-review-app/src/http.rs:44-57,294` (HSTS `max-age=63072000; includeSubDomains`, `Referrer-Policy: same-origin`, `Cache-Control: no-store`)
  - `crates/openlore-review-app/src/routes/settings.rs:36-81` and `crates/openlore-review-app/src/admin.rs:66-83` (transactional right-to-erasure + OAuth grant revocation)
  - `deploy/indexer/host/index.caddy:12-14` (access log disabled so search terms are never logged; `-Server` header)
  - `deploy/tofu/environments/prod-indexer/s3.tf:44-95` (SSE-AES256, full Public Access Block, `aws:SecureTransport` deny policy)
- **Issues found:** None above confidence threshold.
- **Recommendations:** Maintain the closed `LogEvent` invariant and consider adding explicit HSTS on `deploy/indexer/host/index.caddy` for parity with `app.openlore.jeffbailey.us`.

### Dependency Security (6/10)
- **Evidence:**
  - `Cargo.lock`, `atproto/package-lock.json` (committed lock files)
  - `deny.toml:25-128` (`cargo-deny` enforces RustSec advisories, bans `openssl`/`aws-lc-*`/`serde_cbor`, restricts to crates.io; `RUSTSEC-2026-0387` and `RUSTSEC-2026-0543` documented with 2026-12-24 recheck dates)
  - `.trivyignore:1-7` (`CVE-2026-84782` documented with `exp:2026-11-30` expiry; binaries do not link `libssl`)
  - `crates/openlore-review-app/Dockerfile:10,19`, `crates/openlore-indexer/Dockerfile:14,28` (digest-pinned `gcr.io/distroless/cc-debian12:nonroot`, `USER 65532:65532`)
  - `deploy/review-app/host/compose.yaml:15-28`, `deploy/indexer/host/compose.yaml:20-35` (digest-pinned images, `read_only: true`, `cap_drop: [ALL]`, `no-new-privileges:true`, no published ports)
  - `.github/workflows/ci.yml:68-69,358,385,409`, `.github/workflows/publish-contract.yml:79` (`cargo deny check`, `npm audit --audit-level=high`, Trivy, Cosign, SLSA)
  - `.github/workflows/release.yml:225-226,241,264,296`, `.github/workflows/nightly.yml:73-74` (third-party actions pinned to mutable branch/tags)
- **Issues found:** Finding 2 (MEDIUM — unpinned third-party actions in privileged `release.yml` and `nightly.yml` jobs).
- **Recommendations:** Pin all third-party GitHub Actions to 40-character commit SHAs across all workflows, and track the `RUSTSEC-2026-0387` (`crypto-bigint`) recheck date (2026-12-24) once `atrium-oauth` supports `p256 0.14`.

### Error Handling/Logging (6/10)
- **Evidence:**
  - `crates/adapter-xrpc-query-server/src/dispatch.rs:98,110,122,135` (raw `join`/`serde`/body errors returned in 500/400 bodies)
  - `crates/openlore-review-app/src/routes/signin.rs:143-165,340-342,400-410` (CSRF and `Origin` 403 denials not emitted to `LogEvent`)
  - `crates/openlore-review-app/src/config.rs:113-117` (release builds reject all test/debug seams)
  - `crates/openlore-review-app/src/wiring.rs:1-4,48-84` (fail-closed startup probes)
  - `deploy/review-app/host/app.caddy:13,17-19`, `deploy/indexer/host/index.caddy:14,44-48` (`-Server` header stripped, generic 503 error responses)
- **Issues found:** Finding 3 (MEDIUM — internal error strings in XRPC responses), Finding 4 (MEDIUM — unlogged CSRF/Origin denials).
- **Recommendations:** Return generic JSON error bodies for all 400/500 paths in `adapter-xrpc-query-server::dispatch`, and emit PII-free `LogEvent` entries for `Origin` and CSRF refusals in `openlore-review-app`.

### Cryptography (8/10)
- **Evidence:**
  - `crates/adapter-review-store/src/lib.rs:38-131` (XChaCha20-Poly1305 with `OsRng` 24-byte nonces, AAD, key rotation via `kid`)
  - `crates/adapter-atproto-oauth/src/lib.rs:78-109,135-150` (ES256 P-256 `private_key_jwt` generated with `OsRng`, DPoP-bound tokens)
  - `crates/openlore-review-app/src/routes/signin.rs:370-382` (256-bit `OsRng` tokens, SHA-256 hashed at rest)
  - `deny.toml:65-75` (`openssl` and `aws-lc-*` banned; `rustls` enforced)
  - `deploy/review-app/host/render-secrets.sh:17-81` (SSM SecureString fetched on host with `umask 077`, `chmod 0400`, atomic rename, mounted `:ro` into container)
  - Tracked source files: no hardcoded live secrets (all `ghp_*` / `github_pat_*` / `AKIA*` matches are test fixtures in `tests/`, `crates/test-support/`, `crates/adapter-github/src/lib.rs:1311`, and `xtask/tests/`)
  - `.github/workflows/ci.yml` (no repo-wide secret scan job), `.githooks/pre-commit:1-23` (no pre-commit secret check)
- **Issues found:** Finding 8 (LOW — no repository-wide secret scanner in CI or pre-commit).
- **Recommendations:** Add `gitleaks` (or `trivy fs --scanners secret`) to CI and `.githooks/pre-commit`.

## Action Items (up to 5, by impact)

1. **[HIGH]** Guard `adapter-atproto-oauth::RustlsHttpClient` with `net_guard::GuardedResolver`, `redirect::Policy::none()`, and `https_only(true)` (under `HttpsPublicOnly`) to close unauthenticated SSRF on `POST /signin` -- `crates/adapter-atproto-oauth/src/lib.rs:232-244`
2. **[MEDIUM]** Pin all third-party GitHub Actions to 40-character commit SHAs in `release.yml`, `nightly.yml`, and `ci.yml` -- `.github/workflows/release.yml:225-296`
3. **[MEDIUM]** Replace raw `join`/`serde`/transport error formatting in XRPC 500/400 responses with generic JSON error bodies -- `crates/adapter-xrpc-query-server/src/dispatch.rs:98,110,122,135`
4. **[MEDIUM]** Emit PII-free `LogEvent` entries when `Origin` or CSRF checks reject a request in `openlore-review-app` -- `crates/openlore-review-app/src/routes/signin.rs:143-165,400-410`
5. **[LOW]** Add a repository-wide secret scanner (`gitleaks` or `trivy fs --scanners secret`) to CI and `.githooks/pre-commit` -- `.github/workflows/ci.yml`, `.githooks/pre-commit:22-23`

## Reference

Based on [Fundamentals of Software Security](https://jeffbailey.us/blog/2025/12/02/fundamentals-of-software-security/), [Fundamentals of Privacy and Compliance](https://jeffbailey.us/blog/2025/12/19/fundamentals-of-privacy-and-compliance/), and guidance from https://jeffbailey.us/categories/fundamentals/
