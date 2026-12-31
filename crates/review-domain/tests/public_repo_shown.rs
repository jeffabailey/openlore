//! ADR-016 D3: what each list a page renders keeps, and that it says when
//! it left something out. The pages are tested in the app; this holds the
//! pure filters they share.

use ports::claim_domain::{Confidence, Did, UnsignedClaim};
use ports::{PublicRepo, RepoName};
use review_domain::network_claim::{repos_named_by, shown_rows, NetworkClaimRow};
use review_domain::ownership::OwnershipRefusal;
use review_domain::public_repo::{claim_record_repos, shows_path, PublicRepoAnswer};
use review_domain::repo_scope::choice_keeping_hidden;
use review_domain::views::{
    import_removed_message, ownership_message, remove_import_confirm_page, shown_skips,
    shown_suggestions, ImportRow, OwnershipOutcome, SkipRow,
};
use review_ports::{
    ImportedRepo, RepoSkipReason, RepoSource, SavedRepoChoice, SkippedScanRepo, Suggestion,
    SuggestionKey,
};

const PUBLIC: &str = "priyaraman/tidepool";
const SECRET: &str = "acme/secret";

fn only_the_public_one() -> PublicRepoAnswer {
    let name = RepoName::parse_path(PUBLIC).expect("a repo name");
    let repo = PublicRepo {
        repo_id: 7,
        full_name: PUBLIC.to_string(),
    };
    PublicRepoAnswer::of([(name, repo)].into())
}

fn row(repo: &str) -> NetworkClaimRow {
    NetworkClaimRow {
        cid: format!("cid-{repo}"),
        author_did: "did:plc:priya".to_string(),
        subject: format!("github:{repo}"),
        object: "org.openlore.philosophy.memory-safety".to_string(),
        confidence_bp: 2_500,
        is_counter: false,
    }
}

fn suggestion(repo: &str, source: &str, evidence: &str) -> Suggestion {
    Suggestion {
        key: SuggestionKey {
            subject: format!("github:{repo}"),
            predicate: "embodiesPhilosophy".into(),
            object: "org.openlore.philosophy.memory-safety".into(),
        },
        confidence_bp: 2_500,
        evidence: vec![evidence.into()],
        why: vec![],
        source_repo: source.into(),
    }
}

fn skip(repo: &str) -> SkippedScanRepo {
    SkippedScanRepo {
        repo_id: 1,
        full_name: repo.to_string(),
        source: RepoSource::Account(1),
        reason: RepoSkipReason::MissingOrTransferred,
    }
}

/// The skipped repo `repo` as the queue shows it: named when the gate
/// confirmed it public, nameless when it did not.
fn skip_row(repo: &str, named: bool) -> SkipRow {
    SkipRow::of(&skip(repo), named)
}

#[test]
fn a_result_list_keeps_the_public_rows_and_says_when_one_is_hidden() {
    let answer = only_the_public_one();
    let both = [row(SECRET), row(PUBLIC)];
    assert_eq!(shown_rows(&both, &answer), (vec![row(PUBLIC)], true));
    assert_eq!(
        shown_rows(&[row(PUBLIC)], &answer),
        (vec![row(PUBLIC)], false)
    );
    let names: Vec<String> = repos_named_by(&[row(PUBLIC), row(SECRET), row(PUBLIC)])
        .iter()
        .map(RepoName::to_string)
        .collect();
    assert_eq!(names, [SECRET, PUBLIC]);
}

