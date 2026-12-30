//! `file_contents` — what the scan READ of a repo's files (ADR-015 D3).
//!
//! One type per file (nw-code-craftsmanship, File layout): [`FileContents`] is
//! the field of [`RepoFacts`](crate::RepoFacts) the content rules read. PURE:
//! a plain value, no I/O.

use std::collections::BTreeMap;

/// The text of the files a harvest read, or that it read none (ADR-015 D3).
///
/// The two cases are NOT the same, and nothing may collapse them: an empty map
/// says the files were read and hold nothing a rule recognizes, while
/// [`NotRead`](FileContents::NotRead) says nobody looked — no token, or the one
/// request failed. A rule that cannot read its evidence says nothing either
/// way (ADR-015 D2, Silence), but only `NotRead` makes the page warn its
/// reader and keeps the scan out of the cache (ADR-015 D3).
///
/// A file the read SKIPPED — too large, binary, or past the count limit — is
/// simply absent from the map: a file nobody opened never speaks, and the
/// coverage the shell reports says a wanted file was left unread.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum FileContents {
    /// No contents were read at all (ADR-015 D3: no token, or the request
    /// failed). The default, so facts nobody filled in claim nothing.
    #[default]
    NotRead,
    /// The text of each file that was read, by its repo-relative path.
    Read(BTreeMap<String, String>),
}

impl FileContents {
    /// The text read at `path`, or `None` when it was not read. PURE + total:
    /// the one way a content rule reaches a file, so `NotRead` can never be
    /// mistaken for an empty file.
    pub fn text_at(&self, path: &str) -> Option<&str> {
        match self {
            FileContents::NotRead => None,
            FileContents::Read(files) => files.get(path).map(String::as_str),
        }
    }

    /// Every path that was read, in path order. Empty for `NotRead`, so a rule
    /// that scans the read files finds nothing to read.
    pub fn paths(&self) -> impl Iterator<Item = &str> {
        match self {
            FileContents::NotRead => None,
            FileContents::Read(files) => Some(files.keys().map(String::as_str)),
        }
        .into_iter()
        .flatten()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ADR-015 D3: a file that was not read and a file that is empty are
    /// different facts, and the type keeps them apart.
    #[test]
    fn unread_contents_are_not_an_empty_file() {
        let read = FileContents::Read(BTreeMap::from([
            ("README.md".to_string(), String::new()),
            ("ci.yml".to_string(), "on: push\n".to_string()),
        ]));
        assert_eq!(read.text_at("README.md"), Some(""));
        assert_eq!(read.text_at("ci.yml"), Some("on: push\n"));
        assert_eq!(read.text_at("absent.yml"), None);
        assert_eq!(
            read.paths().collect::<Vec<_>>(),
            vec!["README.md", "ci.yml"]
        );

        let unread = FileContents::NotRead;
        assert_eq!(unread.text_at("README.md"), None);
        assert_eq!(unread.paths().next(), None);
        // Facts nobody filled in read nothing.
        assert_eq!(FileContents::default(), FileContents::NotRead);
    }
}
