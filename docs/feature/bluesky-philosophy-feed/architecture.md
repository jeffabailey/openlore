# Architecture brief: bluesky\-philosophy\-feed

## Paradigm

functional

## Shared records

### Decisions

#### D1

```text
Extend openlore-indexer in-place, zero new crates: Reuse the existing read-only, signing-incapable indexer subsystem (appview-domain, lexicon, ports, adapter-index-store, adapter-atproto-ingest, adapter-xrpc-query-server, openlore-indexer, xtask) to preserve ADR-023 capability boundaries and avoid duplicating DuckDB, SSRF-guarded PDS fetching, and hyper HTTP serving.
```
Governed slices: S1, S2, S3

#### D2

```text
Isolate feed ports and routes from search: Add read-only FeedIndexReadPort (ports/src/feed_index.rs) and FeedRoute/dispatch_feed (adapter-xrpc-query-server/src/feed.rs) rather than mutating IndexReadPort, PublicRoute, Handlers, or dispatch, keeping openlore-indexer-lambda and existing searchClaims/public_surface_properties tests UnchangedCompatible.
```
Governed slices: S1, S2, S3

#### D3

```text
Pure core owns feed matching and trust: crates/appview-domain/src/feed.rs owns EligibleSelfClaims (ADR-071 provenance + claim_domain::is_self_retracted), ViewerIdentity, FeedCursor, FeedLimit, FeedError, build_feed_skeleton, describe_feed_generator, and did_web_document; effect adapters perform only I/O and pass values into the pure core.
```
Governed slices: S1, S2, S3

#### D4

```text
Formal verification via Quint plus Rust proptest: Quint 0.33.1 checks all 6 safety, trust, ordering, pagination, and fail-closed invariants over feed_generator.qnt (5000x12 traces, 7/7 targeted mutants killed); liveness is explicitly non-applicable (synchronous read-only snapshot query); Rust proptest verifies broad laws on appview_domain::feed.
```
Governed slices: S1, S2, S3

#### D5

```text
Cross-layer algebra and carrier ownership: Domain (appview_domain::feed) owns EligibleSelfClaims, FeedRequest, ViewerIdentity, FeedCursor, FeedLimit, FeedSkeletonResponse, FeedError; Application (openlore_indexer::feed_handler) owns stateless read-only request orchestration; Adapter (adapter_xrpc_query_server::feed, adapter_index_store, adapter_atproto_ingest, adapter_atproto_did) owns HTTP/DuckDB/PDS/JWT effects; Infrastructure owns index.duckdb v3 indexed_bsky_posts.
```
Governed slices: S1, S2, S3

#### D6

```text
Store recent Bluesky posts in index.duckdb v3: Migration v3 adds indexed_bsky_posts (post_uri PK, non-empty author_did, indexed_at) populated by SSRF-guarded BskyPostListingPort during ingest passes and cleaned by purge_author; onboarding_post AT-URI is configured via FeedConfig and injected once on cold-start page 1 using FeedCursor::AfterOnboarding.
```
Governed slices: S1, S3

#### D7

```text
Verify ATProto service-auth JWTs in adapter-atproto-did: Add crates/adapter-atproto-did/src/feed_auth.rs implementing FeedAuthPort for ES256 (p256 = 0.13, already in Cargo.lock), ES256K (k256 = 0.13, MIT/Apache-2.0, same RustCrypto ecdsa 0.16.9 family), and base64 = 0.22 (already in Cargo.lock); adapter-atproto-did is an effect adapter so no xtask pure-core allowlist update is needed.
```
Governed slices: S1, S2, S3

#### D8

```text
Single-lock atomic snapshot read on FeedIndexReadPort: FeedIndexReadPort exposes one method read_feed_snapshot(&self, max_posts: usize) -> Result<FeedSnapshot, IndexStoreError> returning both self-attested IndexedClaims (with references, provenance, verified_against) and recent FeedPostRows under a single self.lock()? acquisition on IndexStoreAdapter.conn (crates/adapter-index-store/src/lib.rs:60), preventing ingest-pass interleaving and refining feed_generator.qnt's point-in-time snapshot assumption.
```
Governed slices: S1, S2, S3

### Constraints

#### K1

```text
Core-1 and D-5 trust invariant: Only active, published ADR-071 SelfAttested claims (provenance == SelfAttested, bare author DID == verified repo DID, not author-self-retracted) feed personalized or cold-start responses; AppSigned CLI claims, third-party claims, unsigned/private suggestions, and soft-retracted claims are strictly excluded.
```
Governed slices: S1, S2, S3

#### K2

```text
Core-2 and D-3 scope boundary: Single personalized Bluesky Custom Feed Generator in v1 ('Developers who share my philosophies'); read-only with zero write/sign/publish capability; no Bluesky labeler, no per-philosophy topic feeds, no ML ranking or faceless network consensus scores.
```
Governed slices: S1, S2, S3

#### K3

```text
D-1, D-2, D-4 ordering and fallback bounds: Personalized feeds exclude the viewer's own posts and order matching peers' public Bluesky posts newest-first (indexed_at_ms DESC, post_uri DESC); logged-out or zero-claim viewers receive cold-start fallback of active self-attested developers' posts plus one onboarding post on page 1; limit is bounded 1..=100 (default 50, ATProto getFeedSkeleton protocol bound).
```
Governed slices: S1, S3

#### K4

```text
Workspace invariants: Pure core appview-domain has zero I/O deps; axum remains banned (hyper 1.x only); outbound PDS post listing uses SSRF-guarded TransportPolicy + GuardedResolver; feed_handler holds read-only FeedIndexReadPort only; all Rust/cargo checks run inside Lima VM local-dev.
```
Governed slices: S1, S2, S3

#### K5

```text
[Core-1] Self-attested trust invariant: Only active, published, self-attested philosophy claims may feed the Bluesky custom feed; third-party claims, unsigned or private suggestions, and soft-retracted claims are strictly excluded (from Request and J-010 anxiety).
```
Governed slices: S1, S2, S3

#### K6

```text
[Core-2] Feed generator only: Scope of J-010 Request 1 is the Bluesky Custom Feed Generator only; Bluesky labeler and profile philosophy badges remain out of scope (from Request).
```
Governed slices: S1, S2, S3

#### K7

```text
[D-1] Post content in feed (human confirmed Option A): Show recent public Bluesky posts from developers who share at least one active self-attested philosophy with the viewer.
```
Governed slices: S1

#### K8

```text
[D-2] Cold-start and unauthenticated viewer (human confirmed Option A): For logged-out or zero-claim viewers, show a non-personalized fallback of recent posts from developers with active self-attested claims plus an onboarding post explaining how to publish claims via OpenLore (unattested developers never appear).
```
Governed slices: S3

#### K9

