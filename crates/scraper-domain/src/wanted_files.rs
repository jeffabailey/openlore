//! `wanted_files` — which files a content rule reads (ADR-015 D3).
//!
//! ONE owner for the vocabulary: the effect shell asks GitHub for these files,
//! and the pure rules read what came back. Two lists would drift, and the
//! drift is invisible — a rule reading a file the shell never asks for is
//! simply a rule that never fires (found in review, 2026-12-29).
//!
//! PURE: a path in, an answer out.

use crate::repo_path::extension;

/// Where GitHub Actions keeps the workflows a repo runs.
pub const WORKFLOW_FOLDER: &str = ".github/workflows/";

/// Whether `path` is a workflow GitHub Actions would run. The ONE test of the
/// folder and the extension, for the shell and the rules alike.
pub fn is_a_workflow_path(path: &str) -> bool {
    // The folder is case-sensitive: GitHub runs no other spelling of it.
    path.starts_with(WORKFLOW_FOLDER) && matches!(extension(path).as_str(), "yml" | "yaml")
}

/// The root manifests a content rule reads, matched by name whatever the
/// letter case: a repo may commit `cargo.toml` as readily as `Cargo.toml`.
pub const WANTED_MANIFESTS: [&str; 4] = [
    "tsconfig.json",
    "package.json",
    "cargo.toml",
    "pyproject.toml",
];

/// The root documents that may carry a project's SemVer promise (ADR-015 D2),
/// matched by STEM: these names are written in every case, and with any of
/// [`DOCUMENT_EXTENSIONS`] or none at all.
pub const WANTED_DOCUMENT_STEMS: [&str; 4] =
    ["readme", "contributing", "architecture", "changelog"];

/// The extensions a root document is written with. The empty one is a file
/// with no extension at all (`README`).
pub const DOCUMENT_EXTENSIONS: [&str; 6] = ["", "md", "markdown", "rst", "adoc", "txt"];

/// A release tool's own configuration: committing it is how a repo says the
/// tool releases it (ADR-015 D2). Matched by path, whatever the letter case.
pub const RELEASE_TOOL_CONFIGS: [&str; 8] = [
    ".changeset/config.json",
    "release-please-config.json",
    ".release-please-manifest.json",
    ".releaserc",
    ".releaserc.json",
    ".releaserc.yaml",
    ".releaserc.yml",
    "release.config.js",
];

/// How a wanted root file is preferred when the count limit bites: the plain
/// name a project almost always commits comes before the odd variant, so the
/// read is the same every time and is the one most repos need (ADR-015 D3).
///
/// Lower is read first.
pub fn root_file_rank(path: &str) -> u8 {
    let lowercase = path.to_lowercase();
    if RELEASE_TOOL_CONFIGS.contains(&lowercase.as_str()) {
        return 2;
    }
    if WANTED_MANIFESTS.contains(&lowercase.as_str()) {
        return 1;
    }
    // `README.md` before `README` before `readme.txt`: the plain markdown name
    // is what a reader and a rule expect to find.
    match extension(path).as_str() {
        "md" => 0,
        "markdown" | "rst" | "adoc" => 3,
        _ => 4,
    }
}

/// Whether `path` is a root file a content rule reads, by the name it was
/// committed with (ADR-015 D3). A release tool's configuration counts
/// wherever the tool keeps it; everything else counts at the ROOT only.
pub fn is_a_wanted_root_file(path: &str) -> bool {
    let lowercase = path.to_lowercase();
    if RELEASE_TOOL_CONFIGS.contains(&lowercase.as_str()) {
        return true;
    }
    if path.contains('/') {
        return false;
    }
    if WANTED_MANIFESTS.contains(&lowercase.as_str()) {
        return true;
    }
    let (stem, dotted) = lowercase
        .split_once('.')
        .map_or((lowercase.as_str(), ""), |(stem, rest)| (stem, rest));
    WANTED_DOCUMENT_STEMS.contains(&stem) && DOCUMENT_EXTENSIONS.contains(&dotted)
}

/// Whether `path` is any file the contents read asks for.
pub fn is_a_wanted_file(path: &str) -> bool {
    is_a_workflow_path(path) || is_a_wanted_root_file(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ADR-015 D3: a workflow is one by its folder, spelled as GitHub spells it,
    /// and its extension in any letter case — and nothing else is.
    #[test]
    fn a_workflow_is_its_folder_and_its_extension() {
        for workflow in [".github/workflows/ci.yml", ".github/workflows/Release.YAML"] {
            assert!(is_a_workflow_path(workflow), "{workflow}");
        }
        for other in [
            ".GitHub/Workflows/ci.yaml",
            ".github/workflows/README.md",
            ".github/actions/test/action.yml",
            "ci.yml",
            ".github/dependabot.yml",
        ] {
            assert!(!is_a_workflow_path(other), "{other}");
        }
    }

    /// ADR-015 D3: the root files, by the name the repo committed. A release
    /// tool's configuration counts where the tool keeps it; every other wanted
    /// file counts at the root only.
    #[test]
    fn a_wanted_root_file_is_named_as_the_repo_committed_it() {
        for wanted in [
            "README.md",
            "readme.rst",
            "CONTRIBUTING",
            "Changelog.txt",
            "ARCHITECTURE.adoc",
            "cargo.toml",
            "Cargo.toml",
            "tsconfig.json",
            ".changeset/config.json",
            ".releaserc.yaml",
            "release.config.js",
        ] {
            assert!(is_a_wanted_root_file(wanted), "{wanted}");
        }
        for other in [
            "docs/README.md",
            "README.png",
            "src/main.rs",
            "architecture.drawio",
            "packages/web/tsconfig.json",
        ] {
            assert!(!is_a_wanted_root_file(other), "{other}");
        }
    }

    /// The plain name is read before the odd variant, so a repo with more
    /// wanted files than the read takes is read the same way every time.
    #[test]
    fn the_plain_name_is_preferred_to_the_odd_variant() {
        let mut names = [
            "readme.txt",
            "Cargo.toml",
            "README.md",
            ".changeset/config.json",
            "CHANGELOG.rst",
        ];
        names.sort_by_key(|path| (root_file_rank(path), path.to_lowercase()));
        assert_eq!(
            names,
            [
                "README.md",
                "Cargo.toml",
                ".changeset/config.json",
                "CHANGELOG.rst",
                "readme.txt",
            ]
        );
    }
}
