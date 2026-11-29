# Development Process Fitness Report

**Target:** `/Users/jeffbailey/Projects/foss/leading/openlore`
Config: fitness-config.toml
Effective weights: architecture=14 security=14 algorithms=10 data=10 performance=10 reliability=10 testing=10 accessibility=8 process=8 maintainability=6

## Summary

| Dimension                    | Score | Key Finding |
|------------------------------|-------|-------------|
| Documentation Quality        | 6/10  | Strong README and 92 ADRs, but `LICENSE` text file is absent despite `MIT OR Apache-2.0` claim and `CONTRIBUTING.md` is missing |
| Development Workflow         | 9/10  | Comprehensive root CI (`fmt`, `clippy`, `cargo-deny`, `check-arch`, `msrv`, `nextest`, moto RIO) and 100% conventional commits |
| Code Review Practices        | 4/10  | Solo trunk-based repo (100% direct commits per `AGENTS.md`), but no PR template, `CODEOWNERS`, or contributor review guidance |
| Dependency Management        | 6/10  | Strong `cargo-deny` / `npm audit` / Trivy scanning and lockfiles for `atproto/` and OpenTofu, but `Cargo.lock` is gitignored and no Dependabot/Renovate |
| Project Organization         | 8/10  | Clean hexagonal Rust workspace and stack-aware `.gitignore` with zero tracked IDE/build junk; minor doc-layout duplication (`ADR-ADR-001.md`) |
| Portability                  | 7/10  | Configurable paths and pinned Dockerfiles/toolchain, but author home paths appear in the architecture SSOT doc, no `.gitattributes`/`.editorconfig`, and PR test CI is Linux-only |
| Technical Leadership Signals | 8/10  | 92 ADRs, 61 evolution docs, product KPIs/journeys, zero untracked `TODO`/`FIXME` in code, and semver tags; no `CHANGELOG.md` |
| **Overall**                  | 4.0/10 | Critical |

Overall = mean of Documentation Quality (6), Development Workflow (9), Code Review Practices (4), Dependency Management (6), Project Organization (8), Portability (7), Technical Leadership Signals (8) = 4.0 (uncapped mean 6.9, capped at 4.0 because of a CRITICAL finding).

## Git Evidence

- Commits: 1546 total (1545 non-merge), 2 authors (`Jeff Bailey`: 1544, `github-actions[bot]`: 1); first commit 2026-05-25, last commit 2026-11-28
- Conventional commits: 100/100 (100%); vague subjects: 0; repeated subjects: 0; short subjects (<12 chars): 0
- Default branch integration: 0 PR merges, 0 squash-merged PRs, 100 direct commits (first-parent, last 100; 0% via PR; 0 bot PRs)
- Branches: 1 local, 2 remote; 0 stale branches (90+ days)
- Releases: 2 semver tags (`v0.1.0` 2026-07-13, `v0.2.0` 2026-11-22; 51 commits since `v0.2.0`); 0 changelogs
- CI workflows at root: `.github/workflows/ci.yml`, `.github/workflows/deploy-pds-check.yml`, `.github/workflows/formula-smoke.yml`, `.github/workflows/nightly.yml`, `.github/workflows/publish-contract.yml`, `.github/workflows/release.yml`; nested (never run): none

## Detailed Findings

### Finding 1: Missing `LICENSE` file despite declaring `MIT OR Apache-2.0`
- **Severity:** CRITICAL
- **Confidence:** 10/10
- **Dimension:** Documentation Quality
- **Location:** `LICENSE (absent; README.md:255 names MIT OR Apache-2.0)`
- **Description:** The repository is published for outside use on GitHub (`https://github.com/jeffabailey/openlore`) with public Homebrew installation instructions (`README.md:31-35`) and declares dual licensing (`MIT OR Apache-2.0`) in `README.md:255-257`, `Cargo.toml:71`, `atproto/package.json:6`, and both Dockerfiles (`crates/openlore-indexer/Dockerfile:18`, `crates/openlore-review-app/Dockerfile:14`), yet no `LICENSE`, `LICENSE-MIT`, or `LICENSE-APACHE` file exists anywhere in the repository.
- **Evidence:** `README.md:255-257` states `## License` / `MIT OR Apache-2.0.`, `Cargo.toml:71` sets `license = "MIT OR Apache-2.0"`, and `git ls-files | grep -i license` returns no files.
- **Impact:** Naming a license without shipping its text grants no enforceable legal terms to users or outside contributors, blocks downstream redistribution/packaging audits, and contradicts the repository's own metadata.
- **Remediation:** Commit standard `LICENSE-MIT` and `LICENSE-APACHE` files at the repository root (matching standard Rust dual-license convention) and link them from `README.md:255-257`.

