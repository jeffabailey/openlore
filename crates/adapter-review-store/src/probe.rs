//! Earned-Trust probe for the private store (ADR-074). Six hard arms:
//!
//! 0. DuckDB caps (B11): `memory_limit` and `threads` read back as set;
//! 1. schema version: the file is exactly this build's version;
//! 2. AEAD canary: a sealed canary opens under its own binding and a blob
//!    re-bound to another owner does not;
//! 3. cross-owner canary: inside a rolled-back transaction, a row written
//!    for one owner is invisible to an owner-scoped read for another;
//! 4. removal canary (ADR-088 §8): inside a rolled-back transaction,
//!    removing an account deletes its row and its `pending` suggestions only;
//! 5. conditional-insert canary (ADR-088 §7): inside a rolled-back
//!    transaction, the scan's insert adds a suggestion from a listed account
//!    and nothing from an unlisted one.
//!
//! The arm verdicts are pure; the glue below only gathers their inputs.

use duckdb::Connection;
use ports::{ProbeOutcome, ProbeRefusalReason};
use review_ports::{Suggestion, SuggestionKey, SuggestionSource};
use serde_json::json;

use crate::removal::remove_account_rows;
use crate::schema::{schema_verdict, SchemaVerdict, SCHEMA_VERSION};
use crate::suggestions::insert_if_listed;
use crate::{
    caps_honoured, db_error, recorded_version, reported_settings, ReviewStore, StoreError,
};

const CANARY_OWNER: &str = "did:plc:probe-canary-owner";
const OTHER_OWNER: &str = "did:plc:probe-canary-other";
const CANARY_PLAINTEXT: &[u8] = b"openlore-review-store-canary";

const INSERT_CANARY_ACCOUNT: &str = "INSERT INTO accounts \
    (owner_did, handle_last_seen, pds_endpoint_last_seen, created_at, last_seen_at) \
    VALUES (?, 'probe.invalid', 'https://probe.invalid', now(), now())";
const COUNT_ACCOUNTS_FOR_OWNER: &str = "SELECT count(*) FROM accounts WHERE owner_did = ?";

/// The removal canary's account and another of the same owner's accounts.
const REMOVED_ACCOUNT: i64 = 1;
const KEPT_ACCOUNT: i64 = 2;

const INSERT_CANARY_GITHUB_ACCOUNT: &str = "INSERT INTO github_accounts \
    (owner_did, github_user_id, github_login_seen, status, verified_at, last_checked_at, \
     last_verdict, added_at) \
    VALUES (?, ?, 'probe-canary', 'verified', now(), now(), 'verified', now())";
const INSERT_CANARY_SUGGESTION: &str = "INSERT INTO suggestions \
    (owner_did, subject, predicate, object, confidence_bp, evidence, signals, source_repo, \
     state, first_suggested_at, state_changed_at, source_kind, source_account_id) \
    VALUES (?, ?, 'embodies', 'probe-canary', 0, '[]', '[]', 'probe/canary', ?, now(), now(), \
     'account', ?)";
const COUNT_CANARY_SUGGESTIONS: &str = "SELECT count(*) FROM suggestions \
    WHERE owner_did = ? AND state = ? AND source_account_id = ?";
const COUNT_CANARY_GITHUB_ACCOUNTS: &str =
    "SELECT count(*) FROM github_accounts WHERE owner_did = ? AND github_user_id = ?";

/// The canary suggestions: `(subject, state, account)`.
const CANARY_SUGGESTIONS: [(&str, &str, i64); 4] = [
    ("probe:pending", "pending", REMOVED_ACCOUNT),
    ("probe:declined", "declined", REMOVED_ACCOUNT),
    ("probe:published", "published", REMOVED_ACCOUNT),
    ("probe:other", "pending", KEPT_ACCOUNT),
];

/// What a rolled-back removal of the canary account left behind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct RemovalCanary {
    pub(crate) account_rows: i64,
    pub(crate) pending: i64,
    pub(crate) declined: i64,
    pub(crate) published: i64,
    pub(crate) other_account_pending: i64,
}

/// One arm's verdict.
type Arm = Result<(), (ProbeRefusalReason, String)>;