```text
[D-3] Feed granularity (human confirmed Option A): Ship a single personalized feed in v1 ('Developers who share my philosophies'); no per-philosophy topic feeds in v1.
```
Governed slices: S1

#### K10

```text
[D-4] Ordering and self-exclusion (human confirmed Option A): Exclude the viewer's own posts from the personalized feed and order matching posts chronological newest-first.
```
Governed slices: S1

#### K11

```text
[D-5] Self-attested provenance boundary (human confirmed Option A): Accept strictly ADR-071 SelfAttested published claims (author equals repo DID, active/non-retracted); exclude CLI AppSigned claims.
```
Governed slices: S2

#### K12

```text
[Q-1] Bounded Quint scenario exploration completed (quint 0.33.1; model feed.qnt sha256 3e4858104c6419e1ef3f4f750b4d88fd9ce194a7febf36a2b9926ac77219b441; renderer render.py sha256 a30cddfa77541602b4c2e2915cde432838c69d85e11ab7989f7ea59fb70de859; command: quint run feed.qnt --seed 0x42 --max-steps 8 --max-samples 500 --n-traces 2 --invariants invAll --witnesses witnessPersonalizedMatch witnessColdStart witnessErrorRefused witnessPaginated; exit 0). 500 bounded traces (min=9, max=9) passed invNoUnattestedLeak, invNoSelfInPersonalized, invErrorHasNoItems with 0 violations; all 4 witnesses reached (14, 383, 487, 21 of 500). Trace-derived behavior integrated: unattested developers never leak in personalized or cold-start responses; invalid_cursor/unknown_feed always return 0 items; soft-retraction removes the peer from all subsequent feed reads/pages while an already-fetched page remains client-cached until refresh. Per-value relevance: S1, S2, S3 all Quint-relevant due to self-exclusion, provenance/retraction, and cold-start/cursor sad paths.
```
Governed slices: S1, S2, S3

#### K13

```text
test:feedback-loop-budget: unit test median <= 10 ms; property tests <= 10 ms/case (256 cases <= 2.56 s per property, <= 10.5 s across 4 broad laws); total feature test share <= 30 s of the 300 s default CI suite ceiling; derogation status: no derogation requested.
```
Governed slices: S1, S2, S3

### Reuse

is\_self\_retracted

crates\/claim\-domain\/src\/retraction\.rs\:43

Reuse

```text
Canonical pure author-self-retraction rule (ADR-060 D-RF-D3); EligibleSelfClaims reuses it directly so no second retraction predicate exists.
```

IndexedClaim

crates\/ports\/src\/indexed\_claim\.rs\:56

Reuse

```text
Already carries non-Option author_did, provenance (PeerClaimProvenance), verified_against, and references needed for ADR-071 self-attested gating.
```

BareDid

crates\/appview\-domain\/src\/purge\_plan\.rs\:1

Reuse

```text
Existing bare DID value type in appview-domain; reused for viewer identity and author matching.
```

XrpcQueryServer

crates\/adapter\-xrpc\-query\-server\/src\/lib\.rs\:185

Extend

```text
Add optional .with_feed(FeedHandler) builder reusing the existing hyper 1.x server, connection cap, timeouts, and rate limiter.
```

IndexStoreAdapter

crates\/adapter\-index\-store\/src\/lib\.rs\:59

Extend

```text
Implement FeedIndexReadPort and FeedPostStorePort over index.duckdb migration v3 (indexed_bsky_posts) and extend purge_author.
```

AtProtoIngestAdapter

crates\/adapter\-atproto\-ingest\/src\/lib\.rs\:79

Extend

```text
Implement BskyPostListingPort reusing the existing SSRF-guarded reqwest client and listRecords paging for app.bsky.feed.post.
```

AtProtoDidAdapter

crates\/openlore\-indexer\/src\/run\.rs\:372

Extend

```text
Reuse verify-only DID resolution to implement FeedAuthPort for Bluesky AppView service-auth JWT verification.
```

IndexerConfig

crates\/openlore\-indexer\/src\/config\.rs\:158

Extend

```text
Add optional feed generator config env vars validated at startup by parse_config.
```

appview\_domain\:\:feed

crates\/appview\-domain\/src\/feed\.rs\:1

CreateNew

```text
No existing module owns Bluesky feed skeleton matching, EligibleSelfClaims witness, FeedCursor codec, or cold-start onboarding assembly.
```

lexicon\:\:bsky\_feed

crates\/lexicon\/src\/bsky\_feed\.rs\:1

CreateNew

```text
No existing module defines ATProto app.bsky.feed.describeFeedGenerator or getFeedSkeleton wire DTOs.
```

openlore\_indexer\:\:feed\_handler

crates\/openlore\-indexer\/src\/feed\_handler\.rs\:1

CreateNew

```text
Isolates read-only feed HTTP orchestration from search_handler and ingest_pass so xtask can enforce zero write/purge handles.
```

appview\_query

crates\/lexicon\/src\/lib\.rs\:1

Extend

```text
Re-export new bsky_feed DTO module alongside appview_query.
```

FeedIndexReadPort

crates\/ports\/src\/feed\_index\.rs\:1

CreateNew

```text
Separate read-only feed port keeps IndexReadPort and its existing implementors UnchangedCompatible.
```

FeedAuthPort

crates\/ports\/src\/feed\_auth\.rs\:1

CreateNew

```text
No existing port verifies Bluesky AppView service-auth JWTs.
```

IndexReadPort

crates\/ports\/src\/lib\.rs\:240

Extend

```text
Re-export feed_index and feed_auth traits alongside IndexReadPort.
```

compose

crates\/appview\-domain\/src\/lib\.rs\:44

Extend

```text
Expose pub mod feed alongside compose in existing pure appview-domain crate.
```

LATEST\_VERSION

crates\/adapter\-index\-store\/src\/schema\.rs\:28

Extend

```text
Bump LATEST_VERSION to 3 and append forward-only migration v3 for indexed_bsky_posts.
```

purge\_author

crates\/adapter\-index\-store\/src\/purge\.rs\:1

Extend

```text
Clean up indexed_bsky_posts when an author is purged.
```

adapter\_xrpc\_query\_server\:\:feed

crates\/adapter\-xrpc\-query\-server\/src\/feed\.rs\:1

CreateNew

```text
Separate FeedRoute and dispatch_feed keeps PublicRoute and dispatch UnchangedCompatible.
```

in\_serve\_pass

crates\/openlore\-indexer\/src\/ingest\_pass\.rs\:40

Extend

```text
Fetch recent app.bsky.feed.post records for active self-attested authors inside existing per-DID ingest pass.
```

search\_handler

crates\/openlore\-indexer\/src\/lib\.rs\:21

Extend

```text
Expose pub mod feed_handler alongside search_handler.
```

Workspace

xtask\/src\/check\_arch\.rs\:143

Extend

```text
Add feed_handler_read_only_and_self_attested_only rule to existing xtask check-arch.
```

