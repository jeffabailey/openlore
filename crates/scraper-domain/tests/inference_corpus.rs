//! ADR-015 D7: the rules are measured on a labelled corpus of real public
//! repos, offline, on every change.
//!
//! The gate: **no inference the labels call wrong**. A missed philosophy is
//! reported, never failed — silence is acceptable, a false claim is not — and
//! an `unclear` label fails nothing either, because reasonable people differ.
//!
//! The corpus is `tests/fixtures/inference_corpus/*.json`: the public answers
//! GitHub gave for each repo, with one label per philosophy. `tuning` (58
//! repos) is what the rules were adjusted against; `held-out` (18 repos) was
//! kept apart for I1, `held-out-2` (24 repos) for I2, and
//! `held-out-3` (20 repos) for I2b — labelled before
//! the content rules ran and never read while a rule could still change. **No label is ever edited to make this test pass** — a wrong
//! inference is a rule to fix or a finding to report.
//!
//! This is the effect shell of the pure core: reading the fixture files is
//! the only I/O, and what it drives is the REAL `detect_signals` +
//! `derive_candidates`, never a copy of them.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use scraper_domain::{derive_candidates, detect_signals, load_mapping, FileContents, RepoFacts};

/// Inferences the labels call wrong that are accepted ANYWAY, each with its
/// reason. Ideally empty, and empty today: an entry here is a claim the
/// corpus says is false, kept on purpose.
const NAMED_EXCEPTIONS: [(&str, &str, &str); 0] = [];

/// One repo of the corpus, as its fixture records it.
#[derive(Debug, serde::Deserialize)]
struct CorpusRepo {
    full_name: String,
    set: String,
    default_branch: Option<String>,
    #[serde(default)]
    languages: BTreeMap<String, u64>,
    #[serde(default)]
    topics: Vec<String>,
    #[serde(default)]
    tree_truncated: bool,
    #[serde(default)]
    tree_paths: Vec<String>,
    /// The version tags GitHub served for the repo (ADR-015 D2).
    #[serde(default)]
    tags: Vec<String>,
    /// What each file the contents read asked for HOLDS (ADR-015 D3).
    /// `None` = the recording read no contents at all, which is
    /// `FileContents::NotRead` and silences every content rule.
    contents: Option<BTreeMap<String, String>>,
    /// The wanted files the recording did NOT read — too large, binary, or
    /// past a limit (ADR-015 D3). They are absent from `contents`, and this
    /// list is what says so; the harness checks the two agree, so a fixture
    /// cannot quietly feed a rule a file the real read would have skipped.
    #[serde(default)]
    contents_skipped: Vec<String>,
    labels: BTreeMap<String, Label>,
}

#[derive(Debug, serde::Deserialize)]
struct Label {
    verdict: String,
    why: String,
}

impl CorpusRepo {
    /// The pure facts the rules read, exactly as the effect shell builds
    /// them: the language byte counts in GitHub's own order (most bytes
    /// first, ties by name, as `adapter-github::client::parse_languages`
    /// sorts them), the file list as recorded, and the declared topics.
    fn facts(&self) -> RepoFacts {
        let mut language_bytes: Vec<(String, u64)> = self
            .languages
            .iter()
            .map(|(name, bytes)| (name.clone(), *bytes))
            .collect();
        language_bytes.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        for skipped in &self.contents_skipped {
            assert!(
                !self
                    .contents
                    .as_ref()
                    .is_some_and(|files| files.contains_key(skipped)),
                "{}: {skipped} is recorded as skipped AND as read; a file the \
                 read skipped is not evidence (ADR-015 D3)",
                self.full_name
            );
        }
        RepoFacts {
            source_url: format!("https://github.com/{}", self.full_name),
            default_branch: self.default_branch.clone(),
            topics: self.topics.clone(),
            language_bytes,
            tree_paths: self.tree_paths.clone(),
            tree_truncated: self.tree_truncated,
            cargo_lock_url: None,
            tags: self.tags.clone(),
            contents: match self.contents.clone() {
                None => FileContents::NotRead,
                Some(files) => FileContents::Read(files),
            },
        }
    }

