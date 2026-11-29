# Data Fitness Review

**Target:** Whole repository (`/Users/jeffbailey/Projects/foss/leading/openlore`)
Config: fitness-config.toml
Effective weights: architecture=14 security=14 algorithms=10 data=10 performance=10 reliability=10 testing=10 accessibility=8 process=8 maintainability=6

## Summary

Overall fitness score: 7.2 / 10 (mean of Schema Design, Migration Safety, Data Integrity, Query Correctness, Data Modeling, Pipeline Quality) — Needs Attention

| Dimension | Score | Key Finding |
|-----------|-------|-------------|
| Schema Design | 6/10 | Strong typing and FKs in `openlore.duckdb` and `index.duckdb`, but `review-app.duckdb` defines zero FKs across 11 owner-scoped child tables |
| Migration Safety | 8/10 | Forward-only policy documented and enforced with startup probes and v1 backup; `review-app.duckdb` v1→v2 `ALTER TABLE` omits `IF NOT EXISTS` and `Fresh` bootstrap is non-transactional |
| Data Integrity | 7/10 | Atomic transactions, conditional inserts, and live startup probes; several enum/bounded columns added in later migrations lack `CHECK` constraints |
| Query Correctness | 7/10 | Parameterized queries and cycle-safe recursive CTEs throughout; `adapter-duckdb` contributor queries use unescaped `LIKE '<bare>%'` instead of `starts_with` |
| Data Modeling | 7/10 | Clean append-only history tables and anti-merging attribution; no expiry sweep for expired sessions/plans/scan runs and mixed `TIMESTAMP`/`TIMESTAMPTZ`/`BIGINT` time columns |
| Pipeline Quality | 8/10 | Idempotent CID/URI upserts, per-DID fault isolation, conditional S3 publish, and structured pass summaries; Bluesky post sync errors are logged to stderr only |

Documented policies credited: forward-only migrations (`docs/adrs/ADR-001-local-storage-duckdb.md`, `docs/adrs/ADR-025-network-index-duckdb-schema-anti-merging.md`, `docs/adrs/ADR-088-review-app-store-v2-accounts-by-github-id-repo-choices-imports-frozen-scan-plan.md`), intentional absence of FK on `peer_claims.author_did` (`crates/adapter-duckdb/src/schema_v3.rs:51-52`), DuckDB partial-index limitation (`crates/adapter-duckdb/src/schema_v3.rs:66-75`), two-transaction child-then-parent delete for DuckDB FK checks (`crates/adapter-duckdb/src/peer_storage.rs:656-685`, `crates/adapter-index-store/src/purge.rs:25-27`), and anti-merging author-attribution schema (`docs/adrs/ADR-025-network-index-duckdb-schema-anti-merging.md`).

## Detailed Findings

### Finding 1: Unescaped `LIKE '<bare>%'` contributor filter over-matches prefix-sharing DIDs and treats `%`/`_` as wildcards
- **Severity:** MEDIUM
- **Confidence:** 9/10
- **Dimension:** Query Correctness
- **Location:** `crates/adapter-duckdb/src/graph_query.rs:115`
- **Description:** Contributor filtering in `adapter-duckdb` matches `author_did` with `LIKE ?` bound to `format!("{}%", bare_did(&did.0))` in three places (`crates/adapter-duckdb/src/graph_query.rs:115-133`, `crates/adapter-duckdb/src/graph_query.rs:609-613`, and `crates/adapter-duckdb/src/store_read.rs:702-712`). Unlike `adapter-index-store` (which explicitly avoids `LIKE` in `crates/adapter-index-store/src/lib.rs:658-664` and `crates/adapter-index-store/src/purge.rs:39-42`), `adapter-duckdb` neither anchors the suffix on `#` nor escapes `LIKE` metacharacters.
- **Evidence:**
  ```rust
  // crates/adapter-duckdb/src/graph_query.rs:115-118, 131
  DimensionFilter::Contributor(_) => (
      "c.author_did LIKE ?".to_string(),
      "pc.author_did LIKE ?".to_string(),
  ),
  // ...
  DimensionFilter::Contributor(did) => vec![format!("{}%", bare_did(&did.0))],
  ```