### Finding 2: `Cargo.lock` is gitignored for a multi-binary Rust workspace
- **Severity:** HIGH
- **Confidence:** 9/10
- **Dimension:** Dependency Management
- **Location:** `.gitignore:4`
- **Description:** `.gitignore:4` ignores `Cargo.lock`, so none of the 33 Rust `Cargo.toml` manifests in the workspace have a committed lockfile, even though the workspace builds and ships 5 binaries (`openlore`, `openlore-indexer`, `openlore-review-app`, `openlore-indexer-lambda`, `openlore-labeler`). By contrast, `atproto/package-lock.json` and the three OpenTofu `.terraform.lock.hcl` files are committed.
- **Evidence:** `.gitignore:4` contains `Cargo.lock`. `git-evidence.sh` reports 33 of 34 manifests without a lockfile. `.github/workflows/ci.yml:9` comments `# Cache via Swatinem/rust-cache@v2 keyed on Cargo.lock (§8)` while `.github/workflows/ci.yml:99-100` works around the missing lockfile (`Cargo.lock is gitignored, so fallback keeps an upstream MSRV bump from turning main red for no code reason`).
- **Impact:** Builds, `cargo deny check`, and release binaries resolve fresh crates.io versions on every run, breaking build reproducibility and allowing upstream transitive updates or newly published advisories to alter CI and release output without a code change.
- **Remediation:** Remove `Cargo.lock` from `.gitignore`, run `cargo generate-lockfile`, commit `Cargo.lock`, and pass `--locked` to `cargo build` / `cargo test` / `cargo deny check` in `.github/workflows/ci.yml` and `.github/workflows/release.yml`.

### Finding 3: Missing `CONTRIBUTING.md` and contributor onboarding guidance
- **Severity:** MEDIUM
- **Confidence:** 9/10
- **Dimension:** Documentation Quality
- **Location:** `CONTRIBUTING.md (absent)`
- **Description:** Neither a `CONTRIBUTING.md` file nor a contributing section in `README.md` exists. While `AGENTS.md` and `CODING_STANDARDS.md` document rules for AI agents and coding style, there is no human-facing guide explaining whether outside contributions are accepted, how to propose changes or report bugs, how to enable `.githooks/pre-commit`, or how local checks map to CI.
- **Evidence:** `git ls-files | grep -i contributing` returns nothing; `README.md` jumps directly from `## Development` (`README.md:242-253`) to `## License` (`README.md:255`).
- **Impact:** External contributors arriving at the public repository have no clear path for reporting issues, submitting patches, or running the full local verification suite.
- **Remediation:** Add `CONTRIBUTING.md` at the repo root covering contribution policy (including the trunk-based/maintainer model), local prerequisites, how to run the full test and `xtask` suite, and commit conventions, and link it from `README.md`.

### Finding 4: Stale version example and incomplete test command in `README.md`
- **Severity:** MEDIUM
- **Confidence:** 8/10
- **Dimension:** Documentation Quality
- **Location:** `README.md:34`
- **Description:** `README.md:34` shows `openlore --version # → openlore 0.1.0`, which is stale relative to `crates/cli/Cargo.toml:6` (`version = "0.2.0"`) and tag `v0.2.0`. In addition, `README.md:245` instructs developers to run `cargo test --workspace` without mentioning the required pre-build of cross-package binaries (`openlore`, `openlore-indexer`, `openlore-review-app`) or `--test-threads=1` that CI requires for the full acceptance suite.
- **Evidence:** `README.md:34` prints `# → openlore 0.1.0` while `crates/cli/Cargo.toml:6` is `version = "0.2.0"`. `.github/workflows/ci.yml:158-174` explicitly runs `cargo build --bin openlore --bin openlore-indexer --bin openlore-review-app` before `cargo nextest run --workspace --test-threads=1` and documents that acceptance suites spawn those binaries from `target/debug` and race on `OPENLORE_TEST_NOW` without `--test-threads=1`.
- **Impact:** A contributor running `cargo test --workspace` on a fresh checkout can hit missing-binary failures in cross-package acceptance tests or intermittent clock-env races, slowing local onboarding.
- **Remediation:** Update `README.md:34` to reflect `0.2.0` (or remove the hardcoded version comment) and document the binary pre-build and `--test-threads=1` requirement (or wrap them in an `xtask` test command) under `README.md:242-248`.

