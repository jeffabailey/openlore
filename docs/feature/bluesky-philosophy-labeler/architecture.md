# Architecture brief: bluesky\-philosophy\-labeler

## Paradigm

functional

## Shared records

### Decisions

#### D1

```text
Dedicated fifth composition root openlore-labeler: Preserves Core-3 and ADR-023 by keeping openlore-indexer and openlore-indexer-lambda strictly read-only and signing-incapable while isolating the #atproto_label signing key in crates/openlore-labeler.
```
Governed slices: S1, S2, S3

#### D2

```text
Pure functional core in labeler-domain crate: Isolates ADR-071 eligibility, soft-retraction negation state, DAG-CBOR P-256 signing/verification, uriPatterns matching, and keyset cursor pagination in crates/labeler-domain with zero I/O or async dependencies.
```
Governed slices: S1, S2, S3

#### D3

```text
P-256 ECDSA low-S with DAG-CBOR signing: Uses p256 0.13 deterministic RFC 6979 ECDSA with low-S normalization, ciborium 0.2 RFC 8949 canonical CBOR, sha2 0.10, multibase 0.9 zDn... Multikey encoding, and base64 0.22 — all already in Cargo.lock with zero new third-party dependencies.
```
Governed slices: S1, S2, S3

#### D4

```text
Strictly read-only LabelClaimReadPort over index.duckdb: Adds crates/ports/src/labeler.rs implemented on IndexStoreAdapter with a single-lock atomic snapshot of indexed_claims and indexed_claim_references plus read-only DuckDB open so openlore-labeler cannot write, migrate, or purge the index.
```
Governed slices: S1, S2, S3

#### D5

```text
Cross-layer algebra and carrier ownership: Domain (labeler-domain) owns LabelVal, UriPattern, LabelCursor, LabelLimit, UnsignedLabel, SignedLabel, LabelSigningKey, LabelVerifyingKey, and LabelerError; Wire (lexicon::bsky_labeler) owns ATProto DTOs; Ports (ports::labeler) owns LabelClaimReadPort; Application/Adapter (openlore-labeler) owns config, key loading, read-only DuckDB wiring, and hand-rolled hyper 1.x HTTP serving.
```
Governed slices: S1, S2, S3

#### D6

```text
Formal verification via Quint Apalache plus proptest: Quint 0.32.0 with Apalache 0.56.1 symbolically verifies all 6 safety, trust, retraction, signing, pagination, and fail-closed invariants (invAll) over docs/architecture/models/philosophy_labeler.qnt through States 0..5 (--max-steps=5, exit 0, 48.6s), complemented by quint run (5000x12 traces, 5/5 witnesses, 6/6 targeted mutants killed); liveness is non-applicable for synchronous read-only snapshot queries; Rust proptest covers broad pure-core laws.
```
Governed slices: S1, S2, S3

#### D7

```text
Deterministic label timestamps from claim composed_at: Positive labels use latest active self-attested composed_at and negation labels use latest same-author retraction composed_at so signatures and cursor walks stay deterministic without wall-clock jitter.
```
Governed slices: S1, S2, S3

### Constraints

#### K1

```text
[Core-1] Self-attested trust invariant: Only active, published ADR-071 self-attested philosophy claims emit positive labels; third-party, CLI app-signed, and unsigned/private claims never emit labels; soft-retraction emits a signed negation label (neg: true).
```
Governed slices: S1, S2, S3

#### K2

```text
[Core-2] Labeler v1 scope boundary: HTTP com.atproto.label.queryLabels and /.well-known/did.json only; no moderation/takedown workflows and no WebSocket subscribeLabels firehose in v1.
```
Governed slices: S1, S2, S3

#### K3

```text
[Core-3] ADR-023 signing boundary: openlore-indexer stays strictly read-only and signing-incapable; the labeler signing key lives outside openlore-indexer.
```
Governed slices: S1, S2, S3

#### K4

```text
ATProto queryLabels input bounds: uriPatterns is required and non-empty with each pattern non-empty, whitespace-free, and wildcard * allowed only as trailing suffix or sole *; sources is optional repeated bare DIDs (did:plc:... or did:web:..., no #fragment, no whitespace) where malformed DID fails closed with HTTP 400 and non-empty sources excluding this labeler's DID returns HTTP 200 empty labels with cursor omitted; limit is bounded 1..=250 (default 50); cursor is canonical <did>::<val>; val matches [a-z0-9-]+ up to 128 bytes; any invalid input fails closed with HTTP 400 XrpcErrorDto and zero labels.
```
Governed slices: S1, S2, S3

#### K5

```text
ATProto v1 label and DID document wire format: Label ver is 1, neg is omitted on positive labels and true on negations, sig is 64-byte low-S P-256 ECDSA over SHA-256(DAG-CBOR(unsigned)) encoded as {$bytes: base64}; /.well-known/did.json advertises #atproto_label AtprotoLabeler service and #atproto_label Multikey zDn... derived directly from the active signing key.
```
Governed slices: S1, S2, S3

#### K6

```text
Supply-chain and HTTP framework constraints: Hand-rolled hyper 1.x server matching openlore-review-app and adapter-xrpc-query-server; axum, actix-web, openssl, and serde_cbor remain banned per deny.toml; zero new external crates beyond Cargo.lock.
```
Governed slices: S1, S2, S3

#### K7

```text
Test feedback-loop budgets (test:feedback-loop-budget): Per-unit test median wall-time <= 10 ms; proptest cases ~10 ms each (<= 2.6 s per 256-case law, <= 13 s across L1-L5); total feature share of the 300 s default CI suite <= 20 s (<= 7% of 300 s across labeler-domain unit/proptest, openlore-labeler contract tests, and S1-S3 real-DuckDB acceptance tests); no infrastructure derogation ADR is required.
```
Governed slices: S1, S2, S3

### Reuse

is\_self\_retracted

crates\/claim\-domain\/src\/retraction\.rs\:43

Reuse

```text
Single SSOT for same-author soft-retraction detection (prevents heckler's veto).
```

is\_own\_retraction\_marker

