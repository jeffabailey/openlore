# Product brief: github\-proof\-social\-accounts

## Request

```text
Change how a GitHub profile proves a DID for identity verification: replace the DID-in-bio proof with the GitHub profile social accounts Bluesky link, resolved from handle to DID through public atproto resolution; keep the bio DID token as an accepted zero-cost fallback source during migration. The proof must stay re-checkable by any federated reader from public data.
```

## Work

M

```text
A GitHub user proves their DID by adding their Bluesky profile link to GitHub social accounts, with no raw DID in the bio
```

### Rework

None.

## Promises

### P1

Outcome

```text
A GitHub account whose profile social accounts hold a Bluesky link that resolves to the signed-in DID verifies that DID, with no DID in the bio.
```

### P2

Outcome

```text
A DID that appears as an exact token in the GitHub bio still verifies, as the fallback source during migration.
```

### P3

Outcome

```text
When neither the social accounts nor the bio proves the DID, verification refuses and the verdict names what was found.
```

### P4

Outcome

```text
Any reader can re-check the proof from public endpoints and public atproto resolution, without the signer's token.
```

## Scope

```text
Person identity proof source: GitHub social accounts Bluesky link resolved to the DID, with the bio token as fallback, across the CLI verify path and the review-app gate.
```

```text
Repo authority proofs (ADR-087 .github/openlore-authority file) stay unchanged.
```

```text
Retiring the bio fallback: deferred to a later Request.
```

```text
Per-user GitHub OAuth and any indexer GitHub capability remain out.
```

## Decisions

None.

## Journey

None.

## Slices

### S1

```text
The GitHub-DID proof verdict accepts a Bluesky social-accounts link resolved to the DID, falls back to the bio token, and refuses fail-closed naming what it found
```

#### Promises

P1

P2

P3

P4

#### Depends on

None.

#### Slice work

None.
