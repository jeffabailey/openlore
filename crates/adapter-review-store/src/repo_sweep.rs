//! `RepoSweepPort` over every table that can name a repo (ADR-016 D8,
//! I-PUB-2): the one capability besides the forget that works ACROSS owners
//! (check-arch `review_store_owner_scoped_sql`).
//!
//! A repo GitHub no longer serves publicly under its name is nobody's to
//! keep, so every owner's rows under that name go, all in ONE transaction.
//! What the sweep must never reach is as much of its design as what it
//! deletes: `accounts`, `web_sessions`, `oauth_sessions`, `github_accounts`,
//! `github_links`, `scan_runs` and the anonymous `kpi_counters` name a
//! person or a run, never a repo, and no statement here names one of them.
//!
//! Which rows name the repo is NOT decided by SQL. Every candidate row is
//! read and handed to `review_domain::repo_sweep`, the pure owner of "which
//! repo does this stored text name" — so `acme/tool` can never take
//! `acme/tool-kit` with it, letter case is no difference, a name inside a
//! plan's JSON is found the way a page finds it, and a bare `word/word` in
//! free text (`CI/CD`, `and/or`, `docs/README.md`) names nothing at all.
//!
//! Two ids are never confused. A row's OWN id — `repo_id` beside
//! `full_name`, `source_repo_id` beside `source_repo` — belongs to that one
//! name and to no other name the row happens to mention. So a suggestion
//! about one repo whose evidence links to another is never deleted as
//! "the other repo under a reused id".
//!
//! Every row is read again INSIDE the transaction and deleted by its own
//! primary key, with its name in the statement, so a row that changed since
//! the names were read is judged on what it holds now.

use std::collections::BTreeMap;

use duckdb::{params, Connection};
use ports::RepoName;
use review_domain::repo_sweep::{
    name_of_path, names_in_free_text, names_in_json, names_in_subject, names_in_suggestion_key,
    subjects_in_json,
};
use review_ports::{RepoSweepAction, RepoSweepPort, ReviewStoreError, SweptCounts};

use crate::secrets::port_error;
use crate::{db_error, in_transaction, ReviewStore, StoreError};

/// Every repo name an owner's import holds.
const NAMED_IMPORTS: &str = "SELECT owner_did, repo_id, full_name_seen FROM imported_repos";
/// Every repo name a saved choice holds.
const NAMED_CHOICES: &str =
    "SELECT owner_did, github_user_id, repo_id, full_name_seen FROM repo_choices";
/// Every repo name a frozen scan plan holds.
const NAMED_SCAN_ROWS: &str =
    "SELECT owner_did, run_id, position, repo_id, full_name FROM scan_run_repos";
/// Every text of a suggestion a page can render, and the repo the scan read
/// it from (`source_repo` with `source_repo_id`, ADR-088 §4).
const NAMED_SUGGESTIONS: &str = "SELECT owner_did, subject, predicate, object, source_repo,
    evidence, signals, coalesce(published_uri, ''), coalesce(published_object, ''),
    coalesce(source_repo_id, 0) FROM suggestions";
/// Every open plan, as the plain JSON text it is stored as (ADR-089 §3).
const NAMED_PLANS: &str =
    "SELECT owner_did, plan_id, plan, coalesce(suggestion_key, '') FROM plans";

const DELETE_IMPORT_ROW: &str =
    "DELETE FROM imported_repos WHERE owner_did = ? AND repo_id = ? AND full_name_seen = ?";
const DELETE_CHOICE_ROW: &str = "DELETE FROM repo_choices
    WHERE owner_did = ? AND github_user_id = ? AND repo_id = ? AND full_name_seen = ?";
const DELETE_SCAN_ROW: &str = "DELETE FROM scan_run_repos
    WHERE owner_did = ? AND run_id = ? AND position = ? AND full_name = ?";
const DELETE_SUGGESTION_ROW: &str =
    "DELETE FROM suggestions WHERE owner_did = ? AND subject = ? AND predicate = ? AND object = ?";
const DELETE_PLAN_ROW: &str = "DELETE FROM plans WHERE owner_did = ? AND plan_id = ?";

const RENAME_IMPORT_ROW: &str = "UPDATE imported_repos SET full_name_seen = ?
    WHERE owner_did = ? AND repo_id = ? AND full_name_seen = ?";
const RENAME_CHOICE_ROW: &str = "UPDATE repo_choices SET full_name_seen = ?
    WHERE owner_did = ? AND github_user_id = ? AND repo_id = ? AND full_name_seen = ?";

/// What one sweep does with one row.
#[derive(Debug, Clone, PartialEq, Eq)]
enum RowVerdict {
    /// The row goes.
    Delete,
    /// The repo carries on under this name: a row that NAMES a repo takes
    /// it, a row that recorded work under the old name goes (ADR-016 D8).
    RenameTo(String),
}

