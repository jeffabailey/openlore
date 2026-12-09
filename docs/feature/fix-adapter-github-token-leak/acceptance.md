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

None.