    /// The philosophies the REAL rules infer about this repo, by slug.
    fn inferred(&self) -> Vec<String> {
        let mapping = load_mapping(scraper_domain::EMBEDDED_MAPPING_YAML)
            .expect("the embedded SSOT mapping parses");
        let signals = detect_signals(&self.facts());
        let subject = format!("github:{}", self.full_name);
        derive_candidates(&subject, &signals, &mapping)
            .iter()
            .map(|candidate| slug_of(&candidate.object))
            .collect()
    }
}

/// `org.openlore.philosophy.memory-safety` as the labels name it.
fn slug_of(object: &str) -> String {
    object
        .rsplit_once('.')
        .map_or(object, |(_, slug)| slug)
        .to_string()
}

fn corpus_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/inference_corpus")
}

/// Every labelled repo of the corpus, in file order.
fn corpus() -> Vec<CorpusRepo> {
    let dir = corpus_dir();
    let mut files: Vec<PathBuf> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("the corpus at {} must be readable: {e}", dir.display()))
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "json"))
        .collect();
    files.sort();
    assert!(
        files.len() >= 50,
        "ADR-015 D7 asks for at least 50 labelled repos; found {}",
        files.len()
    );
    files
        .iter()
        .map(|path| {
            let bytes = std::fs::read(path).expect("a corpus file");
            serde_json::from_slice(&bytes)
                .unwrap_or_else(|e| panic!("{} is a labelled repo: {e}", path.display()))
        })
        .collect()
}

/// What one set's run found, per philosophy.
#[derive(Debug, Default, Clone)]
struct Tally {
    supported: usize,
    unclear: usize,
    unlabelled: usize,
    wrong: usize,
    /// The repos whose labels support this philosophy and whose evidence no
    /// rule read: reported, never failed (ADR-015 D7). Named, because a count
    /// alone cannot be acted on.
    missed: Vec<String>,
}

/// One inference the labels call wrong: the repo, the philosophy, and the
/// reason the labeller gave.
struct WrongInference {
    repo: String,
    philosophy: String,
    why: String,
}

/// Run the real rules over `set` and report what the labels say about every
/// inference. Returns the per-philosophy tally and every wrong inference.
fn measure(set: &str) -> (BTreeMap<String, Tally>, Vec<WrongInference>) {
    let mut tally: BTreeMap<String, Tally> = BTreeMap::new();
    let mut wrong: Vec<WrongInference> = Vec::new();
    for repo in corpus().iter().filter(|repo| repo.set == set) {
        let inferred = repo.inferred();
        for philosophy in &inferred {
            let entry = tally.entry(philosophy.clone()).or_default();
            match repo.labels.get(philosophy) {
                None => entry.unlabelled += 1,
                Some(label) => match label.verdict.as_str() {
                    "supported" => entry.supported += 1,
                    "unclear" => entry.unclear += 1,
                    _ => {
                        entry.wrong += 1;
                        wrong.push(WrongInference {
                            repo: repo.full_name.clone(),
                            philosophy: philosophy.clone(),
                            why: label.why.clone(),
                        });
                    }
                },
            }
        }
        // A philosophy the labels support that no rule found: reported, not
        // failed (ADR-015 D7).
        for (philosophy, label) in &repo.labels {
            if label.verdict == "supported" && !inferred.contains(philosophy) {
                tally
                    .entry(philosophy.clone())
                    .or_default()
                    .missed
                    .push(repo.full_name.clone());
            }
        }
    }
    (tally, wrong)
}

/// The per-philosophy report a reader of the test output gets.
fn report(set: &str, tally: &BTreeMap<String, Tally>) -> String {
    let mut lines = vec![format!(
        "{set}: philosophy                    supported unclear unlabelled wrong missed"
    )];
    let mut total = Tally::default();
    for (philosophy, t) in tally {
        total.supported += t.supported;
        total.unclear += t.unclear;
        total.unlabelled += t.unlabelled;
        total.wrong += t.wrong;
        total.missed.extend(t.missed.iter().cloned());
        lines.push(format!(
            "{set}: {philosophy:<32} {:>9} {:>7} {:>10} {:>5} {:>6}",
            t.supported,
            t.unclear,
            t.unlabelled,
            t.wrong,
            t.missed.len()
        ));
    }
    lines.push(format!(
        "{set}: {:<32} {:>9} {:>7} {:>10} {:>5} {:>6}",
        "TOTAL",
        total.supported,
        total.unclear,
        total.unlabelled,
        total.wrong,
        total.missed.len()
    ));
    for (philosophy, t) in tally {
        if !t.missed.is_empty() {
            lines.push(format!(
                "{set}: missed {philosophy}: {}",
                t.missed.join(", ")
            ));
        }
    }
    lines.join("\n")
}

