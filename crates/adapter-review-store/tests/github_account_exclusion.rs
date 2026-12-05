//! ADR-002 §1 / D9: one DID per GitHub account, whichever way the account
//! was claimed. A claim is a recorded connection through GitHub OAuth OR a
//! bio-verified standing, and EITHER of them makes the account that DID's:
//! the other DID is refused, and nothing changes for it.
//!
//! These two cases exist because the exclusion has two independent sources.
//! A world where every claimed account carries both at once cannot tell them
//! apart: dropping the connection half, or the standing half, would leave it
//! green. Here each case gives the first DID exactly ONE of them.
//!
//! Driven through the store's own public port over a real DuckDB store. One
//! case writes a row the port itself would refuse — two DIDs holding one
//! GitHub account — because that is a state only a file written elsewhere can
//! be in, and the door must answer for it rather than pick one of them.

use adapter_review_store::{DataKey, ReviewStore};
use review_ports::{
    AccountAdmission, AccountAdmitted, AccountRefusal, AccountStatusWrite, ConnectedOwner,
    GithubAccountsRead, GithubAccountsWrite, KpiTally,
};

const HERS: &str = "did:plc:priyaraman7777777777777777";
const HIS: &str = "did:plc:dvolkov999999999999999999";
const THE_ACCOUNT: u64 = 4_210_001;
const HER_LOGIN: &str = "priyaraman";
const HIS_LOGIN: &str = "dvolkov";
const MOST_ACCOUNTS: usize = 3;

fn store() -> ReviewStore {
    ReviewStore::open_in_memory(DataKey::generate()).expect("a store of her own")
}

/// Both ways the other person could try to take the account: through GitHub,
/// and through a profile that names his DID.
fn he_tries_to_take_it(store: &ReviewStore) -> [AccountAdmission; 2] {
    [
        store
            .connect_account(HIS, HIS_LOGIN, THE_ACCOUNT, MOST_ACCOUNTS, KpiTally::NONE)
            .expect("the connect answers"),
        store
            .add_or_reverify(HIS, HIS_LOGIN, THE_ACCOUNT, MOST_ACCOUNTS, KpiTally::NONE)
            .expect("the profile check answers"),
    ]
}

fn then_he_got_nothing(store: &ReviewStore, answers: [AccountAdmission; 2]) {
    for answer in answers {
        assert_eq!(
            answer,
            AccountAdmission::Refused(AccountRefusal::HeldByAnotherOwner),
            "WHAT: his attempt was answered {answer:?}.\n\
             WHY: the GitHub account is already somebody else's here, so no \
             second person may take it, whichever door he comes through.\n\
             HOW: refuse an account another DID has claimed, by a recorded \
             connection or by a verified standing."
        );
    }
    let his = store.github_accounts(HIS).expect("his accounts");
    assert!(
        his.is_empty(),
        "WHAT: his accounts now hold {his:?}.\n\
         WHY: a refused attempt changes nothing for him.\n\
         HOW: leave no row behind when the account is refused."
    );
    assert!(
        store
            .verified_for_another_owner(HIS, THE_ACCOUNT)
            .expect("the read answers"),
        "WHAT: the store answers that no other DID holds that account.\n\
         WHY: she holds it, so every reader asking on his behalf must be \
         told so.\n\
         HOW: count a claim of either kind as another DID's."
    );
}

/// She connected the account through GitHub and a later profile check failed,
/// so her row carries the connection and NOT a verified standing. The
/// connection alone keeps the account hers.
#[test]
fn an_account_connected_through_github_stays_hers_after_her_profile_check_fails() {
    let store = store();
    assert_eq!(
        store
            .connect_account(HERS, HER_LOGIN, THE_ACCOUNT, MOST_ACCOUNTS, KpiTally::NONE)
            .expect("her connect answers"),
        AccountAdmission::Admitted(AccountAdmitted::Added)
    );
    store
        .mark_account_unverified(HERS, THE_ACCOUNT, "profile_missing_did")
        .expect("her re-check is recorded");
    let hers = store.github_accounts(HERS).expect("her accounts");
    assert!(
        hers.len() == 1 && !hers[0].verified,
        "the case needs her account listed and NOT verified: {hers:?}"
    );

    let answers = he_tries_to_take_it(&store);

    then_he_got_nothing(&store, answers);
    let hers_after = store.github_accounts(HERS).expect("her accounts");
    assert_eq!(hers_after, hers, "her own account is as it was");
}

