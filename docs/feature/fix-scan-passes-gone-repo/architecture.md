# Architecture brief: fix\-scan\-passes\-gone\-repo

## Paradigm

functional

## Shared records

None.

## Slices

### S1

#### Targets

tests\/acceptance\/review\_app\_scan\_passes\_gone\_repo\.rs

Create

None.

crates\/openlore\-review\-app\/src\/scan\.rs

Extend

None.

crates\/adapter\-review\-store\/src\/scan\_runs\.rs

Extend

None.

crates\/review\-ports\/src\/lib\.rs

Extend

None.

crates\/review\-domain\/src\/repo\_scope\/plan\.rs

Extend

None.

crates\/review\-domain\/src\/repo\_scope\/resume\.rs

Extend

None.

crates\/review\-domain\/src\/views\/queue\.rs

Extend

None.

crates\/openlore\-review\-app\/src\/wiring\.rs

Extend

None.

crates\/openlore\-review\-app\/Cargo\.toml

Extend

None.

tests\/acceptance\/review\_app\_scan\_passes\_gone\_repo\.rs

#### Verification

```text
cargo test -p openlore-review-app --test review_app_scan_passes_gone_repo
```

#### Supports

None.

None.

None.

#### Public oracle

```text
The owner imports public repos A, B and C in that order, GitHub then answers that B is missing or not public, and the owner scans, or resumes a run that already stopped at B
```

```text
A and C are read, the run ends completed, the queue says without a name that a repo she imported is no longer public or was removed and that she can remove it on Choose repos, and her pending suggestions are unchanged
```

```text
The run ends interrupted, C is never read, Resume stops at B again, the page or a log line names B, or a pending suggestion about B is withdrawn
```

##### Promises

P1

P2

P3

P4

P5

P6

#### Prefactoring

None.

#### Records

None.

## ADRs

None.