crates\/claim\-domain\/src\/retraction\.rs\:37

Reuse

```text
Binary predicate matching a target claim's own same-author retraction marker; reused to locate same-author retraction markers for D7 negation composed_at timestamps.
```

IndexedClaim

crates\/ports\/src\/indexed\_claim\.rs\:56

Reuse

```text
Already carries non-Option author_did, provenance, verified_against, object, composed_at, and references.
```

XrpcErrorDto

crates\/lexicon\/src\/bsky\_feed\.rs\:82

Reuse

```text
Standard ATProto XRPC JSON error envelope reused verbatim for HTTP 400/500 responses.
```

IndexStoreAdapter

crates\/adapter\-index\-store\/src\/lib\.rs\:60

Extend

```text
Add LabelClaimReadPort impl (single-lock atomic claims+references snapshot) and read-only DuckDB open.
```

COMPOSITION\_ROOTS

xtask\/src\/check\_arch\.rs\:126

Extend

```text
Register openlore-labeler as 5th composition root, labeler-domain pure-core check, and ADR-023 labeler capability boundary.
```

ports\:\:labeler\:\:LabelClaimReadPort

crates\/ports\/src\/labeler\.rs\:1

CreateNew

```text
Strictly read-only claims snapshot port isolating openlore-labeler from IndexStorePort write/purge methods.
```

lexicon\:\:bsky\_labeler

crates\/lexicon\/src\/bsky\_labeler\.rs\:1

CreateNew

```text
Pure serde DTOs for /.well-known/did.json (#atproto_label service + Multikey) and com.atproto.label.queryLabels v1.
```

labeler\_domain

crates\/labeler\-domain\/src\/lib\.rs\:1

CreateNew

```text
Pure functional core for ADR-071 label materialization, DAG-CBOR P-256 signing/verification, uriPatterns, and keyset cursor pagination.
```

openlore\_labeler

crates\/openlore\-labeler\/src\/main\.rs\:1

CreateNew

```text
Fifth composition root holding the #atproto_label signing key and hyper 1.x HTTP server outside openlore-indexer (Core-3 / ADR-023).
```

members

Cargo\.toml\:14

Extend

```text
Register crates/labeler-domain and crates/openlore-labeler workspace members.
```

bsky\_feed

crates\/lexicon\/src\/lib\.rs\:79

Extend

```text
Export pub mod bsky_labeler alongside bsky_feed.
```

feed\_index

crates\/ports\/src\/lib\.rs\:235

Extend

```text
Export pub mod labeler (LabelClaimReadPort) alongside feed_index.
```

labeler\-domain

crates\/labeler\-domain\/Cargo\.toml\:1

CreateNew

```text
New pure functional core crate manifest with zero I/O dependencies.
```

openlore\-labeler

crates\/openlore\-labeler\/Cargo\.toml\:1

CreateNew

```text
New fifth composition root manifest isolating signing key from openlore-indexer (Core-3 / ADR-023).
```

openlore\_labeler\_lib

crates\/openlore\-labeler\/src\/lib\.rs\:1

CreateNew

```text
Labeler configuration, signing-key loading, and read-only store wiring.
```

dispatch\_labeler

crates\/openlore\-labeler\/src\/http\.rs\:1

CreateNew

```text
Transport-free HTTP dispatcher and hyper 1.x server for /.well-known/did.json and com.atproto.label.queryLabels.
```

is\_retraction

crates\/claim\-domain\/src\/retraction\.rs\:28

Reuse

```text
Unary predicate ClaimLineage::is_retraction(&self) excluding retraction marker claims from emitting positive philosophy labels.
```

### Impact

workspace\-manifest

Cargo\.toml\:12

Changed

```text
Add crates/labeler-domain and crates/openlore-labeler to workspace members.
```

ports\-export

crates\/ports\/src\/lib\.rs\:234

Changed

```text
Export strictly read-only LabelClaimReadPort.
```

lexicon\-export

crates\/lexicon\/src\/lib\.rs\:79

Changed

```text
Export pub mod bsky_labeler DTOs.
```

adapter\-impl

crates\/adapter\-index\-store\/src\/lib\.rs\:676

Changed

```text
Implement LabelClaimReadPort and IndexStoreAdapter::open_read_only without altering index.duckdb schema.
```

arch\-checker

xtask\/src\/check\_arch\.rs\:126

Changed

```text
Enforce openlore-labeler root, pure labeler-domain, and ADR-023 isolation from openlore-indexer.
```

composition\-root

crates\/openlore\-indexer\/src\/lib\.rs\:1

UnchangedCompatible

```text
Strictly untouched; remains read-only and signing-incapable per Core-3 and ADR-023.
```

composition\-root

crates\/openlore\-indexer\-lambda\/src\/main\.rs\:1

UnchangedCompatible

```text
Strictly untouched; remains signing-incapable per Core-3 and ADR-023.
```

lexicon\-dto

crates\/lexicon\/src\/bsky\_labeler\.rs\:1

Changed

```text
New ATProto labeler discovery and queryLabels v1 DTOs.
```

port\-trait

crates\/ports\/src\/labeler\.rs\:1

Changed

```text
New strictly read-only LabelClaimReadPort trait.
```

crate\-manifest

crates\/labeler\-domain\/Cargo\.toml\:1

Changed

```text
New pure-core crate manifest reusing existing Cargo.lock dependencies.
```

domain\-core

crates\/labeler\-domain\/src\/lib\.rs\:1

Changed

```text
New pure functional core for ADR-071 label materialization, P-256 DAG-CBOR signing, uriPatterns, and cursor pagination.
```

crate\-manifest

crates\/openlore\-labeler\/Cargo\.toml\:1

Changed

```text
New fifth composition root manifest.
```

composition\-root

crates\/openlore\-labeler\/src\/lib\.rs\:1

Changed

```text
New labeler config, signing-key loader, and wiring.
```

http\-server

crates\/openlore\-labeler\/src\/http\.rs\:1

Changed

```text
New transport-free dispatch_labeler and hyper 1.x HTTP server.
```

cli\-entrypoint