### Finding 5: Author-specific absolute paths in architecture docs and missing line-ending config
- **Severity:** MEDIUM
- **Confidence:** 8/10
- **Dimension:** Portability
- **Location:** `docs/product/architecture/brief.md:27`
- **Description:** The cross-feature architecture SSOT (`docs/product/architecture/brief.md:27`, linked directly from `README.md:252`) and `docs/architecture/github-did-identity-link/architecture-design.md:5` embed the author's local macOS path `/Users/jeffbailey/Projects/foss/leading/openlore/`. Additionally, the repository has neither `.gitattributes` nor `.editorconfig` to pin LF line endings for shell scripts and Rust/TypeScript sources across macOS, Linux, and WSL2.
- **Evidence:** `docs/product/architecture/brief.md:27` reads `Workspace layout — all crates live under /Users/jeffbailey/Projects/foss/leading/openlore/:` and `docs/architecture/github-did-identity-link/architecture-design.md:5` repeats `/Users/jeffbailey/Projects/foss/leading/openlore/`. `git ls-files | grep -iE '(gitattributes|editorconfig)'` returns nothing.
- **Impact:** Hardcoded developer paths in core docs leak machine-specific assumptions, and missing `.gitattributes` risks CRLF corruption of `cli.sh`, `run.sh`, and `.githooks/pre-commit` on Windows/WSL2 clones (which `README.md:24` lists as supported).
- **Remediation:** Replace `/Users/jeffbailey/Projects/foss/leading/openlore/` with repository-relative paths in architecture docs, and commit `.gitattributes` (enforcing `text=auto eol=lf` for `*.sh`, `*.rs`, `*.ts`, `*.toml`) and `.editorconfig`.

### Finding 6: No PR template or `CODEOWNERS` for incoming contributors
- **Severity:** LOW
- **Confidence:** 9/10
- **Dimension:** Code Review Practices
- **Location:** `.github/PULL_REQUEST_TEMPLATE.md (absent)`
- **Description:** Because this is a solo trunk-based repository (`AGENTS.md:4-5` explicitly mandates committing directly to `main` with no PRs, and 1544 of 1545 non-merge commits are by one human author), direct commits to `main` are consistent with policy. However, `.github/PULL_REQUEST_TEMPLATE.md` and `CODEOWNERS` are both absent, leaving no review checklist or ownership mapping if an outside contributor opens a PR on GitHub.
- **Evidence:** `ls -la .github` shows only `workflows/` (no `PULL_REQUEST_TEMPLATE.md`, `ISSUE_TEMPLATE/`, or `CODEOWNERS`). `git log --first-parent main` (last 100 commits): 100/100 direct commits.
- **Impact:** Low impact today while development is solo, but increases triage friction as soon as external PRs arrive.
- **Remediation:** Add a concise `.github/PULL_REQUEST_TEMPLATE.md` (what changed, why, how tested) and `.github/CODEOWNERS` when ready to accept outside PRs, or document a "no unsolicited PRs" policy in `CONTRIBUTING.md`.

### Finding 7: No automated dependency update configuration
- **Severity:** LOW
- **Confidence:** 9/10
- **Dimension:** Dependency Management
- **Location:** `.github/dependabot.yml (absent)`
- **Description:** No `.github/dependabot.yml` or `renovate.json` exists to automate version and security updates for Cargo (`Cargo.toml`), npm (`atproto/package.json`), GitHub Actions (`.github/workflows/`), Dockerfiles, or OpenTofu providers.
- **Evidence:** `git ls-files | grep -iE '(dependabot|renovate)'` returns nothing; `git-evidence.sh` reports `bot_prs: 0`.
- **Impact:** Dependency freshness and advisory remediation (such as the `2026-12-24` recheck dates in `deny.toml:115,120`) rely entirely on manual sweeps.
- **Remediation:** Once `Cargo.lock` is committed, add `.github/dependabot.yml` covering `cargo`, `npm` (`/atproto`), `github-actions`, and `docker` ecosystems.

