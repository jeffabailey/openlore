# ADR\-001 OpenLore Bluesky Labeler as Fifth Composition Root with Pure P\-256 DAG\-CBOR Core
Status: Accepted

## Context

```text
Delivering J-010 Request 2 requires serving /.well-known/did.json and cryptographically signed ATProto v1 DAG-CBOR labels via com.atproto.label.queryLabels driven solely by active ADR-071 self-attested philosophy claims and their soft-retractions. Core-3 and ADR-023 strictly forbid placing any signing key inside openlore-indexer or openlore-indexer-lambda.
```

## Decision

```text
Create a fifth composition root crates/openlore-labeler (hand-rolled hyper 1.x server) backed by a new pure functional core crates/labeler-domain (zero I/O) and a strictly read-only LabelClaimReadPort in crates/ports implemented by adapter-index-store. Sign ATProto v1 labels using P-256 deterministic RFC 6979 ECDSA with low-S normalization (p256 0.13) over SHA-256(DAG-CBOR) via ciborium 0.2, advertising the derived compressed public key as a Multikey (zDn..., multicodec 0x80 0x24) in /.well-known/did.json. Enforce pure-core and ADR-023 signing-boundary isolation in cargo xtask check-arch.
```

## Alternatives

```text
1) Embed labeler routes and signing key inside openlore-indexer: rejected because it violates Core-3 and ADR-023 signing-incapable indexer invariant. 2) Use K-256 (secp256k1) instead of P-256: rejected because p256 0.13 is already in Cargo.lock and audited in deny.toml while k256 would add a new crypto crate. 3) Emit one label per claim row: refuted because multiple claims for the same philosophy on different repos cause duplicate or contradictory labels.
```

## Consequences

```text
Positive: Preserves ADR-023 structurally in xtask check-arch, reuses 100% of existing Cargo.lock dependencies (zero new third-party crates), guarantees deterministic reproducible signatures from claim composed_at, and keeps all trust/retraction/pagination logic pure and property-testable. Negative: Adds two workspace crates (labeler-domain, openlore-labeler) and requires operators to provision a 32-byte P-256 labeler signing key for openlore-labeler.
```