- **Impact:** Querying a bare DID that is a prefix of another DID (e.g., `did:web:alice` vs `did:web:alice.example.com`) returns another author's claims in contributor lookups, graph traversals, and scoring feeds. Valid `did:web` characters such as `_` or percent-encoded ports (`%3A`) also act as SQL wildcards.
- **Remediation:** Replace `author_did LIKE ?` + `format!("{}%", bare)` in all three call sites with `author_did = ? OR starts_with(author_did, ? || '#')`, matching `crates/adapter-index-store/src/lib.rs:662`.

### Finding 2: No foreign key constraints on owner-scoped child tables in `review-app.duckdb`
- **Severity:** MEDIUM
- **Confidence:** 9/10
- **Dimension:** Schema Design
- **Location:** `crates/adapter-review-store/src/schema.rs:28`
- **Description:** None of the 11 owner-scoped child tables in `review-app.duckdb` (`github_links`, `suggestions`, `scan_runs`, `plans`, `oauth_sessions`, `web_sessions`, `github_accounts`, `repo_choices`, `imported_repos`, `scan_run_repos`) declare `FOREIGN KEY` constraints referencing `accounts(owner_did)` or parent composite keys such as `scan_runs(owner_did, run_id)` and `github_accounts(owner_did, github_user_id)`.
- **Evidence:**
  ```sql
  -- crates/adapter-review-store/src/schema.rs:138-145, 156-167
  CREATE TABLE IF NOT EXISTS repo_choices (
      owner_did VARCHAR NOT NULL,
      github_user_id BIGINT NOT NULL,
      repo_id BIGINT NOT NULL,
      ...
      PRIMARY KEY (owner_did, github_user_id, repo_id))
  -- (no REFERENCES accounts or github_accounts)
  ```
- **Impact:** Referential integrity relies solely on application-level `EXISTS` checks and manual multi-table `DELETE` sequences (`crates/adapter-review-store/src/purge.rs:14-27`, `crates/adapter-review-store/src/removal.rs:17-39`). Any future write path, migration backfill, or manual operation can leave orphaned child rows without database rejection.
- **Remediation:** Add `FOREIGN KEY (owner_did) REFERENCES accounts (owner_did)` on owner-scoped child tables and `FOREIGN KEY (owner_did, run_id) REFERENCES scan_runs (owner_did, run_id)` on `scan_run_repos` (leaving `suggestions.source_account_id` unconstrained where declined/published suggestions intentionally outlive account removal per ADR-088 §8).

### Finding 3: Missing `CHECK` constraints on bounded and enum-like columns in later migrations
- **Severity:** MEDIUM
- **Confidence:** 9/10
- **Dimension:** Data Integrity
- **Location:** `crates/adapter-review-store/src/schema.rs:42`
- **Description:** Several constrained columns omit database-level `CHECK` constraints despite equivalent constraints on sibling tables:
  - `suggestions.confidence_bp INTEGER NOT NULL` (`crates/adapter-review-store/src/schema.rs:42`) has no `CHECK (confidence_bp >= 0 AND confidence_bp <= 10000)`.
  - `suggestions.source_kind` and `suggestions.outside_default` (`crates/adapter-review-store/src/schema.rs:169-174`) have no `CHECK` constraint, whereas `scan_run_repos.source_kind` in the same migration (`schema.rs:162`) enforces `CHECK (source_kind IN ('account', 'imported'))`.
  - `peer_claims.provenance` (`crates/adapter-duckdb/src/schema_v6.rs:16-17`) and `indexed_claims.provenance` (`crates/adapter-index-store/src/schema.rs:87-88`) are nullable `VARCHAR DEFAULT 'app-signed'` without `NOT NULL` or `CHECK (provenance IN ('app-signed', 'self-attested'))`.
  - `imported_candidates.confidence DOUBLE NOT NULL` (`crates/adapter-duckdb/src/schema_v9.rs:29`) omits `CHECK (confidence >= 0.0 AND confidence <= 1.0)`.
