# Product brief: fix\-scan\-passes\-gone\-repo

## Request

````text
# Bug: one missing GitHub repo interrupts every scan, and Resume cannot get past it

Repo: `jeffabailey/openlore` (code read at `e7fb1bf1`; the deployed version was not checked)
App: `openlore-review-app`, https://openlore.space/review
Observed: 2026-12-30

## Symptom

After adding the public repo `nWave-ai/nWave`, the review queue shows:

> Your last scan was interrupted. The suggestions found so far are kept; press Resume scan to finish it.

No nWave suggestions are in the queue.

## Likely cause

nWave is not the failing repo. An older import, `(a private repo, name withheld)`, is no longer publicly readable, and it comes before nWave in the scan order.

Path in `crates/openlore-review-app/src/scan.rs`:

1. `read_planned` reads the planned repos in order: account repos, then imports by `added_at`.
2. `scan_repo` calls `harvest_repo`. For a missing or private repo this returns `GithubError::NotFound` or `NotPublic`.
3. `failed()` maps every error except `RateLimited` to `ScanStatus::Interrupted`:

   ```rust
   match error {
       GithubError::RateLimited { .. } => paused(app),
       _ => Ended::with_status(ScanStatus::Interrupted),
   }
   ```

4. `read_planned` returns on that error, so no later repo is read.
5. The failed row stays `planned`. `resumes_frozen_plan` makes the next scan reuse the frozen plan, so Resume reads the same missing repo first and stops again.

Two things make it worse:

- **New imports can be left out.** Resume uses the frozen plan, so a repo added after the interrupted run started is not in it.
- **The cause is lost.** `failed()` drops the `GithubError`. The log has only `scan.finished` with `status=interrupted`, and the page names no repo or reason.

`POST /repos/imports` (`add_import`) does not start a scan. The banner describes the latest scan run, not the add.

## Evidence

Each import was opened on the live public page `/repo/{owner}/{name}`, which also calls `harvest_repo`:

| Import, in listed order | Public page | Suggestions in queue |
|---|---|---|
| `likec4/likec4` | 200 | 10 |
| `InnerSourceCommons/innersource-working-group` | 200 | 1 |
| `(a private repo, name withheld)` | **404, "Repo not found"** | 4, from an earlier scan |
| `paperclipai/paperclip` | 200 | 7 |
| `nWave-ai/nWave` | 200, 4 philosophies inferred | **0** |

**Not confirmed:** production logs and the `scan_run_repos` rows were not read, and no scan was resumed. The cause is inferred from the code and the table above. Store write failures and other GitHub errors also end a run as `interrupted`.

To confirm, find the first `planned` row of the latest run in `scan_run_repos`. It should be the withheld repo.

## Reproduce in a test

1. Import public repos A, B and C, in that order.
2. Make the GitHub fake answer 404 for B.
3. Scan. Actual: A is read, the run ends `interrupted`, C is never read.
4. Resume. Actual: it stops at B again.

## Expected

- A repo that is gone or private is skipped, and the scan goes on to the next repo.
- The scan ends `completed` if nothing else failed.
- The summary names the skipped repo and tells the owner what to do.
- Resuming a run that is already stuck this way also finishes.

## Suggested fix

1. In `scan_repo` / `read_planned`, use the existing `GithubError::is_gone()` to treat `NotFound` and `NotPublic` as "skip this repo", not as the end of the run. Keep `RateLimited` as paused. Keep network failures and rejected tokens as interrupted.
2. Persist the skip on the existing plan row, for example with a new `ScanRunPort` method that sets `status = 'skipped'` and `skip_reason` at a `RunPosition`. Calling `record_skipped` alone adds a second row and leaves the original `planned`.
3. Make skipped rows work for imports. Today they assume an account:
   - `SkippedScanRepo.source_account_id` is a required `u64`.
   - `RECORD_SKIPPED_ROW` hardcodes `'account'` as the source kind.
   - `latest_skipped` drops rows whose account id is NULL.
4. Reuse `RepoSkipReason::MissingOrTransferred`, but change its advice for imports. "Untick it." is wrong there: imports have a Remove button on Choose repos.
5. Log a fixed error label when a GitHub error ends a run (such as `not_found`, `network`, `api_shape`). Do not log the error's text: it can contain the repo name, and the log rules in `wiring.rs` forbid that.

Decide separately: an `ApiShape` error that affects only one repo (HTTP 451, or a repeated 5xx) would block the scan the same way.

## Acceptance checks

- [ ] A missing import between two good ones: both good ones are read, and the run ends `completed`.
- [ ] The same for `NotPublic`, and for a chosen account repo that disappears between listing and harvest.
- [ ] The summary names the skipped import with import-specific advice.
- [ ] A run already `interrupted` at a missing repo finishes on Resume.
- [ ] A skipped repo is not read again when the same run is resumed after a later pause.
- [ ] Existing pending suggestions for the missing repo are not withdrawn.
- [ ] Rate limits still pause, and a network outage still interrupts.
- [ ] The log carries the error label and no repo name.

Related tests: `tests/acceptance/review_app_repos_and_accounts_imports.rs`, `review_app_repos_read_across_resume.rs`, `review_app_scan_store_failure.rs`.
````

## Work

M

```text
A scan reads every chosen repo it can, even when one of them is gone from GitHub
```

### Rework

None.

## Promises

### P1

Outcome

```text
A chosen repo that GitHub answers is missing or not public is skipped, and the scan reads the repos after it and ends completed
```

#### Amendment

None.

### P2

Outcome

```text
A run that already stopped at such a repo finishes when the owner resumes it, and a skipped repo is not read again by a later resume of that run
```

#### Amendment

None.

### P3

Outcome

```text
The queue says that a chosen repo was skipped and how to take it out, for an import and for a repo of an account, and names no repo that GitHub does not call public
```

#### Amendment

None.

### P4

Outcome

```text
A GitHub rate limit still pauses the scan, and a GitHub outage or a refused token still interrupts it
```

#### Amendment

None.

### P5

Outcome

```text
A scan that a GitHub error ends logs a fixed label for the error and no repo name
```

#### Amendment

None.

### P6

Outcome

```text
Skipping a repo withdraws no pending suggestion
```

#### Amendment

None.

## Scope

None.

## Decisions

None.

## Journey

None.

## Slices

### S1

```text
A scan passes over a repo that GitHub no longer serves publicly and reads the repos after it
```

#### Promises

P1

P2

P3

P4

P5

P6

#### Depends on

None.

#### Slice work

None.
