# Acceptance brief: bluesky\-philosophy\-feed

## Slices

### S1

##### Covers

P1

P4

```text
Developer Maya and developer Sam each hold an active self-attested philosophy claim for local-first, developer Jordan holds an active self-attested philosophy claim for memory-safety only, and all three have recent public Bluesky posts (including a newer post by Maya and a recent post by Jordan); Maya opens the OpenLore feed discovery endpoints and requests the personalized feed skeleton.
```

```text
The service DID document advertises the feed generator endpoint, feed discovery lists only the single OpenLore feed, and the feed skeleton returns only Sam's recent public Bluesky posts ordered newest-first while excluding both Maya's own posts and Jordan's posts from a non-overlapping philosophy.
```

```text
Maya discovers the single OpenLore custom feed in Bluesky and sees only Sam's recent public Bluesky posts newest-first without seeing her own posts or posts from attested developers who share zero philosophies with her, so she can follow matching peers inside Bluesky.
```

##### Disposition

Tested

crates\/openlore\-indexer\/tests\/feed\_generator\_acceptance\.rs\:\:s1\_developer\_sees\_matching\_peer\_posts\_newest\_first\_excluding\_own\_with\_discovery\_metadata

```text
A feed generator matches philosophies and excludes self and non-overlapping attested peers while accepting a test bearer token instead of verifying live ES256/ES256K signatures, or does not yet exclude non-self-attested and soft-retracted claims (covered in later slices).
```

###### Obligations


##### Covers

P1

```text
A client requests the feed skeleton with an unknown feed identifier, a malformed pagination cursor, an out-of-range page limit of zero or one hundred one, or an invalid or expired authorization token.
```

```text
Each invalid request is refused with a client or authentication error carrying zero feed items and no pagination cursor.
```

```text
Malformed or unauthorized requests fail cleanly without leaking feed items or broken cursors.
```

##### Disposition

Tested

crates\/openlore\-indexer\/tests\/feed\_generator\_acceptance\.rs\:\:s1\_invalid\_feed\_requests\_are\_refused\_with\_zero\_items

```text
A server rejects the six concrete invalid requests with matching error codes and zero items but fails to reject other malformed cursor shapes or other out-of-range limits (covered by pure-core property tests).
```

###### Obligations





##### Covers

P1

P4

```text
Generated collections of mixed self-attested, app-signed, foreign-repo, and retracted claims, public posts with equal timestamps, pagination cursors, and page limits are evaluated across the pure feed core.
```

```text
Only active self-attested authors ever appear, personalized feeds strictly exclude the viewer and sort newest-first, valid cursors round-trip while malformed cursors fail, and multi-page walks visit every matching post once.
```

```text
Every combination of claims, posts, and page sizes preserves self-attested trust, newest-first ordering, and duplicate-free paging.
```

##### Disposition

NotTested

```text
Broad property tests for L1/F139, L2/F145, L3/F151, and L4/F156 target crates/appview-domain/src/feed.rs, which is a craft Create target absent on the unchanged baseline and outside the acceptance designer write set.
```

nw\-functional\-software\-crafter

##### Covers

P1

```text
The workspace architectural checker inspects the feed handler and pure domain dependencies.
```

```text
The feed handler holds only read-only index access with no write, purge, or signing handles, the pure feed core has zero input-output dependencies, and forbidden web frameworks remain absent.
```

```text
The feed generator remains strictly read-only and cannot modify or sign claims.
```

##### Disposition

NotTested

```text
Architectural rule T1 lives in xtask/src/check_arch.rs, which is a declared craft production target outside the acceptance designer write set.
```

nw\-functional\-software\-crafter

##### Covers

P1

P4

```text
Real feed handler output is serialized and parsed against the Bluesky feed generator wire contract for discovery, feed skeleton, and error responses.
```

```text
All discovery, feed skeleton, and error payloads parse cleanly with valid post identifiers, optional cursors, and zero items on errors.
```

```text
Bluesky clients parse OpenLore discovery, feed, and error responses without schema mismatches.
```

##### Disposition

NotTested

```text
Contract test T2 targets crates/openlore-indexer/tests/feed_contract.rs and requires craft Create targets lexicon::bsky_feed and openlore_indexer::feed_handler, outside the acceptance designer S1 write set.
```

nw\-functional\-software\-crafter

### S2

##### Covers

P2

P5

```text
An authenticated developer with active self-attested philosophy claims, a logged-out visitor, and a zero-claim authenticated developer open the custom feed while another developer has a newer public post backed only by an app-signed claim, a foreign-repo third-party claim, and an unindexed private suggestion.
```

```text
Personalized and cold-start feed responses return only posts from developers holding active self-attested claims in newest-first order and strictly exclude the developer without active self-attested claims.
```

```text
Opening the personalized or cold-start feed never displays a developer whose only claims are app-signed, third-party, or unpublished private suggestions.
```

##### Disposition

Tested

crates\/openlore\-indexer\/tests\/feed\_generator\_acceptance\.rs\:\:s2\_third\_party\_app\_signed\_and\_unpublished\_claims\_never\_place\_developer\_in\_feed