#[test]
fn a_queue_keeps_the_public_cards_and_says_when_one_is_hidden() {
    let answer = only_the_public_one();
    let shown = suggestion(PUBLIC, PUBLIC, "https://github.com/priyaraman/tidepool");
    for hidden in [
        suggestion(SECRET, PUBLIC, ""),
        suggestion(PUBLIC, SECRET, ""),
        suggestion(PUBLIC, PUBLIC, "https://github.com/acme/secret"),
    ] {
        assert_eq!(
            shown_suggestions(&[hidden, shown.clone()], &answer),
            (vec![shown.clone()], true)
        );
    }
    let all = [shown.clone()];
    assert_eq!(shown_suggestions(&all, &answer), (vec![shown], false));

    // A repo the scan passed over is said either way: ADR-016 I-PUB-1
    // withholds its NAME, not the line.
    let skips = [skip(SECRET), skip(PUBLIC)];
    assert_eq!(
        shown_skips(&skips, &answer),
        vec![skip_row(SECRET, false), skip_row(PUBLIC, true)]
    );
    assert_eq!(
        shown_skips(&skips[1..], &answer),
        vec![skip_row(PUBLIC, true)]
    );
}

#[test]
fn a_path_shows_only_while_its_repo_is_public() {
    let answer = only_the_public_one();
    assert!(shows_path(&answer, PUBLIC));
    assert!(!shows_path(&answer, SECRET));
    assert!(!shows_path(&answer, "not a path"));
}

#[test]
fn a_record_names_the_repos_of_its_subject_object_and_reason() {
    let claim = |subject: &str, object: &str, reason: &str| UnsignedClaim {
        subject: subject.into(),
        predicate: "embodiesPhilosophy".into(),
        object: object.into(),
        evidence: vec![],
        confidence: Confidence::from_basis_points(2_500),
        author_did: Did("did:plc:priya".into()),
        composed_at: "2026-12-30T00:00:00Z".into(),
        references: vec![],
        reason: Some(reason.into()),
    };
    let secret = "github.com/acme/secret";
    for (record, shows) in [
        (claim("github:priyaraman/tidepool", "x", "y"), true),
        (claim("github:acme/secret", "x", "y"), false),
        (claim("github:priyaraman/tidepool", secret, "y"), false),
        (claim("github:priyaraman/tidepool", "x", secret), false),
    ] {
        let repos = claim_record_repos(&record);
        assert_eq!(repos.shows(&only_the_public_one()), shows, "{record:?}");
    }
}

/// A Save carries only the rows she was shown; a hidden row stays as it was.
#[test]
fn a_save_leaves_a_hidden_choice_as_it_stands() {
    let saved = |repo_id: u64, ticked: bool| SavedRepoChoice {
        repo_id,
        full_name: format!("me/repo-{repo_id}"),
        ticked,
    };
    let hidden = [saved(8, true), saved(9, false)];
    assert_eq!(
        choice_keeping_hidden(&[], &[9].into(), &hidden),
        hidden.to_vec()
    );
}

#[test]
fn an_import_is_called_by_its_name_only_while_it_is_shown() {
    let import = ImportedRepo {
        repo_id: 7,
        full_name: PUBLIC.to_string(),
    };
    let shown = remove_import_confirm_page(&ImportRow::of(&import, true), 3, "csrf");
    assert!(shown.contains(PUBLIC) && shown.contains("3 pending suggestions"));
    let hidden = remove_import_confirm_page(&ImportRow::of(&import, false), 1, "csrf");
    assert!(!hidden.contains(PUBLIC) && hidden.contains("1 pending suggestion"));

    assert_eq!(
        import_removed_message(Some(PUBLIC), 1),
        "priyaraman/tidepool removed. Its 1 pending suggestion was deleted."
    );
    assert_eq!(
        import_removed_message(None, 2),
        "The repo removed. Its 2 pending suggestions were deleted."
    );
}

#[test]
fn a_missing_account_is_named_only_when_it_could_be_an_account() {
    let message = |typed: &str| {
        let refused = OwnershipOutcome::Refused(&OwnershipRefusal::AccountNotFound);
        ownership_message(refused, typed, "did:plc:priya", "priya.example")
    };
    assert!(message("priyaraman").contains("github.com/priyaraman"));
    assert!(!message("github.com/acme/secret").contains("secret"));
}
