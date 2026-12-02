//! `graph_query` — slice-04 recursive-CTE traversal + attributed scoring-feed
//! reads for `DuckDbStorageAdapter` (component-boundaries.md §`crates/adapter-duckdb`).
//!
//! These are the EFFECT-shell bodies for the four slice-04 `StoragePort` read
//! methods (`query_by_object`, `query_by_contributor`,
//! `query_attributed_for_scoring`, `traverse_graph`). They AUGMENT the existing
//! single-file DuckDB store (WD-8): NO new table, NO store swap, NO new
//! dependency. The cross-store reads use `UNION ALL` with explicit `author_did`
//! (NEVER a merging `JOIN`/`GROUP BY` — `xtask check-arch`'s extended
//! `no_cross_table_join_elides_author` enforces it on every SQL literal in this
//! crate). Aggregation (the weight) happens later in the pure `scoring` core in
//! Rust, NEVER in SQL (WD-73 / I-GRAPH-2).
//!
//! ## Query shapes (data-models.md — live SQL lands per-scenario in Phase 03/04/05)
//!
//! - dimension / scoring-feed: `SELECT author_did, cid, subject, predicate,
//!   object, confidence, composed_at FROM claims WHERE … UNION ALL SELECT …
//!   FROM peer_claims WHERE …` — one attributed row per claim, `author_did`
//!   projected (the renderer / pure scoring core aggregates).
//! - traversal: a `WITH RECURSIVE` CTE whose `edges_base` UNION-ALLs both
//!   stores projecting `author_did` + `cid AS claim_cid`, bounded by a `depth`
//!   column (WD-76) AND guarded by a delimited `visited` path string
//!   (`NOT LIKE '%|' || claim_cid || '|%'`) so it terminates on a cyclic graph
//!   (ADR-021 — DuckDB recursive CTEs do NOT auto-detect cycles). Every output
//!   row maps to exactly ONE signed claim (`claim_cid` non-`Option`, Gate 5).
//!
//! ## SCAFFOLD status
//!
//! SCAFFOLD: true (slice-04) — the bodies are `todo!()`; the live recursive-CTE
//! / scoring-feed SQL + per-row → `AttributedClaim` / `GraphEdge` projection
//! lands per-scenario in Phase 03/04/05, driven by the dimension / weighted /
//! traversal acceptance tests. The signatures + the SAFE query shapes above are
//! the contract these bodies will satisfy.

use crate::conn::SharedConn;
use std::collections::{BTreeMap, HashSet};

use chrono::{DateTime, Utc};
use claim_domain::{Cid, Did, ReferenceType};
use ports::{
    AttributedClaim, AuthorRelationship, GraphEdge, GraphNode, ScoringFeedRow, ScoringFilter,
    StorageError, TraversalBound, TraversalResult,
};

use crate::bare_did;

/// Which claims assert this `object` (philosophy), across own + peer stores.
/// SAFE cross-store `UNION ALL` projecting `author_did` (I-GRAPH-2): two
/// identical-content claims by different authors stay TWO rows (never merged).
///
/// The query mirrors `query_federated_by_subject` (slice-03) but filters on
/// `object` and returns the lighter [`AttributedClaim`] projection the pure
/// scoring core + dimension renderer consume (no on-disk artifact re-read —
/// every field the renderer shows is already a column). The literal names BOTH
/// `claims` AND `peer_claims` AND projects `author_did`, so it passes
/// `xtask check-arch::no_cross_table_join_elides_author` (I-FED-1 / WD-73);
/// aggregation (the weight) is the pure `scoring` core's job, NEVER SQL.
pub(crate) fn query_by_object(
    conn: &SharedConn,
    object: &str,
) -> Result<Vec<AttributedClaim>, StorageError> {
    // Slice-26 (AC-005.1): the object read filters on the pure equivalence CLASS
    // — the queried object plus its seed-alias siblings — so a claim authored on
    // a near-synonym alias triangulates into a query for the canonical (and vice
    // versa). Resolution is a read-time derivation only; the stored claim `object`
    // (DB column + signed `<cid>.json`) is NEVER rewritten (AC-005.2). A no-alias /
    // unknown / non-philosophy object resolves to a singleton class, reproducing
    // today's exact-match read byte-for-byte (AT-5 no over-widening).
    let class = lexicon::equivalence_class(object);
    query_attributed_dimension(conn, &DimensionFilter::Object(class))
}