AtProtoDidAdapter

crates\/adapter\-atproto\-did\/src\/lib\.rs\:102

Extend

```text
Implement FeedAuthPort on AtProtoDidAdapter reusing verify-only DID resolution.
```

feed\_auth

crates\/adapter\-atproto\-did\/src\/feed\_auth\.rs\:1

CreateNew

```text
No existing module verifies ATProto service-auth JWTs (ES256/ES256K + aud/exp/lxm).
```

ed25519\-dalek

crates\/adapter\-atproto\-did\/Cargo\.toml\:47

Extend

```text
Add base64 = 0.22, p256 = 0.13 (ecdsa), and k256 = 0.13 (ecdsa) for ATProto service-auth JWT verification.
```

proptest

crates\/openlore\-indexer\/Cargo\.toml\:61

Extend

```text
Add openlore-test-support dev-dependency for feed_generator_acceptance.rs.
```

fixtures

crates\/test\-support\/src\/lib\.rs\:26

Extend

```text
Re-export fake_bsky_feed acceptance support module.
```

### Impact

module

crates\/appview\-domain\/src\/lib\.rs\:44

Changed

```text
Expose pub mod feed.
```

module

crates\/lexicon\/src\/lib\.rs\:1

Changed

```text
Expose pub mod bsky_feed.
```

module

crates\/ports\/src\/lib\.rs\:1

Changed

```text
Export FeedIndexReadPort, FeedPostStorePort, BskyPostListingPort, FeedAuthPort.
```

schema

crates\/adapter\-index\-store\/src\/schema\.rs\:28

Changed

```text
Forward-only migration v3 adds indexed_bsky_posts table.
```

adapter

crates\/adapter\-index\-store\/src\/lib\.rs\:59

Changed

```text
Implement FeedIndexReadPort and FeedPostStorePort on IndexStoreAdapter.
```

adapter

crates\/adapter\-index\-store\/src\/purge\.rs\:1

Changed

```text
Delete author rows from indexed_bsky_posts in purge_author.
```

adapter

crates\/adapter\-atproto\-ingest\/src\/lib\.rs\:79

Changed

```text
Implement BskyPostListingPort over SSRF-guarded listRecords.
```

adapter

crates\/adapter\-xrpc\-query\-server\/src\/lib\.rs\:185

Changed

```text
Add optional .with_feed(FeedHandler) routed via FeedRoute.
```

contract

crates\/adapter\-xrpc\-query\-server\/src\/dispatch\.rs\:37

UnchangedCompatible

```text
Handlers, PublicRequest, and dispatch stay untouched; feed routes via separate dispatch_feed.
```

test

crates\/adapter\-xrpc\-query\-server\/tests\/public\_surface\_properties\.rs\:28

UnchangedCompatible

```text
PublicRoute remains a closed 2-route enum so exhaustive match stays green.
```

consumer

crates\/openlore\-indexer\-lambda\/src\/search\.rs\:108

UnchangedCompatible

```text
Lambda search calls unchanged dispatch and IndexReadPort.
```

root

crates\/openlore\-indexer\/src\/lib\.rs\:11

Changed

```text
Export pub mod feed_handler.
```

config

crates\/openlore\-indexer\/src\/config\.rs\:158

Changed

```text
Parse optional feed generator settings in IndexerConfig.
```

root

crates\/openlore\-indexer\/src\/ingest\_pass\.rs\:40

Changed

```text
Pull recent Bluesky posts for active self-attested authors during ingest pass.
```

root

crates\/openlore\-indexer\/src\/run\.rs\:138

Changed

```text
Wire FeedHandler onto XrpcQueryServer when feed config is set.
```

arch\_check

xtask\/src\/check\_arch\.rs\:1

Changed

```text
Add feed_handler_read_only_and_self_attested_only architectural rule.
```

dto

crates\/lexicon\/src\/bsky\_feed\.rs\:1

Changed

```text
New pure ATProto Bluesky Feed Generator DTO module.
```

port

crates\/ports\/src\/feed\_index\.rs\:1

Changed

```text
New FeedIndexReadPort, FeedPostStorePort, BskyPostListingPort traits.
```

port

crates\/ports\/src\/feed\_auth\.rs\:1

Changed

```text
New FeedAuthPort trait for Bluesky AppView service-auth JWTs.
```

domain

crates\/appview\-domain\/src\/feed\.rs\:1

Changed

```text
New pure feed core module (EligibleSelfClaims, FeedCursor, build_feed_skeleton).
```

adapter

crates\/adapter\-xrpc\-query\-server\/src\/feed\.rs\:1

Changed

```text
New FeedRoute and transport-free dispatch_feed module.
```

root

crates\/openlore\-indexer\/src\/feed\_handler\.rs\:1

Changed

```text
New read-only feed handler module wired into openlore-indexer.
```

adapter

crates\/adapter\-atproto\-did\/src\/lib\.rs\:102

Changed

```text
Expose pub mod feed_auth and implement FeedAuthPort on AtProtoDidAdapter.
```

adapter

crates\/adapter\-atproto\-did\/src\/feed\_auth\.rs\:1

Changed

```text
New ATProto service-auth JWT verifier (ES256/ES256K, aud, exp, lxm).
```

manifest

crates\/adapter\-atproto\-did\/Cargo\.toml\:31

Changed

```text
Add base64 = 0.22, p256 = { version = 0.13, features = [ecdsa] }, k256 = { version = 0.13, features = [ecdsa] }.
```

manifest

crates\/openlore\-indexer\/Cargo\.toml\:58

Changed

```text
Add [dev-dependencies] openlore-test-support = { path = "../test-support" } for acceptance tests.
```

test\_support

crates\/test\-support\/src\/lib\.rs\:26

Changed

```text
Export pub mod fake_bsky_feed.
```

test\_support

crates\/test\-support\/src\/fake\_bsky\_feed\.rs\:1

Changed

```text
Acceptance test support doubles for FeedAuthPort and BskyPostListingPort (owned by acceptance designer).
```

### Agreement

IndexReadPort

crates\/ports\/src\/index\_store\.rs\:65

Producer

UnchangedCompatible

```text
Unmodified; feed reads use separate FeedIndexReadPort.
```

IndexReadPort

crates\/adapter\-index\-store\/src\/lib\.rs\:618

Consumer

UnchangedCompatible

```text
Existing search read impl untouched.
```

IndexReadPort

crates\/openlore\-indexer\/src\/search\_handler\.rs\:30

Consumer

UnchangedCompatible

```text
Search handler untouched.
```

adapter\_xrpc\_query\_server\:\:dispatch

crates\/adapter\-xrpc\-query\-server\/src\/dispatch\.rs\:73

Producer

UnchangedCompatible

```text
Unmodified; feed uses separate dispatch_feed.
```

adapter\_xrpc\_query\_server\:\:dispatch

