//! `yaml_node` — one untyped YAML/JSON value, parsed safely (ADR-015 D3).
//!
//! The content rules read files REAL people wrote: a workflow writes its
//! trigger as a word, a list or a mapping, and a `tsconfig` is JSON with
//! comments. A typed `serde` struct cannot describe that without deciding the
//! shape in advance, and YAML 1.1 makes it worse — `on:` is a BOOLEAN key to
//! any YAML reader, so a struct field named `on` never matches. So the file is
//! parsed ONCE into this node tree and the typed model is projected from it
//! purely ([`Workflow`](crate::workflow::Workflow)).
//!
//! TOTAL: malformed, huge or hostile input gives `None`, never a panic and
//! never a false claim. `serde-saphyr` is a safe-Rust parser with its own
//! budget for alias expansion, so a billion-laughs file is refused by the
//! parser rather than expanded (ADR-015 D3).

use std::collections::BTreeMap;

use serde::Deserialize;

/// One YAML (or JSON) value, as the file wrote it.
///
/// The variant order is the order `serde`'s untagged matching tries, so the
/// narrower scalars come before [`Text`](Node::Text): `true` stays a boolean
/// and `3` stays an integer, while `1.2.3` is text like any version.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(untagged)]
pub enum Node {
    Bool(bool),
    Int(i64),
    Float(f64),
    Text(String),
    Seq(Vec<Node>),
    /// A mapping. Its keys are [`Key`]s and not strings on purpose: a YAML
    /// reader resolves the bare key `on:` to the BOOLEAN `true`, and a map
    /// typed with string keys would refuse the document instead of reading it
    /// (ADR-015 D3).
    Map(BTreeMap<Key, Node>),
    /// An empty value (`pull_request:` with nothing under it).
    Null,
}

/// One mapping key, as the YAML reader resolved it.
///
/// A key is usually text. It is a BOOLEAN whenever a file wrote one of YAML
/// 1.1's boolean words — which `on:`, the key every GitHub workflow writes,
/// is. Keeping the resolved key instead of demanding text is what lets a
/// workflow be read at all (ADR-015 D3).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(untagged)]
pub enum Key {
    Bool(bool),
    Int(i64),
    Text(String),
}

impl Key {
    /// The key as a reader would name it: the text it wrote, or the word a
    /// boolean key was resolved from.
    pub fn name(&self) -> String {
        match self {
            Key::Bool(true) => "true".to_string(),
            Key::Bool(false) => "false".to_string(),
            Key::Int(value) => value.to_string(),
            Key::Text(text) => text.clone(),
        }
    }
}

/// How deep a node tree is walked. A file may nest as it likes; a reader need
/// not follow it, and a bounded walk cannot be made to recurse for ever.
const MAX_DEPTH: usize = 24;

/// Text and values one document may hold AFTER its aliases are replayed
/// (ADR-015 D3, I2c): a file is at most 500,000 bytes, so a document past
/// these grew by repeating itself.
const MAX_DOCUMENT_TEXT_BYTES: usize = 2_000_000;
const MAX_DOCUMENT_NODES: usize = 100_000;

/// Comment lines in a row one document may hold. The parser's default is 32,
/// which refuses a workflow with one job commented out.
const MAX_COMMENTS_IN_A_ROW: usize = 10_000;

/// The parser's own limits, set for a small file from a stranger. Its defaults
/// admit 64 MiB of text and 50,000 aliases.
///
/// `text_bytes` and `nodes` are what is LEFT of the caller's allowance, so a
/// parse can never hold more than that — the transient tree included, which
/// the parser refuses to build past the budget it is given.
fn parser_limits(text_bytes: usize, nodes: usize) -> serde_saphyr::Options {
    let mut options = serde_saphyr::Options::default();
    options.alias_limits.max_total_replayed_events = nodes;
    // Never without a budget, whatever the parser's default becomes.
    let budget = options.budget.get_or_insert_with(Default::default);
    budget.max_aliases = 100;
    budget.max_nodes = nodes;
    budget.max_total_scalar_bytes = text_bytes;
    budget.max_buffered_comment_events = MAX_COMMENTS_IN_A_ROW;
    options
}

/// Why the parser refused a document: a LIMIT was reached, or the file is not
/// YAML (ADR-015 D3, I2c).
///
/// [`Node`] is an untagged enum, and `serde` replaces every error inside one
/// by "data did not match any variant", so the error of the first read says
/// nothing. The document is read a second time into nothing at all, within
/// the same limits, and THAT error is the parser's own.
///
/// A document the second read accepts is YAML this reader has no shape for.
/// It was not read either, so it counts as a limit of the reader.
fn why_refused(text: &str, text_bytes: usize, nodes: usize) -> Unread {
    match serde_saphyr::from_str_with_options::<serde::de::IgnoredAny>(
        text,
        parser_limits(text_bytes, nodes),
    ) {
        Err(error) if is_malformed(&error) => Unread::NotADocument,
        _ => Unread::PastALimit,
    }
}