/// The dimension on which a per-claim attributed read filters. Both the
/// `--object` and `--contributor` dimension reads share the SAME UNION-ALL
/// projection (only the `WHERE` clause differs), so they decompose to one
/// parameterized query rather than two near-identical SQL literals.
///
/// `Object` carries the resolved equivalence CLASS (>= 1 object-id): a singleton
/// filters by exact `object = ?` (byte-for-byte today's read); a multi-member
/// class filters by `object IN (?, …)` so alias-authored claims triangulate in
/// (slice-26 / AC-005.1). The class is a read-time derivation — anti-merging is
/// preserved (the UNION-ALL still projects `author_did` per row).
enum DimensionFilter {
    Object(Vec<String>),
    Subject(String),
    Contributor(Did),
}

impl DimensionFilter {
    /// The fully-qualified `WHERE` clause for each store side. Own claims store
    /// the `#fragment` signing locator on `author_did`; the contributor filter
    /// therefore matches the bare DID via a `LIKE '<bare>%'` prefix so a query
    /// by the bare contributor DID still finds the locator-suffixed own rows.
    ///
    /// A singleton object class emits `object = ?` (byte-identical to the
    /// pre-slice-26 exact-match read); a multi-member class emits an
    /// `object IN (?, …)` predicate with one placeholder per class member. Both
    /// arms share the SAME placeholder count (the class binds identically on the
    /// own and peer arms — see [`DimensionFilter::params`]).
    fn where_clause(&self) -> (String, String) {
        match self {
            DimensionFilter::Object(class) if class.len() == 1 => {
                ("c.object = ?".to_string(), "pc.object = ?".to_string())
            }
            DimensionFilter::Object(class) => {
                let placeholders = vec!["?"; class.len()].join(", ");
                (
                    format!("c.object IN ({placeholders})"),
                    format!("pc.object IN ({placeholders})"),
                )
            }
            DimensionFilter::Subject(_) => {
                ("c.subject = ?".to_string(), "pc.subject = ?".to_string())
            }
            DimensionFilter::Contributor(_) => (
                "split_part(c.author_did, '#', 1) = ?".to_string(),
                "split_part(pc.author_did, '#', 1) = ?".to_string(),
            ),
        }
    }

    /// The ordered bound parameter values for ONE store arm's `WHERE` clause.
    /// The caller binds this sequence on the own arm and again on the peer arm
    /// (the UNION-ALL binds params positionally, per arm). An object class binds
    /// each member in order (matching the `IN (?, …)` placeholders); a subject /
    /// contributor filter binds its single value.
    fn params(&self) -> Vec<String> {
        match self {
            DimensionFilter::Object(class) => class.clone(),
            DimensionFilter::Subject(subject) => vec![subject.clone()],
            DimensionFilter::Contributor(did) => vec![bare_did(&did.0)],
        }
    }
}

/// One raw per-claim row of the cross-store UNION-ALL projection, before the
/// `You | SubscribedPeer | UnsubscribedCache` relationship is resolved.
struct DimensionProjection {
    author_did: String,
    cid: String,
    subject: String,
    predicate: String,
    object: String,
    confidence: f64,
    composed_at: DateTime<Utc>,
    source_table: String,
}

