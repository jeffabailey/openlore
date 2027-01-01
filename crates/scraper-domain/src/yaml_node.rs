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

/// The parser's own limits, set for a small file from a stranger. Its defaults
/// admit 64 MiB of text and 50,000 aliases.
fn parser_limits() -> serde_saphyr::Options {
    let mut options = serde_saphyr::Options::default();
    options.alias_limits.max_total_replayed_events = MAX_DOCUMENT_NODES;
    // Never without a budget, whatever the parser's default becomes.
    let budget = options.budget.get_or_insert_with(Default::default);
    budget.max_aliases = 100;
    budget.max_nodes = MAX_DOCUMENT_NODES;
    budget.max_total_scalar_bytes = MAX_DOCUMENT_TEXT_BYTES;
    options
}

impl Node {
    /// Parse `text` as YAML (JSON is YAML), or `None` when it is not a
    /// document this reader can hold. PURE + total: no panic on any input.
    pub fn parse(text: &str) -> Option<Node> {
        serde_saphyr::from_str_with_options::<Node>(text, parser_limits())
            .ok()
            .filter(Node::bounded)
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
}
