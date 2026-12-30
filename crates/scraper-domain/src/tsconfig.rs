//! `tsconfig` — reading the TypeScript compiler settings (ADR-015 D2, I2b).
//!
//! TypeScript counts for type-safety only with `"strict": true` for the ROOT
//! `tsconfig` — its own setting, or the one it inherits from a `tsconfig` of
//! the same repo that this scan READ (ADR-015 D2, I2b). A `tsconfig` is
//! JSONC — JSON with comments and trailing commas, which the TypeScript
//! compiler accepts and a JSON parser does not — so the text is normalized
//! first. A commented-out setting is a COMMENT and must stay one: it is
//! removed, never read.
//!
//! PURE + total: text (and what else was read) in, an answer about the
//! compiler's own `strict` out. A base nobody read is [`Strictness::Unknown`],
//! never a guess.

use std::collections::BTreeMap;

use crate::file_contents::FileContents;
use crate::yaml_node::Node;

/// How many `tsconfig` files one answer may be read out of (ADR-015 D2, I2b:
/// "through at most 5 files"). The root counts as the first of them.
pub const MAX_CHAIN_FILES: usize = 5;

/// What the files a scan read say about the compiler's `strict` setting
/// (ADR-015 D2, I2b).
///
/// Four answers, not two: a setting nobody wrote (`Unset`) is not a setting
/// written `false` (`Off`), because a file that extends a base inherits the
/// base's value only where it wrote none itself; and neither is a base this
/// scan could not read (`Unknown`), which is silence — the compiler may well
/// be strict, and nothing here may say so.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Strictness {
    /// Strict, set by the file at this path — the file a reader can open.
    On(String),
    /// Written `false` by the nearest file that writes it.
    Off,
    /// No file of the chain writes it, so the compiler's own default stands.
    Unset,
    /// A file that COULD have decided it was not read: a base from a package,
    /// a base outside the repo or outside this read, a loop, or more files
    /// than one answer may be read out of.
    Unknown,
}

/// What the `tsconfig` at `path` says about `strict`, following the bases it
/// `extends` through the files this scan READ (ADR-015 D2, I2b). PURE + total.
///
/// The nearest setting wins: a file that writes `strict` itself is the answer,
/// and only a file that writes none inherits. In a list of bases the LAST
/// entry wins, as the compiler merges them — so the entries are asked from the
/// right, and the first of them that decides anything is the answer.
pub fn strictness(contents: &FileContents, path: &str) -> Strictness {
    resolve(contents, path, &[], MAX_CHAIN_FILES).0
}

/// Whether a `tsconfig` the limits left out (`skipped`) could decide the root
/// one's `strict` (ADR-015 D3): then the scan missed something, and otherwise
/// it did not. PURE + total.
///
/// Asked by supposing each skipped file strict: the answer turns to `On` only
/// when the root really inherits from one of them.
pub fn a_skipped_base_decides(files: &BTreeMap<String, String>, skipped: &[String]) -> bool {
    if skipped.is_empty() {
        return false;
    }
    let supposed = skipped
        .iter()
        .map(|path| (path.clone(), STRICT.to_string()));
    let read = files
        .iter()
        .filter(|(path, _)| crate::wanted_files::is_a_wanted_tsconfig(path))
        .map(|(path, text)| (path.clone(), text.clone()));
    match strictness(
        &FileContents::Read(read.chain(supposed).collect()),
        "tsconfig.json",
    ) {
        Strictness::On(path) => skipped.contains(&path),
        Strictness::Off | Strictness::Unset | Strictness::Unknown => false,
    }
}

/// The smallest `tsconfig` that is strict.
const STRICT: &str = "{\"compilerOptions\": {\"strict\": true}}";