/// One name a row carries: the name, the id the row holds for THAT name
/// (`None` where the name came from a text the row keeps no id for), and
/// whether the row is ABOUT that repo — its path, its subject — as against
/// merely mentioning it in a piece of evidence.
type RowName = (RepoName, Option<u64>, bool);

/// Every id one OWNER's id-bearing tables hold under a name
/// (`imported_repos`, `repo_choices`, `scan_run_repos`), read inside the
/// transaction before anything is deleted. Another owner's ids never count:
/// what her rows were about is told by HER rows.
type OwnerIds = BTreeMap<(String, RepoName), std::collections::BTreeSet<u64>>;

/// The actions by the name each is about. One action per name: the store
/// never has to guess which of two actions for one name was meant.
type Wanted = BTreeMap<RepoName, RepoSweepAction>;

fn wanted(actions: &[RepoSweepAction]) -> Wanted {
    actions
        .iter()
        .filter_map(|action| name_of_path(action.full_name()).map(|name| (name, action.clone())))
        .collect()
}

/// What the sweep does with a row that carries `names`.
///
/// Delete wins over a rename: a row that names one repo GitHub no longer
/// serves cannot stay because it also names a repo that was renamed.
///
/// A reused name is judged from the row's own id for that very name. A row
/// that is about the name and holds no id goes only when the same owner's
/// other rows say that the name was another repo's; a row that merely
/// mentions the name is left alone by [`RepoSweepAction::DeleteOtherThan`].
fn row_verdict(
    names: &[RowName],
    owner: &str,
    wanted: &Wanted,
    owner_ids: &OwnerIds,
) -> Option<RowVerdict> {
    let mut rename = None;
    for (name, held, is_about) in names {
        match wanted.get(name) {
            None => {}
            Some(RepoSweepAction::DeleteEverything { .. }) => return Some(RowVerdict::Delete),
            Some(RepoSweepAction::DeleteOtherThan { keeps, .. }) => {
                if held.is_some_and(|id| id != *keeps) {
                    return Some(RowVerdict::Delete);
                }
                // A row from before `source_repo_id` existed (schema v2)
                // holds no id of its own. What it was about is then told by
                // the same owner's id-bearing rows under that name: if they
                // name another repo and never the one GitHub serves now,
                // this row belongs to the repo the name was taken from.
                if *is_about && held.is_none() {
                    let hers = owner_ids.get(&(owner.to_string(), name.clone()));
                    let belongs_to_the_old_repo =
                        hers.is_some_and(|ids| !ids.is_empty() && !ids.contains(keeps));
                    if belongs_to_the_old_repo {
                        return Some(RowVerdict::Delete);
                    }
                }
            }
            Some(RepoSweepAction::Renamed {
                repo_id,
                new_full_name,
                ..
            }) => match held {
                // The row names the repo that moved: it follows it.
                Some(id) if id == repo_id => {
                    rename = Some(RowVerdict::RenameTo(new_full_name.clone()));
                }
                // Another repo once held this name: that is gone.
                Some(_) => return Some(RowVerdict::Delete),
                // A text under the old name: what it recorded goes with it.
                None => {
                    rename = Some(RowVerdict::RenameTo(new_full_name.clone()));
                }
            },
        }
    }
    rename
}

/// A `BIGINT` id column as the id it is; `0` is no repo's id (ADR-016 D1).
fn id_of(row: &duckdb::Row<'_>, index: usize) -> Result<Option<u64>, duckdb::Error> {
    let raw: i64 = row.get(index)?;
    Ok(u64::try_from(raw).ok().filter(|id| *id > 0))
}

/// One name a row carries with the row's own id, and the names its free
/// texts carry with no id, as one list.
fn row_names(
    own: (Option<RepoName>, Option<u64>),
    about: Vec<RepoName>,
    mentioned: Vec<RepoName>,
) -> Vec<RowName> {
    let (own_name, own_id) = own;
    let mut names: Vec<RowName> = Vec::new();
    if let Some(name) = own_name.clone() {
        names.push((name, own_id, true));
    }
    for name in about {
        if Some(&name) != own_name.as_ref() {
            names.push((name, None, true));
        }
    }
    for name in mentioned {
        if !names.iter().any(|(held, _, _)| *held == name) {
            names.push((name, None, false));
        }
    }
    names
}

