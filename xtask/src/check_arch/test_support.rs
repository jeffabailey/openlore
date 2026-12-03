//! Shared fixtures for the rule modules' unit tests: a hand-built `Workspace`
//! and the real workspace root.

use super::*;

/// Helper: build a tiny `Workspace` from `(name, [deps])` pairs. All
/// listed names become workspace members; the dep graph is exactly
/// what the caller supplied.
pub(crate) fn ws(rows: &[(&str, &[&str])]) -> Workspace {
    let mut members = BTreeSet::new();
    let mut deps = BTreeMap::new();
    for (name, ds) in rows {
        members.insert((*name).to_string());
        let mut set = BTreeSet::new();
        for d in *ds {
            set.insert((*d).to_string());
        }
        deps.insert((*name).to_string(), set);
    }
    Workspace { members, deps }
}

pub(crate) fn real_workspace_root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("workspace root")
}
