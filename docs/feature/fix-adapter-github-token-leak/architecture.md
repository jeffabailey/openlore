# Architecture brief: fix\-adapter\-github\-token\-leak

## Paradigm

functional

## Shared records

None.

## Slices

### S1

#### Targets

crates\/adapter\-github\/src\/lib\.rs

Extend

None.

crates\/adapter\-github\/tests\/github\_hermetic\_auth\.rs

#### Verification

```text
env GITHUB_TOKEN=ghp_sentinel_test_token_1234567890 cargo nextest run --profile quiet -p adapter-github
```

#### Supports

None.

#### Public oracle

```text
Run cargo nextest run -p adapter-github with GITHUB_TOKEN set to a sentinel value, and construct GithubAdapter::for_api_base while GITHUB_TOKEN is set.
```

```text
GithubAdapter::for_api_base is anonymous regardless of ambient GITHUB_TOKEN, all adapter-github tests pass with GITHUB_TOKEN set, and no test output or assertion message echoes an ambient token.
```

```text
Restoring client::read_auth_mode() in GithubAdapter::for_api_base makes the oracle fail with GITHUB_TOKEN set.
```

##### Promises

P1

#### Prefactoring

None.

#### Records

None.

## ADRs

None.
