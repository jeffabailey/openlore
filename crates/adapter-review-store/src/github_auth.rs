//! `GithubAuthRequestPort` over `github_auth_requests` (ADR-003 §2): the
//! GitHub authorizations in flight, keyed by the HASH of their state secret,
//! so the file never holds the secret a browser carries.
//!
//! Single-use is the storage shape, not a flag: taking a row deletes it and
//! returns what it held in one statement (`expiry::take_github_auth`), so a
//! second return carrying the same state finds nothing to spend.

use duckdb::params;
use review_ports::{GithubAuthRequestPort, GithubAuthRow, ReviewStoreError};

use crate::secrets::port_error;
use crate::{db_error, expiry, in_transaction, ReviewStore};

const START_GITHUB_AUTH: &str = "INSERT INTO github_auth_requests
    (state_hash, purpose, owner_did_expected, created_at, expires_at)
    VALUES (?, ?, ?, now(), to_timestamp(?))";

impl GithubAuthRequestPort for ReviewStore {
    fn start_github_auth(
        &self,
        state_hash: &str,
        purpose: &str,
        owner_did_expected: Option<&str>,
        expires_at: i64,
        now: i64,
    ) -> Result<(), ReviewStoreError> {
        self.with_connection(|conn| {
            in_transaction(conn, |conn| {
                // Started and swept together: an authorization nobody came
                // back for leaves with the next one this owner starts, so
                // the table holds what is still answerable and no more.
                expiry::sweep_github_auth(conn, owner_did_expected, now)?;
                conn.execute(
                    START_GITHUB_AUTH,
                    params![state_hash, purpose, owner_did_expected, expires_at],
                )
                .map(drop)
                .map_err(db_error)
            })
        })
        .map_err(port_error)
    }

    fn take_github_auth(
        &self,
        state_hash: &str,
    ) -> Result<Option<GithubAuthRow>, ReviewStoreError> {
        self.with_connection(|conn| expiry::take_github_auth(conn, state_hash))
            .map_err(port_error)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::DataKey;
    use proptest::prelude::*;

    const LIFE: i64 = 600;

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(24))]

        /// Universe: the github_auth_requests rows of a fresh store. A
        /// started authorization is taken ONCE, with the purpose and the DID
        /// it was started for and its own expiry; the second take of the
        /// same state finds nothing, and an unknown state finds nothing.
        #[test]
        fn an_authorization_in_flight_is_taken_exactly_once(
            hash in "[0-9a-f]{16}", now in 1_700_000_000i64..1_900_000_000,
        ) {
            let store = ReviewStore::open_in_memory(DataKey::generate()).unwrap();
            let priya = "did:plc:priya";
            store.start_github_auth(&hash, "connect", Some(priya), now + LIFE, now).unwrap();

            prop_assert_eq!(store.take_github_auth("unknown-state").unwrap(), None);
            prop_assert_eq!(store.take_github_auth(&hash).unwrap(), Some(GithubAuthRow {
                purpose: "connect".to_string(),
                owner_did_expected: Some(priya.to_string()),
                expires_at: now + LIFE,
            }));
            prop_assert_eq!(store.take_github_auth(&hash).unwrap(), None);
        }

        /// Universe: the same rows. Starting one authorization sweeps the
        /// expired rows of that owner and the ownerless sign-in rows, and
        /// leaves every row that is still answerable, this owner's or not.
        #[test]
        fn starting_one_sweeps_the_expired_rows_of_that_owner_only(
            now in 1_700_000_000i64..1_900_000_000,
        ) {
            let store = ReviewStore::open_in_memory(DataKey::generate()).unwrap();
            let (priya, sam) = ("did:plc:priya", "did:plc:sam");
            // Each row is started by a clock EARLIER than every expiry
            // here, so only the last start's sweep can remove anything.
            let (before, started) = (now - LIFE, now - 2 * LIFE);
            store.start_github_auth("stale-priya", "connect", Some(priya), before, started).unwrap();
            store.start_github_auth("stale-signin", "signin", None, before, started).unwrap();
            store.start_github_auth("stale-sam", "connect", Some(sam), before, started).unwrap();
            store.start_github_auth("live-sam", "connect", Some(sam), now + LIFE, started).unwrap();

            store.start_github_auth("fresh-priya", "connect", Some(priya), now + LIFE, now).unwrap();

            prop_assert_eq!(store.take_github_auth("stale-priya").unwrap(), None);
            prop_assert_eq!(store.take_github_auth("stale-signin").unwrap(), None);
            prop_assert!(store.take_github_auth("stale-sam").unwrap().is_some());
            prop_assert!(store.take_github_auth("live-sam").unwrap().is_some());
            prop_assert!(store.take_github_auth("fresh-priya").unwrap().is_some());
        }
    }
}