/// The gate itself, over one set: print the counts, then fail on any
/// inference the labels call wrong that is not a named exception.
fn gate(set: &str) {
    let (tally, wrong) = measure(set);
    println!("{}", report(set, &tally));
    let unexcused: Vec<&WrongInference> = wrong
        .iter()
        .filter(|w| {
            !NAMED_EXCEPTIONS
                .iter()
                .any(|(repo, philosophy, _)| *repo == w.repo && *philosophy == w.philosophy)
        })
        .collect();
    assert!(
        unexcused.is_empty(),
        "WHAT: {} inference(s) of the {set} set are what the labels call wrong.\n\
         WHY: a rule fires only when its evidence meets the philosophy's own \
         definition (ADR-015 D2); the gate of ADR-015 D7 admits no inference \
         the labels call wrong.\n\
         HOW: fix the rule the evidence does not support — never the label, \
         and never by naming the repo in the rule. A claim kept on purpose \
         goes in NAMED_EXCEPTIONS with its reason.\n{}",
        unexcused.len(),
        unexcused
            .iter()
            .map(|w| format!("  {} {}: {}", w.repo, w.philosophy, w.why))
            .collect::<Vec<_>>()
            .join("\n")
    );
}

/// ADR-015 D7: the 58 repos the rules were written against.
#[test]
fn the_tuning_set_has_no_inference_its_labels_call_wrong() {
    gate("tuning");
}

/// ADR-015 D7: the 18 repos kept apart from the rules. The set has now been
/// seen, so this is a regression check, not a measurement of accuracy.
#[test]
fn the_held_out_set_has_no_inference_its_labels_call_wrong() {
    gate("held-out");
}

/// ADR-015 D7: 24 further repos, labelled before the I2 rules ran and never
/// read while a rule could still change — the measurement the first held-out
/// set can no longer give (§3: "A new measurement needs new repos").
#[test]
fn the_second_held_out_set_has_no_inference_its_labels_call_wrong() {
    gate("held-out-2");
}

/// ADR-015 D7: 20 further repos, chosen and labelled before the I2b rules were
/// final and kept outside the repo until they were.
#[test]
fn the_third_held_out_set_has_no_inference_its_labels_call_wrong() {
    gate("held-out-3");
}

/// Every declared topic is an inference too (ADR-015 D2, last row), so the
/// corpus measures them with the rest: this pins that a repo whose topics
/// name a seeded philosophy really does reach the gate above, and that the
/// corpus is the four sets ADR-015 D7 names.
#[test]
fn the_corpus_covers_every_set_and_the_topics_they_declare() {
    let corpus = corpus();
    let tuning = corpus.iter().filter(|r| r.set == "tuning").count();
    let held_out = corpus.iter().filter(|r| r.set == "held-out").count();
    let held_out_2 = corpus.iter().filter(|r| r.set == "held-out-2").count();
    let held_out_3 = corpus.iter().filter(|r| r.set == "held-out-3").count();
    assert_eq!(
        (tuning, held_out, held_out_2, held_out_3),
        (58, 18, 24, 20),
        "the four sets of ADR-015 D7"
    );
    assert!(
        held_out + held_out_2 >= 15,
        "ADR-015 D7 keeps at least 15 repos apart from the rules"
    );
    let declared: usize = corpus
        .iter()
        .flat_map(|repo| {
            repo.topics
                .iter()
                .filter(|topic| lexicon::philosophy::resolve(topic).is_some())
        })
        .count();
    assert!(
        declared > 0,
        "the corpus must hold at least one declared philosophy topic, or the \
         topic rule is measured by nothing"
    );
}
