//! What a sweep does to what the store holds about one repo name
//! (ADR-016 D8, I-PUB-2). PURE: the verdicts, and which repo a stored text
//! really names.
//!
//! Deleting cannot be undone, so the whole of this module is two rules:
//!
//! 1. **Only a definite answer from GitHub deletes.** A name GitHub did not
//!    answer about — no answer, a rate limit, a refused token, `FORBIDDEN`,
//!    a field left out, a bare null — is kept, whatever else the answer
//!    says. Hiding such a name is the gate's work (ADR-016 D1) and is
//!    immediate; this module is only about what LEAVES the store.
//! 2. **Only a repo the text really names is swept.** Free text is read for
//!    GitHub addresses and `github:` references only. `CI/CD`, `and/or`,
//!    `docs/README.md` and `snyk/actions` in a piece of evidence or a
//!    reason are not repo names, and a `NOT_FOUND` for `ci/cd` must never
//!    take an unrelated suggestion with it. A bare `owner/name` counts in a
//!    column that IS a repo path, and nowhere else.
//!
//! The answer the verdicts are read from is [`PublicRepos`], whose three
//! facts are exactly the three a sweep needs: which names were answered at
//! all, which are public under the very name asked for, and which are public
//! under ANOTHER name (a rename or a move).

use std::collections::{BTreeMap, BTreeSet};

use ports::{PublicRepos, RepoName};

use crate::public_repo::{repos_in_text, subject_names, SubjectNames};

/// What a sweep does with what the store holds under one name
/// (ADR-016 D8). The id a row holds decides which of its rows are meant;
/// the verdict itself is read from GitHub's answer alone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SweepVerdict {
    /// Nothing happens. The only verdict a name GitHub did not answer about
    /// can ever get.
    Keep,
    /// Nothing public is served under this name — private, gone, or a name
    /// nobody may read; GitHub does not say which. Everything held under it
    /// goes, whatever id a row holds.
    DeleteEverything,
    /// The name serves a public repo with this id: the name was reused, so
    /// what belongs to ANOTHER id goes and what belongs to this one stays.
    DeleteOtherThan(u64),
    /// The same repo under a new name: what names the repo with `repo_id`
    /// carries it over, what was recorded under the old name goes, and what
    /// belongs to another id under the old name goes too.
    Renamed { repo_id: u64, new_full_name: String },
}

/// What a sweep does with every name the store holds, given GitHub's answer
/// (ADR-016 D8). PURE + total.
///
/// | GitHub's answer for the name | Verdict |
/// |---|---|
/// | Not answered about | `Keep` |
/// | Public under the very name asked for, id `n` | `DeleteOtherThan(n)` |
/// | Public under another name, id `n` | `Renamed` |
/// | Answered, and nothing public under the name | `DeleteEverything` |
///
/// Letter case alone is not a rename: a name is one name however it is
/// spelt ([`RepoName`]), so a repo GitHub serves as `Acme/Tool` answers for
/// `acme/tool` under the very name that was asked.
pub fn sweep(names: &BTreeSet<RepoName>, answer: &PublicRepos) -> BTreeMap<RepoName, SweepVerdict> {
    names
        .iter()
        .map(|name| (name.clone(), verdict_for(name, answer)))
        .collect()
}

fn verdict_for(name: &RepoName, answer: &PublicRepos) -> SweepVerdict {
    if !answer.answered.contains(name) {
        return SweepVerdict::Keep;
    }
    if let Some(moved) = answer.elsewhere.get(name) {
        return SweepVerdict::Renamed {
            repo_id: moved.repo_id,
            new_full_name: moved.full_name.clone(),
        };
    }
    match answer.public.get(name) {
        Some(public) => SweepVerdict::DeleteOtherThan(public.repo_id),
        None => SweepVerdict::DeleteEverything,
    }
}

