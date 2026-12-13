# ADR-093: Expanded Public GitHub Harvesting and Live Verified Profile Card

- **Status:** Proposed (DESIGN 2026-12-12)
- **Paradigm:** `functional` (settled repository authority: ADR-007 — pure domain cores + effect shells)
- **Scope:** Two ordered, independently shippable value slices:
  - **Slice G1 (Expanded Public GitHub Harvester):** Consolidate repo harvesting onto `/git/trees/HEAD?recursive=1` + `/community/profile` + `/languages` + already-fetched `topics`/`license`, widen `SignalKind` to 12 signals mapped to existing seeded philosophies, and expand `PersonProfile` (`avatar_url`, `twitter_username`, `public_gists`, `orgs`, 1-page `events/public`) for `scrape person` and scan/inference surfaces.
  - **Slice G2 (Live Verified Public GitHub Card on `GET /@{handle}`):** Render a read-only, live public GitHub card (structured fields only: `avatar_url`, `name`, `@login`, `bio`, `company`, `location`, `blog`, sanitized `social_accounts`, `orgs`) on `GET /@{handle}` strictly for owner-verified GitHub accounts, with zero PDS writes and zero `review-store` reads (`I-BRA-5`).
- **Explicitly Excluded:** `org.openlore.profile` PDS record and GitHub profile-sync write flows (dropped by user decision); `/repos/{o}/{r}/releases`, sampled `/commits`, and `{user}/{user}` profile README rendering (deferred to keep request budget lean and avoid Markdown/XSS surface).

---

## 1. Intent and Constraints

- **Product goal:** Enrich OpenLore's project and person profiles with higher-coverage public GitHub signals (bridging from 5 to 12+ seeded philosophies while keeping per-repo HTTP requests at or below today's ~8) and surface verified public GitHub identity context (bio, social links, orgs) on `GET /@{handle}` without introducing PDS sync or violating `I-BRA-5`.
- **Inherited invariants (non-negotiable):**
  - `I-SCR-1` (human gate): Scraped signals produce in-memory `CandidateClaim` proposals only; nothing is signed or published without explicit human confirmation.
  - `I-SCR-2` (public-only): `adapter-github` reads strictly public `/repos/...`, `/users/...`, and `/user/{id}` paths; private targets fail closed with `GithubError::NotPublic` / `NotFound`.
  - `I-SCR-3` (no confidence auto-inflation): Every derived candidate keeps `default_confidence = 0.25`.
  - `I-SCR-4` (auditable evidence): Every `CandidateClaim` carries non-empty `source_signals` and public GitHub evidence URLs.
  - `KPI-PV-6` (zero orphan philosophies): Every emitted candidate's `object` resolves in `lexicon::philosophy::seeds()`.
  - `I-BRA-5` (public profile isolation): `GET /@{handle}` holds no `review-store` port and writes nothing to any PDS.
  - `ADR-085` / `ADR-089` (verified-only authority): Unverified or indeterminate GitHub accounts never display as verified.