/// Read per-claim attributed rows for a dimension filter from BOTH stores via a
/// SAFE `UNION ALL` (explicit `author_did` projection — anti-merging), then
/// resolve each Peer row's subscription relationship. Returns one
/// [`AttributedClaim`] per signed claim (never a SQL aggregate).
fn query_attributed_dimension(
    conn: &SharedConn,
    filter: &DimensionFilter,
) -> Result<Vec<AttributedClaim>, StorageError> {
    let (own_where, peer_where) = filter.where_clause();
    // The bind sequence for ONE arm; the UNION-ALL binds it on the own arm, then
    // again on the peer arm (positional params, per arm). For a singleton object /
    // subject / contributor filter this is `[value, value]` — byte-for-byte the
    // pre-slice-26 binding; for a multi-member object class it is `[class…, class…]`.
    let arm_params = filter.params();
    let mut bind_params: Vec<String> = Vec::with_capacity(arm_params.len() * 2);
    bind_params.extend(arm_params.iter().cloned());
    bind_params.extend(arm_params.iter().cloned());

    // `peer_subscriptions.removed_at IS NULL` ⇒ SubscribedPeer; else
    // UnsubscribedCache (soft-remove residue, ADR-014). Read once.
    let active_peers = active_subscription_dids(conn)?;

    let sql = format!(
        "SELECT author_did, cid, subject, predicate, object, confidence, composed_at, source_table \
         FROM ( \
           SELECT c.author_did AS author_did, c.cid AS cid, c.subject AS subject, \
                  c.predicate AS predicate, c.object AS object, c.confidence AS confidence, \
                  c.composed_at AS composed_at, 'Own' AS source_table \
           FROM claims c \
           WHERE {own_where} \
           UNION ALL \
           SELECT pc.author_did AS author_did, pc.cid AS cid, pc.subject AS subject, \
                  pc.predicate AS predicate, pc.object AS object, pc.confidence AS confidence, \
                  pc.composed_at AS composed_at, 'Peer' AS source_table \
           FROM peer_claims pc \
           WHERE {peer_where} \
         ) ORDER BY subject, source_table, cid"
    );

    let projections: Vec<DimensionProjection> = {
        let conn = conn.lock().map_err(|lock_err| StorageError::QueryFailed {
            message: lock_err.to_string(),
        })?;
        let mut stmt = conn
            .prepare(&sql)
            .map_err(|err| StorageError::QueryFailed {
                message: format!("prepare query_attributed_dimension: {err}"),
            })?;
        let rows = stmt
            .query_map(duckdb::params_from_iter(bind_params.iter()), |row| {
                Ok(DimensionProjection {
                    author_did: row.get::<_, String>(0)?,
                    cid: row.get::<_, String>(1)?,
                    subject: row.get::<_, String>(2)?,
                    predicate: row.get::<_, String>(3)?,
                    object: row.get::<_, String>(4)?,
                    confidence: row.get::<_, f64>(5)?,
                    composed_at: row.get::<_, DateTime<Utc>>(6)?,
                    source_table: row.get::<_, String>(7)?,
                })
            })
            .map_err(|err| StorageError::QueryFailed {
                message: format!("query_map dimension: {err}"),
            })?;
        let mut collected = Vec::new();
        for row in rows {
            collected.push(row.map_err(|err| StorageError::QueryFailed {
                message: format!("row decode dimension: {err}"),
            })?);
        }
        collected
    };

    projections
        .into_iter()
        .map(|projection| attributed_claim_from(projection, &active_peers))
        .collect()
}

/// Resolve one raw projection into an [`AttributedClaim`], normalizing the
/// author DID to its bare form and classifying the relationship.
fn attributed_claim_from(
    projection: DimensionProjection,
    active_peers: &HashSet<String>,
) -> Result<AttributedClaim, StorageError> {
    let author_did = bare_did(&projection.author_did);
    let relationship = match projection.source_table.as_str() {
        "Own" => AuthorRelationship::You,
        "Peer" => {
            if active_peers.contains(&author_did) {
                AuthorRelationship::SubscribedPeer
            } else {
                AuthorRelationship::UnsubscribedCache
            }
        }
        other => {
            return Err(StorageError::QueryFailed {
                message: format!("unknown source_table {other:?} in dimension read"),
            })
        }
    };

    Ok(AttributedClaim {
        author_did: Did(author_did),
        cid: Cid(projection.cid),
        subject: projection.subject,
        predicate: projection.predicate,
        object: projection.object,
        confidence: projection.confidence,
        composed_at: projection.composed_at,
        relationship,
    })
}

/// The set of DIDs with a currently-ACTIVE peer subscription
/// (`removed_at IS NULL`). Mirrors the adapter's own `active_subscription_dids`
/// (the helper takes the shared connection directly so it can run inside the
/// `graph_query` effect shell without a `&self`).
fn active_subscription_dids(conn: &SharedConn) -> Result<HashSet<String>, StorageError> {
    let conn = conn.lock().map_err(|lock_err| StorageError::QueryFailed {
        message: lock_err.to_string(),
    })?;
    let mut stmt = conn
        .prepare("SELECT peer_did FROM peer_subscriptions WHERE removed_at IS NULL")
        .map_err(|err| StorageError::QueryFailed {
            message: format!("prepare active_subscription_dids: {err}"),
        })?;
    let rows = stmt
        .query_map([], |row| row.get::<_, String>(0))
        .map_err(|err| StorageError::QueryFailed {
            message: format!("query active_subscription_dids: {err}"),
        })?;
    let mut dids = HashSet::new();
    for row in rows {
        dids.insert(row.map_err(|err| StorageError::QueryFailed {
            message: format!("row decode active_subscription_dids: {err}"),
        })?);
    }
    Ok(dids)
}