crates\/openlore\-indexer\-lambda\/src\/search\.rs\:114

Consumer

UnchangedCompatible

```text
Lambda consumer untouched.
```

app\.bsky\.feed\.getFeedSkeleton

crates\/lexicon\/src\/bsky\_feed\.rs\:1

Producer

Migrated

```text
New ATProto Bluesky Feed Generator wire DTO contract.
```

app\.bsky\.feed\.getFeedSkeleton

crates\/adapter\-xrpc\-query\-server\/src\/feed\.rs\:1

Consumer

Migrated

```text
New HTTP handler parsing query params and serializing FeedSkeletonResponseDto / XrpcErrorDto.
```

### Not applicable

None.

### Boundaries

```text
HTTP GET /.well-known/did.json, GET /xrpc/app.bsky.feed.describeFeedGenerator, GET /xrpc/app.bsky.feed.getFeedSkeleton via XrpcQueryServer::with_feed and transport-free adapter_xrpc_query_server::feed::dispatch_feed
```

#### Driven ports

```text
FeedIndexReadPort::read_feed_snapshot (sync read-only atomic snapshot of self-attested claims + recent posts under one IndexStoreAdapter::lock()? on conn: Arc<Mutex<Connection>>)
```

```text
FeedPostStorePort (sync write-only ingest upsert of indexed_bsky_posts)
```

```text
BskyPostListingPort (async SSRF-guarded ATProto listRecords for app.bsky.feed.post)
```

```text
FeedAuthPort (Bluesky AppView service-auth JWT verification in adapter-atproto-did returning BareDid)
```

```text
openlore-indexer -> {adapter-xrpc-query-server, adapter-index-store, adapter-atproto-ingest, adapter-atproto-did, appview-domain, ports, lexicon, claim-domain}; adapter-* -> ports; appview-domain -> {ports, claim-domain} (pure, zero I/O)
```

#### Failures

##### B1

```text
Unknown feed URI requested on getFeedSkeleton
```

Refusal

```text
HTTP 400 JSON {"error":"UnknownFeed","message":"..."} with zero feed items and no cursor
```

##### B2

```text
Malformed cursor or limit outside 1..=100 on getFeedSkeleton
```

Refusal

```text
HTTP 400 JSON {"error":"InvalidRequest","message":"..."} with zero feed items and no cursor
```

##### B3

```text
Invalid, wrong-audience, or expired Bearer JWT on getFeedSkeleton
```

Refusal

```text
HTTP 401 JSON {"error":"AuthMissing"|"ExpiredToken","message":"..."} with zero feed items
```

##### B4

```text
index.duckdb unreadable or exceeds request timeout
```

Indeterminate

```text
HTTP 500 IndexUnavailable or HTTP 503 IndexBusy with zero feed items
```

### Observations

```text
Feed skeleton HTTP response: ordered list of Bluesky post AT-URIs and optional opaque cursor
```

Result\<FeedSkeletonResponse\, FeedError\>

```text
Internal DuckDB row order, ignored AppSigned/third-party/private/retracted claims, or client-side Bluesky AppView hydration text
```

```text
Feed discovery metadata: DID web document and describeFeedGenerator feed URI list
```

\(DidWebDocument\, DescribeFeedGeneratorResponse\)

```text
Whether any claims or posts are currently indexed
```

### Equality

FeedSkeletonResponse over all valid \(ViewerIdentity\, FeedUri\, FeedLimit\, Option\<FeedCursor\>\) queries

```text
Two index snapshots are equivalent iff every valid query produces the exact same ordered PostUri sequence and Option<FeedCursor> (or same FeedError variant), invariant to non-self-attested claims, retracted claim pairs, and storage insertion order.
```

### Constructors

EligibleSelfClaims\:\:from\_indexed

fn from\_indexed\(claims\: \&\[IndexedClaim\]\) \-\> EligibleSelfClaims

FeedUri\:\:parse

fn parse\(raw\: \&str\) \-\> Result\<FeedUri\, FeedError\>

PostUri\:\:parse

fn parse\(raw\: \&str\) \-\> Result\<PostUri\, FeedError\>

FeedCursor\:\:parse

fn parse\(raw\: \&str\) \-\> Result\<FeedCursor\, FeedError\>

FeedLimit\:\:try\_new

fn try\_new\(raw\: u32\) \-\> Result\<FeedLimit\, FeedError\>

build\_feed\_skeleton

fn build\_feed\_skeleton\(req\: \&FeedRequest\, claims\: \&EligibleSelfClaims\, posts\: \&\[FeedPost\]\, cfg\: \&FeedConfig\) \-\> Result\<FeedSkeletonResponse\, FeedError\>

### Laws

#### L1

```text
Self-attested-only trust invariant: for every personalized or cold-start feed response, every returned non-onboarding post belongs to an author with at least one active, non-retracted ADR-071 SelfAttested claim (author == repo DID); AppSigned, third-party, private, and soft-retracted claims never admit an author.
```

Invariant

Domain

appview\_domain\:\:feed\:\:EligibleSelfClaims

##### Treatment

Broad

###### Generator

```text
Sets of 0..20 IndexedClaims across 4 DIDs, 3 philosophies, mixed SelfAttested/AppSigned/foreign-repo/retraction markers, plus 0..30 FeedPosts
```

claims \<\= 20\, posts \<\= 30\, cases \= 256

proptest default replayable seed persisted in proptest\-regressions

###### Must include

```text
AppSigned claim only; foreign-repo SelfAttested claim; soft-retracted sole shared claim; third-party Counter/Retracts
```

depth \= 1 \(flat claim and post collections\)

```text
proptest integrated shrinking over claim/post vectors
```

```text
Independent spec filter recomputing active self-attested author set directly from raw claims without calling EligibleSelfClaims
```

```text
Any returned non-onboarding post whose author is absent from the independent active-self-attested author set
```

##### Evidence

\/Users\/jeffbailey\/\.cache\/nwdes\/bluesky\-philosophy\-feed\/design\-verify\/evidence\.md

#### L2

```text
Personalized match, self-exclusion, and newest-first order: when authenticated viewer holds >=1 active self-attested claim, every returned post has author != viewer, shares >=1 active self-attested philosophy with viewer, and consecutive posts satisfy strict (indexed_at_ms DESC, post_uri DESC) order.
```

Invariant

Domain

appview\_domain\:\:feed\:\:build\_feed\_skeleton

##### Treatment

Broad

###### Generator

```text
Authenticated viewer DID, 0..20 claims, 0..30 posts including viewer's own posts and equal-millisecond posts, limit in 1..=100
```

claims \<\= 20\, posts \<\= 30\, limit in 1\.\.\=100\, cases \= 256

proptest default replayable seed

###### Must include

```text
viewer has own posts newer than peer posts; two peer posts with identical indexed_at_ms
```

depth \= 1

```text
proptest integrated shrinking
```

