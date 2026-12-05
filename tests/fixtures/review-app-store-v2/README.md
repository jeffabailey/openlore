# Frozen v2 review-app store (github-and-atproto-sign-in, contract test T7)

A `review-app.duckdb` written by `openlore-review-app` whose store schema is **v2**
(`github_accounts` keyed by GitHub's numeric id, no `authority` column on `web_sessions`),
frozen on 2026-12-05 during DELIVER of slice S1, **before** the v3 migration step landed.
It is the party the migration contract needs and that no run of today's build can stand in
for: a file written by the build before the step, opened by the build after it.

Made by `tests/acceptance/review_app_store_v2_fixture.rs` against `rra_world()`: Priya signed
in, proved `github.com/priyaraman`, saved a choice of two repos, imported a repo she does not
own, ran a scan to the end and published one claim. The session she was holding is in the
file, which is what the contract reads back: a session that was open before the upgrade is
still allowed what it was allowed.

| Path | What |
|---|---|
| `store/review-app.duckdb` + `.wal` | The store as the v2 app left it (the WAL is part of the state; the migration's `CHECKPOINT` folds it in) |
| `accounts.txt` | The accounts her GitHub page listed, with their standing |
| `chosen-repos.txt` | The repos ticked in her saved choice |
| `imported-repos.txt` | The repo she does not own |
| `pending.txt` | The pending suggestions her queue showed |
| `published.txt` | The subject of the claim in her own repo |

The five text files are the row set, in her own words, that the file was built from: a test
that opens this file with a later build compares what it reads back against them.

The store's encrypted fields use the acceptance harness's fixed `data-key`
(`tests/acceptance/support/review_app/app.rs`), so any test app can open it.

**Do not regenerate after the v3 migration lands.** The regenerator
(`OPENLORE_REGEN_REVIEW_STORE_V2=1 cargo test -p openlore-review-app --test review_app_store_v2_fixture -- --ignored`)
is its own test target, never part of a scenario run, and refuses unless the build it runs on
writes schema v2 — once v3 is the build's version, re-freezing is impossible by construction.