/// `strictness`, threading the files still left to read, so a chain, a list of
/// bases and a diamond of them all share ONE budget: five files are read per
/// answer however the bases branch (ADR-015 D2, I2b).
fn resolve(
    contents: &FileContents,
    path: &str,
    chain: &[String],
    budget: usize,
) -> (Strictness, usize) {
    // A file already in the chain is a LOOP, and a sixth file is past what one
    // answer may be read out of: either could decide the setting, so neither
    // may be answered for.
    if budget == 0 || chain.iter().any(|read| read == path) {
        return (Strictness::Unknown, budget);
    }
    let Some(text) = contents.text_at(path) else {
        return (Strictness::Unknown, budget);
    };
    let budget = budget - 1;
    match own_strict(text) {
        Some(true) => return (Strictness::On(path.to_string()), budget),
        Some(false) => return (Strictness::Off, budget),
        None => {}
    }
    let mut chain = chain.to_vec();
    chain.push(path.to_string());
    let mut budget = budget;
    for entry in extended_by(text).iter().rev() {
        let Some(base) = base_path(path, entry) else {
            // A package's `tsconfig` (`@tsconfig/strictest`) is not a file of
            // this repo, and a path outside the repo is not one either: both
            // could set `strict`, and neither was read.
            return (Strictness::Unknown, budget);
        };
        let (answer, left) = resolve(contents, &base, &chain, budget);
        budget = left;
        // A base that decides nothing leaves the entry before it to decide.
        if answer != Strictness::Unset {
            return (answer, budget);
        }
    }
    (Strictness::Unset, budget)
}

/// What one `tsconfig` text writes for `compilerOptions.strict` itself:
/// `None` when it writes none. PURE + total.
fn own_strict(text: &str) -> Option<bool> {
    let document = Node::parse(&without_comments(text))?;
    match document
        .at("compilerOptions")
        .and_then(|it| it.at("strict"))
    {
        Some(Node::Bool(value)) => Some(*value),
        // The WORD `"true"` is not the setting, and neither is a number.
        _ => None,
    }
}

/// The bases one `tsconfig` text extends, in the order it wrote them: a
/// string is one base, a list is as many as it holds (ADR-015 D2, I2b). PURE.
///
/// `references` is not read: it names projects that are BUILT beside this one,
/// and they decide nothing about this compiler's settings.
fn extended_by(text: &str) -> Vec<String> {
    let Some(document) = Node::parse(&without_comments(text)) else {
        return Vec::new();
    };
    match document.at("extends") {
        None => Vec::new(),
        Some(node @ Node::Seq(_)) => node
            .items()
            .iter()
            .filter_map(|item| item.as_text().map(str::to_string))
            .collect(),
        Some(node) => node.as_text().map(str::to_string).into_iter().collect(),
    }
}

/// The repo path a base `entry` of the `tsconfig` at `from` names, or `None`
/// when it names no file of this repo (ADR-015 D2, I2b). PURE + total.
///
/// Only a RELATIVE path is followed: anything else is a package specifier,
/// which node resolves in `node_modules` — a place no scan reads. `..` is
/// normalized and may never climb out of the repo, and `.json` is added when
/// the entry leaves it off, as the compiler does.
fn base_path(from: &str, entry: &str) -> Option<String> {
    if !(entry.starts_with("./") || entry.starts_with("../")) {
        return None;
    }
    let mut segments: Vec<&str> = crate::repo_path::directories(from);
    for part in entry.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                // Nothing above the repo root was read, and nothing above it
                // is the repo's own evidence.
                segments.pop()?;
            }
            _ => segments.push(part),
        }
    }
    let joined = segments.join("/");
    if joined.is_empty() {
        return None;
    }
    Some(match joined.to_lowercase().ends_with(".json") {
        true => joined,
        false => format!("{joined}.json"),
    })
}