```text
Independent set-intersection check and pairwise tuple order comparison (ts_i, uri_i) > (ts_{i+1}, uri_{i+1})
```

```text
Any post authored by viewer, any post whose author shares 0 active self-attested philosophies, or any pair violating strict descending order
```

##### Evidence

\/Users\/jeffbailey\/\.cache\/nwdes\/bluesky\-philosophy\-feed\/design\-verify\/evidence\.md

#### L3

```text
FeedCursor round-trip and malformed refusal: for every valid FeedCursor, FeedCursor::parse(&c.encode()) == Ok(c), and arbitrary non-canonical strings without valid timestamp::at-uri or 'onboarding' return Err(FeedError::InvalidCursor).
```

RoundTrip

Domain

appview\_domain\:\:feed\:\:FeedCursor

##### Treatment

Broad

###### Generator

```text
FeedCursor::AfterOnboarding and FeedCursor::AtPost(i64, valid PostUri), plus arbitrary UTF-8 strings for refusal
```

uri\_rkey \<\= 32 chars\, malformed\_str \<\= 128 bytes\, cases \= 256

proptest default replayable seed

###### Must include

```text
AfterOnboarding; negative/zero/max timestamp; empty string; missing separator; invalid AT-URI
```

depth \= 1

```text
proptest integrated shrinking
```

```text
Structural equality of decoded FeedCursor and Ok/Err discrimination
```

```text
Round-trip mismatch or Ok(_) returned for a malformed cursor string
```

##### Evidence

\/Users\/jeffbailey\/\.cache\/nwdes\/bluesky\-philosophy\-feed\/design\-verify\/evidence\.md

#### L4

```text
Pagination completeness and cross-page non-duplication: walking build_feed_skeleton from cursor=None until cursor=None with any limit in 1..=100 yields the exact full matching stream (with onboarding_post once at index 0 in cold-start) with zero duplicates and zero skipped posts.
```

Algebraic

Domain

appview\_domain\:\:feed\:\:build\_feed\_skeleton

##### Treatment

Broad

###### Generator

```text
ViewerIdentity (Authenticated/Unauthenticated), 0..20 claims, 0..40 posts (including equal timestamps and onboarding_post collision), limit in 1..=100
```

posts \<\= 40\, limit in 1\.\.\=100\, cases \= 256

proptest default replayable seed

###### Must include

```text
limit = 1 on cold-start with >=2 posts; posts.len() exact multiple of limit; empty feed
```

depth \= 1 \(bounded loop \<\= posts\.len\(\) \+ 2 pages\)

```text
proptest integrated shrinking
```

```text
Concatenated multi-page output compared against single-shot full reference sort/filter
```

```text
Any duplicate URI across pages, any missing matching post, onboarding_post appearing != 1 time in cold-start, or non-terminating cursor
```

##### Evidence

\/Users\/jeffbailey\/\.cache\/nwdes\/bluesky\-philosophy\-feed\/design\-verify\/evidence\.md

#### L5

```text
Fail-closed invalid request refusal: unknown feed URI, malformed cursor, out-of-range limit (0 or >100), or invalid service-auth JWT returns HTTP 400/401 JSON error with zero feed items and no cursor.
```

Invariant

Adapter

adapter\_xrpc\_query\_server\:\:feed\:\:dispatch\_feed

##### Treatment

Finite

###### Cases

```text
unknown feed URI -> HTTP 400 UnknownFeed, 0 items
```

```text
malformed cursor -> HTTP 400 InvalidRequest, 0 items
```

```text
limit=0 and limit=101 -> HTTP 400 InvalidRequest, 0 items
```

```text
invalid/expired Bearer JWT -> HTTP 401 AuthMissing/ExpiredToken, 0 items
```

```text
Closed 4-case error-mapping table at HTTP adapter boundary; pure cursor/limit parsing already covered by Broad laws.
```

##### Evidence

\/Users\/jeffbailey\/\.cache\/nwdes\/bluesky\-philosophy\-feed\/design\-verify\/evidence\.md

### Refuted

```text
A previously fetched feed response remains valid against current index claims after a peer retracts a claim without a new feed read.
```

```text
Feed responses are point-in-time snapshots cached by the Bluesky client until refresh or next page request; retraction applies to all subsequent reads, not retroactively to already-delivered HTTP responses.
```

```text
Quint seed 0x48b State 10->11: Maya fetched [0, 4, 3] while Sam held cid 1; Sam then retracted cid 1 (cid 7) without a subsequent openFirstPage/openNextPage.
```

### Claims

#### C1

```text
Unattested, AppSigned, third-party, or self-retracted claims cannot enter build_feed_skeleton
```

```text
Unconsented or retracted developers leak into personalized or cold-start feeds (Core-1 / D-5 violation)
```

appview\_domain\:\:feed\:\:EligibleSelfClaims

```text
Slice of IndexedClaim rows read from index.duckdb
```

EligibleSelfClaims\:\:from\_indexed\(\&\[IndexedClaim\]\)

appview\_domain\:\:feed\:\:build\_feed\_skeleton

```text
GET /xrpc/app.bsky.feed.getFeedSkeleton returns only posts from authors in EligibleSelfClaims (plus onboarding_post on cold-start page 1)
```

```text
Direct SQL mutation of index.duckdb forging provenance='self-attested' and verified_against=author_did; mitigated by ingest_repo_record gate and read-only FeedIndexReadPort
```

#### C2

```text
Malformed cursors and out-of-range limits cannot reach pagination arithmetic
```

```text
Silent truncation, infinite pagination loop, or panic on untrusted query parameters
```

appview\_domain\:\:feed\:\:FeedCursor

```text
Raw HTTP query parameters cursor and limit
```

FeedCursor\:\:parse\(\&str\) and FeedLimit\:\:try\_new\(u32\)

appview\_domain\:\:feed\:\:build\_feed\_skeleton

```text
HTTP 400 InvalidRequest JSON error with zero feed items on malformed cursor or limit outside 1..=100
```

```text
None on typed Rust paths; serde/HTTP boundary always routes through parse/try_new
```

### States

Admitted

```text
Authenticated viewer with >=1 active self-attested claim: personalized feed of peers' newest-first posts excluding own posts
```

appview\_domain\:\:feed

Admitted

```text
Unauthenticated or zero-claim viewer: cold-start fallback of active self-attested developers' newest-first posts plus single onboarding post on page 1
```

appview\_domain\:\:feed

Excluded

```text
AppSigned claims, third-party claims (author != repo DID), private/unsigned suggestions, soft-retracted claims, viewer's own posts in personalized mode, duplicate posts across pages, or non-empty items alongside an error
```

appview\_domain\:\:feed

Unknown

```text
Remote Bluesky post deleted on author PDS after indexing before AppView hydration; Bluesky AppView skips deleted URIs during hydration
```

openlore\_indexer

### Models

Quint