crates\/openlore\-labeler\/src\/main\.rs\:1

Changed

```text
New openlore-labeler binary entrypoint.
```

### Agreement

ATProto Labeler Discovery \(\/\.well\-known\/did\.json\)

crates\/openlore\-labeler\/src\/http\.rs\:1

Producer

Migrated

```text
Serves W3C/ATProto did:web document with #atproto_label AtprotoLabeler service and Multikey zDn... verificationMethod.
```

ATProto Labeler Discovery \(\/\.well\-known\/did\.json\)

docs\/feature\/bluesky\-philosophy\-labeler\/brief\.md\:28

Consumer

UnchangedCompatible

```text
Standard Bluesky AppView / ATProto clients resolve #atproto_label service and key.
```

ATProto com\.atproto\.label\.queryLabels v1

crates\/openlore\-labeler\/src\/http\.rs\:1

Producer

Migrated

```text
Serves signed v1 DAG-CBOR P-256 labels with uriPatterns, sources, limit, cursor, and HTTP 400 XrpcErrorDto.
```

ATProto com\.atproto\.label\.queryLabels v1

docs\/feature\/bluesky\-philosophy\-labeler\/brief\.md\:28

Consumer

UnchangedCompatible

```text
Standard Bluesky clients query labels and verify signatures against did.json #atproto_label key.
```

index\.duckdb indexed\_claims and indexed\_claim\_references v3 schema

crates\/adapter\-index\-store\/src\/schema\.rs\:39

Producer

UnchangedCompatible

```text
Existing v3 schema already stores provenance, verified_against, composed_at, and retracts references.
```

index\.duckdb indexed\_claims and indexed\_claim\_references v3 schema

crates\/adapter\-index\-store\/src\/lib\.rs\:676

Consumer

Migrated

```text
LabelClaimReadPort reads claims and references under one lock without altering schema.
```

### Not applicable

None.

### Boundaries

```text
HTTP GET /.well-known/did.json and GET /xrpc/com.atproto.label.queryLabels on openlore-labeler (transport-free dispatch_labeler and hyper 1.x server)
```

#### Driven ports

```text
LabelClaimReadPort (strictly read-only atomic snapshot over index.duckdb via adapter-index-store)
```

```text
LabelSigningKey loader (P-256 32-byte secret key loaded at openlore-labeler startup from operator env/file)
```

```text
openlore-labeler -> {labeler-domain, lexicon, ports, adapter-index-store}; labeler-domain -> {claim-domain, lexicon, ports} (zero I/O); openlore-indexer and openlore-indexer-lambda have zero dependency on labeler-domain or openlore-labeler
```

#### Failures

##### B1

```text
Missing/empty uriPatterns, invalid wildcard placement, malformed cursor, or limit outside 1..=250
```

Refusal

```text
O3: HTTP 400 XrpcErrorDto with zero labels and no cursor
```

##### B2

```text
index.duckdb unreadable or snapshot query error
```

Indeterminate

```text
HTTP 500 XrpcErrorDto with zero labels and no cursor
```

##### B3

```text
Missing or malformed 32-byte P-256 signing key at openlore-labeler startup
```

Refusal

```text
Process exits non-zero with structured diagnostic before binding HTTP listener
```

### Observations

```text
O1: GET /.well-known/did.json returns HTTP 200 LabelerDidDocumentDto advertising labeler DID, #atproto_label AtprotoLabeler serviceEndpoint, and #atproto_label Multikey publicKeyMultibase (zDn...).
```

HTTP 200 JSON LabelerDidDocumentDto

```text
Internal index.duckdb contents, claim counts, or whether any labels exist.
```

```text
O2: Valid GET /xrpc/com.atproto.label.queryLabels returns HTTP 200 QueryLabelsResponseDto with deterministically ordered, P-256 DAG-CBOR signed v1 labels matching uriPatterns and optional opaque cursor.
```

HTTP 200 JSON QueryLabelsResponseDto

```text
Multiple active self-attested claims for the same (uri, val) beyond latest composed_at, or excluded third-party/app-signed/private claims from absent claims.
```

```text
O3: Malformed GET /xrpc/com.atproto.label.queryLabels (missing/invalid uriPatterns, malformed cursor, out-of-range limit) returns HTTP 400 XrpcErrorDto with zero labels and no cursor.
```

HTTP 400 JSON XrpcErrorDto

```text
Contents of index.duckdb or whether valid labels exist.
```

### Equality

O1 \+ O2 \+ O3

```text
Two labeler states are observationally equal iff /.well-known/did.json matches and every valid queryLabels request yields the identical ordered sequence of (ver, src, uri, val, neg, cts, sig) labels and cursor, with every signature verifying against the advertised #atproto_label Multikey, and every invalid request returns HTTP 400 XrpcErrorDto with zero labels.
```

### Constructors

LabelVal\:\:from\_philosophy\_object

fn\(\&str\) \-\> Result\<LabelVal\, LabelerError\>

UriPattern\:\:parse

fn\(\&str\) \-\> Result\<UriPattern\, LabelerError\>

LabelLimit\:\:try\_new

fn\(u32\) \-\> Result\<LabelLimit\, LabelerError\>

LabelCursor\:\:parse

fn\(\&str\) \-\> Result\<LabelCursor\, LabelerError\>

LabelSigningKey\:\:from\_bytes

fn\(\&\[u8\]\) \-\> Result\<LabelSigningKey\, LabelerError\>

materialize\_labels

fn\(\&Did\, \&\[IndexedClaim\]\, \&LabelSigningKey\) \-\> Result\<Vec\<SignedLabel\>\, LabelerError\>

sign\_label

fn\(\&UnsignedLabel\, \&LabelSigningKey\) \-\> Result\<SignedLabel\, LabelerError\>

verify\_label

fn\(\&SignedLabel\, \&LabelVerifyingKey\) \-\> Result\<\(\)\, LabelerError\>

query\_labels

fn\(\&\[SignedLabel\]\, \&QueryLabelsRequest\) \-\> QueryLabelsPage

labeler\_did\_document