/// Read every row of `sql`, with the key and the names each carries.
fn named_rows<K>(
    conn: &Connection,
    sql: &str,
    read: impl Fn(&duckdb::Row<'_>) -> Result<(K, Vec<RowName>), duckdb::Error>,
) -> Result<Vec<(K, Vec<RowName>)>, StoreError> {
    let mut statement = conn.prepare(sql).map_err(db_error)?;
    let rows = statement.query_map([], |row| read(row)).map_err(db_error)?;
    rows.collect::<Result<_, _>>().map_err(db_error)
}

type ImportKey = (String, i64, String);
type ChoiceKey = (String, i64, i64, String);
type ScanKey = (String, String, i32, String);
type SuggestionKeyRow = (String, String, String, String);
type PlanKey = (String, String);

fn import_rows(conn: &Connection) -> Result<Vec<(ImportKey, Vec<RowName>)>, StoreError> {
    named_rows(conn, NAMED_IMPORTS, |row| {
        let owner: String = row.get(0)?;
        let repo_id: i64 = row.get(1)?;
        let full_name: String = row.get(2)?;
        let names = row_names(
            (name_of_path(&full_name), id_of(row, 1)?),
            Vec::new(),
            Vec::new(),
        );
        Ok(((owner, repo_id, full_name), names))
    })
}

fn choice_rows(conn: &Connection) -> Result<Vec<(ChoiceKey, Vec<RowName>)>, StoreError> {
    named_rows(conn, NAMED_CHOICES, |row| {
        let owner: String = row.get(0)?;
        let account: i64 = row.get(1)?;
        let repo_id: i64 = row.get(2)?;
        let full_name: String = row.get(3)?;
        let names = row_names(
            (name_of_path(&full_name), id_of(row, 2)?),
            Vec::new(),
            Vec::new(),
        );
        Ok(((owner, account, repo_id, full_name), names))
    })
}

fn scan_rows(conn: &Connection) -> Result<Vec<(ScanKey, Vec<RowName>)>, StoreError> {
    named_rows(conn, NAMED_SCAN_ROWS, |row| {
        let owner: String = row.get(0)?;
        let run_id: String = row.get(1)?;
        let position: i32 = row.get(2)?;
        let full_name: String = row.get(4)?;
        let names = row_names(
            (name_of_path(&full_name), id_of(row, 3)?),
            Vec::new(),
            Vec::new(),
        );
        Ok(((owner, run_id, position, full_name), names))
    })
}

/// The suggestion rows, in every state. `source_repo` carries the row's own
/// id; the subject and the texts a page renders carry none of their own.
fn suggestion_rows(conn: &Connection) -> Result<Vec<(SuggestionKeyRow, Vec<RowName>)>, StoreError> {
    named_rows(conn, NAMED_SUGGESTIONS, |row| {
        let owner: String = row.get(0)?;
        let subject: String = row.get(1)?;
        let predicate: String = row.get(2)?;
        let object: String = row.get(3)?;
        let source_repo: String = row.get(4)?;
        let evidence: String = row.get(5)?;
        let signals: String = row.get(6)?;
        let published_uri: String = row.get(7)?;
        let published_object: String = row.get(8)?;
        let about: Vec<RepoName> = names_in_subject(&subject).into_iter().collect();
        let mut mentioned: Vec<RepoName> = Vec::new();
        for text in [
            &object,
            &evidence,
            &signals,
            &published_uri,
            &published_object,
        ] {
            mentioned.extend(names_in_free_text(text));
        }
        mentioned.sort();
        mentioned.dedup();
        let names = row_names(
            (name_of_path(&source_repo), id_of(row, 9)?),
            about,
            mentioned,
        );
        Ok(((owner, subject, predicate, object), names))
    })
}

/// The open plans, read from the plain JSON each is stored as. A plan holds
/// no repo id, so nothing here is ever judged by an id.
fn plan_rows(conn: &Connection) -> Result<Vec<(PlanKey, Vec<RowName>)>, StoreError> {
    named_rows(conn, NAMED_PLANS, |row| {
        let owner: String = row.get(0)?;
        let plan_id: String = row.get(1)?;
        let plan: String = row.get(2)?;
        let suggestion_key: String = row.get(3)?;
        let mut about: Vec<RepoName> = subjects_in_json(&plan).into_iter().collect();
        about.extend(subjects_in_json(&suggestion_key));
        about.sort();
        about.dedup();
        let mut mentioned: Vec<RepoName> = names_in_json(&plan).into_iter().collect();
        mentioned.extend(names_in_suggestion_key(&suggestion_key));
        mentioned.sort();
        mentioned.dedup();
        let names = row_names((None, None), about, mentioned);
        Ok(((owner, plan_id), names))
    })
}

/// Every name the store holds, once each.
fn all_named_repos(conn: &Connection) -> Result<Vec<String>, StoreError> {
    let mut found: std::collections::BTreeSet<RepoName> = std::collections::BTreeSet::new();
    let mut take = |rows: Vec<Vec<RowName>>| {
        found.extend(rows.into_iter().flatten().map(|(name, _, _)| name));
    };
    take(import_rows(conn)?.into_iter().map(|(_, n)| n).collect());
    take(choice_rows(conn)?.into_iter().map(|(_, n)| n).collect());
    take(scan_rows(conn)?.into_iter().map(|(_, n)| n).collect());
    take(suggestion_rows(conn)?.into_iter().map(|(_, n)| n).collect());
    take(plan_rows(conn)?.into_iter().map(|(_, n)| n).collect());
    Ok(found.iter().map(RepoName::full_name).collect())
}

/// Every id each owner's id-bearing tables hold under a name, read before
/// anything is deleted (ADR-016 D8).
fn owner_ids(conn: &Connection) -> Result<OwnerIds, StoreError> {
    let mut ids: OwnerIds = BTreeMap::new();
    let mut take = |rows: Vec<(String, Vec<RowName>)>| {
        for (owner, names) in rows {
            for (name, held, _) in names {
                if let Some(id) = held {
                    ids.entry((owner.clone(), name)).or_default().insert(id);
                }
            }
        }
    };
    take(
        import_rows(conn)?
            .into_iter()
            .map(|((owner, _, _), names)| (owner, names))
            .collect(),
    );
    take(
        choice_rows(conn)?
            .into_iter()
            .map(|((owner, _, _, _), names)| (owner, names))
            .collect(),
    );
    take(
        scan_rows(conn)?
            .into_iter()
            .map(|((owner, _, _, _), names)| (owner, names))
            .collect(),
    );
    Ok(ids)
}

fn sweep_in_transaction(
    conn: &Connection,
    actions: &[RepoSweepAction],
) -> Result<SweptCounts, StoreError> {
    let wanted = wanted(actions);
    let mut counts = SweptCounts::default();
    if wanted.is_empty() {
        return Ok(counts);
    }
    let owner_ids = owner_ids(conn)?;
    for ((owner, repo_id, full_name), names) in import_rows(conn)? {
        match row_verdict(&names, &owner, &wanted, &owner_ids) {
            None => {}
            Some(RowVerdict::Delete) => {
                conn.execute(DELETE_IMPORT_ROW, params![owner, repo_id, full_name])
                    .map_err(db_error)?;
                counts.imports_deleted += 1;
            }
            Some(RowVerdict::RenameTo(now)) => {
                conn.execute(RENAME_IMPORT_ROW, params![now, owner, repo_id, full_name])
                    .map_err(db_error)?;
                counts.renamed += 1;
            }
        }
    }
    for ((owner, account, repo_id, full_name), names) in choice_rows(conn)? {
        match row_verdict(&names, &owner, &wanted, &owner_ids) {
            None => {}
            Some(RowVerdict::Delete) => {
                conn.execute(
                    DELETE_CHOICE_ROW,
                    params![owner, account, repo_id, full_name],
                )
                .map_err(db_error)?;
                counts.choices_deleted += 1;
            }
            Some(RowVerdict::RenameTo(now)) => {
                conn.execute(
                    RENAME_CHOICE_ROW,
                    params![now, owner, account, repo_id, full_name],
                )
                .map_err(db_error)?;
                counts.renamed += 1;
            }
        }
    }
    // A scan read the repo under the old name, so its frozen plan row goes
    // whichever answer came: the next scan records it under the new one.
    for ((owner, run_id, position, full_name), names) in scan_rows(conn)? {
        if row_verdict(&names, &owner, &wanted, &owner_ids).is_some() {
            conn.execute(DELETE_SCAN_ROW, params![owner, run_id, position, full_name])
                .map_err(db_error)?;
            counts.scan_rows_deleted += 1;
        }
    }
    for ((owner, subject, predicate, object), names) in suggestion_rows(conn)? {
        if row_verdict(&names, &owner, &wanted, &owner_ids).is_some() {
            conn.execute(
                DELETE_SUGGESTION_ROW,
                params![owner, subject, predicate, object],
            )
            .map_err(db_error)?;
            counts.suggestions_deleted += 1;
        }
    }
    for ((owner, plan_id), names) in plan_rows(conn)? {
        if row_verdict(&names, &owner, &wanted, &owner_ids).is_some() {
            conn.execute(DELETE_PLAN_ROW, params![owner, plan_id])
                .map_err(db_error)?;
            counts.plans_deleted += 1;
        }
    }
    Ok(counts)
}

impl RepoSweepPort for ReviewStore {
    fn named_repos(&self) -> Result<Vec<String>, ReviewStoreError> {
        self.with_connection(all_named_repos).map_err(port_error)
    }

    fn apply_sweep(&self, actions: &[RepoSweepAction]) -> Result<SweptCounts, ReviewStoreError> {
        self.with_connection(|conn| {
            in_transaction(conn, |conn| sweep_in_transaction(conn, actions))
        })
        .map_err(port_error)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::DataKey;
    use review_ports::{
        GithubAccountsWrite, ImportedRepo, ImportedReposWrite, KpiTally, PlanKind, PlanRowStatus,
        PlannedScanRepo, PublishPlanPort, RepoChoiceWrite, RepoSource, ReviewStateWrite,
        SavedRepoChoice, ScanPlanRow, ScanRunPort, StoredPublishPlan, Suggestion, SuggestionKey,
    };

    const PRIYA: &str = "did:plc:aaaaaaaaaaaa";
    const DMITRI: &str = "did:plc:bbbbbbbbbbbb";
    const WATCHED: &str = "tidal-labs/streamline";
    const RENAMED: &str = "tidal-labs/streamline-rs";
    /// A neighbour whose name begins with the watched one's.
    const NEIGHBOUR: &str = "tidal-labs/streamline-kit";

    /// Every table of the store, dumped row for row (sorted), so a sweep
    /// that touched one row too many cannot hide.
    const UNIVERSE: [&str; 6] = [
        "imported_repos",
        "repo_choices",
        "scan_run_repos",
        "suggestions",
        "plans",
        "scan_runs",
    ];

    fn snapshot(store: &ReviewStore) -> Vec<(String, Vec<String>)> {
        store
            .with_connection(|conn| {
                UNIVERSE
                    .iter()
                    .map(|table| {
                        let sql = format!("SELECT * FROM {table}");
                        let mut statement = conn.prepare(&sql).map_err(db_error)?;
                        let mut rows: Vec<String> = statement
                            .query_map([], |row| {
                                let columns = row.as_ref().column_count();
                                Ok((0..columns)
                                    .map(|i| format!("{:?}", row.get::<_, duckdb::types::Value>(i)))
                                    .collect::<Vec<_>>()
                                    .join("|"))
                            })
                            .map_err(db_error)?
                            .collect::<Result<_, _>>()
                            .map_err(db_error)?;
                        rows.sort();
                        Ok((table.to_string(), rows))
                    })
                    .collect()
            })
            .expect("snapshot")
    }

    /// Every row of the store that holds `full_name` as a NAME — the law of
    /// ADR-016 §4. The name must end where it ends: a row about
    /// `tidal-labs/streamline-kit` does not hold `tidal-labs/streamline`.
    fn columns_holding(store: &ReviewStore, full_name: &str) -> Vec<String> {
        snapshot(store)
            .into_iter()
            .flat_map(|(table, rows)| {
                rows.into_iter()
                    .filter(|row| holds_name(row, full_name))
                    .map(move |row| format!("{table}: {row}"))
            })
            .collect()
    }

    /// Whether `row` spells `full_name` and does not go on as a name does.
    fn holds_name(row: &str, full_name: &str) -> bool {
        let row = row.to_ascii_lowercase();
        let wanted = full_name.to_ascii_lowercase();
        row.match_indices(&wanted).any(|(at, _)| {
            row[at + wanted.len()..]
                .chars()
                .next()
                .is_none_or(|next| !next.is_ascii_alphanumeric() && !"-_.".contains(next))
        })
    }

    fn suggestion_about(full_name: &str) -> Suggestion {
        Suggestion {
            key: SuggestionKey {
                subject: format!("github:{full_name}"),
                predicate: "embodies".into(),
                object: "dependency-pinning".into(),
            },
            confidence_bp: 7000,
            evidence: vec![format!(
                "https://github.com/{full_name}/blob/main/Cargo.lock"
            )],
            why: vec!["CI/CD and/or docs/README.md say so".into()],
            source_repo: full_name.to_string(),
        }
    }

    /// One owner who imported `repos`, ticked them, scanned them and has a
    /// suggestion and an open publish plan about each.
    fn seed(store: &ReviewStore, owner: &str, github_id: u64, repos: &[(&str, u64)]) {
        // A saved choice belongs to a listed GitHub account of hers.
        store
            .add_or_reverify(
                owner,
                &format!("gh-{github_id}"),
                github_id,
                3,
                KpiTally::NONE,
            )
            .unwrap();
        for (full_name, repo_id) in repos {
            let import = ImportedRepo {
                repo_id: *repo_id,
                full_name: (*full_name).to_string(),
            };
            store.add_import(owner, &import, KpiTally::NONE).unwrap();
            store
                .add_pending_from_import(owner, *repo_id, &[suggestion_about(full_name)])
                .unwrap();
        }
        let chosen: Vec<SavedRepoChoice> = repos
            .iter()
            .map(|(full_name, repo_id)| SavedRepoChoice {
                repo_id: *repo_id,
                full_name: (*full_name).to_string(),
                ticked: true,
            })
            .collect();
        store
            .save_choice(owner, github_id, &chosen, KpiTally::NONE)
            .unwrap();
        let run_id = format!("run-{owner}");
        store.start_scan(owner, &run_id).unwrap();
        let plan: Vec<ScanPlanRow> = repos
            .iter()
            .map(|(full_name, repo_id)| ScanPlanRow {
                repo: PlannedScanRepo {
                    repo_id: *repo_id,
                    full_name: (*full_name).to_string(),
                    source: RepoSource::Account(github_id),
                    outside_default: None,
                },
                status: PlanRowStatus::Planned,
            })
            .collect();
        store.record_plan(owner, &run_id, &plan).unwrap();
        for (full_name, repo_id) in repos {
            let record = serde_json::json!({
                "subject": format!("github:{full_name}"),
                "predicate": "embodies",
                "object": "dependency-pinning",
                "evidence": [format!("https://github.com/{full_name}/blob/main/Cargo.lock")],
                "reason": "CI/CD and/or docs/README.md",
            });
            store
                .put_publish_plan(
                    owner,
                    &StoredPublishPlan {
                        plan_id: format!("plan-{owner}-{repo_id}"),
                        kind: PlanKind::Publish,
                        key: suggestion_about(full_name).key,
                        record_json: record.to_string(),
                    },
                    4_102_444_800,
                )
                .unwrap();
        }
    }

    fn store_with_two_owners() -> ReviewStore {
        let store = ReviewStore::open_in_memory(DataKey::generate()).unwrap();
        seed(&store, PRIYA, 1, &[(WATCHED, 5), (NEIGHBOUR, 6)]);
        seed(&store, DMITRI, 2, &[(WATCHED, 5)]);
        store
    }

    fn delete_everything(full_name: &str) -> RepoSweepAction {
        RepoSweepAction::DeleteEverything {
            full_name: full_name.to_string(),
        }
    }

    /// ADR-016 D8: a repo GitHub no longer serves publicly leaves every
    /// table, for every owner, and takes nothing of the neighbour whose
    /// name begins with its own.
    #[test]
    fn a_repo_that_is_gone_leaves_every_table_for_every_owner() {
        let store = store_with_two_owners();
        assert!(
            !store.named_repos().unwrap().is_empty(),
            "the store names the repos it holds"
        );
        assert!(store.named_repos().unwrap().contains(&WATCHED.to_string()));

        let counts = store.apply_sweep(&[delete_everything(WATCHED)]).unwrap();

        assert_eq!(
            columns_holding(&store, WATCHED),
            Vec::<String>::new(),
            "no table may hold the name after the sweep"
        );
        assert_eq!(
            counts,
            SweptCounts {
                // Two owners, one suggestion, one import, one tick, one
                // scan row and one plan each.
                suggestions_deleted: 2,
                imports_deleted: 2,
                choices_deleted: 2,
                scan_rows_deleted: 2,
                plans_deleted: 2,
                renamed: 0,
            }
        );
        // The neighbour keeps everything, and so does the other owner's
        // half of it.
        assert_eq!(columns_holding(&store, NEIGHBOUR).len(), 5);
        assert!(!store.named_repos().unwrap().contains(&WATCHED.to_string()));
    }

    /// Deleting cannot be undone: with no definite answer there are no
    /// actions, and then every row of every table is left exactly as it was.
    #[test]
    fn a_sweep_with_no_definite_answer_leaves_every_row_unchanged() {
        let store = store_with_two_owners();
        let before = snapshot(&store);
        assert_eq!(store.apply_sweep(&[]).unwrap(), SweptCounts::default());
        assert_eq!(snapshot(&store), before, "nothing may change");
        // A name the store does not hold changes nothing either.
        assert_eq!(
            store
                .apply_sweep(&[delete_everything("acme/nothing")])
                .unwrap(),
            SweptCounts::default()
        );
        assert_eq!(snapshot(&store), before, "nothing may change");
    }

    /// ADR-016 D8: a renamed repo carries its import and its tick to the new
    /// name — onto a name the owner already holds, too — and what was
    /// recorded under the old name goes.
    #[test]
    fn a_rename_carries_the_import_and_the_tick_and_drops_what_was_recorded() {
        let store = ReviewStore::open_in_memory(DataKey::generate()).unwrap();
        // She already holds a repo of the name the rename ends at.
        seed(&store, PRIYA, 1, &[(WATCHED, 5), (RENAMED, 9)]);
        let counts = store
            .apply_sweep(&[RepoSweepAction::Renamed {
                full_name: WATCHED.to_string(),
                repo_id: 5,
                new_full_name: RENAMED.to_string(),
            }])
            .unwrap();

        assert_eq!(
            columns_holding(&store, WATCHED)
                .into_iter()
                .filter(|held| !held.contains(RENAMED))
                .collect::<Vec<_>>(),
            Vec::<String>::new(),
            "nothing stays under the old name"
        );
        assert_eq!(
            counts,
            SweptCounts {
                suggestions_deleted: 1,
                scan_rows_deleted: 1,
                plans_deleted: 1,
                renamed: 2,
                ..SweptCounts::default()
            }
        );
        // Both ids are listed under the new name, and the repo she already
        // held is untouched.
        let imports: Vec<String> = store
            .with_connection(|conn| {
                let mut statement = conn
                    .prepare("SELECT repo_id, full_name_seen FROM imported_repos WHERE owner_did = ? ORDER BY repo_id")
                    .map_err(db_error)?;
                let rows = statement
                    .query_map([PRIYA], |row| {
                        Ok(format!(
                            "{}:{}",
                            row.get::<_, i64>(0)?,
                            row.get::<_, String>(1)?
                        ))
                    })
                    .map_err(db_error)?;
                rows.collect::<Result<Vec<_>, _>>().map_err(db_error)
            })
            .unwrap();
        assert_eq!(
            imports,
            vec![format!("5:{RENAMED}"), format!("9:{RENAMED}")]
        );
    }

    /// ADR-016 D8: a row added after the names were read is judged on what
    /// it holds NOW — the id it carries decides, not the id the verdict was
    /// computed for.
    #[test]
    fn a_row_added_after_the_names_were_read_is_judged_on_its_own_id() {
        let store = ReviewStore::open_in_memory(DataKey::generate()).unwrap();
        seed(&store, PRIYA, 1, &[(WATCHED, 5)]);
        // GitHub says the name now serves repo 77: what belongs to 5 goes.
        // Meanwhile she imported the NEW repo under the same name.
        seed(&store, DMITRI, 2, &[(WATCHED, 77)]);
        let counts = store
            .apply_sweep(&[RepoSweepAction::DeleteOtherThan {
                full_name: WATCHED.to_string(),
                keeps: 77,
            }])
            .unwrap();

        assert_eq!(
            counts,
            SweptCounts {
                suggestions_deleted: 1,
                imports_deleted: 1,
                choices_deleted: 1,
                scan_rows_deleted: 1,
                // Her plan holds no id, but her other rows name repo 5 and
                // never 77, so the plan was about the repo the name was
                // taken from and goes with it (ADR-016 D8).
                plans_deleted: 1,
                renamed: 0,
            },
            "only what belongs to the id that is gone"
        );
        let left = columns_holding(&store, WATCHED);
        assert!(
            left.iter().all(|row| !row.contains("5|")),
            "nothing of the old repo stays: {left:#?}"
        );
        assert_eq!(
            left.iter().filter(|row| row.contains("77")).count(),
            5,
            "the new repo's own rows stay — its import, tick, scan row, \
             suggestion and plan: {left:#?}"
        );
    }

    /// A suggestion from before `source_repo_id` existed (schema v2 added
    /// the column; every row written under v1 holds NULL there).
    fn seed_old_suggestion(store: &ReviewStore, owner: &str, full_name: &str, object: &str) {
        store
            .with_connection(|conn| {
                conn.execute(
                    "INSERT INTO suggestions (owner_did, subject, predicate, object,
                         confidence_bp, evidence, signals, source_repo, state,
                         first_suggested_at, state_changed_at)
                     VALUES (?, ?, 'embodies', ?, 7000, '[]', '[]', ?, 'pending', now(), now())",
                    params![
                        owner,
                        format!("github:{full_name}"),
                        object,
                        full_name.to_string()
                    ],
                )
                .map(drop)
                .map_err(db_error)
            })
            .unwrap();
    }

    /// ADR-016 D8: a row with no id of its own belongs to the repo the same
    /// OWNER's id-bearing rows name. Only then does a reused name take it.
    #[test]
    fn an_old_suggestion_without_an_id_follows_its_owners_other_rows() {
        let reused = RepoSweepAction::DeleteOtherThan {
            full_name: WATCHED.to_string(),
            keeps: 77,
        };
        // Her other rows hold the OLD id only: the suggestion was about the
        // repo the name was taken from, so it goes.
        let store = ReviewStore::open_in_memory(DataKey::generate()).unwrap();
        seed(&store, PRIYA, 1, &[(WATCHED, 5)]);
        seed_old_suggestion(&store, PRIYA, WATCHED, "old-id-only");
        assert_eq!(
            store
                .apply_sweep(std::slice::from_ref(&reused))
                .unwrap()
                .suggestions_deleted,
            2,
            "the scan's row and the old row both belonged to repo 5"
        );

        // She holds BOTH ids: her old row may be about the repo that is
        // still there, so it stays.
        let store = ReviewStore::open_in_memory(DataKey::generate()).unwrap();
        seed(&store, PRIYA, 1, &[(WATCHED, 5)]);
        store
            .add_import(
                PRIYA,
                &ImportedRepo {
                    repo_id: 77,
                    full_name: WATCHED.to_string(),
                },
                KpiTally::NONE,
            )
            .unwrap();
        seed_old_suggestion(&store, PRIYA, WATCHED, "both-ids");
        assert_eq!(
            store
                .apply_sweep(std::slice::from_ref(&reused))
                .unwrap()
                .suggestions_deleted,
            1,
            "only the row that holds the old id goes"
        );

        // No id anywhere: nothing says which repo it was about, so it stays.
        let store = ReviewStore::open_in_memory(DataKey::generate()).unwrap();
        seed_old_suggestion(&store, PRIYA, WATCHED, "no-id-anywhere");
        assert_eq!(
            store.apply_sweep(std::slice::from_ref(&reused)).unwrap(),
            SweptCounts::default()
        );

        // Another owner's id tells nothing about HER row.
        let store = ReviewStore::open_in_memory(DataKey::generate()).unwrap();
        seed(&store, DMITRI, 2, &[(WATCHED, 5)]);
        seed_old_suggestion(&store, PRIYA, WATCHED, "his-id-not-hers");
        assert_eq!(
            store.apply_sweep(&[reused]).unwrap().suggestions_deleted,
            1,
            "his rows about repo 5 go, hers stays"
        );
    }

    /// A suggestion about one repo whose evidence links to another is not
    /// deleted as "the other repo under a reused id": the row's id belongs
    /// to its own source repo and to no other name it mentions.
    #[test]
    fn the_id_of_a_row_belongs_only_to_the_name_it_stands_beside() {
        let store = ReviewStore::open_in_memory(DataKey::generate()).unwrap();
        seed(&store, PRIYA, 1, &[(WATCHED, 5)]);
        // The suggestion about the watched repo also links to acme/tool.
        let mut linking = suggestion_about(WATCHED);
        linking.key.object = "test-driven".into();
        linking.evidence = vec!["https://github.com/acme/tool/blob/main/README.md".into()];
        store.add_pending_from_import(PRIYA, 5, &[linking]).unwrap();

        // acme/tool's name was reused by repo 9; the suggestion holds id 5,
        // which is the watched repo's id, not acme/tool's.
        let counts = store
            .apply_sweep(&[RepoSweepAction::DeleteOtherThan {
                full_name: "acme/tool".to_string(),
                keeps: 9,
            }])
            .unwrap();
        assert_eq!(
            counts,
            SweptCounts::default(),
            "nothing of hers belongs to acme/tool"
        );
        assert_eq!(columns_holding(&store, WATCHED).len(), 6);
    }

    /// ADR-016 D8 and section 4: once GitHub says that a linked repo is not
    /// public, no table keeps its name, so the suggestion whose evidence
    /// links to it goes, although it is about a repo that stays public.
    /// Everything else about the public repo stays.
    #[test]
    fn a_suggestion_that_links_to_a_repo_gone_private_goes_and_its_siblings_stay() {
        let store = ReviewStore::open_in_memory(DataKey::generate()).unwrap();
        seed(&store, PRIYA, 1, &[(WATCHED, 5)]);
        let before = columns_holding(&store, WATCHED).len();
        let mut linking = suggestion_about(WATCHED);
        linking.key.object = "test-driven".into();
        linking.evidence = vec!["https://github.com/acme/tool/blob/main/README.md".into()];
        store.add_pending_from_import(PRIYA, 5, &[linking]).unwrap();
        assert!(!columns_holding(&store, "acme/tool").is_empty(), "setup");

        let counts = store
            .apply_sweep(&[RepoSweepAction::DeleteEverything {
                full_name: "acme/tool".to_string(),
            }])
            .unwrap();
        assert_eq!(
            counts,
            SweptCounts {
                suggestions_deleted: 1,
                ..SweptCounts::default()
            }
        );
        assert!(columns_holding(&store, "acme/tool").is_empty());
        assert_eq!(columns_holding(&store, WATCHED).len(), before);
    }

    /// A row that only MENTIONS a name says nothing about whose repo it was:
    /// her import of the old acme/tool goes when another repo takes the
    /// name, and her suggestion about the watched repo stays, link and all.
    #[test]
    fn a_reused_name_takes_no_row_that_only_links_to_it() {
        let store = ReviewStore::open_in_memory(DataKey::generate()).unwrap();
        seed(&store, PRIYA, 1, &[(WATCHED, 5)]);
        let mut linking = suggestion_about(WATCHED);
        linking.key.object = "test-driven".into();
        linking.evidence = vec!["https://github.com/acme/tool/blob/main/README.md".into()];
        store.add_pending_from_import(PRIYA, 5, &[linking]).unwrap();
        let tool = ImportedRepo {
            repo_id: 8,
            full_name: "acme/tool".to_string(),
        };
        store.add_import(PRIYA, &tool, KpiTally::NONE).unwrap();

        let counts = store
            .apply_sweep(&[RepoSweepAction::DeleteOtherThan {
                full_name: "acme/tool".to_string(),
                keeps: 9,
            }])
            .unwrap();
        assert_eq!(
            counts,
            SweptCounts {
                imports_deleted: 1,
                ..SweptCounts::default()
            }
        );
    }

    /// The old name now leads to a repo with ANOTHER id: what she holds under
    /// it was about a repo that is gone, so it goes and is not renamed.
    #[test]
    fn a_rename_of_another_repo_carries_nothing_of_hers_over() {
        let store = ReviewStore::open_in_memory(DataKey::generate()).unwrap();
        seed(&store, PRIYA, 1, &[(WATCHED, 5)]);
        let counts = store
            .apply_sweep(&[RepoSweepAction::Renamed {
                full_name: WATCHED.to_string(),
                repo_id: 77,
                new_full_name: "tidal-labs/current-rs".to_string(),
            }])
            .unwrap();
        assert_eq!(counts.renamed, 0);
        assert_eq!(counts.imports_deleted, 1);
        assert_eq!(counts.choices_deleted, 1);
        assert!(columns_holding(&store, WATCHED).is_empty());
        assert!(columns_holding(&store, "tidal-labs/current-rs").is_empty());
    }
}