\/Users\/jeffbailey\/\.cache\/nwdes\/bluesky\-philosophy\-feed\/design\-verify\/feed\_generator\.qnt

##### Properties

invSelfAttestedOnly

Invariant

```text
Every non-onboarding item returned on a feed read belongs to a developer with >=1 active non-retracted SelfAttested claim
```

eligible\_self\_attested\_claims

crates\/appview\-domain\/src\/feed\.rs\:1

invPersonalizedMatchAndNoSelf

Invariant

```text
On a personalized read, no post is authored by viewer and every author shares >=1 active self-attested philosophy with viewer
```

build\_feed\_skeleton

crates\/appview\-domain\/src\/feed\.rs\:1

invErrorHasZeroItems

Invariant

```text
Error responses always carry zero items and no cursor
```

dispatch\_feed

crates\/adapter\-xrpc\-query\-server\/src\/feed\.rs\:1

invNewestFirstNoPageDuplicates

Invariant

```text
Returned post items are strictly newest-first (ts DESC, uri DESC) with no duplicates within a page
```

build\_feed\_skeleton

crates\/appview\-domain\/src\/feed\.rs\:1

invOnboardingAtMostOnce

Invariant

```text
Onboarding post appears at most once on page 1 and never duplicates
```

build\_feed\_skeleton

crates\/appview\-domain\/src\/feed\.rs\:1

invCrossPageNoDuplicates

Invariant

```text
Sequential pagination across pages never repeats any already-seen item including onboarding
```

build\_feed\_skeleton

crates\/appview\-domain\/src\/feed\.rs\:1

##### Atoms

State

indexedClaims

indexed\_claims

crates\/adapter\-index\-store\/src\/schema\.rs\:47

None.

State

indexedPosts

indexed\_bsky\_posts

crates\/adapter\-index\-store\/src\/schema\.rs\:91

None.

Action

isEligibleSelfClaim

eligible\_self\_attested\_claims

crates\/appview\-domain\/src\/feed\.rs\:1

```text
pure single-step filter over snapshot
```

Action

buildFeedSkeleton

build\_feed\_skeleton

crates\/appview\-domain\/src\/feed\.rs\:1

```text
pure single-step snapshot query
```

State

seenInSession

model\-only

\/Users\/jeffbailey\/\.cache\/nwdes\/bluesky\-philosophy\-feed\/design\-verify\/feed\_generator\.qnt

None.

State

lastAction

model\-only

\/Users\/jeffbailey\/\.cache\/nwdes\/bluesky\-philosophy\-feed\/design\-verify\/feed\_generator\.qnt

None.

##### Assumptions

```text
Indexed claims and posts are read from a consistent point-in-time snapshot per HTTP request
```

```text
Posts are ordered deterministically by (indexed_at_ms DESC, post_uri DESC)
```

```text
Client passes back opaque cursor verbatim when requesting next page
```

##### Mutants

###### N1

```text
Drop provenance == self_attested check in isEligibleSelfClaim (seed 0x42)
```

###### Kills

invSelfAttestedOnly

###### N2

```text
Drop not(isSelfRetracted) check in isEligibleSelfClaim (seed 0x54d)
```

###### Kills

invSelfAttestedOnly

###### N3

```text
Drop p.author != viewer self-exclusion guard (seed 0xe5e)
```

###### Kills

invPersonalizedMatchAndNoSelf

###### N4

```text
Leak onboarding item in error response (seed 0x42)
```

###### Kills

invErrorHasZeroItems

###### N5

```text
Append new post at tail instead of newest-first head (seed 0x18dd)
```

###### Kills

invNewestFirstNoPageDuplicates

###### N6

```text
Emit onboarding post twice on cold-start page 1 (seed 0x42)
```

###### Kills

invOnboardingAtMostOnce

###### N7

```text
Use inclusive <= instead of strict < on cursor tie-breaker (seed 0x171)
```

###### Kills

invCrossPageNoDuplicates

### Closure

```text
Bluesky custom feed generator
```

Safety

Pass

DesignedNotBuilt

```text
Quint 0.33.1 5000x12 traces passed all 6 invariants with 7/7 mutant kills; Rust EligibleSelfClaims and FeedCursor enforce local invariants on typed paths.
```

##### Evidence

\/Users\/jeffbailey\/\.cache\/nwdes\/bluesky\-philosophy\-feed\/design\-verify\/evidence\.md

```text
Bluesky custom feed generator
```

Inhabitation

Pass

DesignedNotBuilt

```text
Quint traces witness personalized match, cold-start fallback, multi-page pagination, and error refusal states.
```

##### Evidence

\/Users\/jeffbailey\/\.cache\/nwdes\/bluesky\-philosophy\-feed\/design\-verify\/evidence\.md

```text
Bluesky custom feed generator
```

PublicReachability

Pass

DesignedNotBuilt

```text
All promises P1..P8 are observable via HTTP GET /.well-known/did.json, describeFeedGenerator, and getFeedSkeleton on XrpcQueryServer.
```

##### Evidence

\/Users\/jeffbailey\/\.cache\/nwdes\/bluesky\-philosophy\-feed\/design\-verify\/evidence\.md

```text
Bluesky custom feed generator
```

Liveness

Pass

DesignedNotBuilt

```text
No liveness claim: synchronous read-only snapshot query with no async retry loop, lock acquisition, or background progress obligation.
```

##### Evidence

\/Users\/jeffbailey\/\.cache\/nwdes\/bluesky\-philosophy\-feed\/design\-verify\/evidence\.md

### Risks

#### Y1

Stressor

```text
Bluesky AppView sends malformed/expired/forged Bearer JWT or omits Authorization header
```

```text
Self-attested-only invariant and zero-item error refusal
```

```text
Missing Authorization header degrades cleanly to cold-start fallback with onboarding post; invalid JWT returns HTTP 401 with zero items
```

```text
Treating forged JWT as authenticated viewer or returning unattested posts
```

```text
Read-only cold-start fallback and fail-closed 401 refusal survive untrusted auth input
```

openlore\_indexer\:\:feed\_handler

#### Y2

Stressor

```text
index.duckdb unreadable, poisoned, or exceeds 5s request timeout during getFeedSkeleton
```

```text
No false-empty 200 response and no unattested fallback leak
```

```text
HTTP 500 IndexUnavailable or 503 IndexBusy with Retry-After and zero items
```

```text
Returning HTTP 200 with empty feed or unattested posts when store fails
```

```text
Fail-closed HTTP error boundary preserves caller trust; store watchdog exits 2 for restart (ADR-080)
```

adapter\_xrpc\_query\_server\:\:feed

#### Y3

Stressor

```text
Peer PDS unreachable, slow, or returning malformed app.bsky.feed.post records during ingest pass
```

```text
Other authors' claims and posts continue indexing; previously indexed posts remain readable
```

