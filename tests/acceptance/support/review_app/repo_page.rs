//! The public repo page as a reader meets it (ADR-014 D6/D7, ADR-015 I1):
//! the words the page owns, and the steps every repo-page suite drives it by.
//! Shared so the ADR-014 suite and the ADR-015 evidence suite name one page.

use super::browser::Page;
use super::html;
use super::world::{show, ReviewWorld};

/// The page's own words (ADR-014 D6, D7; ADR-015 D3).
pub const INFERRED_HEADING: &str = "Inferred from public signals";
pub const NOBODY_CLAIMED: &str = "Nobody has claimed these";
pub const NONE_INFERRED: &str = "No philosophies inferred from public signals";
pub const SCAN_UNAVAILABLE: &str = "Scan unavailable right now";
pub const REPO_NOT_FOUND: &str = "Repo not found";
pub const BUSY: &str = "Busy, try again later";
pub const GITHUB_SILENT: &str = "GitHub is not answering right now";
pub const PEOPLE: &str = "People";
pub const CLAIMS: &str = "Published claims";
pub const CLAIMS_UNAVAILABLE: &str = "Published claims are unavailable right now";
pub const NO_CLAIMS: &str = "No published claims about this repo";
pub const CONTRIBUTORS_UNAVAILABLE: &str = "Contributors are unavailable right now";
pub const CONTRIBUTORS_NOT_LISTED: &str = "GitHub does not list contributors for this repo";
pub const NO_CONTRIBUTORS: &str = "No contributors to show";
/// ADR-015 D3: GitHub listed only part of the repo's files.
pub const FILE_LIST_CUT_SHORT: &str =
    "GitHub lists only part of this repo's files, so some philosophies may be missing.";

/// ADR-015 D3 (I2): the file CONTENTS could not be read (no token, or the
/// request failed), so the content rules said nothing.
pub const CONTENTS_NOT_READ: &str =
    "Some files could not be read, so some philosophies may be missing.";
/// ADR-015 D3 (I2): a wanted file was too large, binary or past the count
/// limit, so it is not evidence and its rules stayed silent.
pub const CONTENTS_CUT_SHORT: &str =
    "Some files are too large to read, so some philosophies may be missing.";

/// ADR-014 D5: public scans admitted in one hour, app-wide.
pub const PUBLIC_REPO_SCANS_PER_HOUR: usize = 100;

/// WHEN a signed-out reader opens `path`.
pub fn when_opens(world: &ReviewWorld, path: &str) -> Page {
    let mut reader = world.browser();
    let page = reader.open(path).clone();
    show("the public repo page", &page);
    page
}

/// The one section labelled `label` (ADR-014 D9).
pub fn section<'p>(page: &'p Page, label: &str) -> &'p str {
    let sections: Vec<&str> = html::elements(&page.html, "section")
        .into_iter()
        .filter(|s| {
            let open = &s[..s.find('>').map_or(0, |end| end + 1)];
            html::attr(open, "aria-label").as_deref() == Some(label)
        })
        .collect();
    assert_eq!(
        sections.len(),
        1,
        "the page must hold exactly one section labelled {label:?}:\n{}",
        page.text()
    );
    sections[0]
}

/// The section that holds the inferences.
pub fn inferred_section(page: &Page) -> &str {
    section(page, INFERRED_HEADING)
}

/// The visible text of the section labelled `label`.
pub fn text_of(page: &Page, label: &str) -> String {
    html::visible_text(section(page, label))
}

/// Where the links inside the section labelled `label` lead.
pub fn hrefs_in(page: &Page, label: &str) -> Vec<String> {
    html::links(section(page, label))
        .into_iter()
        .map(|(_, href)| href)
        .collect()
}

/// How often GitHub was asked about a repo. The app's own daily token check
/// is not counted, so it cannot disturb a scenario.
pub fn repo_reads(world: &ReviewWorld) -> usize {
    world
        .github
        .request_paths()
        .iter()
        .filter(|path| path.starts_with("/repos/"))
        .count()
}

/// THEN the page answered `status` and shows `phrase`.
pub fn then_served(page: &Page, status: u16, phrase: &str) {
    assert_eq!(page.status, status, "{}:\n{}", page.url, page.text());
    assert!(
        page.shows(phrase),
        "{} must show {phrase:?}:\n{}",
        page.url,
        page.text()
    );
}
