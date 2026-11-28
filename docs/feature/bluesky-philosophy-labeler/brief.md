# Product brief: bluesky\-philosophy\-labeler

## Request

```text
Deliver a Bluesky Labeler for OpenLore (J-010 Request 2) so developers who have published self-attested philosophy claims can display opt-in philosophy profile badges inside the Bluesky app, without leaving their social habitat and with only active, published, ADR-071 self-attested claims driving labels.
```

## Work

L

```text
Display self-attested philosophy profile badges on Bluesky accounts via an OpenLore ATProto labeler backed only by active published self-attested claims
```

### Rework

None.

## Promises

### P1

Outcome

```text
A Bluesky user who subscribes to the OpenLore labeler sees signed philosophy profile badges on accounts with active ADR-071 self-attested philosophy claims via standard ATProto labeler discovery (/.well-known/did.json with #atproto_label service and verification key) and com.atproto.label.queryLabels.
```

### P2

Outcome

```text
Only active, published, ADR-071 self-attested philosophy claims (author equals repo DID, not soft-retracted) emit positive profile labels; third-party claims, CLI app-signed claims, and unsigned or private review-app suggestions never emit labels, and soft-retracting a self-attested claim emits a signed negation label (neg: true).
```

### P3

Outcome

```text
A Bluesky client can query com.atproto.label.queryLabels by uriPatterns with deterministic cursor pagination and bounded limit without duplicates, and receives a clean HTTP 400 XRPC error with zero labels on missing or invalid uriPatterns, malformed cursor, or out-of-range limit.
```

### P4

Scenario

```text
Developer with active self-attested philosophy claim receives signed account label
```

```text
Developer Sam has published an active ADR-071 self-attested philosophy claim for local-first in their own PDS and the OpenLore labeler has ingested it.
```

```text
A Bluesky client fetches /.well-known/did.json and queries com.atproto.label.queryLabels for Sam's DID.
```

```text
The DID document advertises the #atproto_label service and multibase verification key, and queryLabels returns a signed v1 ATProto label for Sam's DID with val matching local-first whose signature verifies against the advertised key.
```

### P5

Scenario

```text
Third-party, CLI app-signed, and unpublished claims never emit labels
```

```text
Developer Alex has a third-party claim, a CLI app-signed claim, and an unsigned or private review-app suggestion for memory-safety, but zero active ADR-071 self-attested published claims.
```

```text
A Bluesky client queries com.atproto.label.queryLabels for Alex's DID or with wildcard uriPatterns.
```

```text
No label is returned for Alex.
```

### P6

Scenario

```text
Soft-retracted self-attested claim emits signed negation label
```

```text
Developer Sam previously had an active self-attested philosophy claim for local-first and later publishes a soft-retraction for that claim.
```

```text
A Bluesky client queries com.atproto.label.queryLabels for Sam's DID after the retraction is ingested.
```

```text
The labeler returns a signed v1 negation label (neg: true) for Sam's DID and local-first so the badge is removed.
```

### P7

Scenario

```text
Client pages through queryLabels with uriPatterns and cursor without duplicates
```

```text
Multiple developers hold active self-attested philosophy claims matching the requested uriPatterns, exceeding the requested page limit.
```

```text
A Bluesky client requests page 1 with limit and follows the returned cursor across subsequent pages until no cursor is returned.
```

```text
Every matching label appears exactly once in deterministic order and the final page omits the cursor.
```

### P8

Scenario

```text
Malformed queryLabels inputs return clean HTTP 400 XRPC error
```

```text
The OpenLore labeler service is running.
```

```text
A client calls com.atproto.label.queryLabels with missing uriPatterns, a malformed cursor, or an out-of-range limit.
```

```text
The labeler responds with HTTP 400 and a structured XRPC error payload containing zero labels.
```

## Scope

```text
ATProto Labeler /.well-known/did.json with #atproto_label service endpoint and #atproto_label multibase verification key, com.atproto.label.queryLabels returning cryptographically signed ATProto v1 DAG-CBOR labels over account DIDs, signed negation labels (neg: true) on soft-retraction, uriPatterns matching, cursor pagination, and fail-closed input validation.
```

```text
Live WebSocket com.atproto.label.subscribeLabels firehose streaming (deferred beyond v1), Bluesky moderation/takedown/report workflows, third-party or judgment labels, and adding any signing key to openlore-indexer (ADR-023).
```

## Decisions

```text
[Core-1] Self-attested trust invariant: Only active, published ADR-071 self-attested philosophy claims emit positive labels; third-party, CLI app-signed, and unsigned/private claims never emit labels; soft-retraction emits a signed negation label (neg: true).
```

#### Status

Confirmed


```text
[Core-2] Labeler v1 scope boundary: HTTP com.atproto.label.queryLabels and /.well-known/did.json only; no moderation/takedown workflows and no WebSocket subscribeLabels firehose in v1.
```

#### Status

Confirmed


```text
[Core-3] ADR-023 signing boundary: openlore-indexer stays strictly read-only and signing-incapable; the labeler signing key lives outside openlore-indexer.
```

#### Status

Confirmed


## Journey

None.

## Slices

### S1

```text
Labeler /.well-known/did.json advertises #atproto_label service and key, and com.atproto.label.queryLabels returns signed v1 account labels for active self-attested philosophy claims
```

#### Promises

P1

P4

#### Depends on

None.

#### Slice work

M

```text
Walking skeleton for OpenLore Bluesky Labeler discovery and signed self-attested philosophy labels
```

##### Rework

None.

### S2

```text
Third-party, CLI app-signed, and unsigned/private claims emit zero labels, and soft-retracted self-attested claims emit signed negation labels (neg: true)
```

#### Promises

P2

P5

P6

#### Depends on

S1

#### Slice work

S

```text
Strict ADR-071 provenance filtering and signed negation labels on soft-retraction
```

##### Rework

None.

### S3

```text
queryLabels supports uriPatterns filtering and duplicate-free cursor pagination with bounded limit, and returns HTTP 400 XRPC errors on invalid inputs
```

#### Promises

P3

P7

P8

#### Depends on

S2

#### Slice work

S

```text
URI pattern matching, deterministic cursor pagination, and fail-closed queryLabels validation
```

##### Rework

None.