- **Explicit bounds:**
  - Repo harvest budget: `<= 7` GitHub HTTP requests per repo (`/repos/{o}/{r}`, `/git/trees/HEAD?recursive=1`, `/readme`, `/tags`, `/community/profile`, `/languages`, `/contributors?per_page=100`).
  - Tree truncation: if GitHub sets `truncated: true`, `RepoFacts::tree_truncated = true`; `detect_signals` only matches paths actually returned (never fabricates absent files or issues follow-up tree walks).
  - Person orgs: 1 page (`GET /users/{login}/orgs?per_page=30`), capped at 30.
  - Person public events: 1 page (`GET /users/{login}/events/public?per_page=100`), capped at 100 events (GitHub's 90-day public window, labeled explicitly in CLI output).
  - Public profile extra requests: `<= 2` beyond existing `check_repo_authority` (`social_accounts` if not already fetched by `proof_sources`, plus `orgs`), re-using the already-fetched `GithubAccountProfile`.
  - Per-request timeout: existing `adapter_github::client::REQUEST_TIMEOUT` (10 s).

---

## 2. Code Facts, Reuse Analysis, and Impact Closure

### Reuse Analysis (no new crates)

| Responsibility | Existing Owner | Decision | Rationale |
|---|---|---|---|
| `SignalKind`, `PersonProfile`, `GithubPort` | `crates/ports/src/github.rs`, `crates/ports/src/lib.rs` | **EXTEND** | Single port SSOT shared by `adapter-github`, `scraper-domain`, `cli`, `openlore-review-app`, `openlore-mcp`. No parallel GitHub port. |
| GitHub REST client + pure JSON parsers | `crates/adapter-github/src/lib.rs`, `crates/adapter-github/src/client.rs` | **EXTEND** | Already owns public allowlist, `AuthMode`, redirect guard, and pure response parsers. |
| Pure signal detection & mapping | `crates/scraper-domain/src/detect.rs`, `mapping.rs`, `signal_predicate_mapping.yaml` | **EXTEND** | Pure core (`I-2`); `detect_signals` and `derive_candidates` already own `RepoFacts -> Vec<Signal> -> Vec<CandidateClaim>`. |
| SSOT mapping definition | `docs/product/jobs.yaml :: J-004.signal_predicate_mapping` | **EXTEND** | Enforced by `mapping_matches_ssot` test; embedded snapshot in `crates/scraper-domain/src/signal_predicate_mapping.yaml` updated in lockstep. |
| Philosophy resolution | `crates/lexicon/src/philosophy.rs` (`resolve`, `find`, `object_id`) | **REUSE** | `DeclaredPhilosophyTopic` reuses `lexicon::philosophy::resolve` — zero duplicate alias/normalization logic. |
| CLI person renderer & verb | `crates/cli/src/verbs/scrape_person.rs`, `crates/cli/src/render/person.rs` | **EXTEND** | Already renders `PersonProfile`; extend to display `social_accounts`, `orgs`, and recent external activity summary. |
| Public profile route & pure view | `crates/openlore-review-app/src/routes/profile.rs`, `crates/review-domain/src/views/profile.rs` | **EXTEND** | Already holds `ProfilePorts { identity, repos, github }` with zero `review-store` access (`I-BRA-5`). |
| Safe URL scheme filter | `crates/review-domain/src/views/profile.rs` (pure helper `safe_http_url`) | **CREATE_NEW** (pure function in existing module) | No existing view helper validates `http://` / `https://` for arbitrary GitHub `blog`/`social_accounts` URLs before `href` rendering. |
| Test doubles | `crates/test-support/src/fake_github.rs`, `fake_github_accounts.rs` | **EXTEND** | Must serve `/git/trees/HEAD`, `/community/profile`, `/languages`, `/users/{u}/orgs`, `/users/{u}/events/public` for hermetic tests. |

### Impact Closure

| Locator | Kind | Decision | Reason |
|---|---|---|---|
| `docs/product/jobs.yaml` | SSOT spec | `CHANGED` | Add new `signal_predicate_mapping` entries (keeping `mapping_matches_ssot` green). |
| `crates/scraper-domain/src/signal_predicate_mapping.yaml` | Embedded SSOT | `CHANGED` | Lockstep copy of `jobs.yaml` block. |
| `crates/ports/src/github.rs` | Port types | `CHANGED` | Add 7 `SignalKind` variants, `PublicOrg`, `PublicEventSummary`, and 3 fields on `PersonProfile` (`avatar_url`, `twitter_username`, `public_gists`). |
| `crates/ports/src/lib.rs` | Port trait | `CHANGED` | Add `read_person_orgs` and `read_person_public_events` to `GithubPort`. |
| `crates/adapter-github/src/lib.rs` & `client.rs` | Effect adapter | `CHANGED` | Consolidate `harvest_repo` onto `git/trees` + `community/profile` + `languages`; implement `read_person_orgs`, `read_person_public_events`, and extended `parse_person_profile`. |
| `crates/scraper-domain/src/detect.rs`, `mapping.rs`, `derive.rs` | Pure domain | `CHANGED` | Extend `RepoFacts` + `detect_signals` + `signal_kind_for_description`; handle `DeclaredPhilosophyTopic` via `lexicon::philosophy::resolve`. |
| `crates/cli/src/verbs/scrape_person.rs` & `render/person.rs` | CLI consumer | `MIGRATED` | Call `read_social_accounts`, `read_person_orgs`, `read_person_public_events` (non-fatal on partial failure); render new sections. |
| `crates/openlore-review-app/src/routes/profile.rs` | Web route | `CHANGED` | Reuse verified `GithubAccountProfile` from `check_repo_authority` (or verified `sameAs` claim) to populate `GithubProfileCard`. |
| `crates/review-domain/src/views/profile.rs` | Pure view | `CHANGED` | Add `GithubProfileCard` (`Verified` / `NotLinked` / `Unavailable`), `VerifiedGithubCard`, `safe_http_url`, and render above `ProfileSummary`. |
| `crates/openlore-review-app/src/scan.rs` | Consumer | `UNCHANGED_COMPATIBLE` | Calls `harvest_repo` + `derive_candidates`; automatically receives expanded candidates without schema changes. |
| `crates/openlore-mcp/src/lib.rs` | Consumer | `UNCHANGED_COMPATIBLE` | Uses `read_account` / `read_social_accounts`; unaffected by additive `PersonProfile` fields and new `GithubPort` methods. |
| `crates/test-support/src/fake_github*.rs` | Test double | `MIGRATED` | Serve new public endpoints + fault injection for tree truncation, 403/429, and invalid URLs. |

---

## 3. Prefactoring Decision

- **Slice G1:** `not-applicable` — `detect.rs` and `client.rs` already separate pure JSON reshaping from pure signal detection; adding fields to `RepoFacts` and `PersonProfile` requires no behavior-preserving structural move first.
- **Slice G2:** Minimal L2 move inside `crates/openlore-review-app/src/routes/profile.rs` — extract `check_repo_authority`'s verified `GithubAccountProfile` return value (so `inspect_claim_authorities` returns `(BTreeMap<String, ClaimAuthority>, Option<GithubAccountProfile>)` without a second `/users/{login}` call). Verified against existing `openlore-review-app` profile tests before adding `GithubProfileCard`.

---

## 4. Ports, Boundaries, and Data Shapes

### Slice G1 — `ports::github` + `scraper-domain`

1. **`SignalKind` (12 variants, all mapping to seeded philosophies in `lexicon::philosophy::seeds()`):**
   - Existing (widened):
     - `DependencyManifestPinned` → `dependency-pinning` (matches `Cargo.lock`, `package-lock.json`, `pnpm-lock.yaml`, `yarn.lock`, `uv.lock`, `poetry.lock`, `go.sum`, `flake.lock`, `Gemfile.lock`).
     - `DocsPresentAndSubstantial` → `documentation-first` (README `>= 3000` bytes, `docs/`, `docs/adrs/`, `adr/`, `ARCHITECTURE.md`, or `CONTRIBUTING.md`).
   - Existing (unchanged): `TestRatioOrCiMatrix` (`test-driven`), `SemverAndChangelog` (`semantic-versioning`), `MemorySafetyLanguage` (`memory-safety`).
   - New:
     - `StaticTypeSafetyLanguage` → `type-safety` (any language in `/languages` in `{rust, typescript, haskell, ocaml, scala, kotlin, go, swift, elm, f#, c#, java}`).
     - `InfrastructureAsCodeManifest` → `infrastructure-as-code` (`flake.nix`, `Dockerfile`, `*.tf`, `helm/`, `kustomization.yaml`).
     - `ReproducibleBuildConfig` → `reproducible-builds` (`flake.nix` + `flake.lock`, `rust-toolchain.toml`, `mise.toml`).
     - `SecuritySupplyChainConfig` → `devsecops` (`SECURITY.md`, `.github/dependabot.yml`, `renovate.json`, `deny.toml`, CodeQL/Trivy workflows).
     - `ContractFirstSchema` → `api-first` (`openapi.yaml`/`openapi.json`/`swagger.json`, `*.proto`, `*.graphql`, `lexicons/`).
     - `BddFeatureSpecs` → `behavior-driven-development` (`*.feature`, `features/`).
     - `DeclaredPhilosophyTopic` → resolved canonical philosophy via `lexicon::philosophy::resolve(&topic)` (unrecognized topics silently dropped; never emits an orphan string).
2. **`PersonProfile` additions (0 extra HTTP requests):**
   - `avatar_url: Option<String>`, `twitter_username: Option<String>`, `public_gists: u64`.
3. **New `GithubPort` methods (public allowlist `/users/{login}/...`):**
   - `read_person_orgs(&self, login: &str) -> Result<Vec<PublicOrg>, GithubError>` (`PublicOrg { login, html_url, avatar_url }`, max 30).
   - `read_person_public_events(&self, login: &str) -> Result<PublicActivitySummary, GithubError>` (`external_repos: Vec<String>`, `pr_review_count: u64`, `window_days: u16` = 90).

### Slice G2 — `review-domain::views::profile`

```rust
pub enum GithubProfileCard {
    Verified(VerifiedGithubCard),
    NotLinked,
    Unavailable,
}

pub struct VerifiedGithubCard {
    pub login: String,
    pub html_url: String,           // guaranteed https://github.com/<login>
    pub avatar_url: Option<String>, // sanitized http/https only
    pub name: Option<String>,
    pub bio: Option<String>,
    pub company: Option<String>,
    pub location: Option<String>,
    pub blog: Option<String>,       // sanitized http/https only
    pub social_links: Vec<SanitizedSocialLink>, // sanitized http/https only
    pub orgs: Vec<PublicOrg>,       // bounded <= 30
    pub extras_degraded: bool,      // true if social_accounts or orgs call failed
}
```

---

## 5. Cross-Layer Algebra & Formal Verification

- **Model:** `docs/architecture/models/github_harvester_and_profile_card.qnt`
- **Receipts:** `docs/architecture/models/github_harvester_and_profile_card.receipts.txt`
- **Claims & checkers:**
  1. `everyCandidateIsSeeded` (`KPI-PV-6`) — Quint simulation PASS (10,000 × 12), Mutant M1 KILLED.
  2. `everyCandidateIsAuditableAndUninflated` (`I-SCR-3`, `I-SCR-4`) — Quint simulation PASS, Mutant M2 KILLED.
  3. `harvestIsBoundedAndHonest` (budget `<= 7`, no fabricated paths on truncated tree) — Quint simulation PASS, Mutant M3 KILLED.
  4. `verifiedCardRequiresOwnerVerification` (`ADR-085`/`ADR-089`) — Quint simulation PASS, Mutant M4 KILLED.
  5. `cardLinksUseSafeSchemesOnly` (`http`/`https` only) — Quint simulation PASS, Mutant M5 KILLED.
  6. `publicProfilePreservesIBra5AndBudget` (`pdsWrites == 0`, `reviewStoreReads == 0`, `profileExtraRequests <= 3`) — Quint simulation PASS, Mutant M6 KILLED.
  7. **Inhabitation:** `enrichedCandidateIsImpossible` REFUTED (1 step); `verifiedProfileCardIsImpossible` REFUTED (2 steps).
  8. **Symbolic verification (`quint verify` / Apalache):** `INDETERMINATE` (host missing JDK/Apalache: `jenv: version '26' is not installed`; human waiver recorded 2026-12-12 to proceed to DISTILL with `quint run` 10,000-sample simulation + 6/6 mutant kills + `proptest` projections).
  9. **Liveness:** `no liveness claim: every repo harvest, person scrape, and GET /@{handle} render is a bounded synchronous/async request with a 10s per-request HTTP timeout and fixed 1-page caps`.

---

## 6. Residuality & Second Stressor Walkthrough

| Stressor (negated assumption) | Preserved Observation | Allowed Degradation | Forbidden Outcome |
|---|---|---|---|
| Large monorepo returns `git/trees` with `truncated: true` | `harvest_repo` succeeds within `<= 7` requests | Misses signals in truncated tail; records `tree_truncated = true` | Unbounded recursive tree walk or fabricated file URLs |
| Malicious repo sets `topics: ["evil-unseeded", "<script>"]` | `derive_candidates` ignores unrecognized topics | Zero candidates from unrecognized topics | Orphan philosophy string (`KPI-PV-6`) or unescaped HTML |
| GitHub user puts `javascript:alert(1)` in `blog` or `social_accounts` | `VerifiedGithubCard` drops non-`http(s)` URLs | Link omitted from card | Executable `href` in rendered HTML |
| GitHub rate-limits (403) during `GET /@{handle}` | PDS claims still render (`200 OK`) | Card renders `GithubProfileCard::Unavailable` (or `extras_degraded = true` if only `orgs`/`social_accounts` failed) | `500` error, empty claims, or stale cached bio |
| Second stressor pass: renamed GitHub login between claim publish and `/@{handle}` load | `check_repo_authority` re-checks live account owner | Card shows `NotLinked` if new owner lacks DID proof | Rendering previous owner's GitHub bio as verified |
| Second stressor pass: `/community/profile` returns 404 (disabled/missing) | `harvest_repo` treats 404 as absent community profile | Falls back to tree signals without failing harvest | Aborting whole repo scrape on 404 |

---

## 7. Constructive Closure

| Value Slice | Producer -> Consumer -> Public Port | DESIGN Axis | Runtime Axis | Proof / Check |
|---|---|---|---|---|
| **G1** (Expanded Harvester) | GitHub public REST -> `adapter_github::harvest_repo` / `read_person_*` -> `scraper_domain::detect_signals` / `derive_candidates` -> `cli scrape github`, `cli scrape person`, `openlore-review-app` scan | `PASS` (safety + inhabitation) | `DESIGNED_NOT_BUILT` | `quint run` 6/6 PASS + 6/6 mutants killed; `quint verify` `INDETERMINATE` (no JDK/Apalache) |
| **G2** (Live Verified Profile Card) | GitHub public REST (reused from `check_repo_authority`) -> `openlore_review_app::routes::profile::profile` -> `review_domain::views::profile::profile_page_with_nav` -> `GET /@{handle}` | `PASS` (safety + inhabitation) | `DESIGNED_NOT_BUILT` | `quint run` 6/6 PASS + 6/6 mutants killed; `quint verify` `INDETERMINATE` (no JDK/Apalache) |

---

## 8. Agreement, Architectural, Contract, and Test Substrate

- **Agreement analysis:**
  - `docs/product/jobs.yaml :: J-004.signal_predicate_mapping` (Producer) <-> `crates/scraper-domain/src/signal_predicate_mapping.yaml` (Consumer, `Migrated` via `mapping_matches_ssot`).
  - GitHub REST public API responses (`/git/trees/HEAD`, `/community/profile`, `/languages`, `/users/{u}/orgs`, `/users/{u}/events/public`) (External Producer) <-> `crates/adapter-github/src/client.rs` (Consumer, `Migrated` with strict contract tests against realistic JSON fixtures).
  - No ATProto Lexicon wire change (`org.openlore.claim` and `org.openlore.philosophy` are `UnchangedCompatible`).
- **Architectural checks (`xtask check-arch`):**
  - Existing pure-core rules (`scraper-domain`, `ports`, `review-domain` have zero I/O) and `review_app_capability_boundary` (`openlore-review-app` profile route holds no `review-store`) remain enforced without relaxation.
- **Contract tests:**
  - Pure parser contract tests in `adapter-github::client` for `parse_git_tree`, `parse_community_profile`, `parse_languages`, `parse_person_orgs`, `parse_person_public_events`, and extended `parse_person_profile` (valid, empty, truncated, malformed shapes).
- **Test substrate & feedback-loop budgets (`test:feedback-loop-budget`):**
  - Runner: `cargo nextest run --profile quiet` with hermetic `FakeGithub` (`crates/test-support`).
  - Pure `proptest` projections of all 6 Quint invariants in `scraper-domain` and `review-domain::views::profile`.
  - Budgets: per-test `<= 250 ms`, property tests `<= 2 s`, total feature share `<= 20 s` within the 300 s CI ceiling. No derogation required.