/// Whether the error certainly means the file is not valid YAML.
///
/// Every other error counts as a limit, one this reader does not know
/// included: a limit taken for a malformed file would let a rescan withdraw a
/// suggestion that is still valid. Two places hide a limit. The scanner
/// reports its own limits as syntax errors, so they are named here. An error
/// met while an alias is replayed arrives as `AliasError` with its kind lost,
/// and its text was already parsed once, so a limit stopped it.
fn is_malformed(error: &serde_saphyr::Error) -> bool {
    use serde_saphyr::granit_parser::ErrorKind;
    use serde_saphyr::{Error, ExternalMessageSource};
    match error.without_snippet() {
        Error::ExternalMessage { source, .. } => match source.as_ref() {
            ExternalMessageSource::Parser(scan) => !matches!(
                scan.kind(),
                ErrorKind::TooManyComments
                    | ErrorKind::AnchorCountOverflow
                    | ErrorKind::DirectiveByteLimitExceeded { .. }
                    | ErrorKind::TooManyReservedDirectiveParams { .. }
            ),
            _ => false,
        },
        Error::UnknownAnchor { .. } | Error::MultipleDocuments { .. } | Error::Eof { .. } => true,
        _ => false,
    }
}

/// What one node tree holds: its scalar and key bytes, and its node count
/// (ADR-015 D3, I2c).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HeldByANode {
    pub bytes: usize,
    pub nodes: usize,
}

impl HeldByANode {
    /// Both together, saturating: a figure that cannot wrap.
    #[must_use]
    pub const fn and(self, other: Self) -> Self {
        Self {
            bytes: self.bytes.saturating_add(other.bytes),
            nodes: self.nodes.saturating_add(other.nodes),
        }
    }
}

/// Why a document was NOT read (ADR-015 D3, I2c).
///
/// The two reasons mean opposite things to a reader of the page: a limit left
/// evidence the rules wanted unread, and the scan must say so; a file that is
/// not a YAML document at all told the scan everything it has to say.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unread {
    /// A limit refused it: the allowance left too little for it, the parser's
    /// own budget was spent, its aliases replayed past what is allowed, or it
    /// nests deeper than a reader follows.
    PastALimit,
    /// It is not a document this reader can hold: malformed YAML.
    NotADocument,
}

impl Node {
    /// Parse `text` as YAML (JSON is YAML), or `None` when it is not a
    /// document this reader can hold. PURE + total: no panic on any input.
    pub fn parse(text: &str) -> Option<Node> {
        Self::parse_within(text, MAX_DOCUMENT_TEXT_BYTES, MAX_DOCUMENT_NODES)
    }

    /// [`parse`](Self::parse) within what is LEFT of a caller's allowance
    /// (ADR-015 D3, I2c): a document that does not fit is not read at all.
    /// PURE + total.
    pub fn parse_within(text: &str, text_bytes: usize, nodes: usize) -> Option<Node> {
        Self::read_within(text, text_bytes, nodes).ok()
    }

    /// [`parse_within`](Self::parse_within), saying WHY a document was not
    /// read (ADR-015 D3, I2c): a limit refused it, or it is not a document at
    /// all. The caller tells a reader of the page which of the two happened.
    /// PURE + total.
    pub fn read_within(text: &str, text_bytes: usize, nodes: usize) -> Result<Node, Unread> {
        if text_bytes == 0 || nodes == 0 {
            return Err(Unread::PastALimit);
        }
        let text_bytes = text_bytes.min(MAX_DOCUMENT_TEXT_BYTES);
        let nodes = nodes.min(MAX_DOCUMENT_NODES);
        match serde_saphyr::from_str_with_options::<Node>(text, parser_limits(text_bytes, nodes)) {
            // Deeper than a reader follows is a limit of this reader, not a
            // fault of the file.
            Ok(node) if node.bounded() => Ok(node),
            Ok(_) => Err(Unread::PastALimit),
            Err(_) => Err(why_refused(text, text_bytes, nodes)),
        }
    }

