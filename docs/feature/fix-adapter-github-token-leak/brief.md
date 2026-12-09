# Product brief: fix\-adapter\-github\-token\-leak

## Request

```text
Make cargo test -p adapter-github hermetic when GITHUB_TOKEN is set in the environment and never echo a token value into test output.
```

## Work

M

```text
Running adapter-github tests with an ambient GITHUB_TOKEN passes hermetically and never leaks the token into test output.
```

### Rework

None.

## Promises

### P1

Outcome

```text
Running cargo test -p adapter-github with an ambient GITHUB_TOKEN passes hermetically and never leaks the token value into test output.
```

## Scope

None.

## Decisions

None.

## Journey

None.

## Slices

### S1

```text
Running adapter-github tests with GITHUB_TOKEN set passes all tests hermetically and never echoes the ambient token value in stdout or stderr.
```

#### Promises

P1

#### Depends on

None.

#### Slice work

None.
