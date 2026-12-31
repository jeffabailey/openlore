// ---------------------------------------------------------------------------
// review_app_test_fault_seam (review-app-repos-and-accounts, DWD-RRA-16)
// ---------------------------------------------------------------------------
// `REVIEW_APP_TEST_FAULT` lets the MG-3 acceptance scenario cut the v1 -> v2
// store update off just before COMMIT. A release binary refuses to start with
// the variable set (config.rs `TestFaultInRelease`), and must not even know
// the fault names: every occurrence of a fault name sits behind a
// `#[cfg(...)]` gate, like the viewer fault seams above.

use super::*;

/// The fault names the review app's development build honours, each with
/// the store variant it maps to (review R7): a release build must not even
/// hold the variant. `refuse_*` name a scan write the store refuses: every
/// time it is called (fix-repos-read-truthful S1), or — `*_after_first` —
/// every time after the run's first mark (fix-repos-read-across-resume S1).
const REVIEW_APP_TEST_FAULT_TOKENS: &[&str] = &[
    "migrate_before_commit",
    "StopBeforeCommit",
    "refuse_mark_repo_read",
    "RefuseMarkRepoRead",
    "refuse_mark_repo_read_after_first",
    "RefuseMarkRepoReadAfterFirst",
    "refuse_record_account_checks",
    "gate_holds_nothing",
    "GateHoldsNothing",
    "RefuseRecordAccountChecks",
];

/// The source trees the review-app test-fault guard scans.
const REVIEW_APP_TEST_FAULT_GUARDED_DIRS: &[&str] = &[
    "crates/openlore-review-app/src",
    "crates/adapter-review-store/src",
];

/// Effect shell for the review-app test-fault release-build guard: every
/// source under [`REVIEW_APP_TEST_FAULT_GUARDED_DIRS`] with an UNGATED
/// [`REVIEW_APP_TEST_FAULT_TOKENS`] entry. A missing tree is "nothing to scan".
pub fn scan_review_app_test_fault_guard(workspace_root: &Path) -> anyhow::Result<Vec<String>> {
    let mut findings = Vec::new();
    for dir in REVIEW_APP_TEST_FAULT_GUARDED_DIRS {
        for path in rust_sources_under(&workspace_root.join(dir)) {
            let src = std::fs::read_to_string(&path)?;
            for token in REVIEW_APP_TEST_FAULT_TOKENS {
                if let Some(line) = classify_cfg_gated_token(&src, token) {
                    findings.push(format!(
                        "{}: test fault `{token}` is NOT behind a `#[cfg(...)]` gate — a \
                         release binary would honour REVIEW_APP_TEST_FAULT \
                         (review_app_test_fault_seam, DWD-RRA-16): {}",
                        path.display(),
                        line
                    ));
                }
            }
        }
    }
    Ok(findings)
}