    /// What this tree HOLDS: the bytes of its scalars and keys, and how many
    /// nodes they sit in. The walk is bounded by [`MAX_DEPTH`], which
    /// [`bounded`](Self::bounded) has already established. PURE.
    #[must_use]
    pub fn held(&self) -> HeldByANode {
        match self {
            Node::Null => HeldByANode { bytes: 0, nodes: 1 },
            Node::Bool(_) => HeldByANode { bytes: 1, nodes: 1 },
            Node::Int(_) | Node::Float(_) => HeldByANode { bytes: 8, nodes: 1 },
            Node::Text(text) => HeldByANode {
                bytes: text.len(),
                nodes: 1,
            },
            Node::Seq(items) => items
                .iter()
                .fold(HeldByANode { bytes: 0, nodes: 1 }, |held, item| {
                    held.and(item.held())
                }),
            Node::Map(entries) => {
                entries
                    .iter()
                    .fold(HeldByANode { bytes: 0, nodes: 1 }, |held, (key, value)| {
                        held.and(HeldByANode {
                            bytes: match key {
                                Key::Text(text) => text.len(),
                                _ => 8,
                            },
                            nodes: 1,
                        })
                        .and(value.held())
                    })
            }
        }
    }

    /// Whether the tree is within [`MAX_DEPTH`], so every later walk ends.
    fn bounded(&self) -> bool {
        fn depth_ok(node: &Node, left: usize) -> bool {
            match node {
                Node::Seq(items) => left > 0 && items.iter().all(|i| depth_ok(i, left - 1)),
                Node::Map(entries) => left > 0 && entries.values().all(|v| depth_ok(v, left - 1)),
                _ => true,
            }
        }
        depth_ok(self, MAX_DEPTH)
    }

    /// The value under mapping key `key`, if this is a mapping that holds it.
    ///
    /// A YAML reader turns the bare key `on:` into the boolean `true`
    /// (YAML 1.1, the "Norway problem" for `on`/`off`/`yes`/`no`), so asking
    /// for `on` also answers the key a workflow really wrote.
    pub fn at(&self, key: &str) -> Option<&Node> {
        let Node::Map(entries) = self else {
            return None;
        };
        entries
            .get(&Key::Text(key.to_string()))
            .or_else(|| entries.get(&resolved_key(key)?))
    }

    /// This node as text, when it is a scalar a reader can name. A boolean
    /// reads as the word the file wrote, so `on: true` and `on: on` both name
    /// a trigger nobody can act on and neither becomes a path.
    pub fn as_text(&self) -> Option<&str> {
        match self {
            Node::Text(text) => Some(text),
            Node::Bool(true) => Some("true"),
            Node::Bool(false) => Some("false"),
            _ => None,
        }
    }

    /// The items of a sequence, or none for anything else.
    pub fn items(&self) -> &[Node] {
        match self {
            Node::Seq(items) => items,
            _ => &[],
        }
    }

    /// The keys of a mapping, in order, or none for anything else.
    pub fn keys(&self) -> Vec<String> {
        match self {
            Node::Map(entries) => entries.keys().map(Key::name).collect(),
            _ => Vec::new(),
        }
    }

    /// Whether this node is the literal `false` a runner reads as "skip"
    /// (`if: false`), written as a boolean or as the word (ADR-015 D3).
    pub fn is_literal_false(&self) -> bool {
        match self {
            Node::Bool(value) => !value,
            Node::Text(text) => {
                let trimmed = text.trim().trim_start_matches("${{").trim_end_matches("}}");
                trimmed.trim().eq_ignore_ascii_case("false")
            }
            _ => false,
        }
    }
}