- **Evidence:**
  ```sql
  -- crates/adapter-review-store/src/schema.rs:169, 174
  ALTER TABLE suggestions ADD COLUMN source_kind VARCHAR
  ALTER TABLE suggestions ADD COLUMN outside_default VARCHAR
  ```
- **Impact:** Out-of-range confidence values or invalid discriminator tokens can be persisted without DB rejection; readers silently drop unrecognized values (`crates/adapter-review-store/src/suggestions.rs:64-68`, `199`) or fall back via `COALESCE`.
- **Remediation:** Add `CHECK` constraints (and `NOT NULL` on `provenance` after backfill) in the next forward migration for each store.

### Finding 4: `review-app.duckdb` v1→v2 `ALTER TABLE` lacks `IF NOT EXISTS` and fresh v1 bootstrap runs outside a transaction
- **Severity:** MEDIUM
- **Confidence:** 9/10
- **Dimension:** Migration Safety
- **Location:** `crates/adapter-review-store/src/schema.rs:169`
- **Description:** The five `ALTER TABLE ... ADD COLUMN` statements in `V1_TO_V2` (`crates/adapter-review-store/src/schema.rs:169-175`) omit `IF NOT EXISTS`, unlike `adapter-duckdb` (`schema_v6.rs:17`) and `adapter-index-store` (`schema.rs:88`). Additionally, `SchemaVerdict::Fresh` in `crates/adapter-review-store/src/lib.rs:728-735` executes all 9 `V1_TABLES` DDL statements and `RECORD_SCHEMA_VERSION` outside a transaction, and `schema_version` (`schema.rs:17`) has no `PRIMARY KEY` on `version`.
- **Evidence:**
  ```rust
  // crates/adapter-review-store/src/lib.rs:728-735
  SchemaVerdict::Fresh => {
      for ddl in schema::V1_TABLES {
          conn.execute_batch(ddl).map_err(db_error)?;
      }
      conn.execute(schema::RECORD_SCHEMA_VERSION, [V1])
          .map_err(db_error)?;
      migrate_v1_to_v2(conn, fault)
  }
  ```
- **Impact:** Replaying `V1_TO_V2` against a partially altered schema fails instead of being idempotent, and a crash mid-`Fresh` initialization leaves partial unversioned tables on disk.
- **Remediation:** Use `ADD COLUMN IF NOT EXISTS` in `V1_TO_V2`, wrap the `Fresh` v1 creation + version insert in `in_transaction`, and add `PRIMARY KEY` to `schema_version(version)` for fresh databases.

### Finding 5: No cleanup/retention sweep for expired `web_sessions`, `plans`, `oauth_auth_requests`, or old `scan_runs`
- **Severity:** MEDIUM
- **Confidence:** 9/10
- **Dimension:** Data Modeling
- **Location:** `crates/adapter-review-store/src/expiry.rs:9`
- **Description:** `plans`, `oauth_auth_requests`, and `web_sessions` all store `expires_at TIMESTAMPTZ NOT NULL` (`crates/adapter-review-store/src/schema.rs:72-104`), and ADR-088 §8 specifies `expiry keeps the latest 2 runs per DID; purge removes all.` However, `expiry.rs` only deletes rows on explicit consumption (`take_plan`, `remove_auth_request`, `end_web_session`); there is no sweep deleting expired rows or pruning old `scan_runs`/`scan_run_repos`.
- **Evidence:**
  ```rust
  // crates/adapter-review-store/src/expiry.rs:9-16
  const REMOVE_AUTH_REQUEST: &str = "DELETE FROM oauth_auth_requests WHERE state = ?";
  const REMOVE_OAUTH_SESSION: &str = "DELETE FROM oauth_sessions WHERE owner_did = ?";
  const TAKE_PLAN: &str = "DELETE FROM plans WHERE owner_did = ? AND plan_id = ? AND kind = ? ...";
  const END_WEB_SESSION: &str = "DELETE FROM web_sessions WHERE session_hash = ? AND owner_did = ?";
  ```