```text
A fragment-qualified author identifier or a soft-retracted claim were mistakenly admitted (falsified separately by the domain property test and the soft-retraction scenario).
```

###### Obligations



##### Covers

P2

P6

```text
A developer opens page one of the custom feed while a peer shares a sole self-attested philosophy, a third party attempts to retract that peer's claim, then the peer publishes a same-author soft-retraction, and the viewer requests page two with the prior cursor, refreshes from the top, and opens cold-start.
```

```text
The peer remains visible after the third-party retraction attempt, is excluded cleanly on page two alongside equal-millisecond posts with zero duplicates, is excluded on refresh, and is excluded from cold-start fallback after the peer's own soft-retraction.
```

```text
Soft-retracting a sole shared philosophy claim removes that peer from all subsequent personalized refreshes, next pages, and cold-start reads, while third-party retractions cannot silence them.
```

##### Disposition

Tested

crates\/openlore\-indexer\/tests\/feed\_generator\_acceptance\.rs\:\:s2\_soft\_retracted\_sole\_shared\_claim\_excludes\_peer\_from\_subsequent\_reads\_and\_pages

```text
A peer holding two distinct active self-attested claims who retracts only one were mistakenly excluded (falsified by the domain property test over arbitrary claim sets).
```

###### Obligations





##### Covers

P2

P5

P6

```text
Generated sets of mixed self-attested, app-signed, foreign-repo, fragment-qualified, and retracted claims with public posts are evaluated for authenticated and unauthenticated viewers.
```

```text
Every non-onboarding post returned belongs to an author in the independently computed active self-attested author set.
```

```text
No combination of app-signed, third-party, or self-retracted claims can admit an unattested developer into any feed response.
```

##### Disposition

Tested

crates\/appview\-domain\/src\/feed\.rs\:\:feed\:\:tests\:\:l1\_self\_attested\_only\_trust\_invariant

```text
The database snapshot adapter dropped provenance or retraction reference columns before reaching the pure core (falsified by the real-database HTTP acceptance scenarios).
```

###### Obligations



##### Covers

P2

```text
Generated claim sets, public posts including viewer own posts and equal-millisecond ties, and authenticated viewers are queried for personalized feeds.
```

```text
Every returned post excludes the viewer's own posts, matches at least one shared active self-attested philosophy, and follows strict newest-first order.
```

```text
Personalized feeds always show only matching peers' posts in strict newest-first order and never include the viewer's own posts.
```

##### Disposition

Tested

crates\/appview\-domain\/src\/feed\.rs\:\:feed\:\:tests\:\:l2\_personalized\_match\_self\_exclusion\_and\_newest\_first

```text
HTTP query routing failed to pass the verified viewer identity from the bearer token (falsified by the HTTP acceptance scenarios).
```

###### Obligations



##### Covers

P6

```text
Generated valid pagination cursors are encoded and parsed back, and arbitrary strings are passed to cursor parsing.
```

```text
Every valid cursor round-trips identically and every non-canonical string is rejected as an invalid cursor.
```

```text
Valid pagination cursors never corrupt across pages and malformed cursors are always refused.
```

##### Disposition

Tested

crates\/appview\-domain\/src\/feed\.rs\:\:feed\:\:tests\:\:l3\_feed\_cursor\_round\_trip

```text
HTTP query decoding failed to reject malformed cursors with an empty-item error (falsified by the invalid-request refusal acceptance scenario and l3_malformed_cursor_is_refused).
```

###### Obligations



##### Covers

P6

```text
Generated claim and post snapshots are walked page by page from the start until no cursor remains across all valid page limits for personalized and cold-start viewers.
```

```text
Concatenated pages match the full single-shot stream with zero duplicates, zero skipped posts, clean termination, and the onboarding post once at index zero in cold-start.
```

```text
Paging through the custom feed from start to end never repeats or drops posts and stops cleanly at the end.
```

##### Disposition

Tested

crates\/appview\-domain\/src\/feed\.rs\:\:feed\:\:tests\:\:l4\_pagination\_completeness\_and\_non\_duplication

```text
A live retraction arriving between page one and page two leaked a retracted peer on page two (falsified by the mid-pagination soft-retraction HTTP acceptance scenario).
```

###### Obligations



##### Covers

P2

```text
Requests carrying an unknown feed identifier, a malformed cursor, an out-of-range page limit, or an invalid or expired authorization token are sent to the feed endpoint.
```

```text
Each invalid request is refused with the expected client or authentication error status, zero feed items, and no cursor.
```

```text
Invalid or unauthorized feed requests fail closed with a clear error and never leak feed items.
```

##### Disposition

Tested

crates\/openlore\-indexer\/tests\/feed\_generator\_acceptance\.rs\:\:s1\_invalid\_feed\_requests\_are\_refused\_with\_zero\_items

```text
An unreadable database returned an empty success response instead of a server error (falsified by the feed wire contract test).
```

###### Obligations





##### Covers

P2

```text
Workspace architectural check inspects feed handler dependencies, pure domain crate dependencies, and banned HTTP frameworks.
```