```text
Per-DID skip logged under ADR-078 isolation; stale posts for unreachable DID until next pass
```

```text
Whole ingest pass aborting or indexing unverified/malformed post URIs
```

```text
Per-DID failure isolation and PostUri parser keep feed serving healthy authors
```

openlore\_indexer\:\:ingest\_pass

#### Y4

Stressor

```text
Second unseen stressor set: burst of equal-millisecond posts combined with mid-pagination soft-retraction of a peer's sole shared claim
```

```text
Strict newest-first order, zero duplicate posts across pages, and immediate exclusion of retracted peer on page 2+
```

```text
Already-fetched page 1 stays client-cached until refresh; page 2+ excludes retracted peer cleanly
```

```text
Duplicate posts on equal timestamps, cursor corruption, or retracted peer appearing on subsequent pages
```

```text
Deterministic (indexed_at_ms DESC, post_uri DESC) tie-breaker and fresh snapshot EligibleSelfClaims evaluation survive both concurrent mutations
```

appview\_domain\:\:feed

#### Y5

SinglePointOfFailure

```text
Single index.duckdb handle shared across serve HTTP queries and ingest passes
```

```text
Read-only feed handler cannot corrupt store; unusable store triggers exit 2 restart
```

```text
Temporary 500/503 during store restart
```

```text
Silent serving from a poisoned handle
```

```text
Read-only FeedIndexReadPort split and ADR-080 watchdog
```

openlore\_indexer\:\:run

#### Y6

Bypass

```text
Direct SQL write to index.duckdb inserting AppSigned or third-party row with forged provenance
```

```text
Pure EligibleSelfClaims::from_indexed re-checks provenance == SelfAttested, bare author == verified_against, and !is_self_retracted on every read
```

```text
None on normal indexer ingest path; defense-in-depth re-check on read
```

```text
Serving an author whose indexed row fails ADR-071 shape or is self-retracted
```

```text
Pure-core witness re-verification at read time
```

appview\_domain\:\:feed\:\:EligibleSelfClaims

### Architectural tests

#### T1

```text
feed_handler holds read-only FeedIndexReadPort only (no write/purge/signing ports), appview-domain stays pure with zero I/O deps, and axum remains banned
```

xtask\/src\/check\_arch\.rs

```text
limactl shell local-dev -- sh -c 'cd ~/openlore && cargo xtask check-arch'
```

### Contract tests

#### T2

```text
Real feed_handler + lexicon::bsky_feed output satisfies adapter_xrpc_query_server::feed HTTP wire contract for did.json, describeFeedGenerator, getFeedSkeleton, and XrpcErrorDto
```

ATProto app\.bsky\.feed\.getFeedSkeleton \+ describeFeedGenerator \+ did\:web document

crates\/openlore\-indexer\/src\/feed\_handler\.rs\:1

crates\/adapter\-xrpc\-query\-server\/src\/feed\.rs\:1

```text
Serialized JSON responses parse cleanly into ATProto Bluesky feed generator DTOs with valid post AT-URIs, optional cursor, and zero-item errors on 400/401/500
```

crates\/openlore\-indexer\/tests\/feed\_contract\.rs

```text
limactl shell local-dev -- sh -c 'cd ~/openlore && cargo test -p openlore-indexer --test feed_contract'
```

## Slices

### S1

#### Targets

crates\/lexicon\/src\/bsky\_feed\.rs

Create

```text
ATProto Bluesky Feed Generator wire DTOs and NSID constants.
```

crates\/lexicon\/src\/lib\.rs

Extend

```text
Export pub mod bsky_feed.
```

crates\/ports\/src\/feed\_index\.rs

Create

```text
Sync read-only FeedIndexReadPort, FeedPostStorePort, BskyPostListingPort, and FeedPostRow.
```

crates\/ports\/src\/feed\_auth\.rs

Create

```text
FeedAuthPort and FeedAuthError for Bluesky AppView service-auth JWT verification.
```

crates\/ports\/src\/lib\.rs

Extend

```text
Export feed_index and feed_auth modules.
```

crates\/appview\-domain\/src\/feed\.rs

Create

```text
Pure feed core: EligibleSelfClaims, FeedUri, PostUri, FeedCursor, FeedLimit, ViewerIdentity, build_feed_skeleton, describe_feed_generator, did_web_document.
```

crates\/appview\-domain\/src\/lib\.rs

Extend

```text
Export pub mod feed.
```

crates\/adapter\-index\-store\/src\/schema\.rs

Extend

```text
Forward-only migration v3 creating indexed_bsky_posts.
```

crates\/adapter\-index\-store\/src\/lib\.rs

Extend

```text
Implement FeedIndexReadPort and FeedPostStorePort on IndexStoreAdapter.
```

crates\/adapter\-index\-store\/src\/purge\.rs

Extend

```text
Remove purged author's rows from indexed_bsky_posts.
```

crates\/adapter\-atproto\-ingest\/src\/lib\.rs

Extend

```text
Implement BskyPostListingPort reusing SSRF-guarded listRecords.
```

crates\/adapter\-xrpc\-query\-server\/src\/feed\.rs

Create

```text
FeedRoute, FeedHttpRequest, FeedHandler, and transport-free dispatch_feed.
```

crates\/adapter\-xrpc\-query\-server\/src\/lib\.rs

Extend

```text
Add optional XrpcQueryServer::with_feed routing through FeedRoute.
```

crates\/openlore\-indexer\/src\/feed\_handler\.rs

Create

```text
Read-only feed HTTP handler wiring FeedIndexReadPort, FeedAuthPort, and appview_domain::feed.
```

crates\/openlore\-indexer\/src\/config\.rs

Extend

```text
Parse optional feed generator env vars in IndexerConfig.
```

crates\/openlore\-indexer\/src\/ingest\_pass\.rs

Extend

```text
Fetch and store recent app.bsky.feed.post records for active self-attested authors.
```

crates\/openlore\-indexer\/src\/run\.rs

Extend

```text
Wire FeedHandler onto XrpcQueryServer::with_feed when configured.
```

crates\/openlore\-indexer\/src\/lib\.rs

Extend

```text
Export pub mod feed_handler.
```

xtask\/src\/check\_arch\.rs

Extend

```text
Add feed_handler_read_only_and_self_attested_only structural check.
```

crates\/adapter\-atproto\-did\/src\/feed\_auth\.rs

Create

```text
ATProto service-auth JWT verifier implementing FeedAuthPort (ES256/ES256K).
```

crates\/adapter\-atproto\-did\/src\/lib\.rs

Extend

```text
Export feed_auth module and wire FeedAuthPort impl on AtProtoDidAdapter.
```

crates\/adapter\-atproto\-did\/Cargo\.toml

Extend

```text
Add base64 0.22, p256 0.13 (ecdsa), and k256 0.13 (ecdsa) dependencies.
```

crates\/openlore\-indexer\/Cargo\.toml