fn\(\&LabelerConfig\, \&LabelVerifyingKey\) \-\> LabelerDidDocumentDto

### Laws

#### L1

```text
L1 ADR-071 provenance and soft-retraction law: For any claim snapshot, a positive signed label is emitted for (uri, val) iff >= 1 active non-self-retracted SelfAttested claim (bare author_did == verified_against) exists; a signed negation label (neg: true) is emitted iff >= 1 SelfAttested claim exists and all are same-author soft-retracted; third-party, CLI AppSigned, and foreign-repo claims emit zero labels and third-party retractions never negate.
```

Invariant

Domain

labeler\_domain\:\:materialize\_labels

##### Treatment

Broad

###### Generator

```text
Vec<IndexedClaim> over 1..=6 DIDs, 1..=4 philosophy slugs, all provenance modes (SelfAttested, AppSigned, foreign verified_against), and same-author plus third-party Retracts references
```

0\.\.\=24 claims per generated snapshot

proptest default 256 cases\, replayable via proptest\-regressions

###### Must include

```text
active self-attested claim
```

```text
same-author soft-retraction of sole claim
```

```text
same-author retraction leaving one sibling active claim
```

```text
third-party retraction (no heckler veto)
```

```text
CLI AppSigned and foreign-repo claims
```

1\-hop Retracts reference graph

```text
proptest automatic shrinking to minimal failing claim vector
```

```text
Independent reference set-comprehension over raw claims comparing emitted (uri, val, neg) pairs
```

```text
Any emitted label backed only by non-SelfAttested claims, missing negation after full self-retraction, or positive label suppressed by third-party retraction
```

##### Evidence

\/Users\/jeffbailey\/\.cache\/nwdes\/bluesky\-philosophy\-labeler\/design\-verify\/evidence\.md

#### L2

```text
L2 DAG-CBOR and P-256 low-S sign/verify round-trip: Every UnsignedLabel signed with LabelSigningKey verifies under the Multikey zDn... verifying key advertised in /.well-known/did.json, produces identical deterministic 64-byte low-S signatures on repeated signing, and fails verification if any field (ver, src, uri, val, neg, cts) or signature byte is mutated.
```

RoundTrip

Domain

labeler\_domain\:\:sign\_label

##### Treatment

Broad

###### Generator

```text
Valid P-256 32-byte secret keys, valid labeler DIDs, subject DIDs, LabelVal slugs, positive/negation flags, RFC 3339 timestamps, and 1-byte tamper offsets
```

1\.\.\=64 char slugs\, 1\.\.\=256 cases

proptest default 256 cases\, replayable seed

###### Must include

```text
positive label (neg omitted in DAG-CBOR)
```

```text
negation label (neg: true in DAG-CBOR)
```

```text
1-bit signature flip and field tamper
```

flat DAG\-CBOR map

```text
proptest shrinking to minimal failing label and tamper offset
```

```text
Decode publicKeyMultibase zDn... from LabelerDidDocumentDto, re-encode unsigned label to RFC 8949 CBOR + SHA-256, and verify compact low-S ECDSA signature
```

```text
Verification failure on valid signed label, non-deterministic signature bytes, non-low-S signature, or verification succeeding on tampered label/signature
```

##### Evidence

\/Users\/jeffbailey\/\.cache\/nwdes\/bluesky\-philosophy\-labeler\/design\-verify\/evidence\.md

#### L3

```text
L3 uriPatterns and sources filtering and deduplication law: query_labels returns every materialized label whose uri matches at least one pattern in uriPatterns (exact, trailing prefix*, or global *) and whose src is permitted by sources (omitted/empty sources admits labeler DID; non-empty sources containing labeler DID admits it; non-empty sources excluding labeler DID returns empty labels with cursor omitted), emitting each matching (uri, val) at most once even when multiple overlapping patterns match.
```

Algebraic

Domain

labeler\_domain\:\:query\_labels

##### Treatment

Broad

###### Generator

```text
Non-empty Vec<UriPattern> mixing exact DIDs, prefix wildcards, and global *, optional Vec<Did> sources (empty, including labeler DID, excluding labeler DID), over materialized SignedLabel sets
```

1\.\.\=8 patterns\, 0\.\.\=4 sources\, 0\.\.\=30 labels

proptest default 256 cases\, replayable seed

###### Must include

```text
global wildcard *
```

```text
exact DID match and non-match
```

```text
trailing prefix wildcard did:plc:s*
```

```text
overlapping patterns matching same DID
```

```text
non-empty sources excluding labeler DID returning empty labels and omitted cursor
```

flat pattern and source lists

```text
proptest shrinking to minimal pattern/source list and label set
```

```text
Independent set filter checking (sources.is_empty() || sources.contains(label.src)) && any(pattern.matches(l.uri)) with unique (uri, val) keys
```

```text
Missing matching label, included non-matching label, non-empty result when sources excludes labeler DID, or duplicate (uri, val) in response
```

##### Evidence

\/Users\/jeffbailey\/\.cache\/nwdes\/bluesky\-philosophy\-labeler\/design\-verify\/evidence\.md

#### L4

```text
L4 Deterministic keyset cursor pagination completeness and uniqueness: Following returned cursors from page 1 until cursor is omitted over a fixed snapshot yields the exact ordered sequence of all matching labels in (uri ASC, val ASC) order with zero duplicates, zero skips, every page len <= limit, and final page omitting cursor.
```

Invariant

Domain

labeler\_domain\:\:query\_labels

##### Treatment

Broad

###### Generator

```text
Sorted SignedLabel sets (0..=40 items), valid UriPattern lists, and LabelLimit in 1..=250
```

0\.\.\=40 labels\, limit 1\.\.\=10 plus boundary 250

proptest default 256 cases\, replayable seed

###### Must include

```text
empty result set
```

```text
exact multiple of limit (no trailing empty page cursor)
```

```text
limit = 1 multi-page walk
```

bounded walk \<\= labels\.len\(\) \+ 1 pages

```text
proptest shrinking to smallest label set and limit exhibiting duplicate or skip
```

```text
Concatenation of all walked pages equals single-shot full sorted filter result element-for-element
```

