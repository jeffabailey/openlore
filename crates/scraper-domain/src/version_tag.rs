//! `version_tag` — which published tags are RELEASED versions (ADR-015 D2).
//!
//! semantic-versioning asks for three or more version tags: `1.2.3` or
//! `v1.2.3`, also after a package name such as `core@1.2.3`. A pre-release
//! does not count — it promises nothing about compatibility — and neither does
//! a moving name like `latest` or `nightly`.
//!
//! PURE + total.

/// How many version tags semantic-versioning asks for (ADR-015 D2).
pub const RELEASES_WANTED: usize = 3;

/// Whether `tag` names a released version (ADR-015 D2). PURE + total.
///
/// `name@` is dropped first, because a monorepo tags each package it
/// publishes; `v` is optional; what is left must be exactly three numbers.
/// `v1.0.0-rc.1` is not three numbers, which is the point: a pre-release is
/// not a release.
pub fn is_released_version(tag: &str) -> bool {
    let version = version_of(tag);
    let parts: Vec<&str> = version.split('.').map(str::trim).collect();
    parts.len() == 3
        && parts
            .iter()
            .all(|part| !part.is_empty() && part.chars().all(|c| c.is_ascii_digit()))
}

/// The version `tag` names, without the package it belongs to and without the
/// `v` a repo may write before it: the ONE spelling two tags of the same
/// release share (ADR-015 D2). PURE + total.
fn version_of(tag: &str) -> String {
    let named = tag.trim().rsplit('@').next().unwrap_or("").trim();
    named
        .strip_prefix(['v', 'V'])
        .unwrap_or(named)
        .trim()
        .to_string()
}

/// Whether the published `tags` are enough to show that releases are versioned
/// (ADR-015 D2): [`RELEASES_WANTED`] or more distinct released versions.
pub fn releases_are_versioned(tags: &[String]) -> bool {
    let mut released: Vec<String> = tags
        .iter()
        .map(|tag| tag.trim())
        .filter(|tag| is_released_version(tag))
        // `v1.0.0` and `1.0.0` are the same release written twice, and a repo
        // that tags both has published ONE version, not two (found in review,
        // 2026-12-29).
        .map(version_of)
        .collect();
    released.sort_unstable();
    released.dedup();
    released.len() >= RELEASES_WANTED
}

#[cfg(test)]
mod tests {
    /// ADR-015 D2: `v1.0.0` and `1.0.0` are one release written twice, so a
    /// repo that tags both ways has not published three versions.
    #[test]
    fn a_release_written_twice_counts_once() {
        let spelled = ["v1.0.0", "1.0.0", "core@1.0.0", "V1.0.0"].map(String::from);
        assert!(
            !releases_are_versioned(&spelled),
            "four spellings of one release are one release"
        );
        let three = ["v1.0.0", "1.1.0", "core@1.2.0"].map(String::from);
        assert!(releases_are_versioned(&three));
    }

    use super::*;

    /// ADR-015 D2: `1.2.3`, `v1.2.3` and `core@1.2.3` are releases; a
    /// pre-release, a moving name and a two-part version are not.
    #[test]
    fn a_released_version_is_three_numbers_after_an_optional_name_and_v() {
        for released in [
            "1.2.3",
            "v1.2.3",
            "V1.2.3",
            "core@1.2.3",
            "cli@v0.4.1",
            "0.0.0",
        ] {
            assert!(is_released_version(released), "{released}");
        }
        for not_released in [
            "v1.0.0-rc.1",
            "v1.0.0-beta",
            "1.0.0+build.5",
            "latest",
            "nightly",
            "stable",
            "v1.2",
            "1.2.3.4",
            "release-1.2.3",
            "wincolor-0.1.6",
            "v",
            "",
            "@1.2.3@",
        ] {
            assert!(!is_released_version(not_released), "{not_released}");
        }
    }

    /// ADR-015 D2: three or more, counted as DISTINCT versions — the same
    /// version tagged twice is one release.
    #[test]
    fn three_distinct_released_versions_are_what_counts() {
        let three = ["v1.0.0", "v1.1.0", "v1.2.0"].map(String::from);
        assert!(releases_are_versioned(&three));
        let two_and_a_prerelease = ["v1.0.0", "v1.1.0", "v1.2.0-rc.1"].map(String::from);
        assert!(!releases_are_versioned(&two_and_a_prerelease));
        let repeated = ["v1.0.0", "1.0.0", "v1.0.0"].map(String::from);
        assert!(!releases_are_versioned(&repeated));
        assert!(!releases_are_versioned(&[]));
    }
}
