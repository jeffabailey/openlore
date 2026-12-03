# Agent Memory Review

**Target:** openlore  ·  **Window:** 17 sessions, 2026-09-29 .. 2026-12-03 (~7.8 sessions/month)  ·  **Harnesses seen:** claude (mined); codex, gemini, opencode share the global instruction file by symlink (not mined)

## Where the tokens go

- Subagents cost more than the main thread: 3.67B subagent tokens in 520 transcripts against 1.72B main-thread input. 248 of 533 Agent calls went to `nw-functional-software-crafter`. Every big file below is read by these subagents too, so a file split saves on both sides.
- Read is the most expensive result per call: 3,718 calls, avg ≈ 2,816 tok. The biggest repo files are very large: `tests/acceptance/support/mod.rs` 19,761 lines (~238k tok), `xtask/src/check_arch.rs` 7,782 lines (~80k tok), `docs/feature/scale-to-zero-hosting/feature-delta.md` 1,895 lines (~59k tok), `docs/product/architecture/brief.md` 1,463 lines (~28k tok).
- Same-session re-reads: +86 on `feature-delta.md`, +41 on `check_arch.rs`, +34 on `brief.md`, +49 on `xtask/tests/scale_to_zero_platform.rs` (~31k tok).
- Always-loaded context is small: ~1,354 tok (project ~628 + global ~726) plus MEMORY.md ~340 tok. Hook output is moderate: ~59k tok over 31 compactions, ~53k tok over 248 crafter starts.
- 51 reads of harness `tool-results/` overflow files: commands printed more than the harness shows inline.
- 2,065 `python3 -` runs in 11 sessions, often in `grep -n → python3 - → python3 -` chains: agents script edits into large files that Edit handles badly (56 failed Edit calls).

## Ranked improvements

| # | Improvement | Kind | Evidence | Est. savings / month | Effort | Confidence |
|---|-------------|------|----------|----------------------|--------|------------|
| 1 | Split `xtask/src/check_arch.rs` into one module per check | code: structure | 74 reads in 4 sessions, +41 re-reads, 7,782 lines | ~511k tok | M | 7/10 |
| 2 | Split `tests/acceptance/support/mod.rs` by fixture domain | code: tests | 19,761 lines; 17 reads in 4 sessions; section banners already mark the seams | ~156k tok (+ faster rebuilds) | M | 7/10 |
| 3 | Cap nWave `feature-delta.md` growth: per-wave files plus a short index | workflow | `feature-delta.md` 125 edits, 53 reads > 20k chars, +86 re-reads | ~366k tok | M | 5/10 |
| 4 | Put a section index at the top of `docs/product/architecture/brief.md` | code: structure | 54 reads in 4 sessions, 90 edits, +34 re-reads | ~248k tok | S | 6/10 |
| 5 | Quiet test and deploy output (log to file, print the tail) | code: tooling | 51 re-reads of overflow files | ~188k tok | S | 6/10 |
| 6 | Set the push URL to SSH in repo git config | code: tooling | memory `push-via-gh-credential-helper.md`; `credential.helper` is still `osxkeychain` | removes a recurring push failure | S | 8/10 |
| 7 | Wait for CI with Monitor or `ship-and-watch-ci`, not `sleep` | workflow | 31 failed `sleep 240` / `sleep 60` calls | ~14 failed calls | S | 7/10 |
| 8 | Allowlist safe commands with `fewer-permission-prompts` | harness: hooks | 45 automode-blocked + 32 permission-rule denials | ~36 interruptions | S | 6/10 |
| 9 | Move the follow-up backlog from memory into the repo | harness: memory | `openlore-follow-up-backlog.md` ~4.9k tok, 51 items, project facts | small; fixes knowledge stuck on one machine | S | 7/10 |
| 10 | Delete stale and duplicate memories | harness: memory | 3 memories (see Memory hygiene) | ~34k tok (cached) | S | 8/10 |

### 1. Split `xtask/src/check_arch.rs` into one module per check