- **Impact:** Abandoned OAuth flows, expired sessions, unconfirmed plans, and unbounded `scan_runs`/`scan_run_repos` history accumulate indefinitely in `review-app.duckdb` unless a user triggers full account purge.
- **Remediation:** Add a time/retention sweep in `expiry.rs` (`DELETE ... WHERE expires_at < now()` for ephemeral tables and keeping only the latest 2 `scan_runs` + their `scan_run_repos` per DID) and invoke it on startup and periodically.

### Finding 6: Inconsistent timestamp types across and within DuckDB stores (`TIMESTAMP`, `TIMESTAMPTZ`, and `BIGINT` epoch ms)
- **Severity:** MEDIUM
- **Confidence:** 8/10
- **Dimension:** Data Modeling
- **Location:** `crates/adapter-index-store/src/schema.rs:99`
- **Description:** Within `index.duckdb`, `indexed_claims.indexed_at` is `TIMESTAMP NOT NULL` (`crates/adapter-index-store/src/schema.rs:55`) while `indexed_bsky_posts.indexed_at` is `BIGINT NOT NULL` storing epoch milliseconds (`schema.rs:99`). Across stores, `openlore.duckdb` (`crates/adapter-duckdb/src/schema.rs:60-64`, `schema_v3..v9`) and `index.duckdb` use timezone-naive `TIMESTAMP`, whereas `review-app.duckdb` (`crates/adapter-review-store/src/schema.rs:25-26`) uses `TIMESTAMPTZ`.
- **Evidence:**
  ```sql
  -- crates/adapter-index-store/src/schema.rs:55 vs 99
  indexed_at          TIMESTAMP NOT NULL,
  -- ...
  indexed_at  BIGINT  NOT NULL,
  ```
- **Impact:** Mixing timezone-naive `TIMESTAMP` (populated by SQL `now()` alongside UTC-bound `DateTime<Utc>`) with `TIMESTAMPTZ` risks timezone drift on non-UTC hosts, and reusing the column name `indexed_at` for both `TIMESTAMP` and epoch-millisecond `BIGINT` in the same database invites unit-mismatch bugs.
- **Remediation:** Standardize new tables on `TIMESTAMPTZ`, document UTC session assumptions for legacy `TIMESTAMP` columns, and avoid naming integer epoch-ms columns identically to `TIMESTAMP` columns (e.g., `indexed_at_ms`).

### Finding 7: Bluesky post ingestion failures are logged to stderr only and omitted from structured pass telemetry
- **Severity:** MEDIUM
- **Confidence:** 8/10
- **Dimension:** Pipeline Quality
- **Location:** `crates/openlore-indexer/src/ingest_pass.rs:685`
- **Description:** In `sync_bsky_posts_for_author` (`crates/openlore-indexer/src/ingest_pass.rs:667-707`), `list_bsky_posts_from` errors, timeouts, and `feed_post_store.upsert_bsky_posts` database write failures are printed via `eprintln!` and discarded without updating `IngestTally`, `PassSummary`, or any structured JSON event.
- **Evidence:**
  ```rust
  // crates/openlore-indexer/src/ingest_pass.rs:686-693
  Ok(Ok(posts)) => {
      if let Err(err) = wiring.feed_post_store.upsert_bsky_posts(&posts) {
          eprintln!(
              "openlore-indexer: upsert bsky posts for {} failed: {err}",
              repo_did.0
          );
      }
  }
  ```
- **Impact:** Unlike claim ingestion (which emits structured `indexer.ingest.pass_summary` counts and treats store failures as fatal), a broken Bluesky post feed or failing `indexed_bsky_posts` write completes as an exit-0 pass with no signal in structured monitoring.
- **Remediation:** Track Bluesky post fetch/upsert counts and error counts in `IngestTally` and emit them in `indexer.ingest.pass_summary` (and emit a structured error event on `upsert_bsky_posts` failure).