/// Every claim authored by this DID, across all subjects, own + peer stores.
/// Drives `--contributor` (one developer's reasoning trail).
///
/// Decomposes to the SAME SAFE cross-store `UNION ALL` projection
/// [`query_by_object`] uses (via [`query_attributed_dimension`]) — only the
/// `WHERE` column differs ([`DimensionFilter::Contributor`] matches
/// `author_did LIKE '<bare>%'` so a query by the bare contributor DID also
/// finds the `#fragment`-suffixed own rows). `author_did` is projected per
/// claim (NEVER a merging `JOIN`/`GROUP BY`): two claims by this author about
/// the same `(subject, object)` stay TWO rows, and no row leaks under any
/// OTHER DID — `xtask check-arch::no_cross_table_join_elides_author` enforces
/// it (I-GRAPH-2 / WD-73). Aggregation (the weight) is the pure `scoring`
/// core's job later, NEVER SQL.
pub(crate) fn query_by_contributor(
    conn: &SharedConn,
    author_did: &Did,
) -> Result<Vec<AttributedClaim>, StorageError> {
    query_attributed_dimension(conn, &DimensionFilter::Contributor(author_did.clone()))
}

/// The attributed-claim feed for the pure `scoring::score` core. Returns
/// per-claim rows (the same `UNION ALL` shape as [`query_by_object`]), NEVER a
/// SQL aggregate — so the weight the pure core computes always decomposes into
/// these rows (Gate 1 / I-GRAPH-2 / WD-73).
///
/// The feed reuses the SAME SAFE cross-store `UNION ALL` projection the
/// dimension reads use ([`query_attributed_dimension`]): the only difference is
/// which `WHERE` column the [`ScoringFilter`] selects on. Aggregation (the
/// weight) is the PURE `scoring::score` core's job in Rust over the returned
/// `Vec<AttributedClaim>`, NEVER in SQL — that is what keeps the aggregate
/// decomposable into these per-claim rows (the literal names BOTH `claims` AND
/// `peer_claims` AND projects `author_did`, so it passes
/// `xtask check-arch::no_cross_table_join_elides_author`).
pub(crate) fn query_attributed_for_scoring(
    conn: &SharedConn,
    filter: &ScoringFilter,
) -> Result<Vec<ScoringFeedRow>, StorageError> {
    let claims = query_attributed_dimension(conn, &scoring_filter_to_dimension(filter))?;
    let conn = conn.lock().map_err(|lock_err| StorageError::QueryFailed {
        message: lock_err.to_string(),
    })?;
    with_reference_types(&conn, claims).map_err(|message| StorageError::QueryFailed { message })
}

/// Pair each attributed claim with the types of the references it carries
/// (UC-20), read from `claim_references` and `peer_claim_references`, so the
/// pure scorer can tell an assertion from a dispute, a withdrawal or a link.
/// Types are sorted so a re-read is identical.
pub(crate) fn with_reference_types(
    conn: &duckdb::Connection,
    claims: Vec<AttributedClaim>,
) -> Result<Vec<ScoringFeedRow>, String> {
    let mut by_cid = reference_types_by_cid(conn)?;
    Ok(claims
        .into_iter()
        .map(|claim| ScoringFeedRow {
            reference_types: by_cid.remove(&claim.cid.0).unwrap_or_default(),
            claim,
        })
        .collect())
}

