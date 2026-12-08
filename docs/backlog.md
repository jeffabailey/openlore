# Follow-up backlog

Open follow-ups to offer when someone asks "what next". Moved here from agent memory on 2026-12-03 so every contributor's agent can read it. Remove an item when it ships.

Backlog saved 2026-09-29 at the user's request ("save all this for a follow up"). All 30 nWave features in docs/feature/ are finalized; nothing is in flight. Main at a63235d, CI green. Details live in the evolution docs named below.

**GitHub request budget** (docs/evolution/fix-viewer-double-users-fetch-evolution.md)
- Repo targets fetch `/repos/{o}/{r}` twice (resolve_target + harvest_repo) in CLI and viewer. Within D-6 but wasteful.
- Budgets are tested per driving port (SP-5 CLI, V-S5 viewer); a shared cross-port check would stop the next gap.

**contributor-philosophy-inference leftovers** (docs/evolution/contributor-philosophy-inference-evolution.md)
- Register KPI-CPI-1..5 in docs/product/kpi-contracts.yaml; mark slice briefs shipped (DoD item 9).
- ADR-063 / ADR-064 still Proposed — user deliberately left them; ask before flipping.
- `claim_domain::Confidence::try_new` still a `panic!("Not yet implemented -- RED scaffold")` (pre-existing, off-path).
- `repo_subjects_to_read` lists every claim subject per run — add a case-folded query if stores grow.
- Deferred: GitHub login ↔ ATProto DID linking; `possible rename` flag only in the person view, not `infer people`.
- `latest_composed` relies on lexical RFC3339 order from the single ClockPort (documented invariant).

**Release / Homebrew** (checked 2026-10-23: release-notes.sh skips deleted tags + notes Intel cross-compile; ADR-011 amended; KPI-HB registered; brew style/audit in smoke; cargo-cyclonedx pinned in release.yml and ci.yml e540f54)
- bump-formula → formula-smoke dispatch unverified until the next GA tag.
- SBOM covers the cli binary only.

**Indexer ingest bug (found 2026-10-04 in bluesky-claim-review-app DESIGN)**
- `crates/adapter-atproto-ingest/src/lib.rs:97` calls `com.atproto.repo.listRecords?collection=…` without the required `repo` param, so a real PDS rejects it. Needs a per-DID `repo=` loop over known authors, and cursor paging.
- The source URL may be a relay, not the author's PDS. ADR-071 makes the indexer resolve each DID before trusting a record; that guard is not built yet.
- Route through /nw:bugfix. It overlaps with US-BRA-009 (self-attested claims recognised by peer pull and the index).

**bluesky-claim-review-app (delivered 2026-10-04; see docs/evolution/bluesky-claim-review-app-evolution.md)**
- The indexer `listRecords` bug above is FIXED in 03-02. Remaining gap: the indexer reads every DID from one source URL, so self-attested claims on other PDSes (bsky.social) are refused as relay-origin. The fix would be a per-DID resolved fetch, as a feature.
- Open choices: drop the legacy 64-hex data-key; 5/day share budget; scan auto-resume (resume counts toward 6/day); transactional KPI counters.
- Go-live is operator work (tofu-aws-pds v1.7.0, SSM, PAT, GHCR public, REVIEW_APP_LIVE, alarms, SPIKE-1/3 on the jeff PDS), followed by the batched live canzantest sign-in walkthrough.

**indexer-per-did-pds-fetch (delivered 2026-10-05, 4ae44cf; see docs/evolution/indexer-per-did-pds-fetch-evolution.md)**
- Resolves the "indexer reads every DID from one source URL" gap above.
- FIXED by fix-indexer-follow-ups (2026-10-05, bc362f3): the PLC endpoint is validated (blank refused), upserts are atomic with references deduplicated, and the fallback gets a fresh budget.
- Still open: the guarded DNS resolver is duplicated in 2 adapters. (Scheduling the indexer is done in indexer-deployment.)

