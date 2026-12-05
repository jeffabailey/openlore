//! Row expiry: the only module (with purge) allowed to delete (check-arch
//! `review_store_owner_scoped_sql`). Consumed or declined authorizations,
//! refused OAuth sessions and ended browser sessions are removed outright.

use duckdb::Connection;

use review_ports::GithubAuthRow;

use crate::{db_error, StoreError};

const REMOVE_AUTH_REQUEST: &str = "DELETE FROM oauth_auth_requests WHERE state = ?";
const REMOVE_OAUTH_SESSION: &str = "DELETE FROM oauth_sessions WHERE owner_did = ?";
/// A plan leaves the store as it is executed (taken exactly once), and only
/// by the confirm of its own kind.
const TAKE_PLAN: &str = "DELETE FROM plans
    WHERE owner_did = ? AND plan_id = ? AND kind = ?
    RETURNING suggestion_key, plan, expires_at";
const END_WEB_SESSION: &str = "DELETE FROM web_sessions WHERE session_hash = ? AND owner_did = ?";

/// A GitHub authorization leaves the store as it is answered (ADR-003 §2):
/// taken exactly once, by the ONE return that carries its state.
const TAKE_GITHUB_AUTH: &str = "DELETE FROM github_auth_requests
    WHERE state_hash = ?
    RETURNING purpose, owner_did_expected, expires_at";

/// The authorizations of ONE owner (and the ownerless sign-in rows, which
/// name no owner to be scoped to) that are no longer answerable.
const SWEEP_GITHUB_AUTH: &str = "DELETE FROM github_auth_requests
    WHERE expires_at <= to_timestamp(?)
      AND (owner_did_expected = ? OR owner_did_expected IS NULL)";

pub(crate) fn remove_auth_request(conn: &Connection, state: &str) -> Result<(), StoreError> {
    conn.execute(REMOVE_AUTH_REQUEST, [state])
        .map(drop)
        .map_err(db_error)
}

pub(crate) fn remove_oauth_session(conn: &Connection, owner_did: &str) -> Result<(), StoreError> {
    conn.execute(REMOVE_OAUTH_SESSION, [owner_did])
        .map(drop)
        .map_err(db_error)
}

pub(crate) fn end_web_session(
    conn: &Connection,
    session_hash: &str,
    owner_did: &str,
) -> Result<(), StoreError> {
    conn.execute(END_WEB_SESSION, [session_hash, owner_did])
        .map(drop)
        .map_err(db_error)
}

/// A taken plan row: `(suggestion_key JSON, record JSON, expires_at)`.
pub(crate) type TakenPlanRow = (Option<String>, String, Option<i64>);

/// Remove and return the owner's plan `plan_id` of `kind`, if any.
pub(crate) fn take_plan(
    conn: &Connection,
    owner_did: &str,
    plan_id: &str,
    kind: &str,
) -> Result<Option<TakenPlanRow>, StoreError> {
    let mut statement = conn.prepare(TAKE_PLAN).map_err(db_error)?;
    let mut rows = statement
        .query_map([owner_did, plan_id, kind], |row| {
            Ok((
                row.get::<_, Option<String>>(0)?,
                row.get::<_, String>(1)?,
                crate::scan_runs::unix_secs_of(&row.get::<_, duckdb::types::Value>(2)?),
            ))
        })
        .map_err(db_error)?;
    rows.next().transpose().map_err(db_error)
}

/// Remove and return the authorization `state_hash` names, if any.
pub(crate) fn take_github_auth(
    conn: &Connection,
    state_hash: &str,
) -> Result<Option<GithubAuthRow>, StoreError> {
    let mut statement = conn.prepare(TAKE_GITHUB_AUTH).map_err(db_error)?;
    let mut rows = statement
        .query_map([state_hash], |row| {
            Ok(GithubAuthRow {
                purpose: row.get(0)?,
                owner_did_expected: row.get(1)?,
                expires_at: crate::scan_runs::unix_secs_of(&row.get::<_, duckdb::types::Value>(2)?)
                    .unwrap_or_default(),
            })
        })
        .map_err(db_error)?;
    rows.next().transpose().map_err(db_error)
}

/// Forget the authorizations of this owner that `now` has left behind. A
/// sign-in names no owner, so those rows are swept by whoever starts one.
pub(crate) fn sweep_github_auth(
    conn: &Connection,
    owner_did_expected: Option<&str>,
    now: i64,
) -> Result<(), StoreError> {
    conn.execute(SWEEP_GITHUB_AUTH, duckdb::params![now, owner_did_expected])
        .map(drop)
        .map_err(db_error)
}
