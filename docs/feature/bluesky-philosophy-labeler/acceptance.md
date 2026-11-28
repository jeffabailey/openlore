# Acceptance brief: bluesky\-philosophy\-labeler

## Slices

### S1

##### Covers

P1

P4

```text
A Bluesky client fetches the labeler DID document and queries labels for developer Sam after Sam publishes an active self-attested local-first philosophy claim.
```

```text
The DID document advertises the labeler service endpoint and compressed P-256 Multikey, and the label query returns a deterministic signed version 1 positive account label for Sam with value local-first and omitted negation whose 64-byte low-S DAG-CBOR signature verifies against the advertised Multikey while tampering fails verification and the read-only index remains unchanged.
```

```text
A Bluesky user subscribed to the OpenLore labeler sees a cryptographically verified local-first philosophy badge on Sam's profile.
```

##### Disposition

Tested

tests\/acceptance\/bluesky\_labeler\_walking\_skeleton\.rs\:\:advertises\_labeler\_discovery\_and\_returns\_signed\_positive\_label\_when\_developer\_has\_active\_self\_attested\_claim

```text
The labeler ignores non-self-attested provenance filtering or soft-retraction negation when no adversarial or retracted claims are present in the index, which is explicitly covered by slice two and pure-core property tests.
```

###### Obligations




##### Covers

P1

P4

```text
A Bluesky client queries labels for an unclaimed developer account while developer Sam holds an active self-attested local-first philosophy claim in the same labeler index.
```

```text
The labeler responds with HTTP 200, an empty labels list, and no pagination cursor.
```

```text
A Bluesky user viewing an account with no published philosophy claims sees no OpenLore philosophy badge on that profile.
```

##### Disposition

Tested

tests\/acceptance\/bluesky\_labeler\_walking\_skeleton\.rs\:\:returns\_empty\_labels\_when\_queried\_account\_has\_no\_claims\_given\_populated\_labeler

```text
The labeler mishandles trailing prefix wildcards or multi-page cursors when only exact single-account queries are sent, which is explicitly covered by slice three and pure-core property tests.
```

###### Obligations


## Expectations

### Rows

#### E1

##### Promises

P1

P4

```text
Fetching /.well-known/did.json exposes a valid DID document advertising the #atproto_label service endpoint and multibase verification key, and querying com.atproto.label.queryLabels for an account with an ingested active ADR-071 self-attested philosophy claim returns a signed v1 ATProto label (ver: 1, src matching labeler DID, uri matching account DID, val matching the philosophy slug such as local-first, cts, and sig) whose cryptographic signature verifies against that advertised verification key.
```

```text
An acceptance oracle checking one sample DID and verification key against HTTP responses does not prove that live Bluesky AppView/clients actually render the badge UI, nor that the labeler DID document resolves over public HTTPS/DNS or handles key rotation.
```

None.

None.

None.

#### E2

##### Promises

P2

P5

```text
Querying com.atproto.label.queryLabels by target DID or wildcard uriPatterns returns zero labels for accounts that only have third-party claims (author differs from repo DID), CLI app-signed claims, or unsigned/private review-app suggestions, emitting positive labels exclusively for active, published, ADR-071 self-attested philosophy claims.
```

```text
A finite test fixture with one example per excluded claim class does not prove absence of leakage for all malformed, forged, or mixed-provenance ATProto records or when an account simultaneously holds both eligible and ineligible claims for different philosophies.
```

None.

None.

None.

#### E3

##### Promises

P2

P6

```text
After an account publishes a soft-retraction for a previously active ADR-071 self-attested philosophy claim and the labeler ingests it, com.atproto.label.queryLabels for that account DID returns a signed v1 negation label (neg: true) for that account and philosophy val whose signature verifies against the advertised verification key so subscribing clients remove the badge.
```

```text
Checking that queryLabels returns a neg: true label for a single retraction does not verify how live Bluesky clients reconcile prior positive and subsequent negation labels in feed/profile caches, nor behavior on repeated retract/re-attest cycles or retracting a never-published claim.
```

None.

None.

None.

#### E4

##### Promises

P3

P7

```text
When matching active labels exceed the requested limit, paginating com.atproto.label.queryLabels with uriPatterns and following each returned cursor returns every matching label exactly once in deterministic order, enforces the requested bounded page size, and omits cursor on the final page.
```

```text
A static multi-record pagination scenario does not observe pagination stability under concurrent label ingestion or retraction mid-traversal, nor exact behavior of every wildcard uriPatterns variant beyond tested patterns.
```

None.

None.

None.

#### E5

##### Promises

P3

P8

```text
Calling com.atproto.label.queryLabels with missing or invalid uriPatterns, a malformed cursor, or an out-of-range limit returns HTTP 400 with a structured XRPC error payload (error and message) and zero labels.
```

```text
Testing representative invalid inputs (missing uriPatterns, malformed cursor, out-of-range limit) does not exhaustively cover every invalid query parameter combination, boundary integer value, encoding edge case, or rate-limit/5xx failure mode.
```

None.

None.

None.

## Charter

None.

## Examination

None.