**indexer-deployment (delivered 2026-10-07, 7aed764; not deployed; see docs/evolution/indexer-deployment-evolution.md)**
- Go-live is operator work, sharing the review app's single v1.7.0 instance replacement (13-step sequence in the evolution doc and deploy/indexer/README.md).
- RESOLVED by fix-indexer-deployment-follow-ups (2026-10-08, cd40725): L3 (not a defect, the note was wrong), L5 (search 500 → not_live, plus a store-error event), render-secrets per-file rename, four tautological oracles.
- Go-live gaps fixed by fix-go-live-runbook-gaps (2026-10-09, cdc50e8). A read-only readiness review had found NOT-READY. deploy/README.md now holds THE single go-live checklist for both apps, guarded by xtask/tests/go_live_runbook_drift.rs. Both deploy scripts fail closed: IMDS probe (pinned digest only), Caddy mount, import and adapt checks. New setting OPENLORE_REVIEW_SCAN_CONCURRENCY (1..=4, default 2).
- tofu-aws-pds v1.7.0 RELEASED 2026-10-10: tag on 4773c13, CI green on both main and the tag. M-1 adds the Caddy sites dir, read-only mount and import. M-2 adds input `imds_hop_limit`, default 1. openlore's two tofu roots are pinned to v1.7.0 (403d819, pushed 2026-10-10). Next: the operator steps in deploy/README.md.
- Cleanups DONE 2026-10-08 (3de109c, CI green): `send_idempotent` retry removed; SCAFFOLD headers removed; DuckDB cap parsing shared in crates/ports/src/duckdb_caps.rs.
- Local clippy 1.99 flags `double_must_use` on `#[async_trait]` lines in `ports`, but CI's clippy 1.99 passes. The cause is unknown and the user hasn't said whether to look into it.
- Still open:
  - Pass-failure precedence ("first failure ends the pass") is pinned by no test; it needs a multi-fault seam. DONE 2026-10-11 as fix-pass-failure-precedence (1230b56..1825503, pushed 2026-10-11, CI run 38153888041 green). One behaviour change: a pass that has already failed keeps its cause even if the run passes the deadline.
  - check-arch rule for indexer search-event fields: DONE 2026-10-11 as `indexer_search_events_carry_no_query` (b2ef9cf, pushed 2026-10-11, CI run 38165631097 green).
  - Ops: narrow TRUSTED_PROXIES to the pds_default subnet; `deploy.sh` has no measure/kpi/test-alarm modes.
- Tooling: cargo-mutants 25.3.1 ignores --test-package; a CARGO wrapper ran the cli acceptance suites against the mutated indexer binary.
- Lesson: light/Haiku reviews missed real defects here; use full-model (opus) reviews for design and DELIVER.
- The release-guard CI job was once cancelled with no logs (GitHub-side); a rerun passed.

**Hosting cost (2026-10-13)**: SPIKE-6 logged in docs/feature/bluesky-claim-review-app/design/wave-decisions.md (abd4538): drop OpenLore's own PDS (users bring bsky.social or their own) and run the review app and indexer scale-to-zero, cutting the ~$12/month floor to ~$0. Run with `/nw-spike`; if it passes, follow with /nw-design and /nw-devops (reverses ADR-075, changes ADR-074). Separately, vm.swappiness is now 10 on the live host, and tofu-aws-pds input `swappiness` (4451296) is pushed but unreleased (2026-10-13); release, then set `swappiness = 10` in the openlore prod root.

**Supply chain (2026-10-12)**: RUSTSEC-2024-0449 (unsafe-libyaml unmaintained, via serde_yaml_ng in scraper-domain) is ignored in deny.toml (a3f70ca) because it parses only the embedded mapping. Open: migrate scraper-domain to serde-saphyr (update the check-arch pure-core allowlist), then drop the ignore.