/// Run every hard arm; the first refusal wins.
pub(crate) fn run(store: &ReviewStore) -> ProbeOutcome {
    let arms: [fn(&ReviewStore) -> Arm; 6] = [
        caps_arm,
        schema_arm,
        aead_arm,
        cross_owner_arm,
        removal_arm,
        conditional_insert_arm,
    ];
    match arms.iter().find_map(|arm| arm(store).err()) {
        None => ProbeOutcome::Ok,
        Some((reason, detail)) => ProbeOutcome::Refused {
            reason,
            structured: json!({ "probe": "review-store", "detail": detail }),
            detail,
        },
    }
}

fn caps_arm(store: &ReviewStore) -> Arm {
    let requested = store.caps();
    store
        .with_connection(reported_settings)
        .map_err(|e| {
            (
                ProbeRefusalReason::ReviewStoreCapsNotHonoured,
                format!("DuckDB memory_limit/threads unreadable: {e}"),
            )
        })
        .and_then(|reported| {
            caps_honoured(requested, &reported).map_err(|cap| {
                (
                    ProbeRefusalReason::ReviewStoreCapsNotHonoured,
                    format!(
                        "DuckDB {} is {} but {} was set",
                        cap.setting, cap.reported, cap.requested
                    ),
                )
            })
        })
}

fn schema_arm(store: &ReviewStore) -> Arm {
    let recorded = store
        .with_connection(recorded_version)
        .map_err(|e| (ProbeRefusalReason::ReviewStoreSchemaMismatch, e.to_string()))?;
    classify_schema(recorded)
}

/// Pure: the probe admits only a file that records this build's version.
pub(crate) fn classify_schema(recorded: Option<i64>) -> Arm {
    match schema_verdict(recorded) {
        SchemaVerdict::Current => Ok(()),
        other => Err((
            ProbeRefusalReason::ReviewStoreSchemaMismatch,
            format!("schema is {other:?}, this build is version {SCHEMA_VERSION}"),
        )),
    }
}

fn aead_arm(store: &ReviewStore) -> Arm {
    let own = aad_for(CANARY_OWNER);
    let other = aad_for(OTHER_OWNER);
    let sealed = store.seal(&own, CANARY_PLAINTEXT);
    let opened = sealed.as_ref().ok().map(|blob| store.unseal(&own, blob));
    let rebound = sealed.as_ref().ok().map(|blob| store.unseal(&other, blob));
    classify_aead(
        opened.and_then(Result::ok).as_deref(),
        rebound.is_some_and(|r| r.is_err()),
    )
}

/// Pure: the canary must round-trip and must not open under another binding.
pub(crate) fn classify_aead(opened: Option<&[u8]>, rebound_refused: bool) -> Arm {
    match (opened == Some(CANARY_PLAINTEXT), rebound_refused) {
        (true, true) => Ok(()),
        (false, _) => Err((
            ProbeRefusalReason::ReviewStoreAeadCanaryFailed,
            "the sealed canary did not open under the data key".into(),
        )),
        (true, false) => Err((
            ProbeRefusalReason::ReviewStoreAeadCanaryFailed,
            "a blob re-bound to another owner opened".into(),
        )),
    }
}

fn aad_for(owner: &str) -> Vec<u8> {
    format!("{owner}|oauth_sessions.enc_blob|{SCHEMA_VERSION}").into_bytes()
}

fn cross_owner_arm(store: &ReviewStore) -> Arm {
    let counts = store.with_connection(canary_counts_rolled_back);
    match counts {
        Ok((own, other)) => classify_cross_owner(own, other),
        Err(e) => Err((
            ProbeRefusalReason::ReviewStoreCrossOwnerBleed,
            e.to_string(),
        )),
    }
}

/// Write a canary row for one owner, count it as that owner and as another,
/// then roll everything back so the probe leaves no trace.
fn canary_counts_rolled_back(conn: &Connection) -> Result<(i64, i64), StoreError> {
    conn.execute_batch("BEGIN TRANSACTION").map_err(db_error)?;
    let counts = (|| {
        conn.execute(INSERT_CANARY_ACCOUNT, [CANARY_OWNER])
            .map_err(db_error)?;
        let count = |owner: &str| -> Result<i64, StoreError> {
            conn.query_row(COUNT_ACCOUNTS_FOR_OWNER, [owner], |row| row.get(0))
                .map_err(db_error)
        };
        Ok((count(CANARY_OWNER)?, count(OTHER_OWNER)?))
    })();
    conn.execute_batch("ROLLBACK").map_err(db_error)?;
    counts
}