Extend

```text
Add openlore-test-support under [dev-dependencies] for feed_generator_acceptance.rs.
```

crates\/openlore\-indexer\/tests\/feed\_generator\_acceptance\.rs

#### Verification

```text
limactl shell local-dev -- sh -c 'cd ~/openlore && cargo test -p openlore-indexer --test feed_generator_acceptance s1_'
```

#### Supports

crates\/test\-support\/src\/fake\_bsky\_feed\.rs

#### Public oracle

```text
Start real XrpcQueryServer::with_feed over a real temp index.duckdb populated with Maya and Sam holding active ADR-071 SelfAttested claims for local-first and recent public Bluesky posts by Sam and Maya; issue HTTP GET /.well-known/did.json, GET /xrpc/app.bsky.feed.describeFeedGenerator, and authenticated (Maya JWT) GET /xrpc/app.bsky.feed.getFeedSkeleton?feed=<uri>.
```

```text
did.json advertises #bsky_fg BskyFeedGenerator service endpoint; describeFeedGenerator lists the single OpenLore feed URI; getFeedSkeleton returns HTTP 200 with Sam's recent public Bluesky posts ordered newest-first and excludes all of Maya's own posts.
```

```text
Missing or wrong #bsky_fg service in did.json, missing feed URI in describeFeedGenerator, any missing Sam post, wrong timestamp ordering, or any Maya post present in the returned feed skeleton.
```

##### Promises

P1

P4

#### Prefactoring

None.

#### Records

##### Decisions

```text
Walking skeleton wires full read-only feed path: Wire lexicon::bsky_feed, ports (FeedIndexReadPort, FeedPostStorePort, BskyPostListingPort, FeedAuthPort), pure appview_domain::feed, index.duckdb v3 indexed_bsky_posts, SSRF-guarded post listing, adapter-xrpc-query-server::feed, openlore-indexer::feed_handler, and xtask check-arch rule.
```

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
All S1 additions are additive new modules (feed.rs, bsky_feed.rs, feed_handler.rs) and separate traits (FeedIndexReadPort, FeedRoute) that leave existing IndexReadPort, PublicRoute, and Lambda untouched.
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

crates\/appview\-domain\/src\/feed\.rs

Extend

```text
Complete EligibleSelfClaims::from_indexed provenance/retraction enforcement and proptest suite.
```

crates\/adapter\-index\-store\/src\/lib\.rs

Extend

```text
Ensure FeedIndexReadPort::read_feed_snapshot reads indexed_claims (with references, provenance, verified_against) and indexed_bsky_posts under a single self.lock()? acquisition.
```

crates\/openlore\-indexer\/tests\/feed\_generator\_acceptance\.rs

#### Verification

```text
limactl shell local-dev -- sh -c 'cd ~/openlore && cargo test -p openlore-indexer --test feed_generator_acceptance s2_'
```

#### Supports

crates\/test\-support\/src\/fake\_bsky\_feed\.rs

#### Public oracle

```text
Seed real temp index.duckdb with Maya holding active self-attested memory-safety and local-first claims, Alex holding a public Bluesky post plus an AppSigned claim, a foreign-repo third-party claim, and zero active self-attested claims (plus unindexed private suggestion), and Sam holding an active self-attested local-first claim; query getFeedSkeleton (personalized and cold-start), then ingest Sam's same-author Retracts claim and query getFeedSkeleton again (refresh and next page).
```

```text
Alex never appears in either personalized or cold-start responses; Sam appears before retraction and stops appearing in all subsequent feed reads and pages after Sam's soft-retraction is ingested.
```

```text
Any post by Alex appearing in personalized or cold-start responses, or any post by Sam appearing in a feed read or subsequent page fetched after Sam's soft-retraction is ingested.
```

##### Promises

P2

P5

P6

#### Prefactoring

None.

#### Records

##### Decisions

```text
Enforce ADR-071 provenance and self-retraction in EligibleSelfClaims: EligibleSelfClaims::from_indexed requires provenance == PeerClaimProvenance::SelfAttested, bare author_did == verified_against, non-retraction assertion, and !claim_domain::is_self_retracted; adapter-index-store projects full references and provenance.
```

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
claim_domain::is_self_retracted is already hoisted and pure; S2 extends EligibleSelfClaims and read projection directly without restructuring existing code.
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

crates\/appview\-domain\/src\/feed\.rs

Extend

```text
Complete FeedCursor codec, cold-start onboarding pagination, FeedError refusals, and proptest suite.
```

crates\/adapter\-xrpc\-query\-server\/src\/feed\.rs

Extend

```text
Parse query params (feed, limit, cursor), validate Authorization header, and map FeedError/FeedAuthError to 400/401 JSON with 0 items.
```

crates\/openlore\-indexer\/src\/feed\_handler\.rs

Extend

```text
Wire unauthenticated/zero-claim cold-start fallback and structured error responses.
```

crates\/openlore\-indexer\/tests\/feed\_generator\_acceptance\.rs

#### Verification

```text
limactl shell local-dev -- sh -c 'cd ~/openlore && cargo test -p openlore-indexer --test feed_generator_acceptance s3_'
```

#### Supports

crates\/test\-support\/src\/fake\_bsky\_feed\.rs

#### Public oracle

```text
Page through >1 page of matching newest-first posts (including equal-timestamp posts) via GET /xrpc/app.bsky.feed.getFeedSkeleton with limit and returned cursor until end-of-feed; issue getFeedSkeleton logged-out (no Authorization header) and as a zero-claim authenticated user; issue getFeedSkeleton with a malformed cursor and with an unknown feed URI.
```

```text
Valid paging returns every matching post newest-first with zero duplicates and terminates with cursor absent; logged-out and zero-claim viewers receive cold-start fallback containing the configured onboarding post once on page 1 plus recent posts only from active self-attested developers; malformed cursor and unknown feed URI return HTTP 400 error JSON with zero feed items.
```

```text
Any duplicate or skipped post across pages, non-terminating cursor, missing or duplicated onboarding post, unattested developer in cold-start fallback, or HTTP 200 / non-empty feed items on unknown feed URI or malformed cursor.
```

##### Promises

P3

P7

P8

#### Prefactoring

None.

#### Records

##### Decisions

```text
Canonical FeedCursor, cold-start onboarding, and fail-closed errors: FeedCursor::AfterOnboarding and FeedCursor::AtPost(ms, uri) guarantee lossless limit=1..=100 pagination without duplicates; cold-start injects onboarding_post once on page 1; unknown feed URI, malformed cursor, invalid limit, and invalid JWT return 400/401 JSON with 0 items.
```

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
FeedCursor, cold-start onboarding, and HTTP error mapping extend S1/S2 feed modules additively with no existing callers to refactor.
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

- 001 In\-place Bluesky Custom Feed Generator inside openlore\-indexer — Proposed
