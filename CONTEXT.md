# OpenLore — Resume Context

## Current Task
CI compile time: `cli`'s 101 acceptance `[[test]]` targets merged into one binary, `tests/acceptance/cli_all.rs` (`405f154`, committed, NOT pushed). cli test build ~58 s → ~11 s (local-dev VM); 941 tests pass. v0.3.0 is released; CI runs 4 nextest shards (`796cf9d`); release reuses CI's verdict (`f90beab`).

## Key Decisions
- Do not merge review-app (21) or lambda (6) acceptance targets: measured 34 s vs 35 s, no gain (tried and reverted 2026-12-03).
- Run one cli suite with `cargo test -p cli --test acceptance <suite>::`; the old `--test <suite>` lines in `docs/feature/*/roadmap.json` are history, left as is.
- `cli_all.rs` allows `clippy::duplicate_mod`: `support` and `review_app` both load `common/state_delta.rs`.

## Next Steps
- Push `405f154` when the user says so; the first CI run gives the real per-shard saving.
- Check `scripts/examine/review-app-oracle`: it looks for suite binaries only in `target/debug/deps`; newer cargo puts them under `target/debug/build/<pkg>/<hash>/out/`.
- `act -j clippy` crashed three times (exit 139) in the rust-toolchain setup step on this Mac; `act -j fmt` passed on retry. Not caused by the repo.
