# Acceptance brief: fix\-adapter\-github\-token\-leak

## Slices

### S1

##### Covers

P1

```text
Set an ambient GitHub token in the environment and resolve a public user through an explicit-endpoint adapter against a local stub returning rate-limit headers.
```

```text
The explicit-endpoint adapter remains anonymous, sends no authorization header on the wire, reports an anonymous auth posture, and never echoes the ambient token in assertion output.
```

```text
An explicit-endpoint adapter stays anonymous and hermetic under an ambient GitHub token without leaking the token into output.
```

##### Disposition

Tested

crates\/adapter\-github\/tests\/github\_hermetic\_auth\.rs\:\:explicit\_endpoint\_stays\_anonymous\_when\_ambient\_github\_token\_is\_set

```text
An implementation that hard-codes anonymous auth globally for all adapter constructors instead of only explicit-endpoint construction would still pass this test alone.
```

###### Obligations

None.

##### Covers

P1

```text
Set an ambient GitHub token in the environment and construct an environment-configured adapter.
```

```text
The environment-configured adapter reports an authenticated posture, proving the ambient token is still honored on the environment path.
```

```text
Environment-based adapter construction continues to authenticate when an ambient GitHub token is present.
```

##### Disposition

Tested

crates\/adapter\-github\/tests\/github\_hermetic\_auth\.rs\:\:environment\_adapter\_authenticates\_when\_ambient\_github\_token\_is\_set

```text
An environment-configured adapter that reports authenticated without attaching the token header on live requests would still pass this test alone.
```

###### Obligations

None.

##### Covers

P1

```text
Set an ambient GitHub token in the environment and resolve a public user through an adapter configured with a distinct explicit token against a local stub returning rate-limit headers.
```

```text
The adapter reports authenticated posture, sends only its explicit token header on the wire, reports the authenticated rate budget, and never echoes either token in assertion output.
```

```text
An explicit-token adapter uses only its configured token even when an ambient GitHub token is present in the environment.
```

##### Disposition

Tested

crates\/adapter\-github\/tests\/github\_hermetic\_auth\.rs\:\:explicit\_token\_adapter\_uses\_only\_its\_own\_token\_when\_ambient\_github\_token\_is\_set

```text
An implementation that leaks a token through an unrelated error formatter outside the happy-path request would still pass this test alone.
```

###### Obligations

None.

## Expectations

### Rows

#### E1

##### Promises

P1

```text
When a user runs 'cargo test -p adapter-github' with an ambient GITHUB_TOKEN set to an arbitrary sentinel value, the command exits 0 and all tests pass hermetically without requiring live GitHub network access or a valid token.
```

```text
A green run with one sentinel GITHUB_TOKEN on a networked machine does not by itself prove no outbound network call was attempted, nor does it observe behavior when GITHUB_TOKEN is unset or when sibling variables like GH_TOKEN are set.
```

None.

None.

None.

#### E2

##### Promises

P1

```text
When a user runs 'cargo test -p adapter-github' with an ambient GITHUB_TOKEN set to a recognizable sentinel value (both default output and with '-- --nocapture' or '-- --show-output'), the sentinel token value never appears in stdout or stderr.
```

```text
Inspecting stdout and stderr of passing runs does not observe whether the token would leak into panic or assertion messages on a failing test, into temporary files or structured logs on disk, or into substring or encoded forms of the token.
```

None.

None.

None.

## Charter

None.

## Examination

### E1

met

#### Observations

```text
Built adapter-github test binaries in local-dev VM from the current candidate checkout (cargo test -p adapter-github --no-run exited 0). Executed default 'cargo test --offline -p adapter-github' with GITHUB_TOKEN=github_pat_EXAMINER_DEFAULT_77889900 (GH_TOKEN unset) and outbound HTTP/HTTPS proxy blackhole (HTTPS_PROXY=HTTP_PROXY=ALL_PROXY=http://127.0.0.1:1, NO_PROXY=127.0.0.1,localhost,::1): exited 0 with 70 passed, 0 failed, 0 ignored across 9 test targets (38+8+3+3+7+5+1+5+0); combined stdout+stderr (17040 bytes) had 0 exact, 0 substring ('EXAMINER_'), and 0 base64 matches.
```