### Finding 8: No `CHANGELOG.md` for user-facing release history
- **Severity:** LOW
- **Confidence:** 8/10
- **Dimension:** Technical Leadership Signals
- **Location:** `CHANGELOG.md (absent)`
- **Description:** The repository has two semver tags (`v0.1.0`, `v0.2.0`) and 61 detailed engineering evolution records under `docs/evolution/`, but no root `CHANGELOG.md` summarizing user-facing changes per release.
- **Evidence:** `git-evidence.sh` reports `tags: 2 (newest_tag: v0.2.0 2026-11-22)` and `changelogs: 0`.
- **Impact:** Users upgrading via `brew upgrade openlore` cannot quickly scan breaking changes, new CLI verbs, or bug fixes between releases without reading raw git history or internal evolution logs.
- **Remediation:** Add a root `CHANGELOG.md` following Keep a Changelog format, populated from the `v0.1.0` and `v0.2.0` releases and updated as part of the release process.

---

### Documentation Quality (6/10)
**Evidence:** `README.md` (257 lines), 92 ADRs in `docs/adrs/`, 61 evolution logs in `docs/evolution/`, `docs/product/architecture/brief.md`, `CODING_STANDARDS.md`, `AGENTS.md`, `CLAUDE.md`, `deploy/*/README.md`; `git-evidence.sh` reports 0 missing README paths.
**Strengths:** `README.md` clearly explains purpose, architecture, prerequisites, Homebrew and source installs, quick start, every CLI verb, environment variables, and architecture pointers with zero broken file links. Design rationale is unusually thorough across 92 ADRs.
**Gaps:** No `LICENSE` text file despite claiming `MIT OR Apache-2.0` (CRITICAL); no `CONTRIBUTING.md`; minor staleness in `README.md:34` (`0.1.0` vs `0.2.0`) and incomplete local test instructions (`README.md:245`).

### Development Workflow (9/10)
**Evidence:** Six root workflows in `.github/workflows/` (`ci.yml`, `release.yml`, `nightly.yml`, `publish-contract.yml`, `formula-smoke.yml`, `deploy-pds-check.yml`), 0 nested workflows; `git log` shows 100/100 (100%) conventional commits, 0 vague subjects, 0 stale branches.
**Strengths:** `ci.yml` enforces `rustfmt`, `clippy -D warnings`, `cargo-deny`, `xtask check-arch`, `xtask check-probes`, MSRV (`1.91.0` and `1.94.1`), full `cargo nextest`, real-I/O moto S3/SSM tests, and signed/Trivy-scanned container builds. `release.yml` builds 4 platforms with keyless cosign, SBOM, and SLSA provenance. Commit hygiene is spotless.
**Gaps:** `publish-contract.yml` triggers on `push` to `main` only (not `pull_request`); branch protection rules are not documented in-repo.

### Code Review Practices (4/10)
**Evidence:** `git-evidence.sh` shows 1 human author (`Jeff Bailey`: 1544 commits) + 1 bot commit, 100/100 direct commits on `main`; `AGENTS.md:4-5` explicitly documents trunk-based direct commits with no PRs; `.github/PULL_REQUEST_TEMPLATE.md`, `CODEOWNERS`, and `CONTRIBUTING.md` are all absent.
**Strengths:** Direct commits align with the written trunk-based policy rather than violating it; `nwdes` review receipts are recorded in commit history.
**Gaps:** Under the solo-repo rubric, none of the three contributor-readiness artifacts (PR template, `CODEOWNERS`, or a review section in `CONTRIBUTING.md`) are present.

### Dependency Management (6/10)
**Evidence:** 34 tracked manifests (`Cargo.toml` workspace + 32 member crates + `atproto/package.json`), plus 3 OpenTofu roots; `atproto/package-lock.json` and `.terraform.lock.hcl` committed; `Cargo.lock` absent and listed in `.gitignore:4`; `deny.toml` enforces SPDX allowlist, crate bans, source rules, and RustSec advisories; `publish-contract.yml:79` runs `npm audit --audit-level=high`; no Dependabot/Renovate config.
**Strengths:** Exemplary supply-chain policy in `deny.toml` with documented, time-bounded advisory ignores (`RUSTSEC-2026-0387`, `RUSTSEC-2026-0543` recheck `2026-12-24`), no wildcard crates.io versions, and multi-layer vulnerability scanning (`cargo-deny`, `npm audit`, Trivy).
**Gaps:** `Cargo.lock` is gitignored for a workspace shipping 5 binaries; no automated update bot (Dependabot/Renovate).