**CI (2026-10-10/11)**: nightly.yml is now weekly (Mon 08:00 UTC); the mutants step runs under `ulimit -v` 6 GiB (a runaway base58 mutant used to kill the runner); the CI test job frees disk and slims dependency debuginfo; the live smoke reads the PDS for protected-resource metadata. claim-domain kill rate is 98.6%, and the 2 survivors were left by the user's choice.

**Tooling**
- cargo-mutants can't baseline `-p cli` full tests: 21 appview_search tests fail in its copied tree (workaround: `-- --lib`).
- Viewer acceptance tests hit intermittent local transport errors ("error sending request") on this slow host. This now happens in CI too: on 2026-10-04 the `viewer_peer_counter_aware_counts_invariants` peer-claims baseline failed once on bbedcaf and passed 3/3 locally. ROOT CAUSE found and fixed 2026-10-07 (fbf79cd, indexer-deployment 02-04): the harness closes the viewer's stdout after the "listening" line, and the viewer's next `println!` (startup banner) panicked on the broken pipe and killed the viewer. Startup lines now go through `announce()`, which ignores a closed stdout. The `send_idempotent` retry (417ddf3) only masked it; it could be removed later.

**Push hold (2026-10-09, reaffirmed 2026-10-11):** the user said "do not push a build until I tell you to". Commit locally and push only when the user explicitly says push. On 2026-10-11 they chose "commit locally, hold push" for fix-pass-failure-precedence. Ask before pushing; asking for a fix or tests is not a request to push.

**Why:** the user wants to come back to these later rather than act now.
**How to apply:** when resuming (e.g. /nw:continue finds nothing in flight), offer these as the next options; bugs go through /nw:bugfix, features through /nw:new. See trunk-based-no-prs, slice-cadence-try-test-autoadvance.