```text
Executed 'cargo test --offline -p adapter-github -- --nocapture' with GITHUB_TOKEN=ghp_EXAMINER_SENTINEL_9f8e7d6c5b4a3210 (GH_TOKEN unset) and proxy blackhole: exited 0 with 70 passed, 0 failed, 0 ignored across 9 test targets; combined stdout+stderr (17040 bytes) had 0 exact, 0 substring ('EXAMINER_'), and 0 base64 matches. Executed 'cargo test --offline -p adapter-github -- --show-output' with GITHUB_TOKEN=ghp_EXAMINER_SHOWOUT_a1b2c3d4e5f6 (GH_TOKEN unset) and proxy blackhole: exited 0 with 70 passed, 0 failed, 0 ignored; combined stdout+stderr (21849 bytes) had 0 exact, 0 substring ('EXAMINER_'), and 0 base64 matches.
```

```text
Executed uncovered input forms in local-dev with proxy blackhole and --offline: (1) GITHUB_TOKEN unset with GH_TOKEN=ghp_EXAMINER_GH_TOKEN_112233445566 under '-- --nocapture' exited 0 with 70 passed, 0 failed, 0 ignored and 0 exact/substring/base64 matches in 17040 bytes of stdout+stderr; (2) both GITHUB_TOKEN and GH_TOKEN unset under default 'cargo test --offline -p adapter-github' exited 0 with 70 passed, 0 failed, 0 ignored. Assessment limits: proxy blackhole does not block raw non-proxy sockets at OS netns level, and passing runs do not observe token redaction under failing test panics or disk writes.
```

### E2

met

#### Observations

```text
Built adapter-github test binaries in local-dev VM from the current candidate checkout (cargo test -p adapter-github --no-run exited 0). Executed default 'cargo test --offline -p adapter-github' with GITHUB_TOKEN=github_pat_EXAMINER_DEFAULT_77889900 (GH_TOKEN unset) and outbound HTTP/HTTPS proxy blackhole (HTTPS_PROXY=HTTP_PROXY=ALL_PROXY=http://127.0.0.1:1, NO_PROXY=127.0.0.1,localhost,::1): exited 0 with 70 passed, 0 failed, 0 ignored across 9 test targets (38+8+3+3+7+5+1+5+0); combined stdout+stderr (17040 bytes) had 0 exact, 0 substring ('EXAMINER_'), and 0 base64 matches.
```

```text
Executed 'cargo test --offline -p adapter-github -- --nocapture' with GITHUB_TOKEN=ghp_EXAMINER_SENTINEL_9f8e7d6c5b4a3210 (GH_TOKEN unset) and proxy blackhole: exited 0 with 70 passed, 0 failed, 0 ignored across 9 test targets; combined stdout+stderr (17040 bytes) had 0 exact, 0 substring ('EXAMINER_'), and 0 base64 matches. Executed 'cargo test --offline -p adapter-github -- --show-output' with GITHUB_TOKEN=ghp_EXAMINER_SHOWOUT_a1b2c3d4e5f6 (GH_TOKEN unset) and proxy blackhole: exited 0 with 70 passed, 0 failed, 0 ignored; combined stdout+stderr (21849 bytes) had 0 exact, 0 substring ('EXAMINER_'), and 0 base64 matches.
```

```text
Executed uncovered input forms in local-dev with proxy blackhole and --offline: (1) GITHUB_TOKEN unset with GH_TOKEN=ghp_EXAMINER_GH_TOKEN_112233445566 under '-- --nocapture' exited 0 with 70 passed, 0 failed, 0 ignored and 0 exact/substring/base64 matches in 17040 bytes of stdout+stderr; (2) both GITHUB_TOKEN and GH_TOKEN unset under default 'cargo test --offline -p adapter-github' exited 0 with 70 passed, 0 failed, 0 ignored. Assessment limits: proxy blackhole does not block raw non-proxy sockets at OS netns level, and passing runs do not observe token redaction under failing test panics or disk writes.
```
