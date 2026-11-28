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


### S2

##### Covers

P2

P5

```text
Query labels for Alex directly and with wildcard star when Alex has only a third-party claim, a CLI app-signed claim, a foreign-repo claim, and a key-fragment-verified claim for memory-safety while Carol has an active self-attested type-safety claim
```

```text
Zero labels are returned for Alex on both direct and wildcard queries, Carol receives her verified positive type-safety label on wildcard, and the read-only index remains unchanged
```

```text
Accounts with only third-party, CLI app-signed, foreign-repo, or unpublished claims display no Bluesky philosophy badges while eligible developers still display theirs
```

##### Disposition

Tested

tests\/acceptance\/bluesky\_labeler\_provenance\_and\_retraction\.rs\:\:emits\_zero\_labels\_for\_account\_with\_only\_third\_party\_app\_signed\_and\_foreign\_repo\_claims\_when\_queried\_directly\_or\_by\_wildcard

```text
A non-philosophy object URI or an unsigned claim injected with matching bare author and repo DID bypassing indexer verification were still accepted without checking philosophy URI syntax
```

###### Obligations



##### Covers

P2

P6

```text
Fetch the labeler discovery document and query labels for Sam directly, repeatedly, and with wildcard star after Sam publishes a same-author soft-retraction for their sole self-attested local-first claim
```

```text
A single deterministic signed negation label with neg true and retraction timestamp is returned with no simultaneous positive label, verifies against the advertised Multikey, and fails verification when neg, val, or signature bytes are tampered
```

```text
When a developer retracts their philosophy claim, Bluesky receives a verifiable signed negation label so the profile badge is removed
```

##### Disposition

Tested

tests\/acceptance\/bluesky\_labeler\_provenance\_and\_retraction\.rs\:\:emits\_signed\_negation\_label\_when\_developer\_soft\_retracts\_only\_self\_attested\_claim

```text
A developer with multiple retraction markers for the same claim emitted the earliest rather than latest retraction timestamp
```

###### Obligations






##### Covers

P2

P5

P6

```text
Query labels for Carol and with wildcard star when a third-party developer publishes a retraction claim targeting Carol's active self-attested type-safety claim
```

```text
Carol still receives her single signed positive type-safety label with neg omitted and zero negation or heckler labels are emitted
```

```text
Another user cannot suppress or negate a developer's self-attested Bluesky philosophy badge
```

##### Disposition

Tested

tests\/acceptance\/bluesky\_labeler\_provenance\_and\_retraction\.rs\:\:preserves\_signed\_positive\_label\_and\_emits\_no\_negation\_when\_third\_party\_attempts\_retraction

```text
A third-party retraction carrying a Counters or Supersedes reference instead of Retracts were mistakenly treated differently
```

###### Obligations



##### Covers

P2

P6

```text
Query labels for Sam when Sam holds two active self-attested local-first claims on separate repositories and soft-retracts only the first claim
```

```text
Sam receives a single signed positive local-first label with neg omitted and timestamp from the remaining active claim, with no simultaneous negation label
```

```text
Retracting one repository's philosophy claim keeps the developer's Bluesky badge active as long as another self-attested claim remains active
```

##### Disposition

Tested

tests\/acceptance\/bluesky\_labeler\_provenance\_and\_retraction\.rs\:\:preserves\_signed\_positive\_label\_when\_same\_author\_retracts\_one\_of\_two\_active\_claims

```text
Retracting the newer of two sibling claims used the retracted claim's timestamp instead of the surviving active claim's timestamp
```

###### Obligations





##### Covers

P2

P5

P6

```text
Generate random claim snapshots across provenance modes, same-author and third-party retractions, P-256 keys, uriPatterns, sources, and page limits in the pure labeler core
```

```text
Every generated snapshot satisfies strict self-attested eligibility, retraction negation, deterministic low-S P-256 DAG-CBOR round-trip and tamper rejection, deduplicated pattern and source filtering, and complete duplicate-free cursor pagination
```

```text
Label eligibility, cryptographic verification, filtering, and pagination hold across all combinations of claims, keys, and queries
```

##### Disposition

Tested

crates\/labeler\-domain\/src\/lib\.rs\:\:tests\:\:law\_l1\_adr071\_provenance\_and\_soft\_retraction

```text
HTTP query string percent-decoding or JSON wire serialization diverged from the pure core domain types
```

###### Obligations





















##### Covers

P2

P5

P6

```text
Run workspace architecture verification and real HTTP dispatch contract and fail-closed validation property tests against the labeler discovery document, query endpoint, and read-only store
```

```text
Architecture check confirms pure core isolation and signing key isolation outside the indexer; real discovery Multikey verifies real query output; malformed queries return HTTP 400 error payloads with zero labels and zero store reads
```

```text
The labeler stays isolated from the indexer, verifies end-to-end against its published discovery key, and rejects malformed requests without leaking labels
```

##### Disposition

Tested

crates\/openlore\-labeler\/tests\/labeler\_contract\.rs\:\:contract\_t2\_did\_json\_multikey\_verifies\_real\_duckdb\_query\_labels

```text
An unexercised HTTP method or header framing edge case in the live TCP server differed from transport-free dispatch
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
