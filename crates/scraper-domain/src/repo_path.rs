//! `repo_path` — reading a repo path, the one way every rule reads it.
//!
//! The PATH vocabulary the evidence rules share (ADR-015 D2, Place): a path's
//! name, stem, extension and folders, and whether it sits in a place whose
//! files are not the repo's own evidence. PURE: `&str` in, values out.
//!
//! Extracted from `detect` so the rules that read a file's CONTENTS
//! (`content_rules`, `workflow`) read a path the same way the rules that read
//! the file LIST do — one owner for "where is this file", not two.

/// Folders whose files do not count as a repo's own evidence (ADR-015 D2,
/// Place). Matched against each DIRECTORY segment of a path, lowercased.
pub const EXCLUDED_PLACES: [&str; 25] = [
    "test",
    "tests",
    "testing",
    "testdata",
    "fixture",
    "fixtures",
    "example",
    "examples",
    "sample",
    "samples",
    "bench",
    "benches",
    "benchmark",
    "benchmarks",
    "demo",
    "demos",
    "doc",
    "docs",
    "vendor",
    "vendored",
    "third_party",
    ".devcontainer",
    "__tests__",
    "e2e",
    "node_modules",
];

/// The file name of a path (its last segment).
pub fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// The file name without its extension, lowercased.
pub fn file_stem(path: &str) -> String {
    let name = file_name(path);
    name.rsplit_once('.')
        .map_or(name, |(stem, _)| stem)
        .to_lowercase()
}

/// The file extension of a path, lowercased (empty when it has none).
pub fn extension(path: &str) -> String {
    file_name(path)
        .rsplit_once('.')
        .map_or(String::new(), |(_, ext)| ext.to_lowercase())
}

/// The directory segments of a path, outermost first.
pub fn directories(path: &str) -> Vec<&str> {
    let mut segments: Vec<&str> = path.split('/').collect();
    segments.pop();
    segments
}

/// Whether a path sits in a place whose files are not the repo's own evidence
/// (ADR-015 D2, Place). PURE.
pub fn is_excluded_place(path: &str) -> bool {
    directories(path)
        .iter()
        .any(|segment| EXCLUDED_PLACES.contains(&segment.to_lowercase().as_str()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The four readings of one path, pinned together: a name, its stem, its
    /// extension and the folders above it.
    #[test]
    fn a_path_reads_as_its_name_stem_extension_and_folders() {
        let path = "docs/rfcs/0001-Wire-Format.MD";
        assert_eq!(file_name(path), "0001-Wire-Format.MD");
        assert_eq!(file_stem(path), "0001-wire-format");
        assert_eq!(extension(path), "md");
        assert_eq!(directories(path), vec!["docs", "rfcs"]);
        // A file at the root has no folders above it, and a name with no dot
        // is all stem.
        assert_eq!(file_stem("Dockerfile"), "dockerfile");
        assert_eq!(extension("Dockerfile"), "");
        assert!(directories("Dockerfile").is_empty());
    }

    /// ADR-015 D2, Place: the excluded folders are matched by SEGMENT, at any
    /// depth, whatever their letter case — and a file merely NAMED like one is
    /// not in it.
    #[test]
    fn an_excluded_place_is_a_folder_segment_not_a_name() {
        for excluded in [
            "tests/fixtures/package-lock.json",
            "crate/Examples/demo.tf",
            ".devcontainer/devcontainer.json",
            "a/b/node_modules/c/openapi.yaml",
        ] {
            assert!(is_excluded_place(excluded), "{excluded}");
        }
        for counted in [
            "Cargo.lock",
            "src/tests.rs",
            "src/example.rs",
            "testing.md",
            "infra/main.tf",
        ] {
            assert!(!is_excluded_place(counted), "{counted}");
        }
    }
}