/// Pure: the owner sees exactly its canary; the other owner sees nothing.
pub(crate) fn classify_cross_owner(own_rows: i64, other_rows: i64) -> Arm {
    if own_rows == 1 && other_rows == 0 {
        Ok(())
    } else {
        Err((
            ProbeRefusalReason::ReviewStoreCrossOwnerBleed,
            format!("owner-scoped read saw {own_rows} own and {other_rows} foreign canary rows"),
        ))
    }
}

fn removal_arm(store: &ReviewStore) -> Arm {
    store
        .with_connection(removal_canary_rolled_back)
        .map_err(|e| (ProbeRefusalReason::ReviewStoreRemovalUnsafe, e.to_string()))
        .and_then(classify_removal)
}

/// Seed an account with one suggestion in each state (and a pending one of
/// another account), remove it, read what is left, then roll back.
fn removal_canary_rolled_back(conn: &Connection) -> Result<RemovalCanary, StoreError> {
    conn.execute_batch("BEGIN TRANSACTION").map_err(db_error)?;
    let left = (|| {
        conn.execute(
            INSERT_CANARY_GITHUB_ACCOUNT,
            duckdb::params![CANARY_OWNER, REMOVED_ACCOUNT],
        )
        .map_err(db_error)?;
        CANARY_SUGGESTIONS
            .iter()
            .try_for_each(|(subject, state, account)| {
                conn.execute(
                    INSERT_CANARY_SUGGESTION,
                    duckdb::params![CANARY_OWNER, subject, state, account],
                )
                .map(drop)
                .map_err(db_error)
            })?;
        remove_account_rows(conn, CANARY_OWNER, REMOVED_ACCOUNT as u64)?;
        let count = |sql: &str, params: &[&dyn duckdb::ToSql]| -> Result<i64, StoreError> {
            conn.query_row(sql, params, |row| row.get(0))
                .map_err(db_error)
        };
        let in_state = |state: &str, account: i64| {
            count(COUNT_CANARY_SUGGESTIONS, &[&CANARY_OWNER, &state, &account])
        };
        Ok(RemovalCanary {
            account_rows: count(
                COUNT_CANARY_GITHUB_ACCOUNTS,
                &[&CANARY_OWNER, &REMOVED_ACCOUNT],
            )?,
            pending: in_state("pending", REMOVED_ACCOUNT)?,
            declined: in_state("declined", REMOVED_ACCOUNT)?,
            published: in_state("published", REMOVED_ACCOUNT)?,
            other_account_pending: in_state("pending", KEPT_ACCOUNT)?,
        })
    })();
    conn.execute_batch("ROLLBACK").map_err(db_error)?;
    left
}

/// Pure: the removal took the account and its one pending suggestion, and
/// kept its declined and published keys and the other account's pending one.
pub(crate) fn classify_removal(left: RemovalCanary) -> Arm {
    let exact = RemovalCanary {
        account_rows: 0,
        pending: 0,
        declined: 1,
        published: 1,
        other_account_pending: 1,
    };
    if left == exact {
        Ok(())
    } else {
        Err((
            ProbeRefusalReason::ReviewStoreRemovalUnsafe,
            format!("a rolled-back account removal left {left:?}, expected {exact:?}"),
        ))
    }
}

/// What a rolled-back conditional insert added: from the listed canary
/// account, and from an account the owner does not list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ConditionalInsertCanary {
    pub(crate) from_listed: i64,
    pub(crate) from_unlisted: i64,
}

fn conditional_insert_arm(store: &ReviewStore) -> Arm {
    store
        .with_connection(conditional_insert_canary_rolled_back)
        .map_err(|e| (ProbeRefusalReason::ReviewStoreRemovalUnsafe, e.to_string()))
        .and_then(classify_conditional_insert)
}

