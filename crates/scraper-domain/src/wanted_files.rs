//! `wanted_files` — which files a content rule reads (ADR-015 D3).
//!
//! ONE owner for the vocabulary: the effect shell asks GitHub for these files,
//! and the pure rules read what came back. Two lists would drift, and the
//! drift is invisible — a rule reading a file the shell never asks for is
//! simply a rule that never fires (found in review, 2026-12-29).
//!
//! PURE: a path in, an answer out.

use crate::repo_path::{directories, extension, file_name, is_excluded_place};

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

/// The root documents that may carry a project's SemVer promise (ADR-015 D2,
/// I2b), matched by STEM: these names are written in every case, and with any
/// of [`DOCUMENT_EXTENSIONS`] or none at all.
///
/// A project that keeps its versioning policy out of the README writes it in
/// the document a releaser reads: RELEASE, RELEASES, RELEASING or VERSIONING
/// (ADR-015 D2, I2b).
pub const WANTED_DOCUMENT_STEMS: [&str; 8] = [
    "readme",
    "contributing",
    "architecture",
    "changelog",
    "release",
    "releases",
    "releasing",
    "versioning",
];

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

/// Whether `path` is a `tsconfig` another `tsconfig` of this repo may EXTEND
/// (ADR-015 D2, I2b). PURE.
///
/// Its name holds `tsconfig` and ends in `.json`, and it sits at the root or
/// ONE folder deep — deeper than that nothing extends without leaving the
/// shared layout repos use. A plain `tsconfig.json` inside a folder is that
/// package's own settings and is not read; the ROOT `tsconfig.json` is, as the
/// file every answer starts from. An excluded place is excluded here too
/// (ADR-015 D2, Place): a test's or an example's compiler settings are not
/// the repo's.
pub fn is_a_wanted_tsconfig(path: &str) -> bool {
    let name = file_name(path).to_lowercase();
    let folders = directories(path);
    name.contains("tsconfig")
        && name.ends_with(".json")
        && folders.len() <= 1
        && !(folders.len() == 1 && name == "tsconfig.json")
        && !is_excluded_place(path)
}

/// Whether `path` is a wanted `tsconfig` OTHER than the root `tsconfig.json`:
/// a file that matters only when that one extends it. PURE.
pub fn is_a_shared_tsconfig(path: &str) -> bool {
    is_a_wanted_tsconfig(path) && !path.eq_ignore_ascii_case("tsconfig.json")
}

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
    // A `tsconfig` that another file may extend is read LAST, so it never
    // takes the place of another file (ADR-015 D2, I2b). The ROOT
    // `tsconfig.json` is a manifest and keeps its own rank.
    if is_a_shared_tsconfig(path) {
        return 5;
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
    is_a_workflow_path(path) || is_a_wanted_root_file(path) || is_a_wanted_tsconfig(path)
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
    /// wanted files than the read takes is read the same way every time — and
    /// a `tsconfig` another file may extend is read LAST of all, so it never
    /// takes another file's place (ADR-015 D2, I2b).
    #[test]
    fn the_plain_name_is_preferred_to_the_odd_variant() {
        let mut names = [
            "readme.txt",
            "Cargo.toml",
            "README.md",
            ".changeset/config.json",
            "CHANGELOG.rst",
            "tsconfig.base.json",
            ".configs/tsconfig.base.json",
            "tsconfig.json",
        ];
        names.sort_by_key(|path| (root_file_rank(path), path.to_lowercase()));
        assert_eq!(
            names,
            [
                "README.md",
                "Cargo.toml",
                "tsconfig.json",
                ".changeset/config.json",
                "CHANGELOG.rst",
                "readme.txt",
                ".configs/tsconfig.base.json",
                "tsconfig.base.json",
            ]
        );
    }

    /// ADR-015 D2, I2b: a `tsconfig` another one may extend is read when its
    /// name holds `tsconfig`, ends in `.json`, and sits at the root or one
    /// folder deep — never a package's own plain `tsconfig.json`, and never
    /// one in an excluded place.
    #[test]
    fn a_tsconfig_another_one_may_extend_is_read_at_the_root_or_one_folder_deep() {
        for wanted in [
            "tsconfig.json",
            "tsconfig.base.json",
            "tsconfig.strict.json",
            ".configs/tsconfig.base.json",
            "configs/tsconfig.json.json",
            "TSConfig.Base.JSON",
            "packages/tsconfig.base.json",
        ] {
            assert!(is_a_wanted_tsconfig(wanted), "{wanted}");
            assert!(is_a_wanted_file(wanted), "{wanted}");
        }
        for other in [
            // A package's own settings configure that package.
            "packages/web/tsconfig.json",
            "apps/tsconfig.json",
            // Deeper than one folder.
            "packages/web/tsconfig.base.json",
            // An excluded place is not the repo's own evidence.
            "examples/tsconfig.base.json",
            "docs/tsconfig.base.json",
            // Not a `tsconfig`, or not JSON.
            "tsconfig.base.jsonc",
            "jsconfig.json",
            "package.json",
        ] {
            assert!(!is_a_wanted_tsconfig(other), "{other}");
            // `package.json` is read for another rule.
            assert_eq!(is_a_wanted_file(other), other == "package.json", "{other}");
        }
    }

    /// ADR-015 D2, I2b: the documents a releaser reads may carry the
    /// versioning policy, so the read asks for them too.
    #[test]
    fn the_release_documents_are_read_too() {
        for wanted in [
            "RELEASE.md",
            "RELEASES.md",
            "RELEASING.md",
            "VERSIONING.md",
            "releasing",
            "Versioning.rst",
        ] {
            assert!(is_a_wanted_root_file(wanted), "{wanted}");
        }
        for other in ["docs/RELEASING.md", "release.yml", "src/releasing.rs"] {
            assert!(!is_a_wanted_root_file(other), "{other}");
        }
    }
}