### Project Organization (8/10)
**Evidence:** Hexagonal Rust workspace (`crates/` pure cores, `adapter-*` effect shells, 5 composition roots, `test-support`), `xtask/`, `tests/acceptance/`, `atproto/`, `deploy/`, `Formula/`, `lexicons/`, `docs/`; `.gitignore` covers Rust, DuckDB, OS, editors, `.env`, and Worker state; 0 tracked `.DS_Store`/IDE files; only 1 file over 500 KB (`tests/acceptance/support/mod.rs` at ~949 KB, source code).
**Strengths:** Clean separation of pure core, effect adapters, and composition roots enforced mechanically by `xtask check-arch`. Config is separated from code and documented in `README.md:231-237`.
**Gaps:** Minor doc hygiene gap (`docs/product/architecture/` contains both `ADR-001.md` and `ADR-ADR-001.md` alongside `docs/adrs/`); three root shell scripts (`cli.sh`, `run.sh`, `review-app-preview.sh`) sit outside `scripts/`; no `.env.example` for hosted services.

### Portability (7/10)
**Evidence:** `rust-toolchain.toml`, digest-pinned distroless Dockerfiles (`crates/openlore-indexer/Dockerfile`, `crates/openlore-review-app/Dockerfile`), portable `$REPO_ROOT` shell wrappers (`cli.sh`, `run.sh`, `review-app-preview.sh`), configurable env vars; `/Users/jeffbailey/...` in `docs/product/architecture/brief.md:27` and `docs/architecture/github-did-identity-link/architecture-design.md:5`; no `.gitattributes` or `.editorconfig`; `ci.yml` runs on `ubuntu-latest` only while `README.md:24` claims macOS + Linux (WSL2).
**Strengths:** Production code and setup scripts contain zero hardcoded developer paths; runtime containers are digest-pinned and non-root; release builds cover both macOS and Linux (x86_64 and arm64).
**Gaps:** Author-specific home paths in architecture SSOT docs; missing `.gitattributes`/`.editorconfig`; no macOS test job in `ci.yml` (macOS is only built on tag release and smoke-tested on formula bump).

### Technical Leadership Signals (8/10)
**Evidence:** 92 ADRs in `docs/adrs/` with context and trade-offs, 61 evolution docs in `docs/evolution/`, `docs/product/` (jobs, personas, journeys, KPI contracts, architecture brief), `CONTEXT.md`, 1,546 steady commits over 6 months, 2 semver tags (`v0.1.0`, `v0.2.0`), 0 untracked `TODO`/`FIXME`/`HACK`/`XXX` markers in `crates/`, `atproto/`, or `xtask/`. Issue tracker and project board live outside the repository (not visible from the repository).
**Strengths:** Exceptional decision record, disciplined iteration history, explicit tracking of deferred work and security recheck dates, and zero untracked `TODO`/`FIXME` debt in production code.
**Gaps:** No `CHANGELOG.md` for user-facing release notes; external issue triage and governance are not visible in-repo.

## Action Items (up to 5, by impact)

1. **[CRITICAL]** Commit `LICENSE-MIT` and `LICENSE-APACHE` at the repository root and link them from `README.md:255` -- `LICENSE (absent)`
2. **[HIGH]** Remove `Cargo.lock` from `.gitignore`, commit `Cargo.lock`, and use `--locked` in CI/release builds -- `.gitignore:4`
3. **[MEDIUM]** Add `CONTRIBUTING.md` (linked from `README.md`) covering contributor workflow, local test/build prerequisites, and hook setup -- `CONTRIBUTING.md (absent)`
4. **[MEDIUM]** Update the stale `0.1.0` version example and document the binary pre-build / `--test-threads=1` test requirement -- `README.md:34`, `README.md:245`
5. **[MEDIUM]** Replace hardcoded `/Users/jeffbailey/...` paths in architecture docs and add `.gitattributes` / `.editorconfig` -- `docs/product/architecture/brief.md:27`

## Reference

Based on [Fundamentals of Software Development](https://jeffbailey.us/blog/2025/10/02/fundamentals-of-software-development/), [Fundamentals of Agile Software Development](https://jeffbailey.us/blog/2025/12/23/fundamentals-of-agile-software-development/), [Fundamentals of Software Project Management](https://jeffbailey.us/blog/2026/01/12/fundamentals-of-software-project-management/), and guidance from https://jeffbailey.us/categories/fundamentals/