- **Signal:** 74 reads in 4 sessions, +41 same-session re-reads. The file is 7,782 lines (~80k tok) and holds about 40 independent `check_*` / `scan_*` / `classify_*` rules (for example `check_pure_core_no_io` at line 224 and `scan_identity_verify_holds_no_storage_or_signing_handle` at line 2527). Each new feature adds one more rule to the same file.
- **Why it costs:** to add or fix one rule, an agent reads 2,000-line slices (~20k tok each) to find the rule and its helpers, then reads them again after compaction. Crafter subagents do the same.
- **Change:** make `xtask/src/check_arch/` a directory. Put shared types (`Workspace`, `Violation`, `load_workspace`) in `mod.rs`, and each rule (classify + scan + its unit tests) in its own file named for the invariant, for example `identity_link_checks_insert_only.rs`. `check_workspace` stays the one list that calls them. Behaviour does not change; `cargo xtask check-arch` is the regression test.
- **Savings estimate:** `split-check-arch: 74 ÷ 17 sessions × 7.8 sessions/month × 15,000 tok ≈ 510,736 tok/month (estimate)`
- **Verify:** re-run the miner after 5 sessions; no file under `xtask/src/` should show more than ~5 reads per session.

### 2. Split `tests/acceptance/support/mod.rs` by fixture domain

- **Signal:** 19,761 lines (~238k tok), the largest file in the repo. 17 reads in 4 sessions. It already has 5 `pub mod` children (`people`, `identity_links`, `authority`, ...) and about 15 `// ====` section banners (lines 1023, 2049, 2252, 2740, 4272, 5555, ...), which are the natural cut lines.
- **Why it costs:** no Read can load it whole, so agents grep and slice. Every edit to it also recompiles the shared support code for the merged acceptance binary.
- **Change:** move each banner section into a sibling file under `tests/acceptance/support/` and re-export it from `mod.rs`. Keep `mod.rs` as a short index (one line per module saying which fixtures it holds).
- **Savings estimate:** `split-acceptance-support: 17 ÷ 17 sessions × 7.8 sessions/month × 20,000 tok ≈ 156,442 tok/month (estimate)`
- **Verify:** `mod.rs` under 300 lines; the acceptance suite passes in CI.

### 3. Cap nWave `feature-delta.md` growth

- **Signal:** `docs/feature/scale-to-zero-hosting/feature-delta.md` got 125 edits, 53 reads over 20k chars, and +86 re-reads; it grew to 1,895 lines. `roadmap.json` files do the same (`github-did-identity-link/deliver/roadmap.json`, 34k tok, 64 edits, 20 big reads).
- **Why it costs:** every wave appends to one file, and every role re-reads all of it to find its own section.
- **Change:** this is an nWave workflow pattern, not repo code. Options: write each wave's section to its own file (`discuss.md`, `design.md`, `deliver.md`) with `feature-delta.md` as a short index, or have roles read only their section by heading (`grep -n '^## '` then a ranged read). Raise it in the nWave config or with `nw-buddy`. The feature is finished, so the gain is on the next features.
- **Savings estimate:** `feature-delta-split: 53 ÷ 17 sessions × 7.8 sessions/month × 15,000 tok ≈ 365,798 tok/month (estimate)`. Confidence is low because it depends on future features being as large.
- **Verify:** on the next feature, no single feature doc over ~500 lines.

### 4. Section index for `docs/product/architecture/brief.md`

- **Signal:** 54 reads in 4 sessions, 90 edits, +34 re-reads; 1,463 lines (~28k tok).
- **Why it costs:** the brief is the hub that design and crafter roles read first, and they read all of it.
- **Change:** add a table of contents with line anchors at the top. If sections change for separate reasons (per feature), move per-feature sections out to `docs/product/architecture/<feature>.md` and link them.
- **Savings estimate:** `brief-index: 54 ÷ 17 sessions × 7.8 sessions/month × 10,000 tok ≈ 248,466 tok/month (estimate)`
- **Verify:** fewer whole-file reads of `brief.md` in the next miner run.

### 5. Quiet test and deploy output