**Review app follow-ups (2026-10-13)**: (1) `scan.refused` log event for daily-limit/app-busy refusals (offered, user not yet answered). (2) Move the local viewer (`crates/adapter-http-viewer/assets/htmx.min.js`, htmx 2.0.4) to htmx 4 (not yet asked). (3) Known quirk: an in-card preview is reset by the 2 s queue morph while a scan is polling. (4) Expired batch preview has no end-to-end test (harness can't advance the clock).

**Backlog decisions (user, 2026-10-13)**: work the whole backlog before any deploy (hold lifted 2026-10-15). Build: `scan.refused`, drop legacy 64-hex data-key, transactional KPI counters, scan auto-resume. Keep the 5/day share budget (closed, no change). ADR-063/064 stay Proposed (closed). SPIKE-6 excluded, run separately after the deploy. tofu-aws-pds v1.8.0 tagged locally (168d4d7) and openlore pins it (74b3d20); both need a push, tofu tag first.

**Backlog pass 2026-10-13 (all committed locally, NOT pushed, NOT deployed)**: DONE scan.refused (1269936), in-card preview survives polling (be4b3e8), expired-preview ATs + dev clock seam (0eefc0d), drop legacy data-key (3c57ca0), transactional KPIs (657f08a), 5/day shares (0113314), scan auto-resume (37566db), trusted proxies kept (76fa7a0, 4a477f6), release notes/cyclonedx pin/brew audit (278c77b, 2363cd2), KPI-CPI/HB registered (c4b06a7), Confidence::try_new (3969724), repo double-read + shared budget check (20296e5), net-guard resolver dedupe (f7f8d1d), ADR-011 amended (3fd0540), serde-saphyr (d8b9f14), async-trait 0.1.92 fixes local double_must_use (8afd57d), deploy.sh measure/kpi/test-alarm (f59dc14), infer people rename flag (cd428b9), review-store survivor tests. tofu-aws-pds v1.8.0 tagged locally (168d4d7); openlore pins it (74b3d20). Push tofu tag BEFORE openlore (deploy-pds-check validates the ref). LEFT: GitHub login↔DID linking (needs design, ask user); repo_subjects_to_read case-fold (only if stores grow); bump-formula unverified until next GA tag; claim-domain 2 survivors left by choice.

**github-did-identity-link slice 3 shipped (2026-10-18)**: pushed through af206de, review app deployed at af206de (sha256:c678bc78…). Evolution doc commits 0d4f804 and 7d6db34 are local and not pushed. Follow-ups to offer: NF-1 (the claim, retract and share pages say "Nothing was published." after a lost answer or 5xx; U-44 ruled it link-scoped). F-6 guarded ingest constructor. NF-4/NF-5 (the fake rebinds a port and can race). F-11 remainder. U-20 peer re-follow. Lesson: 949e43b's fixed 30 s ingest timeout broke the indexer's per-author limit, and only the full CI suite caught it, so a change to a shared adapter needs the indexer acceptance suites run locally.

**Slice-3 follow-ups fixed 2026-10-18 (local, NOT pushed)**: NF-4/NF-5/F-11 (ae8cb36, 48dd956), U-20 (fe3f856), NF-1 plus the batch page (1b4fa71, 20e35d9), F-6 (49104a0). New follow-ups: the review app still builds an unguarded `IdentityLookup::new`; the same free-then-rebind port race remains in 3 adapter-atproto-pds tests and in `ClosedIndexerPort::reserve`; `search_keeps_answering_within_a_second_while_a_pass_runs` fails about 1 run in 3 locally under parallel load.
**Update 2026-10-18**: 49104a0 pushed, CI green, review app deployed (sha256:0ba47781…). The follow-ups were then pushed, CI green, and the review app deployed at 4999e24 (sha256:79b33ff1…): e5a8cf5 (port races, shared `refusing_address`), cac4a6b (macOS port claim), 95967a1 (sign-in IdentityLookup guarded, `IdentityLookup::new` removed), 4999e24 (PS-10 times the index over a warm client, not a CLI start). Those two later items were fixed, pushed, CI green, review app deployed at 4c429cf (sha256:85f2d221…): 7c5b5aa (PS-11/PS-12 use `warm_searcher()`), 4c429cf (`pds_read_policy` renamed `atproto_address_policy`; stale dead_code allows dropped).

**review-app-repos-and-accounts + viewer slice 4 shipped (2026-10-20)**: pushed at 85560a6, CI green (one cosign-download flake re-run), review app deployed (sha256:af7f7040…, store v2 live). Follow-ups to offer: slice-4 viewer design still PROPOSED (user to confirm defaults); R4 admin-of-org repos (needs GitHub OAuth); acceptance gaps #214 (moved import keeps old name) and #424 (test double can't rate-limit only a listing); @security AT for cross-origin guard on page POSTs; drop old `github_links` table in a later migration.

**Security recheck due 2026-11-24**
- deny.toml ignores RUSTSEC-2026-0387 (crypto-bigint 0.5 via atrium-oauth 0.1.7 / jose-jwk 0.1.2 -> p256 0.13). Recheck: `cargo update && cargo deny check`; drop the ignore once p256 0.14 is reachable. Rechecked 2026-11-08: still blocked. atrium-oauth 0.2.0 (2026-10-27) still needs p256 ^0.13 / elliptic-curve ^0.13, jose-jwk has nothing newer than 0.1.2, and the advisory is patched only in crypto-bigint >= 0.7.6. `cargo deny check advisories` ok with the ignore kept. CVE-2026-84782 distroless recheck is a cloud routine on 2026-11-25 (trig_01KUsdguwYhRoF61ThV5FwTF); distroless was still unrebuilt (libssl3 3.0.20) on 11-08.

**Deadline 2026-11-30: `.trivyignore` expiry**: CVE-2026-84782 (libssl3 in distroless cc-debian12) is ignored until 2026-11-30 (aa8e632). Before then, bump both Dockerfiles' base digest once distroless rebuilds, and drop the line, or image scans block again.

**fix-github-auth-report-headers follow-ups (2026-11-05, local, not pushed)**: D4, a token with a 200 lacking rate-limit headers still prints the "without GITHUB_TOKEN" note (needs an `Unreported` variant; output change, needs user decision); D6, the thread-local auth report depends on the current-thread runtime; D7, `auth_report_of` takes `Option<&str>` needlessly and the crate-wide `#![allow(dead_code)]`; whitespace-only GITHUB_TOKEN counts as set. Details in `docs/evolution/fix-github-auth-report-headers-evolution.md`.

## 2026-11-06 fix-review-app-repos-link follow-ups
- Preview sign-in form blocked by CSP `form-action 'self' https:` on plain-HTTP loopback; option: dev-only CSP relaxation behind the loopback seam (needs user decision). Preview uses a test-only sign-in link instead.
- "0 repos read" on pre-migration runs is misleading; scan.rs drops mark_repo_read/record_checks errors with `let _ =`. Prod screenshot cause unverified.
  - Fixed by fix-repos-read-truthful (EXAMINE accepted 2026-11-21, c2eb9f1, local, not pushed).

## 2026-11-21 fix-repos-read-truthful follow-ups
- Print helper in tests/acceptance/support/review_app/app.rs keeps private copies of the "repos read" / scan-action wordings; give them one shared home (non-blocking S1 oracle finding).
- EXAMINE reaches behaviour only via scripts/examine/review-app-oracle (suites print owner view under --nocapture); `serve` exposes no fault seam. Printed evidence lacks run id and per-repo read set.
- Whole-candidate review was at 33cf07b; later commits are test/EXAMINE-only and were not re-reviewed.
- `nwdes examine close` needs literal `--outcome accepted`; auto-mode classifier denied it when verdicts derived indeterminate.

**fix-repos-read-across-resume (delivered 2026-11-21; pushed 2026-11-22, CI green at 8ea8b64)**: a resume keeps the paused run's read rows, so "N repos read" counts the whole scan. ADR-092 (docs/adrs). Dev-only fault `refuse_mark_repo_read_after_first` (ADR-091). All candidate findings fixed (command 6 --bins, release build has no seam state, Resume is one disposition per position, producer proptests adopted, missed mutant measured killed). Gotcha: `nwdes examine close --outcome accepted` is refused by the auto-mode classifier when the verdicts derive rejected; it went through when they derived accepted. nwdes writes ADRs to docs/product/architecture/ADR-NNN.md by default; this repo keeps them in docs/adrs.

## 2026-12-01 github-proof-social-accounts DELIVERED (local 23bca66..0d0af22, NOT pushed)
EXAMINE accepted (15/15 expectations, incl. live runs against real GitHub accounts); mutation gate passed (claim-domain 101/101 viable). Carried findings to offer later, all recorded with owners in runs/review.candidate.json:
- Reserve the social-accounts GET against the per-owner page-read allowance (implementation, medium; one admission in proof_sources::read_in_request + arithmetic + one request-path assertion).
- CheckVerdict::plainly comment overclaims the viewer reads it (viewer prints token()); fix the sentence or make the viewer's ProofGone arm read the phrase (would migrate viewer token pins — ATD cost).
- Viewer claims table shows DID+login but not account number or proving source (examiner note; possible new requirement, PO call).
- ADR location: nwdes wrote docs/product/architecture/ADR-ADR-002.md; mirror/move to docs/adrs/ADR-093 is a human call.
- Bio-fallback retirement (scope-out) will force rewording the IdentityChanged-adjacent sentences and the bluesky-link-first instructions.
- nwdes friction seen: reuse rows refuse not-yet-existing files; design closes refuse until post-rename locators re-pointed; examine close needs literal --outcome accepted (classifier blocks it when verdicts derive rejected — user must run it or rework first); examine prompt goes stale per commit.

## 2026-12-01 github-proof-social-accounts candidate-review discoveries (out of that candidate's scope)
- PRE-EXISTING SECURITY-ADJACENT: `cargo test -p adapter-github` reads an ambient `GITHUB_TOKEN` and PRINTS THE REAL PAT into test output (suite also fails with the token set, passes with `env -u GITHUB_TOKEN`). Fix: never echo the token; make the suite hermetic. Route /nw-bugfix.
- VM rule gap: this Mac is `mymacbook` (not AP14Q62T6C4043), so the global "tests run in local-dev VM" rule applied all session, but the VM's ~/openlore is not a git repo and lacks current commits. User decision needed: provision a proper VM checkout, or bless Mac runs + CI as the verifier for this repo.
- Untracked `DESIGN.md`, `agent/` and `mutants.out.old/` in the repo root: DELETED 2026-12-02 at the user's request ("extra folders"). Treat such stray untracked root files as deletable clutter, not peer-session work.

## 2026-12-05 github-and-atproto-sign-in DELIVERED (local 813df681..HEAD, NOT pushed)
GitHub sign-in to the one OAuth-linked DID, ATProto step-up before PDS writes, removal ends GitHub sessions, provider-neutral ATProto sign-in (S1-S4). Candidate review accepted at 1b7d6b1d; later commits are test/EXAMINE evidence only and were not re-reviewed as a candidate. Mutation gate passed: 155/171 viable (90.6%). EXAMINE 3 (last round; level raised to extended in .nwave/config.json, git-ignored): 11/15 met, no product violation; E8 and E10 evidence then added (oracle re-approved) but not re-examined.
- Before production: set GITHUB_OAUTH_CLIENT_ID and add SECRETS_DIR/github-oauth-client-secret (a client id without the secret refuses startup).
- E2 unobserved: needs a real or recorded github.com consent screen (owner nw-solution-architect). E4 (no later GitHub action) unobservable from outside.
- 16 surviving mutants (scratch list): resolve_oauth_base empty guard, parse_access_token blank-token guard, connect_admission ==/limit, oauth_connected_owner [] arm, OauthProof::of empty-DID guard, github_auth pending `+`, not_connected_message, ThisBrowser::of, step_up_unchanged.
- Older suites still assert refusal sentences verbatim (e.g. "No access granted. Nothing changed."); give them the by-case lookup used in S4.
- Accepted-as-designed open items: OAuth proof never expires; ADR-076 per-IP sign-in-start limit not built; revocation at GitHub invisible to the app; GitHub numeric ids assumed never reused; one handle resolver serves every provider; Y14 redundant social-accounts read in the scan; ADR-002 cross-reference says ADR-094 where it means ADR-003 (K17).
- Gotcha: after restoring set-aside patches, force a rebuild (touch *.rs) before trusting a red; stale cargo fingerprints gave false reds twice. nwdes test locators must be file.rs::fn, never a module path.
- Design reviewer's open question for the user: one reply sets the session cookie and clears the spent state cookie together (judged safe: browsers apply a reply's cookies together).