```text
Duplicate label across pages, skipped label, out-of-order pair, page exceeding limit, or non-None cursor on final page
```

##### Evidence

\/Users\/jeffbailey\/\.cache\/nwdes\/bluesky\-philosophy\-labeler\/design\-verify\/evidence\.md

#### L5

```text
L5 Fail-closed query validation law: Any queryLabels request with missing or empty uriPatterns, invalid wildcard placement, malformed DID in sources (empty, whitespace, missing did: prefix, or #fragment), malformed cursor, or limit outside 1..=250 returns HTTP 400 XrpcErrorDto containing zero labels and no cursor without reading the store.
```

Invariant

Application

openlore\_labeler\:\:http\:\:dispatch\_labeler

##### Treatment

Broad

###### Generator

```text
Malformed query strings covering absent uriPatterns, empty/whitespace/mid-wildcard patterns, malformed source DIDs, malformed cursors, and limits 0, negative, >250, or non-numeric
```

1\.\.\=64 byte malformed tokens

proptest default 256 cases\, replayable seed

###### Must include

```text
missing uriPatterns
```

```text
mid-string wildcard did:*:sam
```

```text
malformed source DID (not a bare DID or containing #fragment)
```

```text
malformed cursor without ::
```

```text
limit=0 and limit=251
```

single HTTP request

```text
proptest shrinking to minimal rejected query string
```

```text
HTTP status == 400, JSON decodes to XrpcErrorDto with non-empty error and message, and response body contains no labels or cursor keys
```

```text
HTTP 200 on invalid input, non-empty labels in error payload, or store read invoked on invalid request
```

##### Evidence

\/Users\/jeffbailey\/\.cache\/nwdes\/bluesky\-philosophy\-labeler\/design\-verify\/evidence\.md

### Refuted

```text
Emit one signed label per indexed claim row rather than per (uri, val) account-philosophy pair
```

```text
A developer attesting the same philosophy on two repositories produced duplicate profile labels and contradictory positive+negation labels when retracting only one of the two claims.
```

```text
Sam attests local-first on repo-A and repo-B, then retracts repo-A: row-level emission produced both positive and neg:true labels for (did:plc:sam, local-first); replaced with per-(uri, val) Absent|Active|Retracted state machine.
```

### Claims

#### C1

```text
C1: Unattested, CLI AppSigned, or third-party claims cannot produce emitted labels
```

```text
Bluesky accounts would receive unconsented or unverified philosophy badges violating Core-1.
```

labeler\_domain\:\:materialize\_labels

```text
Vec<IndexedClaim> from LabelClaimReadPort
```

EligibleLabelState\:\:from\_indexed\(\&\[IndexedClaim\]\)

materialize\_labels \-\> sign\_label \-\> query\_labels

```text
O2: queryLabels returns zero labels for accounts lacking ADR-071 self-attested claims
```

```text
Direct SQL tampering of index.duckdb provenance column outside openlore-indexer (mitigated by OS file permissions and bare author_did == verified_against check in EligibleLabelState)
```

#### C2

```text
C2: Unsigned labels or labels signed with an unadvertised key cannot be served
```

```text
Bluesky clients would reject unverified badges or fail signature verification against /.well-known/did.json.
```

labeler\_domain\:\:SignedLabel

```text
UnsignedLabel + validated LabelSigningKey (32-byte P-256 scalar)
```

sign\_label\(\&UnsignedLabel\, \&LabelSigningKey\) \-\> Result\<SignedLabel\, LabelerError\>

QueryLabelsResponseDto serialization and labeler\_did\_document\(config\, key\.verifying\_key\(\)\)

```text
O1 + O2: Every label in queryLabels verifies against #atproto_label Multikey in /.well-known/did.json
```

```text
Manual JSON serialization bypassing SignedLabel DTO (prevented by private fields on SignedLabel and contract test verifying real HTTP output)
```

#### C3

```text
C3: Invalid uriPatterns, malformed cursors, or out-of-range limits cannot reach pagination
```

```text
Invalid queries could return unbounded pages, panic, or leak unintended labels.
```

labeler\_domain\:\:QueryLabelsRequest

```text
Raw HTTP query string parameters
```

QueryLabelsRequest\:\:parse\(uri\_patterns\, sources\, limit\, cursor\)

query\_labels\(\&\[SignedLabel\]\, \&QueryLabelsRequest\)

```text
O3: HTTP 400 XrpcErrorDto with zero labels on any malformed parameter
```

```text
Constructing QueryLabelsRequest directly without smart constructors (prevented by private fields on UriPattern, LabelLimit, LabelCursor, and QueryLabelsRequest)
```

### States

Admitted

```text
Active(uri, val): >= 1 non-retracted ADR-071 self-attested claim -> emits signed positive v1 label (neg omitted)
```

None.

Admitted

```text
Retracted(uri, val): 0 active and >= 1 same-author soft-retracted ADR-071 self-attested claim -> emits signed negation v1 label (neg: true)
```

None.

Admitted

```text
Absent(uri, val): 0 ADR-071 self-attested claims -> emits no label
```

None.

Excluded

```text
Simultaneous positive and negation label for the same (uri, val) in one snapshot
```

None.

Excluded

```text
Unsigned label or non-low-S signature emitted by queryLabels
```

None.

Excluded

```text
Positive or negation label emitted from third-party, CLI AppSigned, or unpublished claim
```

None.

Unknown

```text
Live PDS claim or retraction not yet ingested into index.duckdb (eventual consistency bounded by openlore-indexer pass cadence)
```

openlore\-indexer

### Models

Quint

docs\/architecture\/models\/philosophy\_labeler\.qnt

##### Properties

invOnlySelfAttestedEmit

Invariant

```text
Every emitted label (positive or negation) is backed by >= 1 ADR-071 self-attested (author == repo) non-retraction claim.
```

materialize\_labels

crates\/labeler\-domain\/src\/lib\.rs\:1

invPositiveIffActiveSelfAttested

Invariant

```text
A positive label (neg == false) exists for (uri, val) iff >= 1 active non-self-retracted self-attested claim exists.
```