- **Signal:** 51 reads of `tool-results/` overflow files. `deploy/indexer/lambda.sh` (1,674 lines) and `cargo test -p` chains appear in the repeated sequences. The repo has no `.config/nextest.toml`.
- **Why it costs:** the harness truncates the output, then the agent pays again to read the saved file.
- **Change:** add `.config/nextest.toml` with `status-level = "fail"` and `final-status-level = "fail"`; give long scripts (`deploy/indexer/lambda.sh`, CI waits) a log file and print only the tail and a pass/fail line.
- **Savings estimate:** `quiet-test-output: 51 ÷ 17 sessions × 7.8 sessions/month × 8,000 tok ≈ 187,730 tok/month (estimate)`
- **Verify:** overflow re-reads near zero in the next miner run.

### 6. Set the push URL to SSH

- **Signal:** memory `push-via-gh-credential-helper.md` says plain `git push` fails (osxkeychain -25308), the gh token lacks `workflow` scope, and SSH works. Repo git config still has `credential.helper = osxkeychain`.
- **Why it costs:** each session that pushes must first read the memory or fail once.
- **Change:** `git remote set-url --push origin git@github.com:jeffabailey/openlore.git`. Then cut the workaround from the memory and keep only the "CI verifies the full suite" fact.
- **Verify:** `git push origin main` works with no flags.

### 7. Wait for CI with Monitor, not `sleep`

- **Signal:** 20 failed `sleep 240` and 11 failed `sleep 60` calls. The harness blocks foreground sleep.
- **Change:** no repo change. The installed `canzan-skills:ship-and-watch-ci` skill already does a time-limited CI wait. Add one line to `CLAUDE.md`: "Wait for CI with `ship-and-watch-ci` or Monitor; foreground `sleep` is blocked."
- **Verify:** zero `sleep` failures in the next miner run.

### 8. Allowlist safe commands

- **Signal:** 45 automode-blocked and 32 permission-rule denials in 17 sessions.
- **Change:** run the installed `fewer-permission-prompts` skill on this repo.
- **Verify:** denials fall in the next miner run.

### 9. Move the follow-up backlog into the repo

- **Signal:** `openlore-follow-up-backlog.md` is a 121-line (~4.9k tok) project memory with 51 items, last changed 2026-12-02. It is a project backlog, which another contributor's agent cannot see.
- **Change:** move it to `docs/backlog.md` (or into `CONTEXT.md` next steps); replace the memory with a one-line pointer, or delete it.
- **Verify:** `MEMORY.md` points to the repo file.

### 10. Delete stale and duplicate memories

- See Memory hygiene. Savings: `memory-index-trim: 6192 ÷ 17 sessions × 7.8 sessions/month × 120 tok × 0.1 cache weight ≈ 34,189 tok/month (estimate)`.

## Memory hygiene

- `deploy-hold-until-backlog-done.md`: the hold was lifted on 2026-10-15. Delete it and its index line.
- `act-before-ci-push.md`: same rule as the global `~/.claude/CLAUDE.md` ("ALWAYS use the act command..."). Delete it.
- `des-tooling-broken-manual-deliver.md`: names `~/.claude/bin/des-log-phase`, which no longer exists; `des-log-phase` is not on PATH and `nwdes` is now installed. Ask the user whether the DES CLIs are still in use; if not, delete it.
- `push-via-gh-credential-helper.md`: shrink after item 6.
- `openlore-follow-up-backlog.md`: move to the repo (item 9).
- The `.claude/skills/*` entries are symlinks to `.agents/skills/*`, so they do not drift.

## Not mined / limits

- Only Claude Code transcripts were mined. Codex, Gemini and opencode use the same global file by symlink; their sessions were not read.
- Window is 17 sessions (fewer than the default 30, because only 17 exist).
- Dropped (could not verify): 74 failed Glob calls (cause not visible in the summary); 32 reads of a missing `~/.claude/skills/nw-tdd-review-enforcement/SKILL.md` (no current file references it; probably an older nWave install); 133 `dual-graph` MCP calls (the server is no longer configured, so nothing to remove). 3 candidates dropped.
- Subagent cost (3.67B tokens) has no single fix here; items 1 to 4 reduce what each crafter reads. A deeper fan-out review belongs to nWave configuration (`nw-rigor`).