**CI fixes 2026-11-22 (pushed, green at 8ea8b64)**: cargo fmt; RUSTSEC-2026-0543 (chrono unmaintained) ignored in deny.toml until 2026-12-24 — USER DECISION 2026-11-22: keep the ignore; move off chrono only once adapter-duckdb, adapter-github, duckdb and the review app all have a replacement (at each recheck, see whether duckdb dropped chrono, then extend the date); test-support bin resolvers (resolve_workspace_bin, review_app_binary) walk up from the test binary because CI's newer cargo build-dir layout puts test binaries under target/<profile>/build/<pkg>/<hash>/.

## 2026-12-06 index-custom-domains DELIVERED (local a128b189..HEAD, NOT pushed)
- Not applied yet. To serve openlore.space: apply prod-indexer, add the CNAME that `index_dns_by_hand` prints for each name at Namecheap, and add an apex ALIAS from openlore.space to the CloudFront domain. Until then, E1-E4 (HTTPS search, /healthz and the served certificate on every name, printed records) stay unobserved; EXAMINE waits for that apply.
- edge.tf: the validation-answer check sits on the `index_dns_by_hand` output, so at apply a zoned validation record could be made from the `.invalid` stand-in first. Also put the check on `aws_route53_record.index_validation`, and say in HOW to delete any `acm-has-not-answered.invalid` record.
- deploy.sh: no verb or an unknown verb now reads the descriptor first, so a missing descriptor refuses instead of printing help, and `need jq` gates the help. Read the descriptor for known verbs only, with one verb list.
- Oracle: the new refusal of a name with no validation answer has no standing tofu test run. Add one with `expect_failures = [output.index_dns_by_hand]`.
- `act` cannot run deploy-pds-check's `tofu` job on this Mac (setup-opentofu: exit 139 on amd64, hang on arm64). The new `tofu test` step passed in the opentofu 1.12.6 image; the first CI run is its first real check.
- Pre-existing: `a_hung_heartbeat_query_is_cut_off_and_the_health_line_is_still_written` asserts under 4 s wall-clock and fails on a loaded host.