/// Every repo name a FREE text names (ADR-016 D8): a GitHub address or a
/// `github:` reference, and nothing else.
///
/// PURE and total. A piece of evidence, a signal, a counter's reason and a
/// plan's prose are free text: a bare `word/word` in one of them is not a
/// repo, so `CI/CD` and `docs/README.md` name nothing here.
pub fn names_in_free_text(text: &str) -> BTreeSet<RepoName> {
    repos_in_text(text).repos.into_iter().collect()
}

/// The repo a column that IS a repo path names: `full_name_seen`,
/// `full_name`, `source_repo` (ADR-088 §3, §4, §6). PURE.
pub fn name_of_path(path: &str) -> Option<RepoName> {
    RepoName::parse_path(path.trim())
}

/// Every repo a claim's SUBJECT names (ADR-016 D2), read by the one owner
/// of that rule. PURE.
pub fn names_in_subject(subject: &str) -> BTreeSet<RepoName> {
    match subject_names(subject) {
        SubjectNames::Repos(names) => names.into_iter().collect(),
        SubjectNames::NoRepo | SubjectNames::Never => BTreeSet::new(),
    }
}

/// Every repo name one stored JSON document names (ADR-016 D8): a plan's
/// record, a stored suggestion key.
///
/// The named fields of the plan types are read as what they are — `subject`
/// is a subject, a repo-path field is a path — and every other string is
/// free text. A document that is not JSON at all is read as free text
/// whole, so nothing is missed by a shape nobody foresaw.
pub fn names_in_json(document: &str) -> BTreeSet<RepoName> {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(document) else {
        return names_in_free_text(document);
    };
    let mut found = BTreeSet::new();
    read_json(&value, None, &mut found);
    found
}

/// The field names of the plan and suggestion types whose string is a
/// claim SUBJECT (`review_domain::plans`, `review_ports::SuggestionKey`).
const SUBJECT_FIELDS: [&str; 2] = ["subject", "target_subject"];

/// The field names whose string is a repo PATH (`owner/name`).
const PATH_FIELDS: [&str; 4] = ["source_repo", "full_name", "full_name_seen", "repo"];

/// Every repo the SUBJECT fields of one stored JSON document name: what the
/// document is about, as against what it merely mentions (ADR-016 D8). PURE.
pub fn subjects_in_json(document: &str) -> BTreeSet<RepoName> {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(document) else {
        return BTreeSet::new();
    };
    let mut found = BTreeSet::new();
    read_subjects(&value, None, &mut found);
    found
}

fn read_subjects(value: &serde_json::Value, field: Option<&str>, found: &mut BTreeSet<RepoName>) {
    match value {
        serde_json::Value::String(text) if field.is_some_and(|f| SUBJECT_FIELDS.contains(&f)) => {
            found.extend(names_in_subject(text));
        }
        serde_json::Value::Array(items) => {
            for (index, item) in items.iter().enumerate() {
                read_subjects(item, if index == 0 { field } else { None }, found);
            }
        }
        serde_json::Value::Object(fields) => {
            for (name, item) in fields {
                read_subjects(item, Some(name.as_str()), found);
            }
        }
        _ => {}
    }
}

/// Read `value` into `found`, knowing which field it was found under.
fn read_json(value: &serde_json::Value, field: Option<&str>, found: &mut BTreeSet<RepoName>) {
    match value {
        serde_json::Value::String(text) => {
            if field.is_some_and(|f| SUBJECT_FIELDS.contains(&f)) {
                found.extend(names_in_subject(text));
            } else if field.is_some_and(|f| PATH_FIELDS.contains(&f)) {
                found.extend(name_of_path(text));
            } else {
                found.extend(names_in_free_text(text));
            }
        }
        // A list keeps the field it is under: a key stored as
        // `[subject, predicate, object]` puts the subject first.
        serde_json::Value::Array(items) => {
            for (index, item) in items.iter().enumerate() {
                let under = if index == 0 { field } else { None };
                read_json(item, under, found);
            }
        }
        serde_json::Value::Object(fields) => {
            for (name, item) in fields {
                read_json(item, Some(name.as_str()), found);
            }
        }
        _ => {}
    }
}