/// Every local claim's reference types, own and pulled, keyed by the
/// referencing claim's cid.
fn reference_types_by_cid(
    conn: &duckdb::Connection,
) -> Result<BTreeMap<String, Vec<ReferenceType>>, String> {
    let sql = "SELECT referencing_cid, ref_type FROM claim_references \
               UNION ALL \
               SELECT referencing_cid, ref_type FROM peer_claim_references";
    let mut stmt = conn
        .prepare(sql)
        .map_err(|err| format!("prepare reference_types_by_cid: {err}"))?;
    let rows = stmt
        .query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })
        .map_err(|err| format!("query_map reference_types_by_cid: {err}"))?;
    let mut by_cid: BTreeMap<String, Vec<ReferenceType>> = BTreeMap::new();
    for row in rows {
        let (cid, ref_type) =
            row.map_err(|err| format!("row decode reference_types_by_cid: {err}"))?;
        by_cid
            .entry(cid)
            .or_default()
            .push(crate::reference_type_from_sql(&ref_type)?);
    }
    for types in by_cid.values_mut() {
        types.sort_by_key(|reference| crate::reference_type_to_sql(*reference));
        types.dedup();
    }
    Ok(by_cid)
}

/// Map a [`ScoringFilter`] onto the shared [`DimensionFilter`] the cross-store
/// UNION-ALL projection consumes. `BySubject` filters on the `subject` column;
/// `ByObject` / `ByContributor` reuse the existing dimension predicates so the
/// scoring feed and the `--object`/`--contributor` dimension reads share ONE
/// query shape (no near-duplicate SQL literal).
fn scoring_filter_to_dimension(filter: &ScoringFilter) -> DimensionFilter {
    match filter {
        // Slice-26 (AC-005.1): the weighted/score feed filters on the equivalence
        // CLASS too, so `--weighted`/`--score` over the canonical philosophy
        // aggregates alias-authored claims (grouped by subject in the pure
        // `scoring::score` core). Read-time derivation only; stored objects
        // immutable (AC-005.2). A singleton class reproduces the exact-match feed.
        ScoringFilter::ByObject { object } => {
            DimensionFilter::Object(lexicon::equivalence_class(object))
        }
        ScoringFilter::BySubject { subject } => DimensionFilter::Subject(subject.clone()),
        ScoringFilter::ByContributor { author_did } => {
            DimensionFilter::Contributor(author_did.clone())
        }
    }
}