## 2026-12-07 prod-indexer first apply (Stage 0): two AWS refusals fixed in the repo

- **Design change (x-amzn line):** CloudFront refuses `x-amzn-requestid` and `x-amzn-errortype` in a
  response headers policy's RemoveHeaders (InvalidArgument; each probed alone, the other five are
  accepted). Both are on CloudFront's disallowed-header list for edge functions, so no function can
  strip them either. They are out of `openlore-index-strip`, and `edge_checks` lets exactly these two
  through. This reverses part of `fix-edge-x-amzn-errortype-strip`: an error response may now tell a
  client the origin is Lambda. Owner: the design (D-STZ x-amzn line) must record it.
- **Scheduler trust:** `aws:SourceArn` is the schedule group's ARN, not `schedule/<group>/*`;
  CreateSchedule refused the role. Fixed in `iam.tf`.
- **OpenTofu 1.13.11 panics** in output-precondition check reporting during a `-target` apply
  (state saved to errored.tfstate, pushed by hand). Pin the operator's tofu to 1.12.x as the
  runbook says, or report upstream.
- **Probe could not cold-start once an index existed (fixed 2026-12-08 03:43 UTC):** the probe's
  init read probe HEADs `index/index.duckdb`, but its role read only `last-pass.json`. Before the
  first publish the HEAD was 404 (Absent, OK); after it, 403, so every cold start from 22:06 UTC
  refused and `not-live`, `lambda-errors`, `pass-failed` and `freshness-failed` went to ALARM. The
  probe role now has GET on the index object. Test gap: no test runs the probe's init against the
  probe role's actual grants with an index present; the design (D-STZ-38/39) should say whether the
  probe should HEAD `last-pass.json` instead.
- **A11 cannot be drilled (accepted shape-only, 2026-12-08, operator choice):** `Url5xxCount` counts
  only 5xx responses a running function returns. `test-alarm a11 --metric` breaks the candidate's
  bucket, so init fails and the 502s land in `Errors` (A6), never `Url5xxCount`; CloudWatch holds no
  `Url5xxCount` series at all. The only fault that makes search answer 500
  (`search_store_read_fails`) is refused by release builds. Alarm actions were turned on and
  Stage 1 started with A11 unproven. Owner: the design must say what proves A11 (or drop it).
- **a10 clears slowly:** `freshness-failed` (900 s period) took about 45 min to return to OK, longer
  than `test-alarm`'s 900 s wait, so `test-alarm a10` exits 1 although the alarm works. Raise
  `ALARM_WAIT_S` for 900 s-period alarms.