### Finding 8: JSON-in-`VARCHAR` columns in `suggestions` silently swallow decode errors
- **Severity:** LOW
- **Confidence:** 8/10
- **Dimension:** Data Modeling
- **Location:** `crates/adapter-review-store/src/suggestions.rs:57`
- **Description:** `suggestions.evidence` and `suggestions.signals` (`crates/adapter-review-store/src/schema.rs:43-44`) store `Vec<String>` as JSON strings in `VARCHAR NOT NULL` and decode via `serde_json::from_str(stored).unwrap_or_default()`.
- **Evidence:**
  ```rust
  // crates/adapter-review-store/src/suggestions.rs:57-59
  fn from_json(stored: &str) -> Vec<String> {
      serde_json::from_str(stored).unwrap_or_default()
  }
  ```
- **Impact:** Corrupted or truncated JSON in `evidence` or `signals` silently returns an empty list instead of raising a `StoreError::Database`.
- **Remediation:** Propagate `serde_json::from_str` errors as `StoreError::Database` rather than defaulting to an empty vector.

---

### Schema Design (6/10)
- **Evidence:** `crates/adapter-duckdb/src/schema.rs:53-91`, `crates/adapter-duckdb/src/schema_v3.rs:58-123`, `schema_v4.rs:46-62`, `schema_v5.rs:22-37`, `schema_v7.rs:17-29`, `schema_v8.rs:20-39`, `schema_v9.rs:22-35`; `crates/adapter-index-store/src/schema.rs:47-108`; `crates/adapter-review-store/src/schema.rs:21-175`; `atproto/src/instance.ts:64-71`.
- **Issues found:** Finding 2 (`review-app.duckdb` lacks foreign keys on all 11 owner-scoped child tables); nullable `provenance` columns in `peer_claims` and `indexed_claims`.
- **Recommendations:** Add FKs on `review-app.duckdb` child tables where parent rows must exist, and constrain `provenance` as `NOT NULL` with a `CHECK` constraint.

### Migration Safety (8/10)
- **Evidence:** `crates/adapter-duckdb/src/schema.rs:128-163`, `schema_v3.rs`..`schema_v9.rs`, `probe.rs:49-129`; `crates/adapter-index-store/src/schema.rs:140-173`; `crates/adapter-review-store/src/lib.rs:365-374`, `725-844`; `atproto/wrangler.toml:15-17`.
- **Issues found:** Finding 4 (`review-app.duckdb` `V1_TO_V2` omits `IF NOT EXISTS` on 5 `ALTER TABLE ADD COLUMN` statements; `Fresh` v1 bootstrap runs outside a transaction; `schema_version` has no PK).
- **Recommendations:** Add `IF NOT EXISTS` to `V1_TO_V2` `ALTER TABLE` statements, wrap `Fresh` v1 bootstrap in `in_transaction`, and add a PK to `schema_version`.

### Data Integrity (7/10)
- **Evidence:** `crates/adapter-duckdb/src/lib.rs:460-530`, `peer_storage.rs:141-195`, `687-739`, `contribution_links.rs:118-136`; `crates/adapter-index-store/src/lib.rs:591-611`, `814-846`, `purge.rs:105-139`; `crates/adapter-review-store/src/suggestions.rs:29-45`, `removal.rs:74-120`, `purge.rs:29-41`, `probe.rs:77-94`; `atproto/src/instance.ts:146-181`.
- **Issues found:** Finding 3 (missing `CHECK` constraints on `suggestions.confidence_bp`, `suggestions.source_kind`, `suggestions.outside_default`, `peer_claims.provenance`, `indexed_claims.provenance`, and `imported_candidates.confidence`).
- **Recommendations:** Add `CHECK` constraints to all bounded numeric and discriminator columns so invalid values are rejected at the database layer.