/// Bounded, cycle-safe traversal of contributor↔project↔philosophy edges from
/// `start`, capped at `bound.max_depth` (WD-76). The recursive CTE selects FROM
/// existing rows only (Gate 5 — invents no edge), is depth-bounded by a `depth`
/// column AND visited-set-guarded by a delimited `visited` path string so it
/// terminates on a cyclic graph (ADR-021).
///
/// The graph is the bipartite philosophy↔project↔contributor lattice each signed
/// claim induces: a claim `(subject, object, author_did, cid)` is an edge from
/// its `object` (philosophy) to its `subject` (project), attributed to
/// `author_did` and backed by `cid`. A `--object O` walk seeds at the philosophy
/// node and discovers every project that embodies `O` (depth 1); each such edge
/// also names the contributor who authored it (the project↔contributor leg the
/// renderer surfaces). Every output [`GraphEdge`] maps to exactly ONE signed
/// claim (`claim_cid` non-`Option`, Gate 5 / I-GRAPH-5).
///
/// ## SQL shape (ADR-021 cycle-safety)
///
/// `edges_base` UNION-ALLs both stores (projecting `author_did` + `cid AS
/// claim_cid` — `xtask check-arch::no_cross_table_join_elides_author` enforces
/// the projection). The recursive `walk` carries a 1-based `depth` column; the
/// recursive arm steps from an edge to every other edge that shares its
/// project (`subject`) OR its contributor (bare `author_did`) — the
/// project↔contributor legs of the lattice — while the new depth is within
/// `max_depth`. `UNION` set semantics plus the depth bound make a cyclic claim
/// graph terminate; each edge is reported once, at its minimum depth.
pub(crate) fn traverse_graph(
    conn: &SharedConn,
    start: &GraphNode,
    bound: &TraversalBound,
) -> Result<TraversalResult, StorageError> {
    // The seed selects the row set the walk fans out from. A philosophy seed
    // anchors on `object`; a project seed on `subject`; a contributor seed on
    // the (bare-prefixed) `author_did`. Only the WHERE column differs, so the
    // base CTE is parameterized exactly like the dimension reads.
    let (seed_where_own, seed_where_peer, seed_param) = seed_predicate(start);
    let max_depth = bound.max_depth as i64;
    let _ = seed_where_peer; // both stores share the base CTE; seed filters the unioned rows.

    let conn = conn.lock().map_err(|lock_err| StorageError::QueryFailed {
        message: lock_err.to_string(),
    })?;

    if max_depth == 0 {
        let seed_count_sql = format!(
            "WITH edges_base AS ( \
               SELECT c.object AS object, c.subject AS subject, c.author_did AS author_did, \
                      c.cid AS claim_cid \
               FROM claims c \
               UNION ALL \
               SELECT pc.object AS object, pc.subject AS subject, pc.author_did AS author_did, \
                      pc.cid AS claim_cid \
               FROM peer_claims pc \
             ) \
             SELECT count(DISTINCT claim_cid) FROM edges_base WHERE {seed_where_own}"
        );
        let mut stmt = conn
            .prepare(&seed_count_sql)
            .map_err(|err| StorageError::QueryFailed {
                message: format!("prepare traverse_graph max_depth=0 count: {err}"),
            })?;
        let count: i64 = stmt
            .query_row(duckdb::params![seed_param], |row| row.get(0))
            .map_err(|err| StorageError::QueryFailed {
                message: format!("query traverse_graph max_depth=0 count: {err}"),
            })?;
        let omitted_edge_count = count.max(0) as u32;
        return Ok(TraversalResult {
            edges: Vec::new(),
            omitted_edge_count,
            reached_bound: omitted_edge_count > 0,
        });
    }

    // Pull every distinct edge the bounded, cycle-safe walk reaches AND,
    // separately, the count of distinct edges that exist beyond the bound (so
    // the renderer can report "N edges omitted" — WD-76). Using `UNION` (set
    // deduplication per depth) keeps the walk O(N * max_depth) instead of
    // factorial in path permutations, and grouping by `claim_cid` returns each
    // edge once at its minimum depth.
    let sql = format!(
        "WITH RECURSIVE edges_base AS ( \
           SELECT c.object AS object, c.subject AS subject, c.author_did AS author_did, \
                  c.cid AS claim_cid, c.confidence AS confidence \
           FROM claims c \
           UNION ALL \
           SELECT pc.object AS object, pc.subject AS subject, pc.author_did AS author_did, \
                  pc.cid AS claim_cid, pc.confidence AS confidence \
           FROM peer_claims pc \
         ), \
         walk(object, subject, author_did, claim_cid, confidence, depth) AS ( \
           SELECT object, subject, author_did, claim_cid, confidence, 1 AS depth \
           FROM edges_base \
           WHERE {seed_where_own} \
           UNION \
           SELECT eb.object, eb.subject, eb.author_did, eb.claim_cid, eb.confidence, \
                  w.depth + 1 AS depth \
           FROM edges_base eb \
           JOIN walk w ON (eb.subject = w.subject \
                OR split_part(eb.author_did, '#', 1) = split_part(w.author_did, '#', 1)) \
           WHERE w.depth + 1 <= ? \
             AND eb.claim_cid != w.claim_cid \
         ) \
         SELECT object, subject, author_did, claim_cid, MIN(depth) AS depth \
         FROM walk \
         GROUP BY object, subject, author_did, claim_cid, confidence \
         ORDER BY depth, confidence DESC, subject, claim_cid"
    );

    // The omitted-edge count: distinct edges first reachable at depth
    // max_depth+1 — an edge already shown at a shallower depth is not omitted.
    let omitted_sql = format!(
        "WITH RECURSIVE edges_base AS ( \
           SELECT c.object AS object, c.subject AS subject, c.author_did AS author_did, \
                  c.cid AS claim_cid \
           FROM claims c \
           UNION ALL \
           SELECT pc.object AS object, pc.subject AS subject, pc.author_did AS author_did, \
                  pc.cid AS claim_cid \
           FROM peer_claims pc \
         ), \
         walk(subject, author_did, claim_cid, depth) AS ( \
           SELECT subject, author_did, claim_cid, 1 AS depth \
           FROM edges_base \
           WHERE {seed_where_own} \
           UNION \
           SELECT eb.subject, eb.author_did, eb.claim_cid, w.depth + 1 AS depth \
           FROM edges_base eb \
           JOIN walk w ON (eb.subject = w.subject \
                OR split_part(eb.author_did, '#', 1) = split_part(w.author_did, '#', 1)) \
           WHERE w.depth + 1 <= ? \
             AND eb.claim_cid != w.claim_cid \
         ) \
         SELECT count(DISTINCT claim_cid) FROM walk WHERE depth = ? \
           AND claim_cid NOT IN (SELECT claim_cid FROM walk WHERE depth < ?)"
    );

    let edges: Vec<GraphEdge> = {
        let mut stmt = conn
            .prepare(&sql)
            .map_err(|err| StorageError::QueryFailed {
                message: format!("prepare traverse_graph walk: {err}"),
            })?;
        let rows = stmt
            .query_map(duckdb::params![seed_param, max_depth], |row| {
                Ok(TraversalProjection {
                    object: row.get::<_, String>(0)?,
                    subject: row.get::<_, String>(1)?,
                    author_did: row.get::<_, String>(2)?,
                    claim_cid: row.get::<_, String>(3)?,
                    depth: row.get::<_, i64>(4)?,
                })
            })
            .map_err(|err| StorageError::QueryFailed {
                message: format!("query_map traverse walk: {err}"),
            })?;
        let mut collected = Vec::new();
        for row in rows {
            let projection = row.map_err(|err| StorageError::QueryFailed {
                message: format!("row decode traverse walk: {err}"),
            })?;
            collected.push(graph_edge_from(projection));
        }
        collected
    };

    // Edges one level past the bound — the "N omitted" count (WD-76).
    let omitted_edge_count: u32 = {
        let beyond_depth = max_depth + 1;
        let mut stmt = conn
            .prepare(&omitted_sql)
            .map_err(|err| StorageError::QueryFailed {
                message: format!("prepare traverse_graph omitted: {err}"),
            })?;
        let count: i64 = stmt
            .query_row(
                duckdb::params![seed_param, beyond_depth, beyond_depth, beyond_depth],
                |row| row.get(0),
            )
            .map_err(|err| StorageError::QueryFailed {
                message: format!("query traverse omitted count: {err}"),
            })?;
        count.max(0) as u32
    };

    Ok(TraversalResult {
        edges,
        omitted_edge_count,
        reached_bound: omitted_edge_count > 0,
    })
}

