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









### S3

##### Covers

P3

```text
Seed five active self-attested philosophy claims across four developers and query com.atproto.label.queryLabels with exact DID, trailing prefix wildcards (did:plc:s* and did:plc:*), global wildcard *, overlapping repeated uriPatterns, and a non-matching DID
```

```text
Each pattern returns the exact matching verified signed v1 labels in canonical (uri ASC, val ASC) order with zero duplicates on overlapping patterns, and the non-matching DID returns HTTP 200 with empty labels and omitted cursor
```

```text
A Bluesky client sees only the signed philosophy badges matching its requested account URI patterns, with no duplicate badges when overlapping patterns match the same account and an empty result when no account matches
```

##### Disposition

Tested

tests\/acceptance\/bluesky\_labeler\_query\_and\_pagination\.rs\:\:filters\_and\_deduplicates\_signed\_labels\_by\_exact\_prefix\_wildcard\_and\_overlapping\_uri\_patterns

```text
Overlapping patterns returned labels in arbitrary order before deduplication or a prefix wildcard matched a substring in the middle of a DID that did not appear in the 5-claim corpus
```

###### Obligations






##### Covers

P3

P7

```text
Walk com.atproto.label.queryLabels from page 1 following each returned cursor until omitted with limit=2 over five matching labels, limit=2 over four did:plc:* labels (exact multiple), limit=1 over five labels, limit=250 upper bound, and a cursor past the final label
```

```text
Every walk returns all matching verified labels exactly once in strict (uri ASC, val ASC) order with page sizes [2,2,1], [2,2], and [1,1,1,1,1], omits cursor on the final page with no trailing empty page, accepts limit=250 in one page, and returns empty labels with omitted cursor past the end
```

```text
A Bluesky client can page through all matching philosophy badges deterministically within its requested page limit without seeing duplicate or skipped badges and stops cleanly when the final page omits the cursor
```

##### Disposition

Tested

tests\/acceptance\/bluesky\_labeler\_query\_and\_pagination\.rs\:\:walks\_deterministic\_duplicate\_free\_cursor\_pages\_within\_limit\_and\_omits\_cursor\_on\_final\_page

```text
Pagination broke only at page sizes larger than 5 (between 6 and 250) or failed to advance past an intermediate label value with special slug characters not in the 5-claim fixture
```

###### Obligations





##### Covers

P3

```text
Query com.atproto.label.queryLabels with sources omitted, sources set to the labeler DID, repeated sources containing another DID plus the labeler DID, a valid non-matching bare DID, and malformed sources DIDs (with #fragment, missing did: prefix, empty, or whitespace)
```

```text
Omitted and matching sources return verified signed labels, valid non-matching sources returns HTTP 200 with empty labels and omitted cursor, and every malformed sources DID fails closed with HTTP 400 XrpcErrorDto containing zero labels and no cursor
```

```text
A Bluesky client filtering by labeler source receives OpenLore badges when OpenLore is included or sources is omitted, an empty result when filtering for a different valid labeler, and a clean HTTP 400 error when passing an invalid source DID
```

##### Disposition

Tested

tests\/acceptance\/bluesky\_labeler\_query\_and\_pagination\.rs\:\:filters\_labels\_by\_sources\_did\_and\_rejects\_malformed\_sources\_with\_http\_400

```text
A malformed sources DID with an unsupported DID method other than did:plc:/did:web: (e.g. did:key:) were accepted instead of rejected
```

###### Obligations





##### Covers

P3

P8

```text
Send malformed com.atproto.label.queryLabels requests against a populated 5-claim index: missing uriPatterns, empty uriPatterns, whitespace in uriPatterns, invalid wildcard positions (*foo, did:*:sam, did:plc:**), malformed cursors, and out-of-range, negative, non-numeric, or duplicate limit values (0, 251, -1, abc, duplicate)
```

```text
Every malformed request returns HTTP 400 with a structured JSON XrpcErrorDto containing non-empty error and message fields, zero labels (no labels key), and no cursor, leaving index.duckdb unchanged
```

```text
A Bluesky client sending malformed query parameters receives a clean HTTP 400 XRPC error with no leaked labels
```

##### Disposition

Tested

tests\/acceptance\/bluesky\_labeler\_query\_and\_pagination\.rs\:\:rejects\_malformed\_query\_labels\_inputs\_with\_http\_400\_xrpc\_error\_and\_zero\_labels

```text
Validation read the store before rejecting an invalid request (covered separately by the labeler-domain/http unit law) or failed to reject a duplicate cursor parameter
```

###### Obligations






##### Covers

P3

```text
Run the workspace architecture check across openlore-labeler, labeler-domain, and openlore-indexer
```

