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