/// Her profile named her DID and nobody connected the account through
/// GitHub, so her row carries a verified standing and NO connection. The
/// standing alone keeps the account hers.
#[test]
fn an_account_verified_by_her_profile_alone_is_refused_to_another_did() {
    let store = store();
    assert_eq!(
        store
            .add_or_reverify(HERS, HER_LOGIN, THE_ACCOUNT, MOST_ACCOUNTS, KpiTally::NONE)
            .expect("her profile check answers"),
        AccountAdmission::Admitted(AccountAdmitted::Added)
    );
    let hers = store.github_accounts(HERS).expect("her accounts");
    assert!(
        hers.len() == 1
            && hers[0].verified
            && hers[0].oauth == ports::claim_domain::authority::OauthProof::Absent,
        "the case needs her account verified with NO connection recorded: {hers:?}"
    );

    let answers = he_tries_to_take_it(&store);

    then_he_got_nothing(&store, answers);
    let hers_after = store.github_accounts(HERS).expect("her accounts");
    assert_eq!(hers_after, hers, "her own account is as it was");
}

/// A file that already holds the forbidden state — the same GitHub account
/// connected to two DIDs — makes the GitHub door answer that several people
/// hold it, instead of naming one of them. Which of the two it would have
/// named is nobody's to choose: the sign-in opens nothing.
#[test]
fn an_account_two_dids_are_connected_to_names_neither_of_them() {
    let dir = tempfile::tempdir().expect("a folder of her own");
    let path = dir.path().join("review-app.duckdb");
    let store = ReviewStore::open(&path, DataKey::new("d1", [7; 32]).expect("key"))
        .expect("a store of her own");
    assert_eq!(
        store
            .connect_account(HERS, HER_LOGIN, THE_ACCOUNT, MOST_ACCOUNTS, KpiTally::NONE)
            .expect("her connect answers"),
        AccountAdmission::Admitted(AccountAdmitted::Added)
    );
    assert_eq!(
        store
            .oauth_connected_owner(THE_ACCOUNT)
            .expect("the door asks"),
        ConnectedOwner::Owner(HERS.to_string()),
        "the case starts from the account being hers alone"
    );
    drop(store);

    // The row the port refuses to write, as a file written elsewhere can
    // already hold it: his DID connected to the very same account.
    let conn = duckdb::Connection::open(&path).expect("open the file");
    conn.execute_batch(&format!(
        "INSERT INTO github_accounts (owner_did, github_user_id, github_login_seen, status, \
         verified_at, last_checked_at, last_verdict, added_at, oauth_proven_at) VALUES \
         ('{HIS}', {THE_ACCOUNT}, '{HIS_LOGIN}', 'verified', now(), now(), 'oauth_connected', \
         now(), now());"
    ))
    .expect("the forbidden row");
    drop(conn);

    let store = ReviewStore::open(&path, DataKey::new("d1", [7; 32]).expect("key"))
        .expect("the file opens");
    let answer = store
        .oauth_connected_owner(THE_ACCOUNT)
        .expect("the door asks");

    assert_eq!(
        answer,
        ConnectedOwner::Several,
        "WHAT: the door was answered {answer:?} for an account two people are \
         connected to.\n\
         WHY: naming either of them would open one person's account to a \
         sign-in the other one proved; there is no right answer, so the door \
         must be told there is none and open nothing.\n\
         HOW: answer that several people hold the account instead of taking \
         the first row."
    );
}