```text
The feed handler depends only on read-only index reads with no write or signing ports, the pure domain crate has zero I/O dependencies, and banned frameworks remain absent.
```

```text
The feed generator remains strictly read-only and structurally isolated from write or signing capabilities.
```

##### Disposition

Tested

xtask\/src\/check\_arch\.rs\:\:check\-arch

```text
A read-only query inside the index adapter filtered out retraction references at SQL time (falsified by the real-database soft-retraction acceptance scenario).
```

###### Obligations


##### Covers

P2

```text
Real feed handler and wire serialization output are exercised through the HTTP feed dispatcher for discovery metadata, feed skeleton responses, and error responses.
```

```text
All responses deserialize cleanly into the expected Bluesky feed generator wire shapes with valid post identifiers, optional cursor, and zero-item error payloads.
```

```text
The Bluesky client receives well-formed discovery, skeleton, and error payloads on every feed request.
```

##### Disposition

Tested

crates\/openlore\-indexer\/tests\/feed\_contract\.rs\:\:t2\_feed\_wire\_contract\_discovery\_skeleton\_and\_errors

```text
Real TCP HTTP framing failed over loopback sockets (falsified by the real-server HTTP acceptance scenarios).
```

###### Obligations


## Expectations

### Rows

#### E1

##### Promises

P1

P4

```text
When a signed-in Bluesky developer with at least one active published ADR-071 self-attested philosophy claim opens the single OpenLore custom feed, the feed returns recent public Bluesky posts from other developers who share at least one active self-attested philosophy, ordered newest-first, excludes the viewer's own posts, and resolves to real Bluesky post URIs so the viewer can open a peer's profile and follow them without leaving Bluesky.
```

```text
Automated feed-skeleton or fixture tests may verify post URI ordering and self-exclusion without observing that returned URIs actually hydrate and render as followable profiles inside the Bluesky app, how ties on identical timestamps break, or what exact recency window defines 'recent'.
```

None.

None.

None.

#### E2

##### Promises

P1

P4

```text
A signed-in developer with active published ADR-071 self-attested philosophy claims does not see posts from another developer whose active self-attested philosophy claims share zero philosophies with the viewer.
```

```text
P4 verifies a matching peer appears and self is excluded, while P5 verifies an unattested developer is excluded; an oracle without a non-overlapping attested peer could pass even if the personalized feed returned the unpersonalized fallback list.
```

None.

None.

None.

#### E3

##### Promises

P2

P5

```text
A developer who holds only third-party philosophy claims (author DID differs from repo DID), CLI app-signed claims, or unsigned or private review-app suggestions—and zero active published ADR-071 self-attested claims—never appears in either a personalized feed or the cold-start fallback feed.
```

```text
P5 exercises a third-party claim and a private review-app suggestion, leaving CLI app-signed claims (named in P2) and mixed-claim cases (a developer with an unrelated self-attested claim plus a third-party claim matching the viewer) potentially unverified.
```

None.

None.

None.

#### E4

##### Promises

P2

P6

```text
After a developer soft-retracts a self-attested philosophy claim and the retraction is ingested, subsequent feed refreshes and next-page requests no longer include that developer on the basis of the retracted claim in either personalized feeds or the cold-start fallback.
```

```text
Synchronous fixture tests may not observe real-world ingestion delay between retraction publication and feed disappearance, whether a developer retaining a second shared active claim remains included, or whether mid-pagination retraction causes cursor skips or errors.
```

None.

None.

None.

#### E5

##### Promises

P3

P7

```text
When a viewer opens the OpenLore custom feed while logged out or while signed in with zero active published ADR-071 self-attested philosophy claims, the feed returns a non-personalized newest-first fallback of recent public posts from developers with active self-attested claims plus an onboarding post explaining how to publish self-attested claims via OpenLore, and excludes unattested developers.
```

```text
An oracle checking only for a fallback post URI and an onboarding post URI may not verify that the onboarding post is public, readable, and explains how to publish claims via OpenLore, nor resolve the contract ambiguity of what a signed-in viewer with active claims but zero matching peers sees (empty feed vs. fallback).
```

None.

None.

None.

#### E6

##### Promises

P3

P8

```text
Paging through the OpenLore custom feed with each returned cursor advances newest-first across pages without repeating any already-seen post and stops cleanly at the end of the feed without errors.
```

```text
Static multi-page fixtures may not observe behavior when new posts arrive between page requests, when the total item count is an exact multiple of page size, or when paging through the cold-start fallback (ensuring the onboarding post is not duplicated on later pages).
```

None.

None.

None.

#### E7

##### Promises

P3

P8

```text
Requesting the custom feed with an unknown feed URI or a malformed cursor is refused with a clear error and zero feed items.
```

```text
Contract checks for an error status and empty item list may not verify that the error is a clear, client-safe Bluesky/XRPC error (not a generic 500), nor cover boundary inputs such as an empty-string cursor, stale cursor, or invalid viewer authorization header.
```

None.

None.

None.

## Charter

None.

## Examination

None.
