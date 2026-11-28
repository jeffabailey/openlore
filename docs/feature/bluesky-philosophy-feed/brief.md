# Product brief: bluesky\-philosophy\-feed

## Request

```text
Deliver a Bluesky Custom Feed Generator for OpenLore (J-010 Request 1) so developers who have published self-attested philosophy claims can find and follow developers on Bluesky who share their philosophies inside the Bluesky app, without leaving their social habitat and with only self-attested published claims feeding the feed.
```

## Work

L

```text
Find developers on Bluesky who share my philosophies via a Bluesky custom feed backed only by self-attested published claims
```

### Rework

None.

## Promises

### P1

Outcome

```text
A developer on Bluesky who has published active ADR-071 self-attested philosophy claims can open the single OpenLore personalized custom feed inside the Bluesky app and see recent public Bluesky posts (newest-first, excluding their own posts) from other developers who share at least one active self-attested philosophy, so they can follow those developers without leaving Bluesky.
```

### P2

Outcome

```text
Only active, published, ADR-071 self-attested philosophy claims (author equals repo DID, not soft-retracted) feed the custom feed; third-party claims, CLI app-signed claims, unsigned or private review-app suggestions, and soft-retracted claims never cause a developer to appear in either the personalized feed or the cold-start fallback.
```

### P3

Outcome

```text
A Bluesky user can page through the custom feed newest-first without duplicates or errors, sees a non-personalized fallback of recent posts from developers with active self-attested claims plus an onboarding post when logged out or holding zero active self-attested claims, and receives a clean empty-item error on an unknown feed URI or malformed cursor.
```

### P4

Scenario

```text
Developer sees recent posts from peers who share a self-attested philosophy inside Bluesky
```

```text
Developer Maya has published an active self-attested philosophy claim for local-first, developer Sam has also published an active self-attested philosophy claim for local-first and published recent public Bluesky posts, and Maya has also published a Bluesky post.
```

```text
Maya opens the OpenLore philosophy custom feed inside the Bluesky app.
```

```text
Maya sees Sam's recent public Bluesky posts ordered newest-first so Maya can open Sam's profile and follow Sam without leaving Bluesky, and Maya's own posts are excluded.
```

### P5

Scenario

```text
Third-party and unpublished claims never place a developer into the feed
```

```text
Developer Maya has published an active self-attested claim for memory-safety, and developer Alex has a public Bluesky post plus a third-party claim for local-first and a private review-app suggestion for memory-safety, but zero active self-attested published claims.
```

```text
Maya opens the OpenLore philosophy custom feed inside the Bluesky app (personalized or cold-start).
```

```text
Alex does not appear in Maya's feed.
```

### P6

Scenario

```text
Developer who soft-retracts their only shared philosophy claim stops matching subsequent feed reads
```

```text
Developer Sam previously shared only the philosophy local-first with Maya via a self-attested claim, and Sam later soft-retracts that claim.
```

```text
Maya refreshes the OpenLore philosophy custom feed or requests a subsequent page after the retraction is ingested.
```

```text
Sam no longer appears in subsequent feed responses based on the retracted claim (while any page Maya already fetched remains client-cached only until refresh).
```

### P7

Scenario

```text
Logged-out or zero-claim viewer sees non-personalized fallback of self-attested developers plus onboarding
```

```text
A Bluesky user is logged out or has zero active published self-attested philosophy claims, while developer Sam has an active self-attested claim and a public post and developer Alex has zero self-attested claims.
```

```text
The user opens the OpenLore philosophy custom feed inside the Bluesky app.
```

```text
The feed returns a non-personalized fallback showing recent posts from developers with active self-attested claims (such as Sam) plus an onboarding post explaining how to publish self-attested claims via OpenLore, and never includes unattested developers (such as Alex).
```

### P8

Scenario

```text
Paging through the feed handles end-of-feed and invalid requests cleanly
```

```text
Developer Maya has more matching newest-first posts than fit on one page, or a client sends a malformed cursor or an unknown feed URI.
```

```text
The Bluesky app requests the next page with the returned cursor, or sends a malformed cursor or unknown feed URI.
```

```text
Valid paging advances newest-first without repeating already-seen items and stops cleanly at the end; a malformed cursor or unknown feed URI is refused with a clear error and zero feed items.
```

## Scope

```text
A single personalized Bluesky Custom Feed Generator ('Developers who share my philosophies') for OpenLore inside the Bluesky app (J-010 Request 1).
```

```text
Matching viewing developers to other Bluesky developers strictly via active, published, ADR-071 self-attested philosophy claims (author equals repo DID, not soft-retracted).
```

```text
Serving recent public Bluesky posts from matching developers ordered newest-first, excluding the viewer's own posts, so viewers can follow peers inside Bluesky.
```

```text
Excluding third-party claims, CLI app-signed claims, unsigned or private review-app suggestions, and soft-retracted claims from both personalized and fallback feeds.
```

```text
Stable newest-first pagination, non-personalized cold-start fallback (recent posts from active self-attested developers plus an onboarding post) for logged-out or zero-claim viewers, and clean empty-item errors for unknown feed URIs or malformed cursors.
```

```text
Bluesky Labeler and profile philosophy badges (second half of J-010; deferred to a separate request).
```

```text
Per-philosophy topic feeds (v1 ships one personalized feed only per D-3).
```

```text
Authoring, approving, editing, or retracting philosophy claims inside Bluesky (stays in the J-009 review app and J-001 CLI; the feed generator is strictly read-only).
```