```text
labeler-domain remains pure with zero I/O dependencies, openlore-labeler remains strictly read-only, and openlore-indexer has zero dependency on labeler-domain or openlore-labeler
```

```text
The labeler signing key stays isolated outside openlore-indexer and the query/pagination core stays pure
```

##### Disposition

Tested

xtask\/src\/check\_arch\.rs

```text
An architecture rule only checked Cargo.toml edges without checking runtime file open flags (covered by read-only DuckDB acceptance checks)
```

###### Obligations


##### Covers

P3

```text
Run the labeler contract and pure-core property suites verifying real /.well-known/did.json Multikey against real queryLabels DAG-CBOR P-256 signatures, read-only IndexStoreAdapter snapshots, and inherited provenance/signing laws
```

```text
Every served label verifies cryptographically against the advertised #atproto_label Multikey over real DuckDB snapshots and inherited provenance and signing invariants remain satisfied
```

```text
Published labeler discovery metadata and signed queryLabels responses stay cryptographically consistent and provenance-safe across pagination and filtering
```

##### Disposition

Tested

crates\/openlore\-labeler\/tests\/labeler\_contract\.rs

```text
A contract-only regression occurred on a query parameter combination not exercised in labeler_contract.rs (covered by the S3 HTTP acceptance tests and labeler-domain proptests)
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

### E1

met

#### Observations

```text
E1 probe (openlore-labeler on temporary DuckDB): GET /.well-known/did.json returned HTTP 200 with id=did:web:labeler.openlore.org, #atproto_label AtprotoLabeler serviceEndpoint=https://labeler.openlore.org, and #atproto_label Multikey zDnaeQa8zprPhHA7Yuxcgc2Uh6XNQgaKjmFZE4EaA9fk5svmJ (valid P-256 0x80 0x24 + 33-byte compressed point; identical under hex and base64 signing key). GET /xrpc/com.atproto.label.queryLabels?uriPatterns=did:plc:sam returned HTTP 200 with 1 label (ver=1, src=did:web:labeler.openlore.org, uri=did:plc:sam, val=local-first, cts=2026-01-01T10:00:00.000Z, neg omitted) whose 64-byte low-S P-256 DAG-CBOR signature verified against the advertised Multikey and failed verification when val was tampered.
```

### E2

met

#### Observations

```text
E2 probe (openlore-labeler on temporary DuckDB): Account did:plc:alex seeded with foreign-repo third-party claim (author_did!=verified_against), CLI app-signed, unsigned, private, NULL provenance, and non-philosophy object returned HTTP 200 with 0 labels on both uriPatterns=did:plc:alex and wildcard uriPatterns=*. Mixed account did:plc:mixed holding 1 eligible self-attested type-safety claim plus ineligible app-signed memory-safety and foreign-repo minimalism claims returned only 1 signed label (val=type-safety) with zero leakage.
```

### E3

met

#### Observations

```text
E3 probe (openlore-labeler on temporary DuckDB): Retracted self-attested claim for did:plc:retracted (same-author retracts reference) returned HTTP 200 with only 1 label (ver=1, uri=did:plc:retracted, val=local-first, neg=True, cts=2026-01-02T10:00:00.000Z, valid 64-byte low-S P-256 DAG-CBOR signature) and no simultaneous positive label. Partial retraction on did:plc:partial kept immutability positive (neg omitted) while negating local-first (neg=True). Third-party retraction by did:plc:eve against did:plc:carol left test-driven positive (neg omitted). Retract-then-reattest on did:plc:cycle emitted positive local-first at t3.
```

### E4

met

#### Observations

```text
E4 probe (openlore-labeler on 6 active self-attested labels across 4 DIDs): Walking uriPatterns=*&limit=2 returned 3 pages of sizes (2,2,2) with cursor on pages 1-2 and cursor omitted on page 3, yielding all 6 labels once in exact (uri ASC, val ASC) order with valid signatures. Walking uriPatterns=did:plc:*&limit=2 returned 3 pages (2,2,1) with 5 unique did:plc:* labels excluding did:web:delta.example and final page omitting cursor. Multi-pattern uriPatterns=did:plc:alpha&uriPatterns=did:plc:gamma&limit=2 returned 2 pages (2,1) with 3 unique labels. Non-matching exact pattern and non-matching sources returned HTTP 200 with 0 labels and no cursor.
```

### E5

met

#### Observations

```text
E5 probe (openlore-labeler): All 12 malformed queryLabels inputs (missing uriPatterns, empty uriPatterns=, mid-wildcard did:plc:*:foo, double wildcard did:*:foo*, leading wildcard *foo, malformed cursors not-a-valid-cursor and !!!, out-of-range limits 0, -1, 251, 999999, and non-integer limit=abc) returned HTTP 400 with structured JSON {error: InvalidRequest, message: ...} and zero labels.
```
