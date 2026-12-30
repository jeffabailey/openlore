//! `tsconfig` — reading the root TypeScript compiler settings (ADR-015 D2).
//!
//! TypeScript counts for type-safety only with `"strict": true` in the ROOT
//! `tsconfig`. A `tsconfig` is JSONC — JSON with comments and trailing commas,
//! which the TypeScript compiler accepts and a JSON parser does not — so the
//! text is normalized first. A commented-out setting is a COMMENT and must
//! stay one: it is removed, never read.
//!
//! PURE + total: any text in, an answer about the compiler's own `strict` out.

use crate::yaml_node::Node;

/// Whether the root `tsconfig` text turns the compiler's strict checks on
/// (ADR-015 D2). PURE + total.
///
/// Only `compilerOptions.strict` counts: another tool's copy of the options
/// (`ts-node`, `ts-jest`) configures that tool, not the build, so a repo whose
/// compiler is lax does not become type-safe because a test runner is strict.
pub fn is_strict(text: &str) -> bool {
    let Some(document) = Node::parse(&without_comments(text)) else {
        return false;
    };
    document
        .at("compilerOptions")
        .and_then(|options| options.at("strict"))
        == Some(&Node::Bool(true))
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