```text
Third-party claims, CLI app-signed claims (per D-5), unsigned candidates, private pending or declined review-app suggestions, or unverified claims feeding the feed.
```

```text
Network-wide consensus scores or opaque ML ranking (OpenLore forbids faceless consensus views and opaque ML scoring).
```

## Decisions

```text
[Core-1] Self-attested trust invariant: Only active, published, self-attested philosophy claims may feed the Bluesky custom feed; third-party claims, unsigned or private suggestions, and soft-retracted claims are strictly excluded (from Request and J-010 anxiety).
```

#### Status

Confirmed


```text
[Core-2] Feed generator only: Scope of J-010 Request 1 is the Bluesky Custom Feed Generator only; Bluesky labeler and profile philosophy badges remain out of scope (from Request).
```

#### Status

Confirmed


```text
[D-1] Post content in feed (human confirmed Option A): Show recent public Bluesky posts from developers who share at least one active self-attested philosophy with the viewer.
```

#### Status

Confirmed


```text
[D-2] Cold-start and unauthenticated viewer (human confirmed Option A): For logged-out or zero-claim viewers, show a non-personalized fallback of recent posts from developers with active self-attested claims plus an onboarding post explaining how to publish claims via OpenLore (unattested developers never appear).
```

#### Status

Confirmed


```text
[D-3] Feed granularity (human confirmed Option A): Ship a single personalized feed in v1 ('Developers who share my philosophies'); no per-philosophy topic feeds in v1.
```

#### Status

Confirmed


```text
[D-4] Ordering and self-exclusion (human confirmed Option A): Exclude the viewer's own posts from the personalized feed and order matching posts chronological newest-first.
```

#### Status

Confirmed


```text
[D-5] Self-attested provenance boundary (human confirmed Option A): Accept strictly ADR-071 SelfAttested published claims (author equals repo DID, active/non-retracted); exclude CLI AppSigned claims.
```

#### Status

Confirmed


```text
[Q-1] Bounded Quint scenario exploration completed (quint 0.33.1; model feed.qnt sha256 3e4858104c6419e1ef3f4f750b4d88fd9ce194a7febf36a2b9926ac77219b441; renderer render.py sha256 a30cddfa77541602b4c2e2915cde432838c69d85e11ab7989f7ea59fb70de859; command: quint run feed.qnt --seed 0x42 --max-steps 8 --max-samples 500 --n-traces 2 --invariants invAll --witnesses witnessPersonalizedMatch witnessColdStart witnessErrorRefused witnessPaginated; exit 0). 500 bounded traces (min=9, max=9) passed invNoUnattestedLeak, invNoSelfInPersonalized, invErrorHasNoItems with 0 violations; all 4 witnesses reached (14, 383, 487, 21 of 500). Trace-derived behavior integrated: unattested developers never leak in personalized or cold-start responses; invalid_cursor/unknown_feed always return 0 items; soft-retraction removes the peer from all subsequent feed reads/pages while an already-fetched page remains client-cached until refresh. Per-value relevance: S1, S2, S3 all Quint-relevant due to self-exclusion, provenance/retraction, and cold-start/cursor sad paths.
```

#### Status

Confirmed


## Journey

```text
Developer who has published active ADR-071 self-attested philosophy claims (J-009) opens the OpenLore personalized custom feed inside the Bluesky app.
```

```text
Familiar habit — stays inside Bluesky social habitat (from J-010).
```

```text
Developer browses recent public Bluesky posts (newest-first, excluding own posts) from other Bluesky developers who share at least one active self-attested philosophy.
```

```text
Reassured that only consented, self-attested published claims drive the feed, not a judgment or blacklist mechanism (from J-010).
```

```text
Developer taps a matching developer's Bluesky profile and follows them inside Bluesky.
```

```text
Not supplied.
```

```text
If a peer soft-retracts their only shared claim, subsequent feed refreshes/pages exclude them; if a logged-out or zero-claim visitor opens the feed, they see the non-personalized self-attested fallback plus an onboarding post.
```

```text
Not supplied.
```

## Slices

### S1

```text
A Bluesky developer with an active published ADR-071 self-attested philosophy claim opens the single OpenLore personalized custom feed in Bluesky and sees recent public Bluesky posts (newest-first, excluding own posts) from other developers who share at least one active self-attested philosophy, with feed discovery metadata served end-to-end.
```

#### Promises

P1

P4

#### Depends on

None.

#### Slice work

M

```text
Walking skeleton: end-to-end Bluesky custom feed matching a developer's active self-attested philosophy claims to peers' recent public Bluesky posts inside Bluesky.
```

##### Rework

None.

### S2

```text
Only active published ADR-071 self-attested philosophy claims (author equals repo DID, not soft-retracted) feed the custom feed; third-party claims, CLI app-signed claims, unsigned or private review-app suggestions, and soft-retracted claims are strictly excluded from all subsequent personalized and fallback feed reads.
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
Enforces the ADR-071 self-attested-only and soft-retraction-honoring trust invariant across personalized and fallback reads.
```

##### Rework

None.

### S3

```text
A Bluesky user pages newest-first through the custom feed without duplicates; logged-out or zero-claim viewers receive a non-personalized fallback of recent posts from active self-attested developers plus an onboarding post; malformed cursors and unknown feed URIs return clean empty-item errors.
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
Makes the Bluesky custom feed dependable under pagination, cold-start fallback, and invalid-request edge cases.
```

##### Rework

None.