/// The boolean a YAML 1.1 reader resolves `key` to, when it resolves one: the
/// "Norway problem", of which `on:` is the case every workflow hits.
fn resolved_key(key: &str) -> Option<Key> {
    match key.to_ascii_lowercase().as_str() {
        "on" | "yes" | "y" | "true" => Some(Key::Bool(true)),
        "off" | "no" | "n" | "false" => Some(Key::Bool(false)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    /// ADR-015 D3: exactly [`MAX_DEPTH`] levels are read and one more is not,
    /// for lists and mappings alike.
    #[test]
    fn the_depth_limit_is_exact_for_lists_and_mappings() {
        let list = |levels: usize| format!("{}1{}", "[".repeat(levels), "]".repeat(levels));
        let map = |levels: usize| format!("{}1{}", "{a: ".repeat(levels), "}".repeat(levels));
        for nested in [list(MAX_DEPTH), map(MAX_DEPTH)] {
            assert!(Node::parse(&nested).is_some(), "{nested}");
        }
        for nested in [list(MAX_DEPTH + 1), map(MAX_DEPTH + 1)] {
            assert!(Node::parse(&nested).is_none(), "{nested}");
        }
        // One deep branch beside a shallow one is still too deep.
        assert!(Node::parse(&format!("[1, {}]", list(MAX_DEPTH))).is_none());
    }

    /// ADR-015 D3: a file nested deeper than the reader walks is read as
    /// nothing at all, so no walk of it can run away.
    #[test]
    fn a_file_nested_past_the_limit_is_read_as_nothing() {
        let deep = |levels: usize| {
            let mut text = String::from("a: 1\n");
            for _ in 0..levels {
                text = format!(
                    "k:\n{}",
                    text.lines()
                        .map(|line| format!("  {line}\n"))
                        .collect::<String>()
                );
            }
            text
        };
        assert!(Node::parse(&deep(MAX_DEPTH - 2)).is_some());
        assert!(
            Node::parse(&deep(MAX_DEPTH + 2)).is_none(),
            "past the limit the file is not read"
        );
    }

    /// YAML 1.1 resolves `off:` and `no:` to booleans, the same trap as
    /// `on:`. A workflow that writes them is read by the name it wrote.
    #[test]
    fn a_key_yaml_reads_as_a_boolean_is_found_by_its_name() {
        let node = Node::parse("on: push\noff: never\nno: nothing\n").expect("a mapping");
        for key in ["on", "off", "no"] {
            assert!(node.at(key).is_some(), "{key} was written and must be read");
        }
        assert_eq!(node.at("maybe"), None, "a key nobody wrote is not there");
        // Every spelling YAML reads as `true` names the same entry, so `yes`
        // finds what `on:` holds. No rule asks for a name a workflow cannot
        // have, so this costs nothing.
        assert_eq!(node.at("yes"), node.at("on"));
    }

    use super::*;

    /// ADR-015 D3: `on:` is a YAML 1.1 boolean key, and a reader that misses
    /// that reads no trigger at all. Asking for `on` finds what the workflow
    /// wrote, whichever way the parser resolved the key.
    #[test]
    fn a_bare_on_key_is_not_lost_to_the_yaml_boolean() {
        let as_a_word = Node::parse("on: push\n").expect("a document");
        assert_eq!(as_a_word.at("on").and_then(Node::as_text), Some("push"));

        let as_a_list = Node::parse("on: [push, pull_request]\n").expect("a document");
        let items: Vec<&str> = as_a_list
            .at("on")
            .expect("the trigger")
            .items()
            .iter()
            .filter_map(Node::as_text)
            .collect();
        assert_eq!(items, vec!["push", "pull_request"]);

        let as_a_map = Node::parse("on:\n  push:\n    branches: [main]\n  pull_request:\n")
            .expect("a document");
        assert_eq!(
            as_a_map.at("on").map(Node::keys),
            Some(vec!["pull_request".to_string(), "push".to_string()])
        );
    }

    /// TOTAL (ADR-015 D3): nothing a repo can commit makes the reader panic,
    /// and nothing malformed becomes a value a rule can read.
    #[test]
    fn hostile_or_malformed_text_is_silence_not_a_panic() {
        for refused in [
            "\t\tnot: [yaml",
            "a: b\n  c: d\n\t\n",
            "*missing-anchor",
            "{",
            "%YAML 1.3\n---\nx: 1\n",
        ] {
            let parsed = Node::parse(refused);
            assert!(
                parsed.as_ref().and_then(|node| node.at("jobs")).is_none(),
                "{refused:?} produced a workflow-shaped value"
            );
        }
        // A plain scalar is a document, but it is no mapping, so every lookup
        // on it is silence.
        let scalar = Node::parse("just text\n").expect("a scalar document");
        assert_eq!(scalar.at("on"), None);
        assert!(scalar.keys().is_empty());
        assert!(scalar.items().is_empty());
    }

    /// ADR-015 D3: a job or step with `if: false` runs nothing, written as the
    /// boolean, as the word, or as the expression a workflow spells it with.
    #[test]
    fn a_literal_false_is_read_however_it_is_written() {
        for skipped in ["false", "False", "${{ false }}"] {
            assert!(
                Node::Text(skipped.to_string()).is_literal_false(),
                "{skipped}"
            );
        }
        assert!(Node::Bool(false).is_literal_false());
        for runs in ["true", "${{ github.event_name == 'push' }}", "always()"] {
            assert!(!Node::Text(runs.to_string()).is_literal_false(), "{runs}");
        }
        assert!(!Node::Bool(true).is_literal_false());
    }

    /// ADR-015 D3: a file that repeats one long text through aliases, flat or
    /// nested, is refused instead of held; a few ordinary aliases still read.
    #[test]
    fn a_document_that_grows_by_aliases_is_refused() {
        let long = "x".repeat(50_000);
        let flat = format!("a: &a {long}\nb: [{}]\n", vec!["*a"; 90].join(", "));
        assert!(Node::parse(&flat).is_none(), "4.5 MB from 50 KB");
        let ten = |name: &str| vec![format!("*{name}"); 10].join(", ");
        let nested = format!(
            "a: &a {long}\nb: &b [{}]\nc: &c [{}]\nd: &d [{}]\ne: [{}]\n",
            ten("a"),
            ten("b"),
            ten("c"),
            ten("d")
        );
        let started = std::time::Instant::now();
        assert!(Node::parse(&nested).is_none(), "500 MB from 50 KB");
        assert!(started.elapsed().as_secs() < 2, "{:?}", started.elapsed());
        let ordinary = Node::parse("a: &a {x: 1}\nb: *a\nc: *a\n").expect("a document");
        assert_eq!(ordinary.at("b"), ordinary.at("a"));
    }

    /// ADR-015 D3, I2c: a reader of the page must be told when a LIMIT left
    /// evidence unread, and must NOT be told when a file is simply not a YAML
    /// document — the first read less than the rules wanted, the second read
    /// everything there is (found in review, 2027-01-01).
    #[test]
    fn a_limit_is_told_apart_from_a_file_that_is_not_yaml() {
        let long = "x".repeat(50_000);
        let bomb = format!("a: &a {long}\nb: [{}]\n", vec!["*a"; 90].join(", "));
        assert_eq!(
            Node::read_within(&bomb, MAX_DOCUMENT_TEXT_BYTES, MAX_DOCUMENT_NODES),
            Err(Unread::PastALimit),
            "a document past its own limits"
        );
        assert_eq!(
            Node::read_within("a: [1, 2, 3]\n", 3, MAX_DOCUMENT_NODES),
            Err(Unread::PastALimit),
            "an allowance with too few bytes left"
        );
        assert_eq!(
            Node::read_within("a: [1, 2, 3]\n", MAX_DOCUMENT_TEXT_BYTES, 2),
            Err(Unread::PastALimit),
            "an allowance with too few values left"
        );
        assert_eq!(
            Node::read_within("a: [1, 2, 3]\n", 0, 0),
            Err(Unread::PastALimit),
            "an allowance already spent"
        );
        assert_eq!(
            Node::read_within(
                "a: \"unclosed\n  - b\n",
                MAX_DOCUMENT_TEXT_BYTES,
                MAX_DOCUMENT_NODES
            ),
            Err(Unread::NotADocument),
            "malformed YAML is not a limit: there is nothing more to read"
        );
        for malformed in ["a: *nowhere\n", "a: 1\n---\nb: 2\n"] {
            assert_eq!(
                Node::read_within(malformed, MAX_DOCUMENT_TEXT_BYTES, MAX_DOCUMENT_NODES),
                Err(Unread::NotADocument),
                "{malformed:?}"
            );
        }
        assert!(
            Node::read_within("a: 1\n", MAX_DOCUMENT_TEXT_BYTES, MAX_DOCUMENT_NODES).is_ok(),
            "a document a reader can hold"
        );
    }

    /// A job somebody commented out is ordinary: the parser's default of 32
    /// comment lines in a row refused the whole workflow. Past the reader's
    /// own limit the file is left unread, and that is a limit, although the
    /// parser reports it as a syntax error.
    #[test]
    fn a_long_run_of_comments_is_read_and_an_endless_one_is_a_limit() {
        let commented = |lines: usize| {
            format!(
                "on: push\njobs:\n{}  build: 1\n",
                "  # - run: cargo test\n".repeat(lines)
            )
        };
        let read =
            |text: &str| Node::read_within(text, MAX_DOCUMENT_TEXT_BYTES, MAX_DOCUMENT_NODES);
        let node = read(&commented(400)).expect("a workflow with a job commented out");
        assert!(node.at("jobs").is_some(), "{node:?}");
        assert_eq!(
            read(&commented(MAX_COMMENTS_IN_A_ROW + 1)),
            Err(Unread::PastALimit)
        );
    }

    /// A mapping's keys are text and values a tree holds, as its entries are.
    #[test]
    fn what_a_tree_holds_counts_its_keys() {
        let node = Node::parse("name: text\nlist: [ab, cde]\n").expect("a document");
        assert_eq!(
            node.held(),
            HeldByANode {
                bytes: "name".len() + "text".len() + "list".len() + "ab".len() + "cde".len(),
                nodes: 7,
            }
        );
    }
}