materialize\_labels

crates\/labeler\-domain\/src\/lib\.rs\:1

invNegationIffAllSelfRetracted

Invariant

```text
A negation label (neg == true) exists for (uri, val) iff >= 1 self-attested claim exists and all are same-author soft-retracted.
```

materialize\_labels

crates\/labeler\-domain\/src\/lib\.rs\:1

invSingleSignedLabelPerPair

Invariant

```text
At most one label exists per (uri, val) and every emitted label is cryptographically signed.
```

sign\_label

crates\/labeler\-domain\/src\/lib\.rs\:1

invDeterministicUniquePagination

Invariant

```text
Valid queryLabels pages are strictly ordered by (uri, val), bounded by limit, and duplicate-free across cursor continuation.
```

query\_labels

crates\/labeler\-domain\/src\/lib\.rs\:1

invFailClosedOnInvalidQuery

Invariant

```text
Invalid queryLabels requests fail closed with zero labels and omitted cursor.
```

dispatch\_labeler

crates\/openlore\-labeler\/src\/http\.rs\:1

##### Atoms

State

claims

Vec\<IndexedClaim\>

crates\/ports\/src\/labeler\.rs\:1

None.

State

emittedLabels

Vec\<SignedLabel\>

crates\/labeler\-domain\/src\/lib\.rs\:1

None.

Action

materializeLabels

labeler\_domain\:\:materialize\_labels

crates\/labeler\-domain\/src\/lib\.rs\:1

```text
Pure deterministic snapshot projection
```

Action

queryValidStart

labeler\_domain\:\:query\_labels

crates\/labeler\-domain\/src\/lib\.rs\:1

```text
Pure page 1 keyset query
```

Action

queryValidContinue

labeler\_domain\:\:query\_labels

crates\/labeler\-domain\/src\/lib\.rs\:1

```text
Pure cursor-continued keyset query
```

Action

queryInvalidRequest

openlore\_labeler\:\:http\:\:dispatch\_labeler

crates\/openlore\-labeler\/src\/http\.rs\:1

```text
Fail-closed HTTP 400 validation refusal
```

##### Assumptions

```text
Atomic point-in-time snapshot read of indexed_claims and indexed_claim_references under one DuckDB lock
```

```text
Cryptographic P-256 low-S signing and DAG-CBOR encoding abstracted as signed: true and checked separately by Rust proptest L2
```

```text
Finite bounded domain of 3 DIDs x 2 philosophy slugs x 4 provenance modes x 4 uriPatterns x limits {1, 2}
```

##### Mutants

###### N1

```text
m1_drop_provenance: drop self-attested and author==repo check in materializeLabels
```

###### Kills

invOnlySelfAttestedEmit

###### N2

```text
m2_ignore_retraction_pos: emit positive label even when all self-attested claims are retracted
```

###### Kills

invPositiveIffActiveSelfAttested

###### N3

```text
m3_drop_negation: drop negation emission when all self-attested claims are retracted
```

###### Kills

invNegationIffAllSelfRetracted

###### N4

```text
m4_unsigned_label: emit unsigned positive label (signed: false)
```

###### Kills

invSingleSignedLabelPerPair

###### N5

```text
m5_inclusive_cursor: use >= instead of > for keyset cursor filtering causing duplicate across pages
```

###### Kills

invDeterministicUniquePagination

###### N6

```text
m6_leak_on_invalid: return emitted labels instead of [] on queryInvalidRequest
```

###### Kills

invFailClosedOnInvalidQuery

### Closure

```text
philosophy_labeler
```

Safety

Pass

DesignedNotBuilt

```text
Quint 0.32.0 + Apalache 0.56.1 symbolically verified invAll (all 6 invariants, 7 VCGen conditions) across States 0..5 (--max-steps=5, exit 0, 48.6s, NoError) and quint run confirmed 0 violations across 5000x12 traces with 6/6 targeted mutants killed; Rust type system enforces private smart constructors and read-only LabelClaimReadPort.
```

##### Evidence

\/Users\/jeffbailey\/\.cache\/nwdes\/bluesky\-philosophy\-labeler\/design\-verify\/evidence\.md

```text
philosophy_labeler
```

Inhabitation

Pass

DesignedNotBuilt

```text
All 3 admitted states (Active, Retracted, Absent) and valid P-256 signed labels have explicit construction paths from IndexedClaim + LabelSigningKey; Quint witnesses reached all 5 behavioral states.
```

##### Evidence

\/Users\/jeffbailey\/\.cache\/nwdes\/bluesky\-philosophy\-labeler\/design\-verify\/evidence\.md

```text
philosophy_labeler
```

PublicReachability

Pass

DesignedNotBuilt

```text
Every promise P1-P8 maps to GET /.well-known/did.json or GET /xrpc/com.atproto.label.queryLabels on openlore-labeler with independent verification against advertised #atproto_label Multikey.
```

##### Evidence

\/Users\/jeffbailey\/\.cache\/nwdes\/bluesky\-philosophy\-labeler\/design\-verify\/evidence\.md

```text
philosophy_labeler
```

Liveness

Pass

DesignedNotBuilt

```text
no liveness claim: openlore-labeler serves synchronous, stateless, read-only HTTP queries over an atomic DuckDB snapshot with no asynchronous multi-actor protocol, lock handoff, or retry loop requiring fairness.
```

##### Evidence

\/Users\/jeffbailey\/\.cache\/nwdes\/bluesky\-philosophy\-labeler\/design\-verify\/evidence\.md

### Risks

#### Y1

Stressor

```text
Stressor 1 (negates DuckDB availability): index.duckdb locked, missing, or corrupted during queryLabels
```

```text
O1 /.well-known/did.json remains served; O3 invalid query validation still returns HTTP 400; zero unsigned or stale forged labels emitted
```

```text
HTTP 500 XrpcErrorDto with zero labels and no cursor
```

```text
Returning partial/unverified labels, panicking the HTTP server, or mutating index.duckdb
```

```text
Fail-closed read-only labeler; recovers automatically once index.duckdb is readable
```

openlore\-labeler