/// List one canary account, insert one suggestion from it and one from an
/// unlisted account through the scan's conditional insert, count what
/// landed, then roll back.
fn conditional_insert_canary_rolled_back(
    conn: &Connection,
) -> Result<ConditionalInsertCanary, StoreError> {
    conn.execute_batch("BEGIN TRANSACTION").map_err(db_error)?;
    let added = (|| {
        conn.execute(
            INSERT_CANARY_GITHUB_ACCOUNT,
            duckdb::params![CANARY_OWNER, KEPT_ACCOUNT],
        )
        .map_err(db_error)?;
        let insert_from = |account: i64| {
            let source = SuggestionSource {
                account_id: account as u64,
                repo_id: 1,
                outside_default: None,
            };
            insert_if_listed(conn, CANARY_OWNER, &source, &canary_suggestion(account))?;
            conn.query_row(
                COUNT_CANARY_SUGGESTIONS,
                duckdb::params![CANARY_OWNER, "pending", account],
                |row| row.get(0),
            )
            .map_err(db_error)
        };
        Ok(ConditionalInsertCanary {
            from_listed: insert_from(KEPT_ACCOUNT)?,
            from_unlisted: insert_from(REMOVED_ACCOUNT)?,
        })
    })();
    conn.execute_batch("ROLLBACK").map_err(db_error)?;
    added
}

fn canary_suggestion(account: i64) -> Suggestion {
    Suggestion {
        key: SuggestionKey {
            subject: format!("probe:insert-{account}"),
            predicate: "embodies".into(),
            object: "probe-canary".into(),
        },
        confidence_bp: 0,
        evidence: vec![],
        why: vec![],
        source_repo: "probe/canary".into(),
    }
}

/// Pure: the insert landed for the listed account and nothing for the
/// unlisted one.
pub(crate) fn classify_conditional_insert(added: ConditionalInsertCanary) -> Arm {
    let exact = ConditionalInsertCanary {
        from_listed: 1,
        from_unlisted: 0,
    };
    if added == exact {
        Ok(())
    } else {
        Err((
            ProbeRefusalReason::ReviewStoreRemovalUnsafe,
            format!("a rolled-back conditional insert added {added:?}, expected {exact:?}"),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::DataKey;
    use proptest::prelude::*;

    proptest! {
        /// Universe: every (own, other) count pair. Only (1, 0) admits.
        #[test]
        fn cross_owner_arm_admits_only_exact_isolation(own in -2i64..4, other in -2i64..4) {
            prop_assert_eq!(classify_cross_owner(own, other).is_ok(), own == 1 && other == 0);
        }

        /// Universe: every count of what a removal left. Only the account and
        /// its pending suggestion gone, everything else kept, admits.
        #[test]
        fn removal_arm_admits_only_a_pending_only_delete(
            counts in proptest::array::uniform5(0i64..3),
        ) {
            let [account_rows, pending, declined, published, other_account_pending] = counts;
            let left = RemovalCanary { account_rows, pending, declined, published, other_account_pending };
            prop_assert_eq!(classify_removal(left).is_ok(), counts == [0, 0, 1, 1, 1]);
        }

        /// Universe: every count of what a conditional insert added. Only one
        /// from the listed account and none from the unlisted one admits.
        #[test]
        fn conditional_insert_arm_admits_only_an_insert_for_a_listed_source(
            from_listed in 0i64..3, from_unlisted in 0i64..3,
        ) {
            let added = ConditionalInsertCanary { from_listed, from_unlisted };
            prop_assert_eq!(classify_conditional_insert(added).is_ok(), (from_listed, from_unlisted) == (1, 0));
        }

        /// Universe: every opened plaintext x rebound outcome. Only the exact
        /// canary with a refused re-binding admits.
        #[test]
        fn aead_arm_admits_only_an_exact_round_trip_that_is_owner_bound(
            opened in proptest::option::of(proptest::collection::vec(any::<u8>(), 0..40)),
            exact in any::<bool>(),
            rebound_refused in any::<bool>(),
        ) {
            let opened = if exact { Some(CANARY_PLAINTEXT.to_vec()) } else { opened };
            let admits = opened.as_deref() == Some(CANARY_PLAINTEXT) && rebound_refused;
            prop_assert_eq!(classify_aead(opened.as_deref(), rebound_refused).is_ok(), admits);
        }
    }

    // bypass: the probe over a real store is one wiring example — it must
    // pass and must leave no canary row behind.
    #[test]
    fn a_fresh_store_passes_its_probe_and_keeps_no_canary() {
        let store = ReviewStore::open_in_memory(DataKey::generate()).unwrap();
        assert!(matches!(run(&store), ProbeOutcome::Ok));
        let left = store
            .with_connection(|c| {
                c.query_row(COUNT_ACCOUNTS_FOR_OWNER, [CANARY_OWNER], |r| {
                    r.get::<_, i64>(0)
                })
                .map_err(db_error)
            })
            .unwrap();
        assert_eq!(left, 0);
    }
}