/// One raw row of the recursive traversal walk, before projection into a
/// [`GraphEdge`] (which normalizes the author DID to its bare form).
struct TraversalProjection {
    object: String,
    subject: String,
    author_did: String,
    claim_cid: String,
    depth: i64,
}

/// Project one raw walk row into a [`GraphEdge`]: a philosophy→project edge
/// backed by exactly one signed claim (Gate 5) and carrying its bare author DID
/// (anti-merging WD-73). The author DID is normalized to bare form so an own
/// claim's `#fragment` signing locator never splits the contributor identity.
fn graph_edge_from(projection: TraversalProjection) -> GraphEdge {
    GraphEdge {
        from: GraphNode::Philosophy {
            object: projection.object,
        },
        to: GraphNode::Project {
            subject: projection.subject,
        },
        claim_cid: Cid(projection.claim_cid),
        author_did: Did(bare_did(&projection.author_did)),
        depth: projection.depth.clamp(0, u8::MAX as i64) as u8,
    }
}

/// The seed predicate for a traversal start node: the `(own_where, peer_where,
/// param)` triple whose `WHERE` selects the base edges the walk fans out from.
/// Both stores share the unioned `edges_base`, so the seed filter is applied to
/// the projected column names (`object` / `subject` / `author_did`), not a
/// per-table alias. The contributor seed matches the bare DID via a `LIKE`
/// prefix so a seed by the bare contributor DID also finds `#fragment`-suffixed
/// own rows (mirroring [`DimensionFilter::Contributor`]).
fn seed_predicate(start: &GraphNode) -> (&'static str, &'static str, String) {
    match start {
        GraphNode::Philosophy { object } => ("object = ?", "object = ?", object.clone()),
        GraphNode::Project { subject } => ("subject = ?", "subject = ?", subject.clone()),
        GraphNode::Contributor { author_did } => (
            "split_part(author_did, '#', 1) = ?",
            "split_part(author_did, '#', 1) = ?",
            bare_did(&author_did.0),
        ),
    }
}