#### Y2

Stressor

```text
Stressor 2 (negates benign claim corpus): adversarial third-party claims, CLI AppSigned claims, and third-party Retracts references targeting another developer
```

```text
O2 emits positive labels only for active ADR-071 self-attested claims; third-party retractions never negate another developer's badge
```

```text
Adversarial rows silently ignored by EligibleLabelState
```

```text
Emitting a badge for an unattested developer or suppressing a valid badge via heckler's veto
```

```text
Core-1 trust invariant holds unconditionally in pure labeler-domain
```

labeler\-domain

#### Y3

Stressor

```text
Stressor 3 (second independent stressor set: key material failure / rotation mismatch at startup)
```

```text
No HTTP endpoint binds or serves mismatched did.json vs queryLabels signatures
```

```text
Non-zero startup refusal before binding TCP listener when key is missing, malformed, or wrong length
```

```text
Serving /.well-known/did.json with a different key than queryLabels signs with, or falling back to a hardcoded/ephemeral key
```

```text
Single LabelSigningKey derives both did.json Multikey and queryLabels signatures; startup fails closed on invalid key
```

openlore\-labeler

#### Y4

SinglePointOfFailure

```text
Shared index.duckdb file readability between openlore-indexer writer and openlore-labeler read-only reader
```

```text
openlore-labeler opens index.duckdb read-only and never blocks or corrupts indexer writes; /.well-known/did.json stays up
```

```text
Transient HTTP 500 XrpcErrorDto if DuckDB read snapshot fails during file replacement
```

```text
Opening index.duckdb read-write from openlore-labeler or running migrations from the labeler
```

```text
Read-only open + single-lock snapshot read isolates labeler from indexer write path
```

adapter\-index\-store

#### Y5

Bypass

```text
Direct out-of-band SQL mutation of index.duckdb provenance or verified_against columns bypassing openlore-indexer
```

```text
EligibleLabelState still enforces bare author_did == verified_against, non-retraction marker check, and valid org.openlore.philosophy.<slug> syntax
```

```text
Rows passing all ADR-071 shape checks in index.duckdb are treated as authoritative indexer output
```

```text
Skipping bare-DID or author_did == verified_against verification in labeler-domain
```

```text
Host OS file permissions restrict write access on index.duckdb to openlore-indexer; labeler-domain re-checks structural ADR-071 invariants
```

openlore\-labeler

### Architectural tests

#### T1

```text
Enforce labeler-domain pure-core (zero I/O crates), Core-3 / ADR-023 signing boundary (openlore-indexer and openlore-indexer-lambda never reach labeler-domain or openlore-labeler), and openlore-labeler read-only LabelClaimReadPort isolation (no write/purge/PDS/local-store ports).
```

xtask\/src\/check\_arch\.rs

```text
cargo xtask check-arch
```

### Contract tests

#### T2

```text
Real /.well-known/did.json #atproto_label Multikey (zDn...) cryptographically verifies real com.atproto.label.queryLabels signed v1 DAG-CBOR labels produced by openlore-labeler, and real IndexStoreAdapter::read_claims_snapshot feeds labeler_domain::materialize_labels.
```

ATProto Labeler Discovery \+ com\.atproto\.label\.queryLabels v1 \+ LabelClaimReadPort

crates\/openlore\-labeler\/src\/http\.rs\:1

crates\/labeler\-domain\/src\/lib\.rs\:1

```text
O1 + O2: Multikey parsed from HTTP did.json verifies every signed label returned by HTTP queryLabels over a real DuckDB index snapshot.
```

crates\/openlore\-labeler\/tests\/labeler\_contract\.rs

```text
cargo test -p openlore-labeler --test labeler_contract
```

## Slices

### S1

#### Targets

Cargo\.toml

Extend

```text
Register crates/labeler-domain and crates/openlore-labeler workspace members
```

crates\/lexicon\/src\/bsky\_labeler\.rs

Create

```text
Pure ATProto labeler discovery and v1 queryLabels DTOs
```

crates\/lexicon\/src\/lib\.rs

Extend

```text
Export pub mod bsky_labeler
```

crates\/ports\/src\/labeler\.rs

Create

```text
Strictly read-only LabelClaimReadPort trait
```

crates\/ports\/src\/lib\.rs

Extend

```text
Export LabelClaimReadPort
```

crates\/adapter\-index\-store\/src\/lib\.rs

Extend

```text
Implement LabelClaimReadPort and IndexStoreAdapter::open_read_only
```

crates\/labeler\-domain\/Cargo\.toml

Create

```text
Pure functional core manifest (p256, ciborium, sha2, multibase, base64, zero I/O)
```

crates\/labeler\-domain\/src\/lib\.rs

Create

```text
Pure labeler core: LabelVal, LabelSigningKey, DAG-CBOR P-256 low-S sign/verify, materialize_labels, labeler_did_document, query_labels
```

crates\/openlore\-labeler\/Cargo\.toml

Create

```text
Fifth composition root manifest with hyper 1.x and acceptance/contract test targets
```

crates\/openlore\-labeler\/src\/lib\.rs

Create

```text
Labeler config, key loading, and wiring
```

crates\/openlore\-labeler\/src\/http\.rs

Create

```text
Transport-free dispatch_labeler and hyper 1.x HTTP server for /.well-known/did.json and com.atproto.label.queryLabels
```

crates\/openlore\-labeler\/src\/main\.rs

Create

```text
openlore-labeler CLI entrypoint
```

xtask\/src\/check\_arch\.rs

Extend

```text
Enforce labeler-domain pure-core and ADR-023 labeler/indexer isolation
```

tests\/acceptance\/bluesky\_labeler\_walking\_skeleton\.rs

#### Verification

```text
cargo test -p openlore-labeler --test bluesky_labeler_walking_skeleton
cargo test -p labeler-domain
cargo test -p openlore-labeler --test labeler_contract
cargo xtask check-arch
```

#### Supports

tests\/acceptance\/support\/bluesky\_labeler\.rs

#### Public oracle