/// Every repo name a stored suggestion KEY names: its first element is a
/// claim subject, the rest is free text (`adapter_review_store::plans`).
pub fn names_in_suggestion_key(stored: &str) -> BTreeSet<RepoName> {
    let Ok(key) = serde_json::from_str::<serde_json::Value>(stored) else {
        return names_in_free_text(stored);
    };
    let mut found = BTreeSet::new();
    read_json(&key, Some(SUBJECT_FIELDS[0]), &mut found);
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use ports::PublicRepo;
    use proptest::prelude::*;

    fn name(full: &str) -> RepoName {
        RepoName::parse_path(full).expect("a repo name")
    }

    fn named(full: &[&str]) -> BTreeSet<RepoName> {
        full.iter().map(|full| name(full)).collect()
    }

    /// What a plan is ABOUT is its subject fields alone, wherever they stand
    /// in the document; what it mentions is everything else that names a
    /// repo. A list passes its field on to its first element only.
    #[test]
    fn a_plan_is_about_its_subjects_and_mentions_the_rest() {
        let plan = serde_json::json!({
            "claim": {
                "subject": "github:tidal-labs/streamline",
                "evidence": ["https://github.com/acme/tool/blob/main/README.md"],
                "reason": "github:acme/other does CI/CD",
            },
            "target_subject": ["github:priyaraman/kelp", "github:acme/second"],
        })
        .to_string();
        assert_eq!(
            subjects_in_json(&plan),
            named(&["tidal-labs/streamline", "priyaraman/kelp"])
        );
        assert_eq!(
            names_in_json(&plan),
            named(&[
                "tidal-labs/streamline",
                "priyaraman/kelp",
                "acme/tool",
                "acme/other",
                "acme/second",
            ])
        );
        assert!(subjects_in_json("github:tidal-labs/streamline").is_empty());

        // Only the first element of a path field is a path.
        let paths = serde_json::json!({"repo": ["acme/tool", "docs/README.md"]}).to_string();
        assert_eq!(names_in_json(&paths), named(&["acme/tool"]));
    }

    /// A stored key is `[subject, predicate, object]`: the first element is
    /// read as a subject, in every form a subject takes, and the others are
    /// free text, where `CI/CD` names nothing.
    #[test]
    fn a_suggestion_key_names_the_repo_of_its_subject_only() {
        for subject in [
            "github:tidal-labs/streamline",
            "GitHub:Tidal-Labs%2FStreamline.git",
            "https://github.com/tidal-labs/streamline",
        ] {
            let key = serde_json::json!([subject, "embodies", "CI/CD"]).to_string();
            assert_eq!(
                names_in_suggestion_key(&key),
                named(&["tidal-labs/streamline"]),
                "{subject}"
            );
        }
        assert_eq!(
            names_in_suggestion_key("github:tidal-labs/streamline"),
            named(&["tidal-labs/streamline"]),
            "a key that is not JSON is still read"
        );
    }

    /// GitHub answered about every name in `names`, serving `public` under
    /// the very name asked for and `elsewhere` under another.
    fn answered(
        names: &[&str],
        public: &[(&str, u64)],
        elsewhere: &[(&str, &str, u64)],
    ) -> PublicRepos {
        PublicRepos {
            answered: named(names),
            public: public
                .iter()
                .map(|(full, id)| {
                    (
                        name(full),
                        PublicRepo {
                            repo_id: *id,
                            full_name: (*full).to_string(),
                        },
                    )
                })
                .collect(),
            elsewhere: elsewhere
                .iter()
                .map(|(full, now, id)| {
                    (
                        name(full),
                        PublicRepo {
                            repo_id: *id,
                            full_name: (*now).to_string(),
                        },
                    )
                })
                .collect(),
        }
    }

    fn verdict(full: &str, answer: &PublicRepos) -> SweepVerdict {
        sweep(&named(&[full]), answer)
            .remove(&name(full))
            .expect("a verdict for every name asked")
    }

    /// ADR-016 D8, row by row.
    // bypass: a closed table of ANSWERS; one case per row IS the universe.
    #[test]
    fn every_row_of_the_deletion_table_gets_its_verdict() {
        let watched = "tidal-labs/streamline";
        let table = [
            (
                "public, same name",
                answered(&[watched], &[(watched, 5)], &[]),
                SweepVerdict::DeleteOtherThan(5),
            ),
            (
                "letter case alone is not a rename",
                answered(&[watched], &[("Tidal-Labs/Streamline", 5)], &[]),
                SweepVerdict::DeleteOtherThan(5),
            ),
            (
                "answered, nothing public under the name",
                answered(&[watched], &[], &[]),
                SweepVerdict::DeleteEverything,
            ),
            (
                "public under another name",
                answered(&[watched], &[], &[(watched, "tidal-labs/streamline-rs", 5)]),
                SweepVerdict::Renamed {
                    repo_id: 5,
                    new_full_name: "tidal-labs/streamline-rs".to_string(),
                },
            ),
            (
                "no answer at all",
                answered(&[], &[], &[]),
                SweepVerdict::Keep,
            ),
        ];
        for (why, answer, expected) in table {
            assert_eq!(verdict(watched, &answer), expected, "{why}");
        }
    }

    /// A neighbour whose name begins with another's is another repo.
    #[test]
    fn a_name_that_begins_with_another_is_not_that_other_name() {
        let answer = answered(&["acme/tool"], &[], &[]);
        assert_eq!(
            verdict("acme/tool", &answer),
            SweepVerdict::DeleteEverything
        );
        assert_eq!(verdict("acme/tool-kit", &answer), SweepVerdict::Keep);
    }

    /// Free text names a repo only where it carries an address or a
    /// `github:` reference. The text that looks like a name and is not is
    /// what a wrong deletion is made of.
    #[test]
    fn free_text_names_a_repo_only_by_an_address_or_a_github_reference() {
        for text in [
            "https://github.com/tidal-labs/streamline",
            "see github.com/tidal-labs/streamline/blob/main/Cargo.lock",
            "github:tidal-labs/streamline",
            r#"["https://github.com/tidal-labs/streamline/blob/main/Cargo.lock"]"#,
        ] {
            assert!(
                names_in_free_text(text).contains(&name("tidal-labs/streamline")),
                "{text:?} names the repo"
            );
        }
        // Words with a slash between them are not repos, whatever GitHub
        // says about a repo of that name.
        for text in [
            "CI/CD runs on every push",
            "and/or",
            "docs/README.md",
            "uses: snyk/actions",
            "tidal-labs/streamline",
            "the lockfile at tidal-labs/streamline is committed",
        ] {
            assert!(
                names_in_free_text(text).is_empty(),
                "{text:?} is free text and names no repo: {:?}",
                names_in_free_text(text)
            );
        }
        // A column that IS a path reads the bare name, and only a name.
        assert_eq!(
            name_of_path("tidal-labs/streamline"),
            Some(name("tidal-labs/streamline"))
        );
        // A column that IS a repo path holds a repo path: whatever stands
        // in one is read as the name it spells, which is why free text is
        // never read this way.
        assert_eq!(name_of_path("CI/CD"), Some(name("ci/cd")));
        assert_eq!(name_of_path("not a path"), None);
        assert_eq!(name_of_path("a/b/c"), None);
        // And a subject reads the `github:` reference, never a bare name.
        assert!(names_in_subject("github:tidal-labs/streamline")
            .contains(&name("tidal-labs/streamline")));
        assert!(names_in_subject("ci/cd").is_empty());
    }

    /// A plan is stored as its record's JSON: its subject is a subject, its
    /// evidence and its reason are free text.
    #[test]
    fn a_stored_plan_names_its_subject_and_the_addresses_of_its_texts() {
        let watched = name("tidal-labs/streamline");
        let plan = serde_json::json!({
            "subject": "github:tidal-labs/streamline",
            "predicate": "embodies",
            "object": "dependency-pinning",
            "evidence": ["https://github.com/tidal-labs/streamline/blob/main/Cargo.lock"],
            "reason": "CI/CD does not pin and/or verify anything",
        })
        .to_string();
        assert_eq!(names_in_json(&plan), [watched.clone()].into());
        // A counter plan whose reason only reads like a name names nothing.
        let reason_only = serde_json::json!({
            "subject": "github:acme/other",
            "reason": "ci/cd and docs/README.md say so",
        })
        .to_string();
        assert_eq!(names_in_json(&reason_only), [name("acme/other")].into());
        // A stored suggestion key: `[subject, predicate, object]`.
        let key =
            serde_json::json!(["github:tidal-labs/streamline", "embodies", "ci/cd"]).to_string();
        assert_eq!(names_in_suggestion_key(&key), [watched].into());
        // Something that is not JSON at all is read as free text.
        assert!(names_in_json("ci/cd").is_empty());
        assert!(names_in_json("see https://github.com/acme/tool").contains(&name("acme/tool")));
    }

    /// Free text that reads like a name, generated.
    fn word_slash_word() -> impl Strategy<Value = String> {
        ("[a-z]{2,8}", "[a-z]{2,8}").prop_map(|(left, right)| format!("{left}/{right}"))
    }

    fn answers() -> impl Strategy<Value = PublicRepos> {
        (
            prop::collection::vec(0usize..4, 0..4),
            prop::collection::vec((0usize..4, 1u64..4, prop::bool::ANY), 0..4),
        )
            .prop_map(|(answered_names, served)| {
                let full = ["acme/tool", "acme/tool-kit", "a/b", "c/d"];
                let mut answer = PublicRepos {
                    answered: answered_names.iter().map(|i| name(full[*i])).collect(),
                    ..Default::default()
                };
                for (which, id, same_name) in served {
                    let asked = name(full[which]);
                    answer.answered.insert(asked.clone());
                    let repo = PublicRepo {
                        repo_id: id,
                        full_name: if same_name {
                            full[which].to_string()
                        } else {
                            format!("{}-moved", full[which])
                        },
                    };
                    if same_name {
                        answer.elsewhere.remove(&asked);
                        answer.public.insert(asked, repo);
                    } else {
                        answer.public.remove(&asked);
                        answer.elsewhere.insert(asked, repo);
                    }
                }
                answer
            })
    }

    proptest! {
        /// I-PUB-2's first half: nothing is touched without a definite
        /// answer from GitHub about that very name.
        #[test]
        fn nothing_is_touched_without_a_definite_answer(answer in answers()) {
            let names = named(&["acme/tool", "acme/tool-kit", "a/b", "c/d", "e/f"]);
            for (name, verdict) in sweep(&names, &answer) {
                prop_assert!(
                    verdict == SweepVerdict::Keep || answer.answered.contains(&name),
                    "{name:?} was touched on no answer"
                );
            }
        }

        /// Every name asked about gets exactly one verdict, and a name that
        /// is public under itself is never a rename.
        #[test]
        fn a_public_name_is_never_renamed(answer in answers()) {
            let names = named(&["acme/tool", "acme/tool-kit", "a/b", "c/d"]);
            let verdicts = sweep(&names, &answer);
            prop_assert_eq!(verdicts.len(), names.len());
            for (name, verdict) in verdicts {
                let renamed = matches!(verdict, SweepVerdict::Renamed { .. });
                prop_assert_eq!(renamed, answer.elsewhere.contains_key(&name));
            }
        }

        /// Free text never names a repo by a bare `word/word`, however many
        /// of them it carries: that is what keeps a `NOT_FOUND` for `ci/cd`
        /// from deleting somebody's suggestion.
        #[test]
        fn free_text_never_names_a_repo_by_a_bare_word_slash_word(
            words in prop::collection::vec(word_slash_word(), 0..5),
        ) {
            let text = words.join(" and ");
            prop_assert!(names_in_free_text(&text).is_empty(), "{text:?}");
            let json = serde_json::json!({
                "predicate": "embodies",
                "evidence": words.clone(),
                "reason": text.clone(),
            })
            .to_string();
            prop_assert!(names_in_json(&json).is_empty(), "{json}");
        }
    }
}