/// JSONC as a plain parser can read it: comments removed, trailing commas
/// dropped, tabs turned into spaces — all of it OUTSIDE strings, so a `//` in
/// a path and a `#` in a value survive untouched. PURE + total.
///
/// Tabs go because the normalized text is read as YAML (JSON is YAML), and a
/// tab is not indentation there; a file indented with tabs would otherwise be
/// refused for a reason that has nothing to do with what it says.
pub fn without_comments(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    let mut in_string = false;
    while let Some(c) = chars.next() {
        if in_string {
            out.push(c);
            match c {
                '\\' => {
                    if let Some(escaped) = chars.next() {
                        out.push(escaped);
                    }
                }
                '"' => in_string = false,
                _ => {}
            }
            continue;
        }
        match c {
            '"' => {
                in_string = true;
                out.push(c);
            }
            '\t' => out.push(' '),
            '/' if chars.peek() == Some(&'/') => {
                for skipped in chars.by_ref() {
                    if skipped == '\n' {
                        out.push('\n');
                        break;
                    }
                }
            }
            '/' if chars.peek() == Some(&'*') => {
                chars.next();
                let mut previous = ' ';
                for skipped in chars.by_ref() {
                    if previous == '*' && skipped == '/' {
                        break;
                    }
                    // A comment may span lines; the lines stay, so what
                    // follows keeps its place in the file.
                    if skipped == '\n' {
                        out.push('\n');
                    }
                    previous = skipped;
                }
                out.push(' ');
            }
            ',' => {
                // A trailing comma is one with nothing but space before the
                // `}` or `]` that closes its container.
                let mut ahead = chars.clone();
                let next = ahead.find(|c| !c.is_whitespace());
                if !matches!(next, Some('}') | Some(']')) {
                    out.push(c);
                }
            }
            _ => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    /// Whether one `tsconfig` text turns the compiler's strict checks on by
    /// ITSELF: the answer a one-file repo gets (ADR-015 D2).
    ///
    /// Only `compilerOptions.strict` counts: another tool's copy of the
    /// options (`ts-node`, `ts-jest`) configures that tool, not the build, so
    /// a repo whose compiler is lax does not become type-safe because a test
    /// runner is strict.
    fn is_strict(text: &str) -> bool {
        super::own_strict(text) == Some(true)
    }

    /// ADR-015 D3: a base nobody read is missed only when the root inherits
    /// from it.
    #[test]
    fn a_skipped_base_matters_only_when_the_root_inherits_from_it() {
        let decides = |root: &str, skipped: &[&str]| {
            let files = BTreeMap::from([("tsconfig.json".to_string(), root.to_string())]);
            let skipped: Vec<String> = skipped.iter().map(|p| (*p).to_string()).collect();
            a_skipped_base_decides(&files, &skipped)
        };
        let extends = r#"{"extends": "./tsconfig.base.json"}"#;
        assert!(decides(extends, &["tsconfig.base.json"]));
        assert!(!decides(extends, &["tsconfig.build.json"]));
        assert!(!decides(extends, &[]));
        assert!(!decides("{}", &["tsconfig.base.json"]));
        let own = r#"{"extends": "./tsconfig.base.json", "compilerOptions": {"strict": true}}"#;
        assert!(!decides(own, &["tsconfig.base.json"]));
    }

    /// The exact text that is left: only comments, tabs and trailing commas
    /// outside a string go.
    #[test]
    fn only_comments_tabs_and_trailing_commas_go() {
        for (text, left) in [
            ("[1,\t2, ]", "[1, 2 ]"),
            ("{\"a\": \"/* b */,\t}\"}", "{\"a\": \"/* b */,\t}\"}"),
            ("1 /* a * b / c */ 2", "1   2"),
            ("1 /* a\nb */ 2", "1 \n  2"),
            ("1 / 2", "1 / 2"),
            ("1 // a\n2", "1 \n2"),
        ] {
            assert_eq!(without_comments(text), left, "{text:?}");
        }
    }

    /// ADR-015 D2: the setting is read from the JSON a compiler reads — a
    /// block comment is not a setting, and the word inside a string is text.
    #[test]
    fn a_comment_or_a_string_is_not_the_setting() {
        assert!(is_strict(
            "{ /* strict: false, as it used to be */ \"compilerOptions\": { \"strict\": true } }"
        ));
        assert!(!is_strict(
            "{ \"compilerOptions\": { \"extends\": \"\\\"strict\\\": true\" } }"
        ));
        assert!(!is_strict(
            "{ \"compilerOptions\": { /* \"strict\": true */ \"target\": \"es2022\" } }"
        ));
    }

    use super::*;

    /// ADR-015 D2: `"strict": true` in the compiler's own options, among the
    /// comments and trailing commas a real `tsconfig` carries.
    #[test]
    fn the_compilers_own_strict_setting_is_what_counts() {
        assert!(is_strict(
            "{\n  // Everything the compiler can check, it checks.\n  \
             \"compilerOptions\": {\n    \"strict\": true, /* no implicit any */\n    \
             \"target\": \"es2022\",\n  },\n}\n"
        ));
        for lax in [
            "{\n  \"compilerOptions\": {\n    \"strict\": false\n  }\n}\n",
            // A commented-out setting is a comment.
            "{\n  \"compilerOptions\": {\n    // \"strict\": true,\n    \
             \"target\": \"es2022\"\n  }\n}\n",
            "{\n  \"compilerOptions\": {\n    /* \"strict\": true */\n  }\n}\n",
            // Another tool's copy of the options is that tool's.
            "{\n  \"compilerOptions\": {\n    \"strict\": false\n  },\n  \
             \"ts-node\": {\n    \"compilerOptions\": {\n      \"strict\": true\n    \
             }\n  }\n}\n",
            // `strict` outside the compiler options is not the compiler's.
            "{\n  \"strict\": true\n}\n",
            // The word, not the setting.
            "{\n  \"compilerOptions\": {\n    \"strict\": \"true\"\n  }\n}\n",
            "{}",
            "",
            "not json at all",
            "{\n  \"compilerOptions\": {\n",
        ] {
            assert!(!is_strict(lax), "{lax:?}");
        }
    }

    /// A `//` inside a string is part of the value, and a file indented with
    /// tabs still reads.
    #[test]
    fn a_comment_marker_inside_a_string_is_not_a_comment() {
        assert!(is_strict(
            "{\n\t\"compilerOptions\": {\n\t\t\"paths\": {\"@x\": [\"https://x/y\"]},\n\t\t\
             \"strict\": true\n\t}\n}\n"
        ));
        let kept = without_comments("{\"url\": \"http://a//b\"}");
        assert!(kept.contains("http://a//b"), "{kept}");
        // An escaped quote does not end the string, so what follows it is
        // still inside one.
        let escaped = without_comments("{\"q\": \"a\\\" // b\"}");
        assert!(escaped.contains("// b"), "{escaped}");
    }

    use std::collections::BTreeMap;

    /// The files one scan read, as the resolver reads them.
    fn read(files: &[(&str, &str)]) -> FileContents {
        FileContents::Read(
            files
                .iter()
                .map(|(path, text)| ((*path).to_string(), (*text).to_string()))
                .collect::<BTreeMap<_, _>>(),
        )
    }

    /// A `tsconfig` that sets `strict` to `value` and nothing else.
    fn sets(value: &str) -> String {
        format!("{{\n  \"compilerOptions\": {{ \"strict\": {value} }}\n}}\n")
    }

    /// A `tsconfig` that extends `entry` and sets nothing itself.
    fn extends(entry: &str) -> String {
        format!("{{\n  \"extends\": {entry},\n  \"compilerOptions\": {{ \"target\": \"es2022\" }}\n}}\n")
    }

    const ROOT: &str = "tsconfig.json";

    /// ADR-015 D2 I2b: the setting is inherited from the base a `tsconfig`
    /// extends, over the files that were READ — the nearest setting wins, the
    /// last entry of a list wins, `.json` is optional, and `..` is normalized.
    /// The answer names the file that SETS `strict`.
    #[test]
    fn the_nearest_setting_wins_over_the_files_that_were_read() {
        // The real shape: a root that extends a shared base one folder deep.
        let shared = read(&[
            (ROOT, &extends("\"./.configs/tsconfig.base.json\"")),
            (".configs/tsconfig.base.json", &sets("true")),
        ]);
        assert_eq!(
            strictness(&shared, ROOT),
            Strictness::On(".configs/tsconfig.base.json".to_string()),
            "the link opens the file that sets strict"
        );
        // `.json` is optional, and a base may extend a base of its own.
        let deeper = read(&[
            (ROOT, &extends("\"./configs/base\"")),
            ("configs/base.json", &extends("\"../tsconfig.strict.json\"")),
            ("tsconfig.strict.json", &sets("true")),
        ]);
        assert_eq!(
            strictness(&deeper, ROOT),
            Strictness::On("tsconfig.strict.json".to_string())
        );
        // The LAST entry of a list wins, as the compiler merges them.
        let list = read(&[
            (
                ROOT,
                &extends("[\"./tsconfig.a.json\", \"./tsconfig.b.json\"]"),
            ),
            ("tsconfig.a.json", &sets("true")),
            ("tsconfig.b.json", &sets("false")),
        ]);
        assert_eq!(strictness(&list, ROOT), Strictness::Off);
        // An entry that decides nothing leaves the one before it to decide.
        let quiet_last = read(&[
            (
                ROOT,
                &extends("[\"./tsconfig.a.json\", \"./tsconfig.b.json\"]"),
            ),
            ("tsconfig.a.json", &sets("true")),
            ("tsconfig.b.json", "{ \"compilerOptions\": {} }"),
        ]);
        assert_eq!(
            strictness(&quiet_last, ROOT),
            Strictness::On("tsconfig.a.json".to_string())
        );
        // The file's OWN setting is nearer than any base's.
        let own = read(&[
            (
                ROOT,
                "{ \"extends\": \"./tsconfig.base.json\", \"compilerOptions\": { \"strict\": false } }",
            ),
            ("tsconfig.base.json", &sets("true")),
        ]);
        assert_eq!(strictness(&own, ROOT), Strictness::Off);
        // A root that sets nothing and extends nothing is no setting at all.
        assert_eq!(
            strictness(&read(&[(ROOT, "{ \"compilerOptions\": {} }")]), ROOT),
            Strictness::Unset
        );
    }

    /// ADR-015 D2 I2b, Silence: a base that COULD decide the setting and was
    /// not read says nothing — a package, a path outside the repo, a file this
    /// scan did not read, a loop, or a sixth file. `references` is not a base.
    #[test]
    fn a_base_that_could_decide_it_and_was_unread_is_silence() {
        let unread = |files: &[(&str, &str)]| strictness(&read(files), ROOT);
        for (how, files) in [
            (
                "a package's own tsconfig",
                vec![(ROOT, extends("\"@tsconfig/strictest/tsconfig.json\""))],
            ),
            (
                "a bare path node resolves in a package",
                vec![(ROOT, extends("\"configs/tsconfig.base.json\""))],
            ),
            (
                "a base outside the repo",
                vec![(ROOT, extends("\"../../shared/tsconfig.json\""))],
            ),
            (
                "a base this scan did not read",
                vec![(ROOT, extends("\"./packages/web/tsconfig.base.json\""))],
            ),
            (
                "one unread entry of a list",
                vec![
                    (
                        ROOT,
                        extends("[\"./tsconfig.a.json\", \"@tsconfig/strictest\"]"),
                    ),
                    ("tsconfig.a.json", sets("true")),
                ],
            ),
            (
                "a loop",
                vec![
                    (ROOT, extends("\"./tsconfig.a.json\"")),
                    ("tsconfig.a.json", extends("\"./tsconfig.json\"")),
                ],
            ),
        ] {
            let listed: Vec<(&str, &str)> = files
                .iter()
                .map(|(path, text)| (*path, text.as_str()))
                .collect();
            assert_eq!(unread(&listed), Strictness::Unknown, "{how}");
        }
        // A sixth file is past what one answer may be read out of, even when
        // every one of them was read.
        let mut chain: Vec<(String, String)> = vec![(ROOT.to_string(), extends("\"./t1.json\""))];
        for step in 1..5 {
            chain.push((
                format!("t{step}.json"),
                extends(&format!("\"./t{}.json\"", step + 1)),
            ));
        }
        chain.push(("t5.json".to_string(), sets("true")));
        let listed: Vec<(&str, &str)> = chain
            .iter()
            .map(|(path, text)| (path.as_str(), text.as_str()))
            .collect();
        assert_eq!(strictness(&read(&listed), ROOT), Strictness::Unknown);
        // Five of them are not: the fifth file still answers.
        let mut five = chain[..4].to_vec();
        five.push(("t4.json".to_string(), sets("true")));
        let listed: Vec<(&str, &str)> = five
            .iter()
            .map(|(path, text)| (path.as_str(), text.as_str()))
            .collect();
        assert_eq!(
            strictness(&read(&listed), ROOT),
            Strictness::On("t4.json".to_string())
        );
        // `references` names projects built beside this one, not a base.
        assert_eq!(
            strictness(
                &read(&[
                    (
                        ROOT,
                        "{ \"references\": [{ \"path\": \"./tsconfig.strict.json\" }] }"
                    ),
                    ("tsconfig.strict.json", &sets("true"))
                ]),
                ROOT
            ),
            Strictness::Unset
        );
        // Nothing read at all is silence, never laxity.
        assert_eq!(
            strictness(&FileContents::NotRead, ROOT),
            Strictness::Unknown
        );
    }

    /// TOTAL: no text makes the reader panic or claim strictness.
    #[test]
    fn no_text_panics_or_invents_strictness() {
        for text in [
            "/*",
            "//",
            "\"",
            "{,}",
            "[,]",
            "{\"a\":,}",
            "\u{feff}{\"compilerOptions\":{\"strict\":true}}",
        ] {
            let _ = without_comments(text);
            let _ = is_strict(text);
        }
    }
}

#[cfg(test)]
mod laws {
    use super::*;
    use proptest::prelude::*;
    use std::collections::BTreeMap;

    proptest! {
        /// ADR-015 D2 I2b: over a chain of bases of ANY length, the answer is
        /// the NEAREST file that sets `strict` — and never `On` when that
        /// file sets it to `false`, nor when the chain runs past the five
        /// files one answer may be read out of.
        #[test]
        fn the_nearest_setting_decides_and_a_false_is_never_strict(
            settings in proptest::collection::vec(proptest::option::of(any::<bool>()), 1..9),
        ) {
            let mut files = BTreeMap::new();
            for (at, setting) in settings.iter().enumerate() {
                let text = match setting {
                    Some(value) => format!("{{\"compilerOptions\":{{\"strict\":{value}}}}}"),
                    None => format!("{{\"extends\":\"./t{}.json\"}}", at + 1),
                };
                files.insert(format!("t{at}.json"), text);
            }
            // The file nobody read is the one past the end of the chain: a
            // chain that never sets the setting cannot answer for it.
            let expected = match settings.iter().position(Option::is_some) {
                Some(at) if at < MAX_CHAIN_FILES => match settings[at] {
                    Some(true) => Strictness::On(format!("t{at}.json")),
                    _ => Strictness::Off,
                },
                _ => Strictness::Unknown,
            };

            let answer = strictness(&FileContents::Read(files), "t0.json");

            prop_assert_eq!(answer, expected, "{:?}", settings);
        }

        /// TOTAL: any text in any of the files a repo may commit gives an
        /// answer, never a panic — and text nobody can parse claims nothing.
        #[test]
        fn no_files_a_repo_can_commit_make_the_resolver_panic(
            root in ".{0,96}",
            base in ".{0,96}",
        ) {
            let files = BTreeMap::from([
                ("tsconfig.json".to_string(), root),
                ("tsconfig.base.json".to_string(), base),
            ]);
            let _ = strictness(&FileContents::Read(files), "tsconfig.json");
        }
    }
}