```text
Start openlore-labeler against a real temporary index.duckdb containing Sam's active ADR-071 self-attested philosophy claim for local-first, then send HTTP GET /.well-known/did.json and HTTP GET /xrpc/com.atproto.label.queryLabels?uriPatterns=did:plc:sam.
```

```text
GET /.well-known/did.json returns HTTP 200 with #atproto_label AtprotoLabeler serviceEndpoint and #atproto_label Multikey (zDn...); queryLabels returns HTTP 200 with a v1 signed label (ver=1, src=labeler DID, uri=did:plc:sam, val=local-first, neg omitted) whose 64-byte low-S P-256 DAG-CBOR signature verifies against the advertised Multikey.
```

```text
Missing #atproto_label service or Multikey in did.json, missing or unsigned label, wrong val/uri/ver, neg present on positive label, or P-256 DAG-CBOR signature failing verification against did.json key.
```

##### Promises

P1

P4

#### Prefactoring

None.

#### Records

##### Decisions

None.

##### Constraints

None.

##### Reuse

None.

##### Impact

None.

##### Agreement

None.

##### Not applicable

prefactoring

```text
Greenfield fifth composition root (openlore-labeler) and pure core (labeler-domain); existing adapter-index-store, ports, lexicon, and xtask require only additive extensions.
```

##### Boundaries

None.

##### Observations

None.

##### Equality

None.

##### Constructors

None.

##### Laws

None.

##### Refuted

None.

##### Claims

None.

##### States

None.

##### Models

None.

##### Closure

None.

##### Risks

None.

##### Architectural tests

None.

##### Contract tests

None.

### S2

#### Targets

crates\/labeler\-domain\/src\/lib\.rs

Extend

```text
Strict ADR-071 provenance filtering, same-author soft-retraction negation labels (neg: true), and third-party retraction immunity
```

crates\/openlore\-labeler\/src\/http\.rs

Extend

```text
Serialize neg: true on signed negation labels and omit neg on positive labels
```

tests\/acceptance\/bluesky\_labeler\_provenance\_and\_retraction\.rs

#### Verification

```text
cargo test -p openlore-labeler --test bluesky_labeler_provenance_and_retraction
cargo test -p labeler-domain
```

#### Supports

tests\/acceptance\/support\/bluesky\_labeler\.rs

#### Public oracle

```text
Seed index.duckdb with Alex's third-party claim, CLI AppSigned claim, and foreign-repo/unsigned rows (zero ADR-071 self-attested claims) plus Sam's self-attested local-first claim followed by Sam's same-author self-attested soft-retraction (and a third-party retraction attempt on another active claim), then query GET /xrpc/com.atproto.label.queryLabels for Alex, Sam, and wildcard *.
```

```text
Zero labels are returned for Alex; Sam receives a signed v1 negation label (neg: true, val=local-first) whose P-256 DAG-CBOR signature verifies against did.json #atproto_label Multikey; third-party retractions never produce negation labels.
```

```text
Any label emitted for Alex, missing neg: true or unverifiable signature for Sam's retracted claim, simultaneous positive+negation label for Sam, or third-party retraction suppressing an active self-attested badge.
```

##### Promises

P2

P5

P6

#### Prefactoring

None.

#### Records

##### Decisions

None.

##### Constraints

None.

##### Reuse

None.

##### Impact

None.

##### Agreement

None.

##### Not applicable

prefactoring

```text
Extends S1's pure materialize_labels and SignedLabel without modifying existing callers or schemas.
```

##### Boundaries

None.

##### Observations

None.

##### Equality

None.

##### Constructors

None.

##### Laws

None.

##### Refuted

None.

##### Claims

None.

##### States

None.

##### Models

None.

##### Closure

None.

##### Risks

None.

##### Architectural tests

None.

##### Contract tests

None.

### S3

#### Targets

crates\/labeler\-domain\/src\/lib\.rs

Extend

```text
UriPattern exact/prefix/wildcard matching with deduplication, LabelCursor keyset pagination, LabelLimit 1..=250 bounds, and QueryLabelsRequest validation
```

crates\/openlore\-labeler\/src\/http\.rs

Extend

```text
Parse repeated uriPatterns/sources, limit, cursor and fail closed with HTTP 400 XrpcErrorDto containing zero labels on invalid inputs
```

tests\/acceptance\/bluesky\_labeler\_query\_and\_pagination\.rs

#### Verification

```text
cargo test -p openlore-labeler --test bluesky_labeler_query_and_pagination
cargo test -p labeler-domain
```

#### Supports

tests\/acceptance\/support\/bluesky\_labeler\.rs

#### Public oracle

```text
Seed index.duckdb with multiple developers holding active self-attested philosophy claims exceeding limit=2, walk GET /xrpc/com.atproto.label.queryLabels with uriPatterns (exact, prefix*, and *) and limit=2 following each returned cursor until omitted, and also send requests with missing uriPatterns, invalid wildcard pattern, malformed cursor, limit=0, and limit=251.
```

```text
Cursor walk returns every matching label exactly once in deterministic (uri ASC, val ASC) order with final page omitting cursor; every malformed request returns HTTP 400 with structured XrpcErrorDto (error + message) and zero labels.
```

```text
Duplicate or skipped label across pages, cursor present on final page, non-matching label returned, or non-400 status / non-empty labels on any invalid input.
```

##### Promises

P3

P7

P8

#### Prefactoring

None.

#### Records

##### Decisions

None.

##### Constraints

None.

##### Reuse

None.

##### Impact

None.

##### Agreement

None.

##### Not applicable

prefactoring

```text
Extends S1/S2's pure query_labels and transport-free dispatch_labeler without altering upstream contracts.
```

##### Boundaries

None.

##### Observations

None.

##### Equality

None.

##### Constructors

None.

##### Laws

None.

##### Refuted

None.

##### Claims

None.

##### States

None.

##### Models

None.

##### Closure

None.

##### Risks

None.

##### Architectural tests

None.

##### Contract tests

None.

## ADRs

- ADR\-001 OpenLore Bluesky Labeler as Fifth Composition Root with Pure P\-256 DAG\-CBOR Core — Accepted