### Query Correctness (7/10)
- **Evidence:** `crates/adapter-duckdb/src/graph_query.rs:100-186`, `453-568`, `605-615`, `store_read.rs:694-720`, `895-925`; `crates/adapter-index-store/src/lib.rs:651-702`, `707-809`, `purge.rs:39-42`; `crates/adapter-review-store/src/sessions.rs:24-27`, `github_accounts.rs:15-45`, `scan_runs.rs:14-90`.
- **Issues found:** Finding 1 (unescaped `LIKE '<bare>%'` contributor filter in `adapter-duckdb` over-matches prefix-sharing DIDs and treats `%`/`_` as wildcards).
- **Recommendations:** Switch `adapter-duckdb` contributor predicates to `author_did = ? OR starts_with(author_did, ? || '#')`.

### Data Modeling (7/10)
- **Evidence:** `crates/adapter-review-store/src/expiry.rs:9-61`, `suggestions.rs:53-59`, `schema.rs:21-167`; `crates/adapter-duckdb/src/schema_v7.rs:17-26`, `schema_v8.rs:20-36`, `schema_v9.rs:22-32`; `crates/adapter-index-store/src/schema.rs:47-108`.
- **Issues found:** Finding 5 (no expiry sweep for `web_sessions`, `plans`, `oauth_auth_requests`, or `scan_runs` retention); Finding 6 (mixed `TIMESTAMP`/`TIMESTAMPTZ`/`BIGINT` epoch ms time columns); Finding 8 (silent JSON decode fallback in `suggestions.rs`).
- **Recommendations:** Implement the ADR-088 §8 expiry/retention sweep, standardize new timestamps on `TIMESTAMPTZ`, and return errors on malformed JSON payloads.

### Pipeline Quality (8/10)
- **Evidence:** `crates/openlore-indexer/src/ingest_pass.rs:40-109`, `450-514`, `617-738`, `pass_runner.rs:193-250`; `crates/openlore-indexer-lambda/src/pass.rs:161-213`; `crates/adapter-index-store/src/lib.rs:591-611`, `814-925`.
- **Issues found:** Finding 7 (Bluesky post sync/upsert errors in `sync_bsky_posts_for_author` are printed to stderr only and absent from structured pass summaries).
- **Recommendations:** Surface Bluesky post fetch/upsert counts and failures in `IngestTally` and `indexer.ingest.pass_summary`.

## Out of scope

- `crates/adapter-duckdb/src/graph_query.rs:354-360` — `reference_types_by_cid` scans all `claim_references` and `peer_claim_references` without filtering by the queried CIDs (speed/scaling; route to `review-performance`).

## Top Action Items (up to 5, by impact)

1. [MEDIUM] Replace `author_did LIKE ?` with `author_did = ? OR starts_with(author_did, ? || '#')` in `adapter-duckdb` contributor queries -- `crates/adapter-duckdb/src/graph_query.rs:115`
2. [MEDIUM] Add foreign key constraints on owner-scoped child tables in `review-app.duckdb` -- `crates/adapter-review-store/src/schema.rs:28`
3. [MEDIUM] Add `CHECK` constraints on `confidence_bp`, `source_kind`, `outside_default`, `provenance`, and `imported_candidates.confidence` -- `crates/adapter-review-store/src/schema.rs:42`
4. [MEDIUM] Add expiry and `scan_runs` retention cleanup in `adapter-review-store` per ADR-088 §8 -- `crates/adapter-review-store/src/expiry.rs:9`
5. [MEDIUM] Add `IF NOT EXISTS` to `review-app.duckdb` `V1_TO_V2` `ALTER TABLE` statements and wrap `Fresh` v1 bootstrap in a transaction -- `crates/adapter-review-store/src/schema.rs:169`

## Reference

Based on [Fundamentals of Databases](https://jeffbailey.us/blog/2025/09/24/fundamentals-of-databases/), [Fundamentals of Data Engineering](https://jeffbailey.us/blog/2025/11/22/fundamentals-of-data-engineering/), [Fundamentals of Graph Databases](https://jeffbailey.us/blog/2026/02/14/fundamentals-of-graph-databases/), and guidance from https://jeffbailey.us/categories/fundamentals/
