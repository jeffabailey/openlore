# Philosophy inference corpus

Recorded facts for 76 public GitHub repos, each with labels for 12 philosophies. A test runs the inference rules on these files offline. See ADR-015, decision D7.

- `tuning` (58 repos): use these to write and adjust rules.
- `held-out` (18 repos): do not use these to adjust rules.

## Source

Public GitHub REST answers for the repo, recursive tree, languages, first page of tags, README and community profile. `fetched` gives the date.

## Reduction

A full tree is too large, so `tree_paths` holds:

- all root entries and all paths under `.github/`
- paths that match one of these categories: lockfiles, docker, iac, nix_guix, api_contract, bdd, design_docs, toolchain, security, versioning, other_ci, test_dirs

Paths in tests, examples, docs and vendored folders are kept, because rules must not be misled by them.

Each category keeps at most 60 paths outside the root and `.github/`. The choice takes turns between folders, shallow folders first. `tree_dropped` gives `matched` and `kept` for each category that was cut. `tree_total` is the number of entries that GitHub returned. `tree_dirs` lists the root entries that are folders.

`tree_truncated: true` means that GitHub cut the tree, so a missing path proves nothing. `community.security_url` is `null` because the community API answer has no such field.

## Labels

Each label has a `verdict` and a short `why`.

| Verdict | Meaning |
|---|---|
| `supported` | Public evidence meets the definition in `crates/lexicon/src/seeds.json` |
| `wrong` | The claim is false, or nothing public supports it |
| `unclear` | Reasonable people would differ |

One reviewer (an AI agent) wrote the labels from the definitions and the repos. The rules were not written yet. The reviewer had seen the draft rule table in ADR-015, so the labels are not fully blind.

Some labels use evidence outside `tree_paths`, such as file contents or a project's own site. A rule that reads only these files can miss them, and that is acceptable.

Choices that apply to every repo:

- memory-safety needs static protection, data races included. Garbage-collected languages are `wrong`; Haskell, Elixir and Swift are `unclear`.
- type-safety: C is `wrong`, C++ is `unclear`, and a dynamic language with a strict checker is `unclear`.
- documentation-first: a proposal process in a different repo is `unclear`.
- dependency-pinning: a root lockfile counts even if it covers only tools.
- semantic-versioning: three-part tags with no written promise are `unclear`. A documented different scheme is `wrong`.
- devsecops: a check of workflow files only (zizmor), a scorecard or a fuzz job alone is `unclear`.
